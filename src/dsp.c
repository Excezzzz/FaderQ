// Private stereo LADSPA module. One anonymous shared object per filter.
// Only the descriptor ABI is needed. No dependency on an installed LADSPA SDK.
#include <math.h>
#include <rnnoise.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { int flags; float min, max; } Hint;
typedef struct Descriptor {
    unsigned long id;
    const char *label;
    int properties;
    const char *name, *maker, *copyright;
    unsigned long count;
    const int *types;
    const char *const *names;
    const Hint *hints;
    void *data;
    void *(*instantiate)(const struct Descriptor *, unsigned long);
    void (*connect)(void *, unsigned long, float *);
    void (*activate)(void *);
    void (*run)(void *, unsigned long);
    void (*run_adding)(void *, unsigned long);
    void (*set_gain)(void *, float);
    void (*deactivate)(void *);
    void (*cleanup)(void *);
} Descriptor;

enum {
    DRY_L, DRY_R, OUT_L, OUT_R, TRIM, MASTER, BYPASS, MUTE,
    DENOISE, HIGHPASS, THRESHOLD, RATIO, ATTACK, RELEASE, MAKEUP, CEILING, LIMITER,
    LOWPASS, REVERB, DECAY, PREDELAY, DAMPING, WIDTH,
    STEREO_WIDTH, MONO_BASS, EXP_THRESHOLD, EXP_RATIO, EXP_RELEASE, LIMIT_RELEASE, MIC_CHANNEL,
    AUTO_LEVEL, DECLICK, MIC_GAIN, PORTS
};
static const char *const names[PORTS] = {
    "DryL", "DryR", "OutL", "OutR", "Mult", "Master", "Bypass", "Mute",
    "Denoise", "Highpass", "Threshold", "Ratio", "Attack", "Release", "Makeup", "Ceiling", "Limiter",
    "Lowpass", "Reverb", "Decay", "Predelay", "Damping", "Width",
    "StereoWidth", "MonoBass", "ExpThreshold", "ExpRatio", "ExpRelease", "LimitRelease", "MicChannel",
    "AutoLevel", "Declick", "MicGain"
};
enum { INPUT = 1, OUTPUT = 2, CONTROL = 4, AUDIO = 8, BOUNDED = 3 };
static const int types[PORTS] = {
    INPUT|AUDIO, INPUT|AUDIO, OUTPUT|AUDIO, OUTPUT|AUDIO,
    [TRIM ... MIC_GAIN] = INPUT|CONTROL
};
static const Hint hints[PORTS] = {
    [TRIM ... MUTE] = {BOUNDED, 0, 1},
    [DENOISE] = {BOUNDED, 0, 100}, [HIGHPASS] = {BOUNDED, 0, 250},
    [THRESHOLD] = {BOUNDED, -60, 0}, [RATIO] = {BOUNDED, 1, 12},
    [ATTACK] = {BOUNDED, 1, 100}, [RELEASE] = {BOUNDED, 20, 1000},
    [MAKEUP] = {BOUNDED, -12, 12}, [CEILING] = {BOUNDED, -12, 0},
    [LIMITER] = {BOUNDED, 0, 1},
    [LOWPASS] = {BOUNDED, 1000, 20000}, [REVERB] = {BOUNDED, 0, 100},
    [DECAY] = {BOUNDED, .2f, 6}, [PREDELAY] = {BOUNDED, 0, 120},
    [DAMPING] = {BOUNDED, 1000, 18000}, [WIDTH] = {BOUNDED, 0, 150},
    [STEREO_WIDTH] = {BOUNDED, 0, 200}, [MONO_BASS] = {BOUNDED, 0, 300},
    [EXP_THRESHOLD] = {BOUNDED, -80, 0}, [EXP_RATIO] = {BOUNDED, 1, 8},
    [EXP_RELEASE] = {BOUNDED, 20, 1000}, [LIMIT_RELEASE] = {BOUNDED, 20, 1000},
    [MIC_CHANNEL] = {BOUNDED, 0, 2},
    [AUTO_LEVEL] = {BOUNDED, 0, 1}, [DECLICK] = {BOUNDED, 0, 100},
    [MIC_GAIN] = {BOUNDED, 100, 400}
};

typedef struct {
    // Keep small moves over long fades from stalling and jumping at the end.
    double value, step;
    float target;
    unsigned left;
} Ramp;

static void set(Ramp *r, float target, unsigned samples) {
    if (r->target == target) return;
    r->target = target;
    r->left = samples;
    r->step = (target - r->value) / samples;
}

static inline float tick(Ramp *r) {
    if (r->left) r->value = --r->left ? r->value + r->step : r->target;
    return r->value;
}

// Crossfade complete paths (including Master), not two multiplying ramps.
// Restart from the last rendered weights on reversal. Complementary cubic
// weights have zero endpoint slope and preserve identical correlated signals.
typedef struct { double dry, wet; } Weights;
typedef struct {
    Weights from, current, to;
    double inverse_length;
    unsigned left;
    bool started, bypass, exiting;
} Crossfade;

static void redirect(Crossfade *f, Weights to, unsigned length) {
    f->from = f->current;
    f->to = to;
    f->inverse_length = 1. / length;
    f->left = length;
}

static inline Weights advance(Crossfade *f) {
    if (f->left) {
        if (!--f->left) return f->current = f->to;
        double t = 1. - f->left * f->inverse_length;
        t = t * t * (3 - 2 * t);
        f->current.dry = f->from.dry + t * (f->to.dry - f->from.dry);
        f->current.wet = f->from.wet + t * (f->to.wet - f->from.wet);
    }
    return f->current;
}

// Stereo TPT bell. g is the prewarped frequency, k = 1/(Q*A) and
// A = 10^(gain/40). At rest the response matches Band::db in eq.rs.
typedef struct { double g, k, a; } Coeff;
typedef struct {
    float *port[3], hz, q, db;
    Coeff current, target, factor;
    unsigned left;
    double inv, mix, state[2][2];
} Peak;

static void peak_coefficients(Peak *b) {
    Coeff c = b->current;
    b->inv = 1 / (1 + c.g * (c.g + c.k));
    b->mix = c.k * (c.a * c.a - 1);
}

static void tune_peak(Peak *b, double rate, const float *values) {
    float hz = fminf(20000, fmaxf(20, values ? values[0] : *b->port[0]));
    float q = fminf(10, fmaxf(.2f, values ? values[1] : *b->port[1]));
    float db = fminf(12, fmaxf(-12, values ? values[2] : *b->port[2]));
    if (hz == b->hz && q == b->q && db == b->db) return;
    b->hz = hz;
    b->q = q;
    b->db = db;
    double a = exp(db * (M_LN10 / 40));
    b->target = (Coeff){tan(M_PI * fmin(hz / rate, .49)), 1 / (q * a), a};
    if (!db && (b->mix || b->left)) {
        // Removed slots carry a neutral placeholder frequency. Fade the
        // existing bell in place instead of sweeping it across the spectrum.
        b->target.g = b->current.g;
        b->target.k = b->current.k * b->current.a;
    }
    if (!b->mix && !b->left) {
        // A flat band has no audible state. Start it at the requested
        // frequency, then bring in its gain from unity.
        b->current = (Coeff){b->target.g, 1. / q, 1};
        if (!db) {
            b->left = 0;
            return;
        }
    }
    // Exponential steps give a linear sweep in octaves and dB. Retarget
    // from the instantaneous coefficients even across tiny host blocks.
    b->left = (unsigned)fmax(1, rate * .020);
    double step = 1. / b->left;
    b->factor.g = pow(b->target.g / b->current.g, step);
    b->factor.k = pow(b->target.k / b->current.k, step);
    b->factor.a = pow(b->target.a / b->current.a, step);
}

static inline void peak_sample(Peak *b, double x[2]) {
    if (b->left) {
        if (--b->left) {
            b->current.g *= b->factor.g;
            b->current.k *= b->factor.k;
            b->current.a *= b->factor.a;
        } else {
            b->current = b->target;
            if (!b->db) memset(b->state, 0, sizeof(b->state));
        }
        peak_coefficients(b);
    }
    if (!b->mix && !b->left) return;
    double g = b->current.g;
    for (int c = 0; c < 2; c++) {
        double *s = b->state[c];
        double band = (s[0] + g * (x[c] - s[1])) * b->inv;
        double z1 = 2 * band - s[0], z2 = s[1] + 2 * g * band;
        // Reset the integrators together. Zeroing only one can turn the
        // tail of a low bell into a very slowly decaying DC offset.
        if (fabs(z1) < 1e-25 && fabs(z2) < 1e-25) z1 = z2 = 0;
        s[0] = z1;
        s[1] = z2;
        x[c] += band * b->mix;
    }
}

typedef struct {
    Ramp blend, cutoff;
    double z1[2], z2[2];
} Butterworth;

typedef struct {
    float *data;
    unsigned size, pos;
} Delay;

enum { LINES = 8, STAGES = 4 };
typedef struct {
    Delay diffuser[2][STAGES], line[LINES];
    float *buffer;
    size_t samples;
    unsigned capacity, pos, tap, next, requested;
    Ramp fade, wet, width, damping, feedback[LINES], level;
    float filtered[LINES], decay, hz;
    bool active;
} Reverb;

// Scale the delay lengths with sample rate. Use distinct prime lengths to
// avoid coincident reflections, including at integer multiples of 48 kHz.
static unsigned delay_size(unsigned at48k, float rate) {
    unsigned n = (unsigned)roundf(at48k * (rate / 48000.f)) | 1u;
    for (;; n += 2) {
        unsigned d = 3;
        while (d * d <= n && n % d) d += 2;
        if (d * d > n) return n;
    }
}

static bool prepare_reverb(Reverb *r, float rate) {
    static const unsigned lengths[LINES] = {1061, 1187, 1361, 1543, 1747, 1999, 2267, 2539};
    static const unsigned early[2][STAGES] = {{107, 241, 397, 617}, {127, 211, 463, 547}};
    r->capacity = (unsigned)ceilf(rate * .12f) + 1;
    r->samples = 2 * r->capacity;
    Delay *delays[LINES + 2 * STAGES];
    for (int i = 0; i < LINES; i++) {
        delays[i] = &r->line[i];
        delays[i]->size = delay_size(lengths[i], rate);
    }
    for (int c = 0; c < 2; c++) {
        for (int i = 0; i < STAGES; i++) {
            Delay *d = &r->diffuser[c][i];
            delays[LINES + c * STAGES + i] = d;
            d->size = delay_size(early[c][i], rate);
        }
    }
    for (int i = 0; i < LINES + 2 * STAGES; i++) r->samples += delays[i]->size;
    r->buffer = calloc(r->samples, sizeof(float));
    if (!r->buffer) return false;
    float *head = r->buffer + 2 * r->capacity;
    for (int i = 0; i < LINES + 2 * STAGES; i++) {
        delays[i]->data = head;
        head += delays[i]->size;
    }
    return true;
}

static void clear_reverb(Reverb *r) {
    if (!r->active) return;
    memset(r->buffer, 0, r->samples * sizeof(float));
    memset(r->filtered, 0, sizeof(r->filtered));
    r->fade = r->wet = (Ramp){0};
    r->active = false;
}

// RNNoise 0.2 has two frames of internal delay. We also collect one full
// input frame before emitting it, independently of PipeWire's block size.
enum { FRAME = 480, DELAY = FRAME * 3 };
typedef struct {
    DenoiseState *model;
    float input[FRAME], output[FRAME], dry[DELAY];
} Voice;

typedef struct {
    float rms, probability, transient;
} SpeechFrame;

typedef struct {
    SpeechFrame frames[DELAY / FRAME];
    float floor, boost_db, previous_vad;
    Ramp boost, duck, depth;
    bool analyzing;
} Speech;

typedef struct {
    Ramp blend;
    double envelope, gain;
    float threshold, slope, attack, release, decay;
} Expander;

typedef struct {
    float *port[PORTS];
    float rate;
    unsigned ramp;
    bool mic, voice_dirty;
    unsigned mic_channel;
    Crossfade path;
    Ramp trim, makeup, amount, neural;
    Butterworth hp, lp, side_hp;
    Ramp stereo_width;
    Expander expander;
    Reverb room;
    float reduction;
    double limit; // Avoid stalling just below unity on long releases.
    Voice voice[2];
    Speech speech;
    unsigned pos, filled;
    size_t bands, active_end;
    unsigned revision, tuned;
    float *snapshot;
    Peak eq[];
} Processor;

// One private module per graph, one control writer. Atomic words make even
// an interrupted copy race-free. The audio thread never waits for the writer.
static _Atomic unsigned *pending;
static size_t control_count;
static atomic_uint revision, privacy;
_Static_assert(sizeof(unsigned) == sizeof(float), "Expected 32-bit control words");

// One producer per private module, one mic callback. Leave one slot empty
// to distinguish full from empty. Only the callback advances the read head.
enum { PAD_SIZE = 4800 + 1 };
static float pad[PAD_SIZE][2];
static atomic_uint pad_read, pad_write, pad_reset;
_Static_assert(ATOMIC_INT_LOCK_FREE == 2, "Soundpad requires lock-free indices");

// Called by the control thread, serialized with pushes. An idle graph may
// never run again, so don't wait for the consumer to acknowledge the reset.
void msd_clear_soundpad(void) {
    atomic_store(&pad_reset, 1);
}

size_t msd_soundpad(const float *pcm, size_t frames) {
    if (atomic_load(&privacy) || atomic_load(&pad_reset)) return 0;
    unsigned read = atomic_load_explicit(&pad_read, memory_order_acquire);
    unsigned write = atomic_load_explicit(&pad_write, memory_order_relaxed);
    unsigned space = (read + PAD_SIZE - write - 1) % PAD_SIZE;
    if (frames > space) frames = space;
    if (!frames) return 0;
    size_t first = frames < PAD_SIZE - write ? frames : PAD_SIZE - write;
    memcpy(pad + write, pcm, first * sizeof(*pad));
    if (first < frames) memcpy(pad, pcm + first * 2, (frames - first) * sizeof(*pad));
    atomic_store_explicit(&pad_write, (write + frames) % PAD_SIZE, memory_order_release);
    return frames;
}

static void mix_soundpad(Processor *p, unsigned long count, float ceiling) {
    unsigned read = atomic_load_explicit(&pad_read, memory_order_relaxed);
    unsigned write = atomic_load_explicit(&pad_write, memory_order_acquire);
    for (unsigned long i = 0; i < count && read != write; i++) {
        float sum[2];
        for (int c = 0; c < 2; c++) {
            float sample = pad[read][c];
            sum[c] = p->port[OUT_L + c][i] + (isfinite(sample) ? sample : 0);
        }
        // Link both channels to preserve the stereo image on peaks.
        float peak = fmaxf(fabsf(sum[0]), fabsf(sum[1]));
        float gain = peak > ceiling ? ceiling / peak : 1;
        for (int c = 0; c < 2; c++)
            p->port[OUT_L + c][i] = isfinite(sum[c]) ? sum[c] * gain : 0;
        read = (read + 1) % PAD_SIZE;
    }
    atomic_store_explicit(&pad_read, read, memory_order_release);
}

void msd_publish(const float *values) {
    if (values[MUTE - TRIM] >= .5f) {
        atomic_store(&privacy, 1);
        msd_clear_soundpad();
    }
    unsigned version = atomic_load_explicit(&revision, memory_order_relaxed);
    atomic_store_explicit(&revision, version + 1, memory_order_relaxed);
    atomic_thread_fence(memory_order_release);
    for (size_t i = 0; i < control_count; i++) {
        unsigned word;
        memcpy(&word, values + i, sizeof(word));
        atomic_store_explicit(&pending[i], word, memory_order_relaxed);
    }
    unsigned next = version + 2;
    atomic_store_explicit(&revision, next ? next : 2, memory_order_release);
    if (values[MUTE - TRIM] < .5f) atomic_store(&privacy, 0);
}

static void receive_controls(Processor *p) {
    unsigned version = atomic_load_explicit(&revision, memory_order_acquire);
    if (version == p->revision || (version & 1)) return;
    float *scratch = p->snapshot + control_count;
    for (size_t i = 0; i < control_count; i++) {
        unsigned word = atomic_load_explicit(&pending[i], memory_order_relaxed);
        memcpy(scratch + i, &word, sizeof(word));
    }
    atomic_thread_fence(memory_order_acquire);
    if (atomic_load_explicit(&revision, memory_order_relaxed) != version) return;
    memcpy(p->snapshot, scratch, control_count * sizeof(float));
    p->revision = version;
}

enum { ACTIVE, FADING, DRY };
static atomic_int shutdown_state;
// The process loads a private module per graph. Publish the most recent block
// without locking the audio thread or touching the processor from the GUI.
static _Atomic unsigned reduction_db100;
// Positive IEEE floats sort like unsigned words. The UI drains the peak
// between repaints, with one lock-free publication per selected input block.
static atomic_uint input_peak;
float msd_input_peak(void) {
    unsigned word = atomic_exchange(&input_peak, 0);
    float peak;
    memcpy(&peak, &word, sizeof(peak));
    return peak;
}
static void publish_peak(float peak) {
    unsigned word;
    memcpy(&word, &peak, sizeof(word));
    unsigned old = atomic_load(&input_peak);
    while (old < word && !atomic_compare_exchange_weak(&input_peak, &old, word)) {}
}

static _Atomic unsigned sample_rate;
unsigned msd_sample_rate(void) {
    return atomic_load_explicit(&sample_rate, memory_order_relaxed);
}
_Static_assert(ATOMIC_INT_LOCK_FREE == 2, "Audio metering requires lock-free integers");
unsigned msd_reduction(void) {
    return atomic_load_explicit(&reduction_db100, memory_order_relaxed);
}

bool msd_return_dry(void) {
    int state = ACTIVE;
    atomic_compare_exchange_strong(&shutdown_state, &state, FADING);
    return state == DRY;
}

static void cleanup(void *handle) {
    Processor *p = handle;
    for (int c = 0; c < 2; c++)
        if (p->voice[c].model) rnnoise_destroy(p->voice[c].model);
    free(p->snapshot);
    free(p->room.buffer);
    free(p);
}

static void *instantiate(const Descriptor *desc, unsigned long rate) {
    bool mic = desc->id == 910002;
    if (!rate || rate > 1000000) return NULL;
    if (mic && (rate != 48000 || rnnoise_get_frame_size() != FRAME)) return NULL;
    size_t bands = (desc->count - PORTS) / 3;
    Processor *p = calloc(1, sizeof(*p) + bands * sizeof(Peak));
    if (!p) return NULL;
    p->mic = mic;
    p->bands = bands;
    p->rate = rate;
    p->ramp = (unsigned)fmax(1, rate * .015);
    p->stereo_width = (Ramp){.value = 1, .target = 1};
    p->limit = 1;
    if (control_count) p->snapshot = calloc(control_count * 2, sizeof(float));
    if ((control_count && !p->snapshot) || !prepare_reverb(&p->room, p->rate)) {
        cleanup(p);
        return NULL;
    }
    if (mic) {
        for (int c = 0; c < 2; c++) {
            p->voice[c].model = rnnoise_create(NULL);
            if (!p->voice[c].model) {
                cleanup(p);
                return NULL;
            }
        }
    }
    atomic_store_explicit(&sample_rate, rate, memory_order_relaxed);
    return p;
}

static void connect_port(void *handle, unsigned long port, float *buffer) {
    Processor *p = handle;
    if (port < PORTS) p->port[port] = buffer;
    else p->eq[(port - PORTS) / 3].port[(port - PORTS) % 3] = buffer;
}

static inline float control(Processor *p, int i) {
    float value = p->revision ? p->snapshot[i - TRIM] : *p->port[i];
    return fminf(hints[i].max, fmaxf(hints[i].min, value));
}

static inline float mix(float a, float b, float t) {
    return t == 1 ? b : (t == 0 ? a : a + t * (b - a));
}

static inline float amplitude(float db) {
    return expf(db * (float)(M_LN10 / 20));
}

static void tune(Butterworth *f, float hz, float rate, unsigned ramp) {
    if (hz > 0) {
        float g = tanf((float)M_PI * fminf(hz / rate, .49f));
        set(&f->cutoff, g, f->blend.value ? ramp : 1);
    }
    set(&f->blend, hz > 0, ramp);
}

// State-variable Butterworth, with independent cutoff and bypass ramps.
static inline void filter_sample(Butterworth *f, float *x, int channels, bool lowpass) {
    if (!f->blend.left && !f->blend.value) return;
    float blend = tick(&f->blend);
    double g = tick(&f->cutoff);
    double a = 1 / (1 + g * (M_SQRT2 + g));
    for (int c = 0; c < channels; c++) {
        double high = (x[c] - (M_SQRT2 + g) * f->z1[c] - f->z2[c]) * a;
        double band = f->z1[c] + g * high;
        double low = f->z2[c] + g * band;
        double z1 = band + g * high, z2 = low + g * band;
        f->z1[c] = blend && fabs(z1) > 1e-25 ? z1 : 0;
        f->z2[c] = blend && fabs(z2) > 1e-25 ? z2 : 0;
        x[c] = mix(x[c], lowpass ? low : high, blend);
    }
}

static inline void image_stereo(Processor *p, float x[2]) {
    float width = tick(&p->stereo_width);
    Butterworth *hp = &p->side_hp;
    if (width == 1 && !hp->blend.left && !hp->blend.value) return;
    // Leave Mid intact. Removing LF from Side makes bass common to L and R.
    float mid = .5f * (x[0] + x[1]), side = .5f * (x[0] - x[1]);
    filter_sample(hp, &side, 1, false);
    if (width == 1 && !hp->blend.value) return;
    x[0] = mid + width * side;
    x[1] = mid - width * side;
}

static void configure_expander(Processor *p) {
    Expander *e = &p->expander;
    float slope = control(p, EXP_RATIO) - 1;
    set(&e->blend, slope > 0, p->ramp);
    // Keep the old curve until the fade to unity has finished.
    if (!slope) return;
    if (!e->blend.value) e->envelope = e->gain = 0;
    e->slope = slope;
    e->threshold = amplitude(control(p, EXP_THRESHOLD));
    e->attack = -expm1f(-1000 / p->rate);
    e->release = -expm1f(-1000 / (p->rate * control(p, EXP_RELEASE)));
    e->decay = expf(-1 / (.020f * p->rate));
}

static inline float expand_gain(Expander *e, float peak) {
    float blend = tick(&e->blend);
    if (!blend) return 1;
    // Linked peak follower bridges speech zero crossings. Open in 1 ms,
    // close at the requested release rate. Below threshold the output
    // slope in dB is 1 + slope, with a maximum attenuation of 80 dB.
    e->envelope = fmax(peak, e->envelope * e->decay);
    if (e->envelope < 1e-20) e->envelope = 0;
    float target = e->envelope >= e->threshold ? 1 :
        fmaxf(.0001f, powf(e->envelope / e->threshold, e->slope));
    if (!e->gain) e->gain = target; // The initial fade already smooths engagement.
    e->gain += (target - e->gain) * (target > e->gain ? e->attack : e->release);
    return mix(1, e->gain, blend);
}

static void configure_reverb(Processor *p) {
    Reverb *r = &p->room;
    float wet = control(p, REVERB) * .01f;
    if (!wet && !r->active) return;
    unsigned ramp = r->active ? p->ramp : 1;
    set(&r->wet, wet, p->ramp);
    set(&r->width, control(p, WIDTH) * .01f, ramp);
    r->requested = (unsigned)roundf(control(p, PREDELAY) * p->rate / 1000);
    if (!r->active) r->tap = r->next = r->requested;
    float hz = control(p, DAMPING);
    if (hz != r->hz || !r->active) {
        // Exact -3 dB frequency of a one-pole low-pass in each feedback path.
        float s = 1 - cosf(2 * (float)M_PI * fminf(hz / p->rate, .49f));
        set(&r->damping, sqrtf(s * (s + 2)) - s, ramp);
        r->hz = hz;
    }
    float decay = control(p, DECAY);
    if (decay != r->decay || !r->active) {
        // Each traversal attenuates by 60 dB per RT60 at low frequencies.
        float loss = 0;
        for (int i = 0; i < LINES; i++) {
            float gain = amplitude(-60.f * r->line[i].size / (p->rate * decay));
            set(&r->feedback[i], gain, ramp);
            loss += 1 - gain * gain;
        }
        set(&r->level, .65f * sqrtf(loss / LINES), ramp);
        r->decay = decay;
    }
    r->active = true;
}

static inline float clean(float x) {
    return fabsf(x) < 1e-20f ? 0 : x;
}

static inline void push(Delay *d, float x) {
    d->data[d->pos] = clean(x);
    if (++d->pos == d->size) d->pos = 0;
}

static inline float *tap(Reverb *r, unsigned delay) {
    return r->buffer + 2 * ((r->pos < delay ? r->capacity : 0) + r->pos - delay);
}

static inline void reverberate(Reverb *r, float x[2], unsigned ramp) {
    float wet = tick(&r->wet);
    if (!wet) {
        clear_reverb(r);
        return;
    }
    // Crossfade fixed taps instead of pitch-shifting a moving read head.
    // Coalesce rapid edits until the current pair finishes fading.
    if (!r->fade.left && r->requested != r->tap) {
        r->next = r->requested;
        set(&r->fade, 1, ramp);
    }
    float fade = tick(&r->fade);
    float *write = tap(r, 0), *a = tap(r, r->tap), *b = tap(r, r->next);
    float early[2];
    for (int c = 0; c < 2; c++) {
        write[c] = clean(x[c]);
        float v = mix(a[c], b[c], fade);
        // Cascaded Schroeder allpasses spread both inputs independently.
        for (int j = 0; j < STAGES; j++) {
            Delay *d = &r->diffuser[c][j];
            float k = j < 2 ? .7f : .55f;
            float y = d->data[d->pos] - k * v;
            push(d, v + k * y);
            v = y;
        }
        early[c] = v;
    }
    if (++r->pos == r->capacity) r->pos = 0;
    if (fade && !r->fade.left) {
        r->tap = r->next;
        r->fade = (Ramp){0};
    }

    float v[LINES], alpha = tick(&r->damping);
    for (int i = 0; i < LINES; i++) {
        Delay *d = &r->line[i];
        float prev = r->filtered[i];
        r->filtered[i] = clean(prev + alpha * (d->data[d->pos] - prev));
        v[i] = r->filtered[i];
    }
    // Fast Hadamard transform. Signed permutation and 1/sqrt(8) keep
    // the scattering matrix orthogonal, with no energy gain in the loop.
    for (int stride = 1; stride < LINES; stride *= 2) {
        for (int base = 0; base < LINES; base += 2 * stride) {
            for (int i = base; i < base + stride; i++) {
                float t = v[i];
                v[i] += v[i + stride];
                v[i + stride] = t - v[i + stride];
            }
        }
    }
    for (int i = 0; i < LINES; i++) {
        float feedback = v[(i + 3) % LINES] * (i & 2 ? -.35355339f : .35355339f);
        float input = early[i & 1] * (i & 4 ? -.5f : .5f);
        push(&r->line[i], input + tick(&r->feedback[i]) * feedback);
    }
    float level = tick(&r->level);
    float left = .4f * early[0] + level * v[2], right = .4f * early[1] + level * v[5];
    float mid = .5f * (left + right), side = .5f * (left - right) * tick(&r->width);
    x[0] = mix(x[0], mid + side, wet);
    x[1] = mix(x[1], mid - side, wet);
}

// Measure the louder channel, preserving the stereo image and avoiding
// cancellation. A sharp edge relative to frame RMS distinguishes key strikes
// from sustained noise. Protect voiced consonants as VAD confidence rises.
static SpeechFrame analyze_speech(Processor *p, unsigned start, float probability) {
    float rms = 0, transient = 0;
    for (int c = 0; c < 2; c++) {
        const float *x = p->voice[c].dry + start;
        float energy = 0, peak = 0, edge = 0;
        for (unsigned j = 0; j < FRAME; j++) {
            energy += x[j] * x[j];
            peak = fmaxf(peak, fabsf(x[j]));
            if (j) edge = fmaxf(edge, fabsf(x[j] - x[j-1]));
        }
        float level = sqrtf(energy / FRAME);
        rms = fmaxf(rms, level);
        if (peak > .002f && level > 0) {
            float crest = (peak / level - 3.f) * .5f;
            float sharp = (edge / level - 2.f) * .5f;
            transient = fmaxf(transient, fminf(1, fminf(crest, sharp)));
        }
    }
    // A single isolated impulse can itself cause a high VAD reading.
    // Protect speech only when there was voice in the preceding frame too.
    float prior = p->speech.previous_vad;
    p->speech.previous_vad = probability;
    if (transient > 0) probability = fminf(probability, prior);
    return (SpeechFrame){rms, probability, transient};
}

static void level_speech(Speech *s, SpeechFrame frame) {
    // Learn ambience only from non-speech. Freeze the learned boost during
    // pauses, but fade its audible contribution out so it cannot lift hiss.
    if (frame.probability < .2f && frame.transient < .25f) {
        float speed = frame.rms < s->floor ? .1f : .015f;
        s->floor += speed * (frame.rms - s->floor);
    }
    bool speech = frame.probability >= .6f && frame.transient < .5f &&
                  frame.rms > fmaxf(.001f, 2 * s->floor);
    if (speech) {
        // Aim for -20 dBFS RMS. At 10 ms per frame, back off much faster
        // than we raise distant speech. Leave loud speech to the compressor.
        float target = fminf(18, fmaxf(0, -20 - 20 * log10f(frame.rms)));
        // After a pause the stored gain belongs to the previous phrase.
        // Never ramp back up past what the new voice level needs.
        if (!s->boost.target) s->boost_db = fminf(s->boost_db, target);
        s->boost_db += fminf(.25f, fmaxf(-1.5f, target - s->boost_db));
    }
    float extra = speech ? amplitude(s->boost_db) - 1 : 0;
    set(&s->boost, extra, speech && extra < s->boost.value ? FRAME : 6 * FRAME);
}

static float click_depth(SpeechFrame frame) {
    return .95f * frame.transient * (1 - .9f * frame.probability);
}

static void suppress(Processor *p, float x[2], bool leveling, bool enabled) {
    p->voice_dirty = true;
    const unsigned i = p->pos % FRAME;
    const unsigned slot = p->pos / FRAME;
    Speech *s = &p->speech;
    const float amount = tick(&p->amount);
    // Only collect complete frames after analysis is switched back on.
    if (!i) s->analyzing = leveling || s->depth.target;
    // Prime the delayed branch before crossfading away from real time.
    if (p->filled == DELAY) {
        if (enabled) set(&p->neural, 1, p->ramp);
        if (s->analyzing && !i) {
            SpeechFrame frame = s->frames[slot];
            if (leveling) level_speech(s, frame);
            set(&s->duck, click_depth(frame), FRAME);
        }
        // Use the existing delay to fade down 1 ms before a strike, even
        // when it lands on the very first sample of the next frame.
        if (s->analyzing && i == FRAME - 48) {
            float next = click_depth(s->frames[(slot + 1) % (DELAY / FRAME)]);
            if (next > s->duck.value) set(&s->duck, next, 48);
        }
    }
    const float blend = tick(&p->neural);
    float gain = (1 + tick(&s->boost)) * (1 - tick(&s->depth) * tick(&s->duck));
    float probability = 0;
    for (int c = 0; c < 2; c++) {
        Voice *v = &p->voice[c];
        const float aligned = v->dry[p->pos];
        v->dry[p->pos] = x[c];
        v->input[i] = x[c] * 32768.f;
        x[c] = mix(x[c], gain * mix(aligned, v->output[i] / 32768.f, amount), blend);
        if (i == FRAME - 1) {
            float vad = rnnoise_process_frame(v->model, v->output, v->input);
            probability = fmaxf(probability, vad);
        }
    }
    if (s->analyzing && i == FRAME - 1)
        s->frames[slot] = analyze_speech(p, slot * FRAME, probability);
    if (++p->pos == DELAY) p->pos = 0;
    if (p->filled < DELAY) p->filled++;
}

static void run(void *handle, unsigned long count) {
    Processor *p = handle;
    receive_controls(p);
    bool muted = control(p, MUTE) >= .5f || (p->mic && atomic_load(&privacy));
    if (p->mic) {
        bool reset = atomic_load(&pad_reset);
        if (muted || reset) atomic_store(&pad_read, atomic_load(&pad_write));
        if (reset) atomic_store(&pad_reset, 0);
    }
    unsigned channel = p->mic ? (unsigned)control(p, MIC_CHANNEL) : 0;
    if (channel != p->mic_channel) atomic_store(&input_peak, 0);
    if (channel) {
        float peak = 0;
        const float *source = p->port[DRY_L + channel - 1];
        for (unsigned long i = 0; i < count; i++)
            if (isfinite(source[i])) peak = fmaxf(peak, fabsf(source[i]));
        publish_peak(peak);
    }
    if (p->mic && (muted || channel != p->mic_channel)) {
        // Discard buffered speech on mute and when switching inputs.
        p->mic_channel = channel;
        p->reduction = 0;
        p->limit = 1;
        atomic_store_explicit(&reduction_db100, 0, memory_order_relaxed);
        p->path = (Crossfade){0};
        p->neural = (Ramp){0};
        p->speech = (Speech){0};
        p->filled = p->pos = 0;
        p->hp = p->lp = p->side_hp = (Butterworth){0};
        p->expander = (Expander){0};
        clear_reverb(&p->room);
        for (size_t i = 0; i < p->bands; i++)
            memset(p->eq[i].state, 0, sizeof(p->eq[i].state));
        if (p->voice_dirty) {
            // RNNoise 0.2 with the built-in model resets in place.
            for (int c = 0; c < 2; c++) rnnoise_init(p->voice[c].model, NULL);
            p->voice_dirty = false;
        }
        if (muted) {
            memset(p->port[OUT_L], 0, count * sizeof(float));
            memset(p->port[OUT_R], 0, count * sizeof(float));
            return;
        }
    }

    unsigned ramp = p->ramp;
    bool bypass = control(p, BYPASS) >= .5f;
    Crossfade *path = &p->path;
    float master = muted ? 0 : control(p, MASTER);
    // Share the wet makeup ramp so manual gain precedes limiting and pad mixing.
    float makeup = amplitude(control(p, MAKEUP));
    if (p->mic) makeup *= control(p, MIC_GAIN) * .01f;
    unsigned transition = ramp;
    if (!path->started) {
        // Playback takes over from the original route. Never start a mic
        // from unprocessed audio, or open a muted/zero-volume output.
        if (!p->mic && master > 0) path->current.dry = 1;
        path->started = true;
        transition = (unsigned)fmax(1, p->rate * .020);
        float trim = control(p, TRIM);
        p->trim = (Ramp){.value = trim, .target = trim};
        p->makeup = (Ramp){.value = makeup, .target = makeup};
    } else if (bypass != path->bypass) {
        transition = (unsigned)fmax(1, p->rate * .075);
    }
    path->bypass = bypass;
    if (!p->mic && atomic_load(&shutdown_state) != ACTIVE) {
        if (!path->exiting) {
            path->exiting = true;
            redirect(path, (Weights){.dry = 1}, (unsigned)fmax(1, p->rate * .025));
        }
    } else {
        Weights to = bypass ? (Weights){.dry = master} : (Weights){.wet = master};
        if (path->to.dry != to.dry || path->to.wet != to.wet)
            redirect(path, to, transition);
    }
    set(&p->trim, control(p, TRIM), ramp);
    if (!p->revision || p->tuned != p->revision) {
        p->tuned = p->revision;
        p->active_end = 0;
        for (size_t j = 0; j < p->bands; j++) {
            Peak *b = &p->eq[j];
            tune_peak(b, p->rate, p->revision ? p->snapshot + PORTS - TRIM + 3*j : NULL);
            if (b->left || b->mix) p->active_end = j + 1;
        }
    }
    set(&p->makeup, makeup, ramp);
    tune(&p->hp, control(p, HIGHPASS), p->rate, ramp);
    float hz = control(p, LOWPASS);
    tune(&p->lp, hz < 20000 ? hz : 0, p->rate, ramp);
    configure_expander(p);
    configure_reverb(p);
    set(&p->stereo_width, control(p, STEREO_WIDTH) * .01f, ramp);
    tune(&p->side_hp, control(p, MONO_BASS), p->rate, ramp);
    float amount = p->mic ? control(p, DENOISE) * .01f : 0;
    set(&p->amount, amount, ramp);
    bool leveling = p->mic && control(p, AUTO_LEVEL) >= .5f;
    float depth = p->mic ? control(p, DECLICK) * .01f : 0;
    bool enabled = amount || leveling || depth;
    set(&p->speech.depth, depth, ramp);
    if (!leveling) {
        p->speech.boost_db = p->speech.floor = 0;
        set(&p->speech.boost, 0, ramp);
    }
    if (!enabled) set(&p->neural, 0, ramp);
    if (!leveling && !depth && p->speech.analyzing) {
        // RNNoise can stay active. Invalidate decisions immediately, even
        // during a gain fade, without disturbing the audio delay line.
        Speech *s = &p->speech;
        s->analyzing = false;
        memset(s->frames, 0, sizeof(s->frames));
        s->previous_vad = 0;
        set(&s->duck, 0, ramp);
    }
    bool expanding = p->expander.blend.left || p->expander.blend.value;
    float slope = 1 - 1 / control(p, RATIO);
    float threshold = control(p, THRESHOLD);
    float attack = -expm1f(-1000 / (p->rate * control(p, ATTACK)));
    float limit_release = -expm1f(-1000 / (p->rate * control(p, LIMIT_RELEASE)));
    float release = -expm1f(-1000 / (p->rate * control(p, RELEASE)));
    float ceiling = amplitude(control(p, CEILING));
    bool limiter = control(p, LIMITER) >= .5f;

    for (unsigned long i = 0; i < count; i++) {
        // A single invalid float would otherwise poison the IIR state
        // indefinitely, even after the input returned to silence.
        float dry[2] = {p->port[DRY_L][i], p->port[DRY_R][i]};
        for (int c = 0; c < 2; c++) if (!isfinite(dry[c])) dry[c] = 0;
        if (channel) dry[0] = dry[1] = dry[channel - 1];
        double signal[2] = {dry[0], dry[1]};
        for (size_t j = 0; j < p->active_end; j++) peak_sample(&p->eq[j], signal);
        float x[2] = {signal[0], signal[1]};
        if (enabled || p->neural.value) suppress(p, x, leveling, enabled);
        else if (p->filled) {
            p->filled = p->pos = 0;
            p->speech = (Speech){0};
        }

        filter_sample(&p->hp, x, 2, false);
        filter_sample(&p->lp, x, 2, true);

        // Linked peak detector preserves stereo position. Smooth gain
        // reduction in dB, then enforce the sample ceiling after makeup.
        float trim = tick(&p->trim);
        float expansion = 1, target = 0;
        if (expanding || slope > 0) {
            float peak = fmaxf(fabsf(x[0]), fabsf(x[1])) * trim;
            if (expanding) expansion = expand_gain(&p->expander, peak);
            peak *= expansion;
            if (slope > 0 && peak > 0)
                target = fmaxf(0, 20 * log10f(peak) - threshold) * slope;
        }
        p->reduction += (target - p->reduction) * (target > p->reduction ? attack : release);
        if (p->reduction < 1e-6f) p->reduction = 0;
        float gain = expansion * tick(&p->makeup);
        if (p->reduction > 0) gain *= amplitude(-p->reduction);
        for (int c = 0; c < 2; c++) x[c] = x[c] * trim * gain;
        if (p->room.active) reverberate(&p->room, x, ramp);
        // Stereo reverb can decorrelate identical inputs. Fold its return
        // before limiting, keeping both output samples equal even in bypass.
        if (channel) x[0] = x[1] = .5f * x[0] + .5f * x[1];
        else image_stereo(p, x);
        float bound = 1;
        // Keep automatic boost safe through fade-out even with the user
        // limiter off. Leave the bypass and soundpad paths untouched.
        if (limiter || leveling || p->speech.boost.value) {
            float bound_peak = limiter ? ceiling : .89125094f; // -1 dBFS
            float peak = fmaxf(fabsf(x[0]), fabsf(x[1]));
            if (peak > bound_peak) bound = bound_peak / peak;
        }
        p->limit = fmin(bound, p->limit + (1 - p->limit) * limit_release);
        if (bound == 1 && p->limit > .9999999) p->limit = 1;
        Weights w = advance(path);
        for (int c = 0; c < 2; c++) {
            float processed = x[c] * p->limit;
            p->port[OUT_L + c][i] = w.wet == 0 ? dry[c] * w.dry :
                                     dry[c] * w.dry + processed * w.wet;
        }
    }
    if (p->mic) mix_soundpad(p, count, limiter ? ceiling : 1);
    while (p->active_end) {
        Peak *last = &p->eq[p->active_end - 1];
        if (last->mix || last->left) break;
        p->active_end--;
    }
    float expansion = mix(1, p->expander.gain, p->expander.blend.value);
    double total = path->current.dry + path->current.wet;
    float wet = total > 0 ? path->current.wet / total : !bypass;
    float reduction = (p->reduction - 20.f * log10f(fmaxf(expansion * p->limit, 1.e-10f))) * wet;
    atomic_store_explicit(&reduction_db100, (unsigned)(100.f * fmaxf(0, reduction)), memory_order_relaxed);
    if (path->exiting && !path->left) atomic_store(&shutdown_state, DRY);
}

static Descriptor plugins[] = {
    {910001, "msd_output", 0, "FaderQ EQ", "Maltronic", "Maltronic",
     PORTS, types, names, hints, NULL, instantiate, connect_port, NULL, run,
     NULL, NULL, NULL, cleanup},
    {910002, "msd_mic", 0, "FaderQ Mic", "Maltronic", "Maltronic",
     PORTS, types, names, hints, NULL, instantiate, connect_port, NULL, run,
     NULL, NULL, NULL, cleanup}
};

const Descriptor *ladspa_descriptor(unsigned long index) {
    return index < 2 ? &plugins[index] : NULL;
}

// A private module is loaded once per graph. Publish its immutable port
// layout before PipeWire queries either descriptor. The SPA writer uses
// the same names, so both stereo channels share one set of band controls.
static int *port_types;
static Hint *port_hints;
static const char **port_names;
static char (*labels)[32];

__attribute__((destructor)) static void free_layout(void) {
    free(pending);
    free(labels);
    free(port_names);
    free(port_hints);
    free(port_types);
}

const char *const *msd_configure(size_t bands, size_t *count) {
    static const char *const fields[] = {"Freq", "Q", "Gain"};
    static const Hint ranges[] = {{BOUNDED, 20, 20000}, {BOUNDED, .2f, 10}, {BOUNDED, -12, 12}};
    if (pending || bands > (SIZE_MAX - sizeof(Processor)) / sizeof(Peak)) return NULL;
    *count = PORTS - TRIM + bands * 3;
    pending = calloc(*count, sizeof(*pending));
    if (!pending) return NULL;
    control_count = *count;
    if (!bands) return names + TRIM;
    size_t n = PORTS + bands * 3;
    port_types = calloc(n, sizeof(*port_types));
    port_hints = calloc(n, sizeof(*port_hints));
    port_names = calloc(n, sizeof(*port_names));
    labels = calloc(bands * 3, sizeof(*labels));
    if (!port_types || !port_hints || !port_names || !labels) return NULL;
    memcpy(port_types, types, sizeof(types));
    memcpy(port_hints, hints, sizeof(hints));
    memcpy(port_names, names, sizeof(names));
    for (size_t i = 0; i < bands * 3; i++) {
        snprintf(labels[i], sizeof(labels[i]), "b%zu_%s", i / 3, fields[i % 3]);
        port_names[PORTS + i] = labels[i];
        port_types[PORTS + i] = INPUT | CONTROL;
        port_hints[PORTS + i] = ranges[i % 3];
    }
    for (int i = 0; i < 2; i++) {
        plugins[i].count = n;
        plugins[i].names = port_names;
        plugins[i].types = port_types;
        plugins[i].hints = port_hints;
    }
    return port_names + TRIM;
}

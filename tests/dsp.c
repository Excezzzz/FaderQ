// Offline DSP regression tests. No PipeWire connection or hardware.
#include "../src/dsp.c"
#include <assert.h>
#include <time.h>
#include <pthread.h>

enum { BLOCK = 997 }; // deliberately not aligned with RNNoise frames
static float in[2][BLOCK], out[2][BLOCK], controls[PORTS];
enum { TEST_BANDS = 16 };
static float bands[TEST_BANDS][3];
static Processor *start_rate(bool mic, unsigned rate) {
    const Descriptor *d = ladspa_descriptor(mic);
    Processor *p = d->instantiate(d, rate);
    assert(p);
    for (int c = 0; c < 2; c++) {
        d->connect(p, DRY_L + c, in[c]);
        d->connect(p, OUT_L + c, out[c]);
    }
    memset(controls, 0, sizeof(controls));
    controls[TRIM] = controls[MASTER] = controls[RATIO] = 1;
    controls[LOWPASS] = 20000;
    controls[DECAY] = 1.4f;
    controls[PREDELAY] = 18;
    controls[DAMPING] = 6500;
    controls[WIDTH] = controls[STEREO_WIDTH] = 100;
    controls[EXP_THRESHOLD] = -50;
    controls[EXP_RATIO] = 1;
    controls[EXP_RELEASE] = 180;
    controls[ATTACK] = 10;
    controls[LIMIT_RELEASE] = 120;
    controls[RELEASE] = 120;
    for (int i = TRIM; i < PORTS; i++) d->connect(p, i, &controls[i]);
    assert(p->bands <= TEST_BANDS);
    for (size_t j = 0; j < p->bands; j++) {
        bands[j][0] = 1000;
        bands[j][1] = 1;
        bands[j][2] = 0;
        for (int k = 0; k < 3; k++) d->connect(p, PORTS + 3*j + k, &bands[j][k]);
    }
    return p;
}

static Processor *start(bool mic) {
    return start_rate(mic, 48000);
}

static void constant_input(float l, float r) {
    for (int i = 0; i < BLOCK; i++) {
        in[0][i] = l;
        in[1][i] = r;
    }
}

static void imaging(void) {
    Processor *p = start(false);
    constant_input(.5f, 0);
    run(p, BLOCK);
    float previous = .5f;
    for (int width = 0; width <= 200; width += 100) {
        controls[STEREO_WIDTH] = width;
        run(p, BLOCK);
        for (int i = 0; i < BLOCK; i++) {
            assert(fabsf(out[0][i] + out[1][i] - .5f) < 1e-7f);
            assert(fabsf(out[0][i] - previous) < .0004f);
            previous = out[0][i];
        }
        assert(previous == .25f * (1 + width / 100.f));
    }
    // A DC side signal must fade completely to mono, then return smoothly.
    for (int pass = 0; pass < 2; pass++) {
        controls[MONO_BASS] = pass ? 0 : 300;
        for (int block = 0; block < 4; block++) {
            run(p, 251);
            for (int i = 0; i < 251; i++) {
                assert(fabsf(out[0][i] - previous) < .0012f);
                previous = out[0][i];
            }
        }
        assert(fabsf(previous - (pass ? .75f : .25f)) < 1e-6f);
    }
    controls[LIMITER] = 1;
    controls[CEILING] = -6;
    run(p, BLOCK);
    assert(fabsf(out[0][BLOCK-1] - amplitude(-6)) < 1e-6f);
    cleanup(p);
}

static double side_response(unsigned rate, unsigned hz) {
    Processor *p = start_rate(false, rate);
    controls[MONO_BASS] = 200;
    double energy = 0;
    // Measure the last 100 ms, with a constant Mid component.
    for (unsigned base = 0; base < rate / 5; base += BLOCK) {
        unsigned n = rate / 5 - base;
        if (n > BLOCK) n = BLOCK;
        for (unsigned i = 0; i < n; i++) {
            float side = .5 * sin(2 * M_PI * hz * (base + i) / rate);
            in[0][i] = .125f + side;
            in[1][i] = .125f - side;
        }
        run(p, n);
        for (unsigned i = 0; i < n; i++) {
            if (base + i < rate / 10) continue;
            assert(fabsf(out[0][i] + out[1][i] - .25f) < 1e-7f);
            double diff = out[0][i] - out[1][i];
            energy += diff * diff;
        }
    }
    controls[MONO_BASS] = 0;
    for (int j = 0; j < 3; j++) run(p, BLOCK);
    assert(!memcmp(in, out, sizeof(in)));
    cleanup(p);
    return 10 * log10(energy * 20 / rate);
}

static void mono_bass(unsigned rate) {
    double low = side_response(rate, 40), cross = side_response(rate, 200);
    double high = side_response(rate, 2000);
    fprintf(stderr, "Side at %u Hz, 40/200/2000 Hz: %.3f %.3f %.3f dB\n",
            rate, low, cross, high);
    assert(low < -27 && fabs(cross + 3.0103) < .01 && fabs(high) < .01);
}

static float speech_release(float ms) {
    Processor *p = start(true);
    controls[EXP_THRESHOLD] = -30;
    controls[EXP_RATIO] = 3;
    controls[EXP_RELEASE] = ms;
    constant_input(.1f, -.025f);
    run(p, BLOCK);
    run(p, BLOCK);
    assert(out[0][BLOCK-1] == .1f);
    constant_input(.01f, -.0025f);
    for (int j = 0; j < 10; j++) run(p, 480);
    float gain = out[0][479] / .01f;
    constant_input(.025f, -.1f);
    run(p, 480);
    assert(fabsf(out[1][479] + .1f) < 1e-5f);
    cleanup(p);
    return gain;
}

static void expansion(void) {
    Processor *p = start(true);
    constant_input(.01f, -.0025f);
    run(p, BLOCK);
    controls[EXP_THRESHOLD] = -30;
    controls[EXP_RELEASE] = 20;
    float previous = .01f;
    for (int pass = 0; pass < 2; pass++) {
        controls[EXP_RATIO] = pass ? 1 : 3;
        run(p, BLOCK);
        for (int i = 0; i < BLOCK; i++) {
            assert(out[1][i] == -.25f * out[0][i]);
            assert(fabsf(out[0][i] - previous) < .000013f);
            previous = out[0][i];
        }
        if (!pass) {
            // -40 dBFS input at 3:1 gives -60 dBFS, 20 dB reduction.
            assert(fabsf(previous - .001f) < 1e-7f);
            assert(abs((int)msd_reduction() - 2000) <= 1);
        }
    }
    run(p, BLOCK);
    assert(!memcmp(in, out, sizeof(in)));
    cleanup(p);
    // A voiced tone peaking 3 dB above threshold should stay open through
    // zero crossings, even at the fastest release and highest ratio.
    p = start(true);
    controls[EXP_THRESHOLD] = -30;
    controls[EXP_RELEASE] = 20;
    controls[EXP_RATIO] = 8;
    for (int i = 0; i < 480; i++) {
        in[0][i] = .045f * sin(2 * M_PI * i / 480);
        in[1][i] = .001f;
    }
    for (int j = 0; j < 5; j++) run(p, 480);
    for (int i = 0; i < 480; i++) assert(fabsf(out[1][i] - .001f) < 1e-8f);
    cleanup(p);
    float fast = speech_release(20), slow = speech_release(1000);
    fprintf(stderr, "Expander gain after 100 ms, 20/1000 ms: %.3f %.3f\n", fast, slow);
    assert(fast > .1f && fast < .2f && slow > .9f && slow < 1);
}

static void high_cut(void) {
    Processor *p = start(false);
    controls[LOWPASS] = 2000;
    for (int i = 0; i < 960; i++) {
        in[0][i] = sin(2 * M_PI * i * 2000 / 48000);
        in[1][i] = sin(2 * M_PI * i * 12000 / 48000);
    }
    run(p, 960);
    run(p, 960);
    double energy[2] = {0};
    for (int c = 0; c < 2; c++)
        for (int i = 0; i < 960; i++) energy[c] += out[c][i] * out[c][i];
    assert(fabs(10 * log10(energy[0] / 480) + 3.01) < .01);
    assert(10 * log10(energy[1] / 480) < -34);
    controls[LOWPASS] = 20000;
    run(p, 960);
    run(p, BLOCK);
    assert(!memcmp(in, out, sizeof(in)));
    cleanup(p);
}

typedef struct {
    double mid, side, early, late, treble;
    unsigned onset, dense;
} Response;

static Response impulse(unsigned rate, float width, float decay, float damping, float predelay) {
    Processor *p = start_rate(false, rate);
    memset(in, 0, sizeof(in));
    controls[REVERB] = 100;
    controls[WIDTH] = width;
    controls[DECAY] = decay;
    controls[DAMPING] = damping;
    controls[PREDELAY] = predelay;
    for (int i = 0; i < 3; i++) run(p, BLOCK);
    in[0][0] = in[1][0] = 1;
    Response r = {.onset = rate};
    unsigned offset = roundf(predelay * rate / 1000);
    float prev = 0;
    for (unsigned base = 0; base < rate + offset; base += BLOCK) {
        run(p, BLOCK);
        in[0][0] = in[1][0] = 0;
        for (int i = 0; i < BLOCK; i++) {
            unsigned n = base + i;
            float l = out[0][i], right = out[1][i];
            assert(isfinite(l) && isfinite(right));
            if ((l || right) && n < r.onset) r.onset = n;
            if (n < offset) continue;
            n -= offset;
            double power = l*l + right*right;
            r.mid += (l + right) * (l + right);
            r.side += (l - right) * (l - right);
            if (n >= rate/5 && n < 3*rate/10) {
                r.early += power;
                r.treble += (l-prev) * (l-prev);
                if (power > 1e-14) r.dense++;
            }
            if (n >= 7*rate/10 && n < 8*rate/10) r.late += power;
            prev = l;
        }
    }
    assert(r.onset == offset);
    cleanup(p);
    return r;
}

static void acoustics(void) {
    Response normal = impulse(48000, 100, 1.4f, 6500, 18);
    Response mono = impulse(48000, 0, 1.4f, 6500, 0);
    Response wide = impulse(48000, 150, 1.4f, 6500, 120);
    assert(normal.mid > .1 && normal.side > .5 * normal.mid && normal.dense > 4700);
    assert(mono.side == 0 && fabs(mono.mid / normal.mid - 1) < .001);
    assert(fabs(wide.side / normal.side - 2.25) < .001);
    Response dark = impulse(44100, 100, 2, 1000, 37);
    Response bright = impulse(44100, 100, 2, 18000, 37);
    assert(dark.treble / dark.early < .1 * bright.treble / bright.early);
    Response short_room = impulse(96000, 100, .2f, 6500, 120);
    Response hall = impulse(96000, 100, 6, 6500, 120);
    assert(short_room.late < short_room.early * 1e-10);
    assert(hall.late > hall.early * .1 && hall.late < hall.early * .5);
    double drop = 10 * log10(normal.early / normal.late);
    fprintf(stderr, "Reverb decay over 500 ms %.2f dB, side/mid %.2f\n",
            drop, normal.side / normal.mid);
    // Broadband decay includes extra HF losses from the feedback filters.
    assert(fabs(drop - 60 * .5 / 1.4) < 4);
}

static void room_changes(void) {
    Processor *p = start(false);
    for (int i = 0; i < BLOCK; i++) {
        in[0][i] = .5f;
        in[1][i] = -.25f;
    }
    run(p, BLOCK);
    controls[REVERB] = 100;
    controls[PREDELAY] = 120;
    run(p, BLOCK);
    // The dry branch fades out before any reflections can arrive.
    assert(out[0][0] > .499f && out[0][BLOCK - 1] == 0);
    for (int i = 1; i < BLOCK; i++) assert(fabsf(out[0][i] - out[0][i-1]) < .001f);
    controls[PREDELAY] = 0;
    run(p, 200);
    assert(fabsf(out[0][0]) < .001f);
    float last = out[0][199];
    controls[PREDELAY] = 60;
    controls[WIDTH] = 0;
    controls[DECAY] = 6;
    controls[DAMPING] = 1000;
    run(p, BLOCK);
    assert(fabsf(out[0][0] - last) < .001f);
    assert(out[0][BLOCK-1] == out[1][BLOCK-1]);
    controls[REVERB] = 0;
    run(p, BLOCK);
    run(p, BLOCK);
    assert(!memcmp(in, out, sizeof(in)));
    memset(in, 0, sizeof(in));
    controls[REVERB] = 100;
    for (int i = 0; i < 10; i++) {
        run(p, BLOCK);
        assert(!memcmp(in, out, sizeof(in)));
    }
    cleanup(p);
}

static void tail_limiter(void) {
    Processor *p = start(false);
    controls[REVERB] = 100;
    controls[PREDELAY] = 120;
    controls[CEILING] = -12;
    controls[LIMITER] = 1;
    controls[MAKEUP] = 12;
    memset(in, 0, sizeof(in));
    run(p, BLOCK);
    for (int i = 0; i < BLOCK; i++) in[0][i] = sin(.2 * i);
    run(p, BLOCK);
    assert(msd_reduction() == 0);
    memset(in, 0, sizeof(in));
    float highest = 0;
    for (int j = 0; j < 20; j++) {
        run(p, BLOCK);
        for (int c = 0; c < 2; c++)
            for (int i = 0; i < BLOCK; i++)
                highest = fmaxf(highest, fabsf(out[c][i]));
    }
    assert(fabsf(highest - amplitude(-12)) < 1e-6f);
    cleanup(p);
}

static void room_mute(void) {
    Processor *p = start(true);
    bands[0][0] = 80;
    bands[0][1] = 10;
    bands[0][2] = 12;
    controls[REVERB] = controls[DENOISE] = 100;
    controls[DECAY] = 6;
    controls[PREDELAY] = 120;
    controls[MONO_BASS] = 150;
    controls[EXP_RATIO] = 4;
    controls[LOWPASS] = 3500;
    controls[HIGHPASS] = 80;
    memset(in, 0, sizeof(in));
    for (int i = 0; i < BLOCK; i++) in[1][i] = .5f * sin(.1 * i);
    for (int i = 0; i < 10; i++) run(p, BLOCK);
    double energy = 0;
    for (int i = 0; i < BLOCK; i++) energy += out[0][i] * out[0][i];
    assert(energy > 0);
    controls[MUTE] = controls[BYPASS] = 1;
    run(p, 1);
    assert(!out[0][0] && !out[1][0]);
    controls[MUTE] = controls[BYPASS] = 0;
    memset(in, 0, sizeof(in));
    for (int j = 0; j < 20; j++) {
        run(p, BLOCK);
        for (int i = 0; i < BLOCK; i++) assert(!out[0][i] && !out[1][i]);
    }
    cleanup(p);
}

static void independent_release(void) {
    Processor *p = start(false);
    controls[LIMITER] = 1;
    controls[CEILING] = -6;
    controls[RELEASE] = 1000;
    controls[LIMIT_RELEASE] = 20;
    constant_input(1, 0);
    run(p, BLOCK);
    constant_input(.25f, 0);
    run(p, 960);
    // One limiter time constant at 48 kHz, with the compressor set to 1 s.
    float expected = 1 - (1 - amplitude(-6)) * expf(-1);
    assert(fabsf(out[0][959] - .25f * expected) < .00001f);
    cleanup(p);
}

static void dynamics(void) {
    Processor *p = start(false);
    for (int i = 0; i < BLOCK; i++) {
        in[0][i] = 1;
        in[1][i] = -.25f;
    }
    controls[DENOISE] = 100;
    run(p, BLOCK);
    run(p, BLOCK);
    assert(!memcmp(in, out, sizeof(in)));
    controls[THRESHOLD] = -24;
    controls[RATIO] = 4;
    run(p, 480);
    assert(fabsf(out[0][479] - amplitude(-18 * (1 - expf(-1)))) < .001);
    for (int i = 0; i < 10; i++) run(p, BLOCK);
    assert(fabsf(out[0][0] - amplitude(-18)) < .001);
    assert(out[1][0] == -.25f * out[0][0]);
    assert(msd_reduction() >= 1799 && msd_reduction() <= 1801);
    controls[RATIO] = 1;
    for (int i = 0; i < 12; i++) run(p, 480);
    assert(fabsf(out[0][479] - amplitude(-18 * expf(-1))) < .001);
    controls[MAKEUP] = 12;
    controls[LIMITER] = 1;
    controls[CEILING] = -9;
    run(p, BLOCK);
    for (int i = 0; i < BLOCK; i++) {
        assert(out[0][i] <= amplitude(-9) + 1e-6f);
        assert(out[1][i] == -.25f * out[0][i]);
    }
    cleanup(p);
}

static void neural(void) {
    Processor *full = start(true);
    Processor *half = start(true);
    unsigned seed = 42;
    double noise = 0, suppressed = 0;
    float delayed[DELAY] = {0}, wet[BLOCK];
    for (int block = 0; block < 60; block++) {
        for (int i = 0; i < BLOCK; i++) {
            seed = seed * 1664525u + 1013904223u;
            in[0][i] = (seed / 4294967296.f - .5f) * .1f;
            in[1][i] = 0;
        }
        controls[DENOISE] = 100;
        run(full, BLOCK);
        memcpy(wet, out[0], sizeof(wet));
        controls[DENOISE] = 50;
        run(half, BLOCK);
        for (int i = 0; i < BLOCK; i++) {
            int k = (block * BLOCK + i) % DELAY;
            if (block > 12) {
                noise += delayed[k] * delayed[k];
                suppressed += wet[i] * wet[i];
                assert(fabsf(out[0][i] - (wet[i] + delayed[k]) * .5f) < 1e-6f);
                assert(out[1][i] == 0);
            }
            delayed[k] = in[0][i];
        }
    }
    fprintf(stderr, "RNNoise white noise attenuation %.1f dB\n", 10 * log10(suppressed / noise));
    assert(suppressed < noise * .25);
    controls[BYPASS] = controls[MUTE] = 1;
    run(half, BLOCK);
    for (int i = 0; i < BLOCK; i++) assert(out[0][i] == 0);
    controls[MUTE] = 0;
    for (int i = 0; i < 5; i++) run(half, BLOCK);
    assert(!memcmp(in, out, sizeof(in)));
    cleanup(half);
    cleanup(full);
}

static void bell_accuracy(unsigned rate, unsigned hz, float q, float gain) {
    Processor *p = start_rate(false, rate);
    assert(msd_sample_rate() == rate);
    bands[2][0] = hz;
    bands[2][1] = q;
    bands[2][2] = gain;
    // A resonant LF bell needs several seconds to reach steady state.
    // Measure residual against the exact, zero-phase centre-frequency gain.
    double expected = pow(10, gain / 20.);
    double error = 0, power = 0;
    for (unsigned base = 0; base < rate * 7; base += BLOCK) {
        for (int i = 0; i < BLOCK; i++) {
            in[0][i] = .125 * sin(2 * M_PI * hz * (base+i) / rate);
            in[1][i] = -.5f * in[0][i];
        }
        run(p, BLOCK);
        if (base < rate * 6) continue;
        for (int i = 0; i < BLOCK; i++) {
            double y = in[0][i] * expected;
            double diff = out[0][i] - y;
            error += diff * diff;
            power += y * y;
            assert(out[1][i] == -.5f * out[0][i]);
        }
    }
    fprintf(stderr, "EQ %u Hz @ %u Hz, residual %.1f dB\n", hz, rate, 10 * log10(error/power));
    assert(error < power * 1e-12);
    cleanup(p);
}

static void bell_silence(void) {
    Processor *p = start(false);
    const float profile[TEST_BANDS][3] = {{32, 1, 1.1f}, {66, 1, .2f}, {122, 1, 1.6f}};
    memcpy(bands, profile, sizeof(profile));
    controls[TRIM] = amplitude(-1.759694f);
    controls[RELEASE] = 20;
    memset(in, 0, sizeof(in));
    run(p, BLOCK);
    in[0][0] = .25f;
    in[1][0] = -.25f;
    run(p, BLOCK);
    memset(in, 0, sizeof(in));
    for (int j = 0; j < 48; j++) {
        run(p, BLOCK);
        for (int i = 0; i < BLOCK; i++) assert(out[0][i] == -out[1][i]);
    }
    // Both integrators must eventually come to rest, even at 32 Hz.
    for (size_t j = 0; j < p->bands; j++)
        for (int c = 0; c < 2; c++)
            assert(!p->eq[j].state[c][0] && !p->eq[j].state[c][1]);
    for (int c = 0; c < 2; c++)
        for (int i = 0; i < BLOCK; i++) assert(out[c][i] == 0);

    // A bad frame must neither contaminate the quiet channel nor leave
    // invalid state behind for subsequent valid input.
    in[0][0] = NAN;
    in[0][1] = INFINITY;
    in[0][2] = -INFINITY;
    in[0][3] = 1e-6f;
    run(p, BLOCK);
    assert(out[0][3] > 8e-7f);
    for (int i = 0; i < BLOCK; i++) {
        assert(isfinite(out[0][i]) && out[1][i] == 0);
        if (i < 3) assert(out[0][i] == 0);
    }
    cleanup(p);
}

static void bell_automation(void) {
    Processor *p = start(false);
    double last = 0, largest = 0;
    unsigned n = 0;
    for (int block = 0; block < 160; block++) {
        int samples = block % 2 ? 257 : 521;
        if (block % 5 == 0) {
            bands[1][0] = block % 10 ? 32 : 85;
            bands[1][1] = block % 10 ? 1 : 3;
            bands[1][2] = block % 10 ? 12 : -12;
        }
        for (int i = 0; i < samples; i++) {
            in[0][i] = .1 * sin(2 * M_PI * 32 * n++ / 48000);
            in[1][i] = 0;
        }
        run(p, samples);
        for (int i = 0; i < samples; i++) {
            assert(isfinite(out[0][i]) && out[1][i] == 0);
            largest = fmax(largest, fabs(out[0][i] - last));
            last = out[0][i];
        }
    }
    fprintf(stderr, "Moving LF bell, largest adjacent step %.6f\n", largest);
    assert(largest > .0005 && largest < .004);
    bands[1][2] = 0;
    run(p, 480);
    assert(memcmp(in[0], out[0], 480 * sizeof(float)));
    run(p, 480);
    assert(in[0][479] == out[0][479]);
    run(p, BLOCK);
    assert(!memcmp(in, out, sizeof(in)));
    cleanup(p);
}

// Compare every sample to an independent reference, across uneven blocks.
// Return the last emitted level as the starting point for the next reversal.
static double check_fade(Processor *p, double from, double to, unsigned length, unsigned frames) {
    double previous = from;
    for (unsigned n = 0; n < frames;) {
        unsigned count = frames - n > 251 ? 251 : frames - n;
        run(p, count);
        for (unsigned i = 0; i < count; i++) {
            double t = ++n / (double)length;
            double expected = from + (to - from) * t*t*(3 - 2*t);
            assert(fabs(out[0][i] - expected) < 2e-7);
            assert(out[1][i] == -.5f * out[0][i]);
            assert(fabs(out[0][i] - previous) < 1.5 * fabs(to - from) / length + 2e-7);
            previous = out[0][i];
        }
    }
    return previous;
}

static void reversals(unsigned rate) {
    Processor *p = start_rate(false, rate);
    constant_input(1, -.5f);
    controls[MASTER] = controls[TRIM] = .5f;
    unsigned entry = rate * 20 / 1000, toggle = rate * 75 / 1000;
    double level = check_fade(p, 1, .25, entry, entry);
    assert(level == .25);
    for (unsigned i = 0; i < 8; i++) {
        controls[BYPASS] = !(i % 2);
        controls[MASTER] = controls[BYPASS] ? 1 : .5f;
        level = check_fade(p, level, controls[BYPASS] ? 1 : .25, toggle,
                           i == 7 ? toggle : 113 + 97*i);
    }
    assert(level == .25);
    // Bypass alone keeps Master unchanged. Interrupt it with shutdown.
    controls[BYPASS] = 1;
    level = check_fade(p, level, .5, toggle, toggle/2);
    assert(!msd_return_dry());
    unsigned exit_frames = rate * 25 / 1000;
    check_fade(p, level, 1, exit_frames, exit_frames - 1);
    assert(!msd_return_dry());
    run(p, BLOCK);
    assert(msd_return_dry() && !memcmp(in, out, sizeof(in)));
    cleanup(p);
    atomic_store(&shutdown_state, ACTIVE); // simulate a fresh private module
}

// An independent Master ramp multiplied by a wet/dry ramp would cause
// a gain bump halfway through this otherwise level-matched switch.
static void matched_paths(void) {
    Processor *p = start(false);
    constant_input(.25f, -.125f);
    controls[MAKEUP] = 6;
    for (int pass = 0; pass < 3; pass++) {
        controls[BYPASS] = pass == 1;
        controls[MASTER] = pass == 1 ? 1 : 1 / amplitude(6);
        for (int j = 0; j < 4; j++) {
            run(p, BLOCK);
            for (int c = 0; c < 2; c++)
                for (int i = 0; i < BLOCK; i++)
                    assert(fabsf(out[c][i] - in[c][i]) < 1e-7f);
        }
    }
    cleanup(p);
}

static void privacy_during_fade(void) {
    constant_input(1, -.5f);
    for (int mic = 0; mic <= 1; mic++) {
        Processor *p = start(mic);
        controls[MUTE] = 1;
        run(p, BLOCK);
        for (int i = 0; i < BLOCK; i++) assert(!out[0][i] && !out[1][i]);
        if (mic) {
            controls[MUTE] = 0;
            check_fade(p, 0, 1, 960, 400);
            controls[BYPASS] = 1;
            run(p, 123);
            controls[MUTE] = 1;
            run(p, 1);
            assert(!out[0][0] && !out[1][0]);
        }
        cleanup(p);
    }
}

static void transitions(void) {
    Processor *p = start(false);
    for (int i = 0; i < BLOCK; i++) in[0][i] = 1;
    run(p, BLOCK);
    controls[MASTER] = controls[TRIM] = .5;
    run(p, BLOCK);
    assert(out[0][0] > .99 && out[0][BLOCK-1] == .25);
    for (int i = 1; i < BLOCK; i++) assert(fabsf(out[0][i] - out[0][i-1]) < .002);
    // Processing off changes Master and bypass in one 75 ms transition.
    for (int pass = 0; pass < 2; pass++) {
        controls[BYPASS] = pass == 0;
        controls[MASTER] = pass == 0 ? 1 : .5f;
        for (int j = 0; j < 5; j++) {
            run(p, 720);
            for (int i = 0; i < 720; i++) {
                double t = (720*j + i + 1) / 3600.;
                double ease = t*t*(3 - 2*t);
                double level = pass == 0 ? .25 + .75*ease : 1 - .75*ease;
                assert(fabs(out[0][i] - level) < 2e-7);
            }
        }
        assert(out[0][719] == (pass == 0 ? 1 : .25f));
    }
    controls[MUTE] = 1;
    run(p, BLOCK);
    assert(out[0][BLOCK-1] == 0);
    assert(!msd_return_dry());
    run(p, 256);
    assert(!msd_return_dry() && out[0][255] > 0 && out[0][255] < 1);
    run(p, BLOCK);
    assert(msd_return_dry());
    assert(out[0][BLOCK-1] == 1);
    cleanup(p);
}

enum { VALUES = PORTS - TRIM + 3 * TEST_BANDS };

static void make_preset(float *values, unsigned n, unsigned variant) {
    memcpy(values, controls + TRIM, (PORTS - TRIM) * sizeof(float));
    for (unsigned j = 0; j < TEST_BANDS; j++) {
        float *b = values + PORTS - TRIM + j*3;
        b[0] = j < n ? (40 + 60 * variant) * (j+1) : 1000;
        b[1] = j < n ? .75f + variant : 1;
        b[2] = j < n ? ((j + variant) % 2 ? 3 : -3) : 0;
    }
}

static void dynamic_bands(bool mic) {
    Processor *p = start(mic);
    float values[VALUES];
    constant_input(.125f, -.0625f);
    unsigned counts[] = {0, 8, 16, 8, 0};
    for (int j = 0; j < 5; j++) {
        unsigned n = counts[j];
        double old = p->eq[0].current.g;
        make_preset(values, n, 0);
        msd_publish(values);
        run(p, 480);
        if (j == 4) assert(p->eq[0].current.g == old && p->eq[0].left == 480);
        run(p, 480);
        assert(p->active_end == n);
        for (size_t i = n; i < TEST_BANDS; i++) assert(!p->eq[i].mix && !p->eq[i].left);
        if (!n) assert(out[0][479] == in[0][479]);
    }
    if (mic) {
        values[MUTE - TRIM] = 1;
        msd_publish(values);
        run(p, 1);
        assert(!out[0][0] && !out[1][0]);
    }
    cleanup(p);
}

static void *publish_presets(void *data) {
    float (*presets)[VALUES] = data;
    for (unsigned i = 0; i < 50000; i++) msd_publish(presets[i % 2]);
    return NULL;
}

static void concurrent_presets(void) {
    Processor *p = start(false);
    float presets[2][VALUES];
    make_preset(presets[0], 0, 0);
    make_preset(presets[1], TEST_BANDS, 1);
    presets[1][REVERB - TRIM] = 15;
    msd_publish(presets[0]);
    receive_controls(p);
    pthread_t writer;
    assert(!pthread_create(&writer, NULL, publish_presets, presets));
    for (int i = 0; i < 50000; i++) {
        receive_controls(p);
        assert(!memcmp(p->snapshot, presets[0], sizeof(presets[0])) ||
               !memcmp(p->snapshot, presets[1], sizeof(presets[1])));
    }
    assert(!pthread_join(writer, NULL));
    receive_controls(p);
    assert(!memcmp(p->snapshot, presets[1], sizeof(presets[1])));
    cleanup(p);
}

static double cpu_us(void) {
    struct timespec t;
    clock_gettime(CLOCK_THREAD_CPUTIME_ID, &t);
    return 1e6 * t.tv_sec + .001 * t.tv_nsec;
}

static int compare_time(const void *a, const void *b) {
    double x = *(const double *)a, y = *(const double *)b;
    return (x > y) - (x < y);
}

static void preset_burst(void) {
    enum { BLOCKS = 2000, FRAMES = 128, BURST = 16 };
    Processor *p = start(false);
    float presets[2][VALUES];
    for (int v = 0; v < 2; v++) {
        make_preset(presets[v], TEST_BANDS, v);
        float *values = presets[v];
        values[REVERB - TRIM] = v ? 5 : 12;
        values[DECAY - TRIM] = v ? .5f : 2;
        values[PREDELAY - TRIM] = v ? 7 : 20;
        values[LOWPASS - TRIM] = v ? 8000 : 14000;
        values[STEREO_WIDTH - TRIM] = v ? 80 : 130;
        values[MAKEUP - TRIM] = v ? -1 : 1;
        values[MONO_BASS - TRIM] = v ? 60 : 110;
    }
    double timings[BLOCKS], largest = 0;
    float last = 0;
    for (int j = 0; j < BLOCKS; j++) {
        for (int i = 0; i < FRAMES; i++) {
            in[0][i] = .125 * sin(2 * M_PI * 375 * (j * FRAMES + i) / 48000.);
            in[1][i] = .5f * in[0][i];
        }
        double t = cpu_us();
        for (int k = 0; k < BURST; k++) msd_publish(presets[(j + k) % 2]);
        run(p, FRAMES);
        timings[j] = cpu_us() - t;
        assert(!memcmp(p->snapshot, presets[(j + BURST - 1) % 2], sizeof(presets[0])));
        double energy = 0;
        for (int i = 0; i < FRAMES; i++) {
            float y = out[0][i];
            largest = fmax(largest, fabs(y - last));
            energy += y*y;
            last = y;
        }
        assert(energy > .01 && energy < 5);
    }
    qsort(timings, BLOCKS, sizeof(double), compare_time);
    fprintf(stderr, "Preset burst: %d updates + %d frames, CPU us p50 %.1f p99 %.1f max %.1f, step %.6f\n",
            BURST, FRAMES, timings[BLOCKS/2], timings[BLOCKS*99/100], timings[BLOCKS-1], largest);
    assert(largest < .025);
    cleanup(p);
}

static void dual_mono(void) {
    Processor *p = start(true);
    constant_input(.125f, -.5f);
    for (int pass = 0; pass < 2; pass++) {
        controls[BYPASS] = pass;
        for (int side = 1; side <= 2; side++) {
            controls[MIC_CHANNEL] = side;
            run(p, BLOCK);
            assert(!memcmp(out[0], out[1], sizeof(out[0])));
            assert(out[0][BLOCK - 1] == in[side - 1][0]);
        }
    }
    controls[BYPASS] = 0;
    controls[REVERB] = 60;
    for (int i = 0; i < 10; i++) {
        run(p, BLOCK);
        assert(!memcmp(out[0], out[1], sizeof(out[0])));
    }
    controls[MIC_CHANNEL] = 1;
    constant_input(0, .5f);
    run(p, BLOCK);
    for (int i = 0; i < BLOCK; i++) assert(!out[0][i] && !out[1][i]);
    cleanup(p);
}

int main(void) {
    dual_mono();
    imaging();
    mono_bass(44100);
    mono_bass(96000);
    expansion();
    high_cut();
    acoustics();
    room_changes();
    tail_limiter();
    independent_release();
    dynamics();
    neural();
    size_t count;
    const char *const *ports = msd_configure(TEST_BANDS, &count);
    assert(ports && count == PORTS - TRIM + TEST_BANDS * 3);
    assert(!strcmp(ports[19], "StereoWidth") && !strcmp(ports[20], "MonoBass"));
    assert(!strcmp(ports[21], "ExpThreshold") && !strcmp(ports[22], "ExpRatio"));
    assert(!strcmp(ports[23], "ExpRelease") && !strcmp(ports[24], "LimitRelease") && !strcmp(ports[25], "MicChannel") && !strcmp(ports[26], "b0_Freq"));
    assert(!strcmp(ports[count-1], "b15_Gain"));
    bell_accuracy(192000, 20, 10, 12);
    bell_accuracy(44100, 32, 8, -12);
    bell_accuracy(48000, 16000, .2f, 9);
    bell_silence();
    bell_automation();
    room_mute();
    reversals(44100);
    reversals(48000);
    reversals(96000);
    matched_paths();
    privacy_during_fade();
    transitions();
    atomic_store(&shutdown_state, ACTIVE);
    dynamic_bands(false);
    dynamic_bands(true);
    concurrent_presets();
    preset_burst();
}

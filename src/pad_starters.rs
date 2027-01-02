//! Offline synthesis for the first-run WAV export. No device or file I/O.

use std::f32::consts::TAU;

const RATE: usize = 48_000;
type Effect = fn(f32, f32) -> f32;

// Name, duration in ms, stereo peak, noise brightness and synthesis function.
type Sound = (&'static str, usize, f32, f32, Effect);

/// One page of drum hits, rendered lazily as interleaved stereo at 48 kHz.
pub fn drums() -> impl Iterator<Item = (&'static str, Vec<f32>)> {
    let kit: [Sound; 9] = [
        ("Kick", 510, 0.79, 0.38, kick),
        ("Snare", 340, 0.74, 0.76, snare),
        ("Closed Hat", 125, 0.48, 1.0, |t, n| hat(t, n, 0.022)),
        ("Open Hat", 590, 0.49, 1.0, |t, n| hat(t, n, 0.125)),
        ("Clap", 300, 0.65, 0.52, clap),
        ("Low Tom", 650, 0.74, 0.43, |t, n| tom(t, n, 98.0)),
        ("High Tom", 490, 0.71, 0.49, |t, n| tom(t, n, 161.0)),
        ("Crash", 1850, 0.57, 0.92, crash),
        ("Ride", 1380, 0.55, 0.84, ride),
    ];
    kit.into_iter().map(render)
}

/// Original one-shot effects in the same format as the drum kit.
pub fn memes() -> impl Iterator<Item = (&'static str, Vec<f32>)> {
    let effects: [Sound; 9] = [
        ("Bass Boom", 1510, 0.79, 0.18, boom),
        ("Fail Trombone", 950, 0.49, 0.24, trombone),
        ("Record Scratch", 570, 0.62, 0.59, scratch),
        ("Crickets", 1360, 0.32, 0.94, crickets),
        ("Glitch", 420, 0.42, 0.87, glitch),
        ("Bonk", 250, 0.73, 0.55, bonk),
        ("Cartoon Spring", 860, 0.56, 0.68, spring),
        ("Error Buzzer", 480, 0.43, 0.39, buzzer),
        ("Bubble Pop", 155, 0.62, 0.62, bubble),
    ];
    effects.into_iter().map(render)
}

/// One page of original streamer reactions, rendered on demand.
pub fn reactions() -> impl Iterator<Item = (&'static str, Vec<f32>)> {
    let effects: [Sound; 9] = [
        ("Bass Double Take", 1480, 0.78, 0.22, double_take),
        ("Censor Beep", 620, 0.29, 0.48, censor),
        ("Awkward Silence", 1590, 0.26, 0.82, lone_cricket),
        ("Hype Airhorn", 1140, 0.51, 0.52, airhorn),
        ("Crowd Gasp", 850, 0.64, 0.29, gasp),
        ("Rewind Freeze", 780, 0.46, 0.67, rewind),
        ("Awkward Cough", 920, 0.62, 0.34, cough),
        ("Alert Siren", 1120, 0.35, 0.38, siren),
        ("Cartoon Fall", 1320, 0.71, 0.35, cartoon_fall),
    ];
    effects.into_iter().map(render)
}

// A difference of low-pass filters gives the noise a soft, airy band.
struct Noise {
    seed: u32,
    fast: f32,
    slow: f32,
}

impl Noise {
    fn new(seed: u32) -> Self {
        Self {
            seed,
            fast: 0.0,
            slow: 0.0,
        }
    }

    fn next(&mut self, cutoff: f32, slow: f32) -> f32 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let white = self.seed as f32 / 2147483648.0 - 1.0;
        self.fast += cutoff * (white - self.fast);
        self.slow += slow * (self.fast - self.slow);
        self.fast - self.slow
    }
}

fn render((name, ms, peak, cutoff, effect): Sound) -> (&'static str, Vec<f32>) {
    (
        name,
        stereo(
            ms,
            peak,
            |_| (cutoff, 0.56 * cutoff * cutoff),
            |t, noise, _| effect(t, noise),
        ),
    )
}

pub(super) fn stereo(
    ms: usize,
    peak: f32,
    filters: impl Fn(f32) -> (f32, f32),
    effect: impl Fn(f32, f32, f32) -> f32,
) -> Vec<f32> {
    let frames = ms * RATE / 1000;
    let mut mid = Noise::new(73);
    let mut side = Noise::new(971);
    let mut samples = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let t = i as f32 / RATE as f32;
        let remaining = (frames - 1 - i) as f32 / RATE as f32;
        let fade = rise(t / 0.0007) * rise(remaining / 0.018);
        let (fast, slow) = filters(t);
        let center = mid.next(fast, slow);
        let width = 0.32 * side.next(fast, slow);
        for noise in [center + width, center - width] {
            samples.push(fade * effect(t, noise, remaining));
        }
    }

    // One gain for both channels preserves the stereo image.
    let max = samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    let gain = peak / max.max(f32::EPSILON);
    for sample in &mut samples {
        *sample *= gain;
    }
    samples
}

pub(super) fn rise(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

pub(super) fn hit(t: f32, decay: f32) -> f32 {
    rise(t / 0.0008) * (-t / decay).exp()
}

pub(super) fn wave(cycles: f32) -> f32 {
    (TAU * cycles).sin()
}

// Integrated frequency for a pitch drop from base + bend to base.
fn drop_phase(t: f32, base: f32, bend: f32, decay: f32) -> f32 {
    base * t + bend * decay * (1.0 - (-t / decay).exp())
}

fn kick(t: f32, noise: f32) -> f32 {
    let p = drop_phase(t, 53.0, 178.0, 0.016);
    let skin = wave(p) + 0.23 * wave(2.04 * p);
    hit(t, 0.107) * (1.6 * skin).tanh() + hit(t, 0.005) * (1.3 * noise + 0.3 * wave(3100.0 * t))
}

fn snare(t: f32, noise: f32) -> f32 {
    let p = drop_phase(t, 185.0, 88.0, 0.01);
    hit(t, 0.048) * (wave(p) + 0.48 * wave(1.72 * p))
        + noise * (3.4 * hit(t, 0.071) + 2.2 * hit(t, 0.007))
}

fn clap(t: f32, noise: f32) -> f32 {
    let mut burst = 0.0;
    for delay in [0.0, 0.009, 0.021, 0.032] {
        burst += hit((t - delay).max(0.0), 0.005);
    }
    noise * (burst + 0.51 * hit((t - 0.032).max(0.0), 0.058))
}

fn tom(t: f32, noise: f32, hz: f32) -> f32 {
    let p = drop_phase(t, hz, hz * 0.39, 0.036);
    hit(t, 13.0 / hz) * wave(p)
        + hit(t, 0.063) * (0.46 * wave(1.59 * p) + 0.21 * wave(2.14 * p))
        + hit(t, 0.012) * noise
}

// Inharmonic sidebands give the cymbals a metallic ring under the noise.
fn metal(t: f32) -> f32 {
    wave(5437.0 * t + 0.53 * wave(1371.0 * t))
        + wave(6911.0 * t + 0.42 * wave(2317.0 * t))
        + wave(8587.0 * t + 0.38 * wave(1193.0 * t))
}

fn hat(t: f32, noise: f32, decay: f32) -> f32 {
    hit(t, decay) * (noise + 0.092 * metal(t)) + hit(t, 0.004) * wave(3980.0 * t) * 0.33
}

fn crash(t: f32, noise: f32) -> f32 {
    let shimmer = 0.92 + 0.08 * wave(13.7 * t);
    hit(t, 0.043) * (noise + 0.14 * metal(t))
        + rise(t / 0.031)
            * hit(t, 0.41)
            * shimmer
            * (noise + 0.08 * metal(t) + 0.13 * wave(1643.0 * t + 0.61 * wave(719.0 * t)))
}

fn ride(t: f32, noise: f32) -> f32 {
    hit(t, 0.015) * (wave(3128.0 * t) + noise)
        + hit(t, 0.29)
            * (0.38 * wave(817.0 * t) + 0.21 * wave(1331.0 * t) + 0.12 * metal(t) + noise)
}

fn boom(t: f32, noise: f32) -> f32 {
    let p = drop_phase(t, 36.0, 95.0, 0.078);
    let rumble = wave(p) + 0.52 * wave(2.0 * p) + 0.24 * wave(3.01 * p);
    hit(t, 0.34) * (1.9 * rumble).tanh() + noise * (4.0 * hit(t, 0.021) + 1.2 * hit(t, 0.26))
}

fn trombone(t: f32, noise: f32) -> f32 {
    // One uninterrupted brass slide with a loosening lip buzz.
    let p = 228.0 * t - 83.0 * t * t + 0.15 * t * wave(5.4 * t);
    let brass = wave(p) + 0.62 * wave(2.0 * p) + 0.36 * wave(3.0 * p);
    rise(t / 0.034)
        * rise((0.95 - t) / 0.24)
        * ((1.8 * brass).tanh() + 0.15 * noise + 0.14 * wave(5.0 * p))
}

fn scratch(t: f32, noise: f32) -> f32 {
    // Read the same synthetic groove forwards and backwards, slowing at each turn.
    let turn = 2.65 * t - 0.65 * t * t;
    let groove = wave(turn);
    let speed = wave(turn + 0.25).abs();
    let squeak = wave(62.0 * groove + 1.2 * wave(19.0 * groove));
    speed * (0.56 * squeak + 0.27 * wave(127.0 * groove) + 0.8 * noise)
}

fn crickets(t: f32, noise: f32) -> f32 {
    let mut chirp = 0.0;
    for start in [0.0, 0.47, 1.06] {
        let local = t - start;
        if (0.0..0.2).contains(&local) {
            let pulse = local % 0.05;
            chirp = rise(pulse / 0.009)
                * rise((0.037 - pulse) / 0.022)
                * (wave(4180.0 * t + 2200.0 * pulse * pulse) + 0.18 * noise);
        }
    }
    chirp + 0.014 * noise
}

fn glitch(t: f32, noise: f32) -> f32 {
    let block = (t * 40.0) as usize;
    let step = [9.0, 23.0, 9.0, 0.0, 41.0, 41.0, 6.0, 0.0, 17.0][block % 9];
    if step == 0.0 {
        return 0.0;
    }
    let held = (t * RATE as f32 / step).floor();
    0.48 * wave(held * 0.19).signum() + 0.36 * wave(held * 0.071) + 0.65 * noise
}

fn bonk(t: f32, noise: f32) -> f32 {
    let p = drop_phase(t, 344.0, 522.0, 0.019);
    hit(t, 0.041) * wave(p) + hit(t, 0.018) * 0.56 * wave(2.67 * p) + hit(t, 0.004) * noise
}

fn spring(t: f32, noise: f32) -> f32 {
    let p = 283.0 * t + 3.8 * (-3.9 * t).exp() * wave(8.7 * t);
    hit(t, 0.21) * (wave(p) + 0.39 * wave(2.28 * p) + 0.18 * wave(4.72 * p)) + hit(t, 0.009) * noise
}

fn buzzer(t: f32, noise: f32) -> f32 {
    let buzz = wave(109.0 * t) + 0.58 * wave(127.0 * t);
    rise((0.48 - t) / 0.041) * ((3.4 * buzz).tanh() + 0.32 * noise)
}

fn bubble(t: f32, noise: f32) -> f32 {
    let p = drop_phase(t, 1460.0, -1280.0, 0.029);
    hit(t, 0.024) * wave(p) + hit(t, 0.005) * noise
}

fn envelope(t: f32, attack: f32, duration: f32, release: f32) -> f32 {
    rise(t / attack) * rise((duration - t) / release)
}

fn double_take(t: f32, noise: f32) -> f32 {
    let first = drop_phase(t, 84.0, 245.0, 0.013);
    let u = (t - 0.315).max(0.0);
    let p = drop_phase(u, 39.0, 110.0, 0.104);
    let bass = wave(p) + 0.5 * wave(2.0 * p) + 0.27 * wave(3.0 * p);
    envelope(t, 0.002, 0.129, 0.032) * (0.63 * wave(first) + 0.25 * noise)
        + hit(u, 0.29) * (1.7 * bass).tanh()
        + 2.4 * hit(u, 0.016) * noise
}

fn censor(t: f32, noise: f32) -> f32 {
    // The operator lets go a syllable too early.
    let gate = envelope(t, 0.003, 0.391, 0.005) + envelope(t - 0.483, 0.002, 0.118, 0.006);
    gate * (wave(1000.0 * t) + 0.045 * wave(3000.0 * t) + 0.021 * noise)
}

fn lone_cricket(t: f32, noise: f32) -> f32 {
    let chirp = |u: f32, hz: f32| {
        let pulse = u.max(0.0) % 0.036;
        envelope(pulse, 0.005, 0.029, 0.017) * wave(hz * pulse + 3400.0 * pulse * pulse)
    };
    envelope(t, 0.006, 0.18, 0.031) * chirp(t, 3480.0)
        + 0.55 * envelope(t - 1.214, 0.004, 0.108, 0.023) * chirp(t - 1.214, 3730.0)
        + 0.009 * noise
}

fn airhorn(t: f32, noise: f32) -> f32 {
    let blast = |u: f32, duration: f32| {
        let u = u.max(0.0);
        let p = drop_phase(u, 382.0, -68.0, 0.018) - 16.0 * u * u;
        let brass = wave(p) + 0.74 * wave(1.256 * p) + 0.46 * wave(2.01 * p);
        envelope(u, 0.012, duration, duration * 0.29)
            * ((2.1 * brass).tanh() + 0.23 * wave(3.0 * p) + 0.14 * noise)
    };
    blast(t, 0.126)
        + blast(t - 0.179, 0.113)
        + blast(t - 0.358, 0.647)
        + 0.18 * blast(t - 0.508, 0.63)
}

fn gasp(t: f32, noise: f32) -> f32 {
    let mut crowd = 0.0;
    for (delay, hz) in [(0.0, 186.0), (0.029, 289.0), (0.053, 224.0), (0.094, 335.0)] {
        let u = (t - delay).max(0.0);
        let p = drop_phase(u, hz * 1.55, -0.55 * hz, 0.089) + 0.04 * wave(14.0 * u);
        let voice = wave(p) + 0.66 * wave(2.0 * p) + 0.42 * wave(3.0 * p);
        crowd += envelope(u, 0.116, 0.46 + delay, 0.29) * voice;
    }
    0.19 * crowd + envelope(t, 0.075, 0.84, 0.61) * (2.3 + 0.25 * crowd) * noise
}

fn rewind(t: f32, noise: f32) -> f32 {
    // Accelerate the reel, repeat a tiny frozen fragment, then latch shut.
    let reel = 9.0 * t + 21.0 * t * t;
    let tape = wave(44.0 * reel + 1.7 * wave(reel)) + 0.43 * wave(71.0 * reel);
    let loop_time = (t - 0.47).max(0.0) % 0.036;
    let fragment = envelope(loop_time, 0.002, 0.034, 0.007)
        * wave(1560.0 * loop_time - 12500.0 * loop_time * loop_time);
    envelope(t, 0.025, 0.47, 0.009) * (tape + 0.53 * noise)
        + 0.82 * envelope(t - 0.47, 0.003, 0.18, 0.031) * fragment
        + hit((t - 0.666).max(0.0), 0.014) * (wave(217.0 * t) + 1.4 * noise)
}

fn cough(t: f32, noise: f32) -> f32 {
    let hack = |u: f32, hz: f32| {
        let u = u.max(0.0);
        let p = drop_phase(u, hz, 97.0, 0.043) + 0.07 * wave(31.0 * u);
        let throat = wave(p) + 0.8 * wave(4.0 * p) + 0.41 * wave(7.0 * p);
        let rasp = noise * (1.6 + 0.84 * wave(p) + 0.5 * wave(39.0 * u));
        envelope(u, 0.012, 0.284, 0.201) * (rasp + 0.26 * throat) + 2.2 * hit(u, 0.018) * noise
    };
    hack(t, 147.0)
        + 0.68 * hack(t - 0.427, 119.0)
        + 0.25 * envelope(t - 0.62, 0.075, 0.29, 0.21) * noise
}

fn siren(t: f32, noise: f32) -> f32 {
    let p = 794.0 * t - 15.0 * wave(3.0 * t);
    let yelp = wave(p) + 0.28 * wave(2.0 * p) + 0.043 * noise;
    envelope(t, 0.014, 0.968, 0.055) * (0.82 + 0.18 * wave(3.0 * t)) * yelp
        + 0.32 * envelope(t - 0.968, 0.006, 0.15, 0.12) * yelp
}

fn cartoon_fall(t: f32, noise: f32) -> f32 {
    let whistle = 1550.0 * t - 502.0 * t * t * t + 0.52 * wave(8.0 * t);
    let u = (t - 0.984).max(0.0);
    let splat =
        hit(u, 0.069) * wave(drop_phase(u, 71.0, 247.0, 0.021)) + 2.8 * hit(u, 0.043) * noise;
    let bounce = (u - 0.178).max(0.0);
    0.49 * envelope(t, 0.031, 0.95, 0.061) * (wave(whistle) + 0.17 * noise)
        + splat
        + 0.46 * hit(bounce, 0.031) * wave(drop_phase(bounce, 468.0, -319.0, 0.016))
}

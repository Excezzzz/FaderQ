use crate::pulse::Client;
use libpulse_binding::{
    def::BufferAttr,
    mainloop::standard::IterateResult,
    sample::{Format, Spec},
    stream::{FlagSet, PeekResult, State, Stream},
};
use rustfft::{Fft, FftPlanner, num_complex::Complex32};
use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

const RETRY: Duration = Duration::from_secs(2);
const POLL: Duration = Duration::from_millis(16);

#[derive(Clone, Copy)]
struct Frame {
    stats: Stereo,
    levels: [f32; BINS],
    peaks: [f32; 2],
}

#[derive(Clone, Copy, Default)]
pub struct Stereo {
    pub correlation: Option<f32>,
    pub rms_db: f32,
}
impl Stereo {
    const SILENCE: Self = Self {
        correlation: None,
        rms_db: -120.,
    };

    // Unwindowed stereo block from the same monitor as the spectrum.
    fn measure(samples: &[Complex32]) -> Self {
        let (mut ll, mut rr, mut lr) = (0f64, 0f64, 0f64);
        for sample in samples {
            let (l, r) = (sample.re as f64, sample.im as f64);
            ll += l * l;
            rr += r * r;
            lr += l * r;
        }
        let n = samples.len().max(1) as f64;
        let rms_db = 10. * ((ll + rr) / (2. * n)).max(1e-12).log10();
        let correlation =
            (ll.min(rr) > n * 1e-9).then(|| (lr / (ll * rr).sqrt()).clamp(-1., 1.) as f32);
        Self {
            correlation,
            rms_db: rms_db as f32,
        }
    }
}
#[derive(Default, Clone, Copy)]
struct Snapshot {
    frame: Option<Frame>,
    retrying: bool,
}

enum Request {
    DefaultMonitor(mpsc::Sender<Option<String>>),
    Select(Option<String>, Arc<Mutex<Snapshot>>),
}

#[derive(Default)]
pub struct Analyzer {
    worker: Option<mpsc::SyncSender<Request>>,
    target: Option<String>,
    latest: Arc<Mutex<Snapshot>>,
    visible: Snapshot,
    last_frame: Option<Instant>,
    monitor: Option<String>,
    lookup: Option<mpsc::Receiver<Option<String>>>,
    next_lookup: Option<Instant>,
}

impl Analyzer {
    fn request(&mut self, request: Request) -> bool {
        if self.worker.is_none() {
            let (tx, rx) = mpsc::sync_channel(1);
            if thread::Builder::new()
                .name("spectrum".into())
                .spawn(move || run(rx))
                .is_err()
            {
                return false;
            }
            self.worker = Some(tx);
        }
        match self.worker.as_ref().unwrap().try_send(request) {
            Ok(()) => true,
            Err(mpsc::TrySendError::Full(_)) => false,
            Err(mpsc::TrySendError::Disconnected(_)) => {
                self.worker = None;
                false
            }
        }
    }

    pub fn default_monitor(&mut self) -> Option<String> {
        if let Some(rx) = &self.lookup {
            match rx.try_recv() {
                Ok(name) => {
                    self.monitor = name;
                    self.lookup = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.lookup = None,
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        if self.lookup.is_none() && self.next_lookup.is_none_or(|t| Instant::now() >= t) {
            let (tx, rx) = mpsc::channel();
            if self.request(Request::DefaultMonitor(tx)) {
                self.lookup = Some(rx);
                self.next_lookup = Some(Instant::now() + RETRY);
            }
        }
        self.monitor.clone()
    }
    pub fn levels(&self) -> Option<&[f32]> {
        self.visible.frame.as_ref().map(|f| f.levels.as_slice())
    }
    pub fn peaks(&self) -> Option<[f32; 2]> {
        self.visible.frame.as_ref().map(|f| f.peaks)
    }
    pub fn stereo(&self) -> Option<Stereo> {
        self.visible.frame.as_ref().map(|f| f.stats)
    }
    pub fn retrying(&self) -> bool {
        self.visible.retrying
    }
    pub fn update(&mut self, target: Option<String>) {
        if target != self.target {
            // Each source owns a separate slot. Late frames cannot cross a switch.
            self.visible = Snapshot::default();
            let slot = Arc::default();
            if !self.request(Request::Select(target.clone(), Arc::clone(&slot))) {
                return;
            }
            self.latest = slot;
            self.target = target;
        }
        if let Ok(frame) = self.latest.try_lock() {
            let prev = self.visible.frame;
            self.visible = *frame;
            let now = Instant::now();
            let last = self.last_frame.replace(now);
            // Interpolate only the drawing. Keep true peaks and the measured FFT intact.
            if let (Some(last), Some(prev), Some(next)) = (last, prev, &mut self.visible.frame) {
                let dt = now.duration_since(last).as_secs_f32();
                let alpha = -(-dt / 0.042).exp_m1();
                for (v, old) in next.levels.iter_mut().zip(prev.levels) {
                    *v = old + alpha * (*v - old);
                }
            }
        }
    }
}

// Pulse objects stay on this thread. Never queue FFT frames behind a slow renderer.
fn run(rx: mpsc::Receiver<Request>) {
    let mut source = None;
    let mut stream = None;
    let mut next = Instant::now();
    loop {
        let request = if source.is_none() {
            let Ok(command) = rx.recv() else { return };
            Some(command)
        } else {
            match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(command) => Some(command),
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => None,
            }
        };
        match request {
            Some(Request::DefaultMonitor(reply)) => {
                let _ = reply.send(
                    crate::pulse::default_sink()
                        .ok()
                        .map(|s| format!("{s}.monitor")),
                );
                continue;
            }
            Some(Request::Select(target, slot)) => {
                stream = None;
                source = target.map(|name| (name, slot));
            }
            None => (),
        }
        let Some((name, slot)) = &source else {
            continue;
        };
        if stream.is_none() {
            stream = Spectrum::new(name).ok();
        }
        let frame = stream.as_mut().and_then(|s| {
            s.poll().ok()?;
            Some(Frame {
                stats: s.analysis.stats,
                levels: s.analysis.levels,
                peaks: s.peaks,
            })
        });
        *slot.lock().unwrap() = Snapshot {
            frame,
            retrying: frame.is_none(),
        };
        if frame.is_none() {
            stream = None;
            next = Instant::now() + RETRY;
        } else {
            next = Instant::now() + POLL;
        }
    }
}

const N: usize = 8192;
const BINS: usize = 192;
const RATE: u32 = 48_000;

struct Bucket {
    start: usize,
    end: usize,
    center: f32,
}

impl Bucket {
    fn new(index: usize) -> Self {
        let bin = |x: f32| crate::eq::freq(x / BINS as f32) * N as f32 / RATE as f32;
        let x = index as f32;
        Self {
            start: bin(x).ceil() as usize,
            end: bin(x + 1.).ceil() as usize,
            center: bin(x + 0.5),
        }
    }

    fn peak(&self, fft: &[Complex32]) -> f32 {
        // For L + iR, the sum of mirror powers is 2 * (|L|² + |R|²).
        // Take mean channel power, preserving tones even in opposite phase.
        let power = |k: usize| (fft[k].norm_sqr() + fft[N - k].norm_sqr()) * 0.25;
        if self.start == self.end {
            // At low frequencies several display buckets share one FFT interval.
            let k = self.center as usize;
            return power(k) + (power(k + 1) - power(k)) * self.center.fract();
        }
        let mut k = self.start;
        let mut peak = power(k);
        for i in self.start + 1..self.end {
            let value = power(i);
            if value > peak {
                k = i;
                peak = value;
            }
        }
        let (left, right) = (power(k - 1), power(k + 1));
        if peak <= 0. || peak < left || peak < right {
            return peak;
        }
        // Estimate a tone's offset from the local maximum using its two Hann
        // side bins. Compensate scalloping loss only within half an FFT bin.
        let (left, right) = (left.sqrt(), right.sqrt());
        let delta = (2. * (right - left) / (left + 2. * peak.sqrt() + right)).clamp(-0.5, 0.5);
        let x = std::f32::consts::PI * delta;
        if x.abs() < 1e-4 {
            peak
        } else {
            peak * (x * (1. - delta * delta) / x.sin()).powi(2)
        }
    }
}

fn smooth(levels: &mut [f32], targets: impl Iterator<Item = f32>, seconds: f32) {
    let attack = -(-seconds / 0.030).exp_m1();
    let release = -(-seconds / 0.160).exp_m1();
    for (v, target) in levels.iter_mut().zip(targets) {
        *v += (target - *v) * if target > *v { attack } else { release };
    }
}

struct Analysis {
    fft: Arc<dyn Fft<f32>>,
    ring: Vec<Complex32>,
    buckets: [Bucket; BINS],
    window: Vec<f32>,
    work: Vec<Complex32>,
    scratch: Vec<Complex32>,
    cursor: usize,
    silent_samples: usize,
    stats: Stereo,
    levels: [f32; BINS],
}
impl Analysis {
    fn new() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(N);
        Self {
            scratch: vec![Complex32::default(); fft.get_inplace_scratch_len()],
            fft,
            ring: vec![Complex32::default(); N],
            buckets: std::array::from_fn(Bucket::new),
            window: (0..N)
                .map(|i| 0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / N as f32).cos())
                .collect(),
            work: vec![Complex32::default(); N],
            cursor: 0,
            silent_samples: N,
            stats: Stereo::SILENCE,
            levels: [0.; BINS],
        }
    }
    fn push(&mut self, left: f32, right: f32) {
        self.silent_samples = if left == 0. && right == 0. {
            (self.silent_samples + 1).min(N)
        } else {
            0
        };
        self.ring[self.cursor] = Complex32::new(left, right);
        self.cursor = (self.cursor + 1) % N;
    }
    fn analyze(&mut self, seconds: f32) {
        if self.silent_samples == N {
            self.stats = Stereo::SILENCE;
            if self.levels.iter().all(|&v| v == 0.) {
                return;
            }
            smooth(&mut self.levels, std::iter::repeat(0.), seconds);
            if self.levels.iter().all(|&v| v < 0.0001) {
                self.levels.fill(0.);
            }
            return;
        }
        // The hold interval republishes this result without rescanning the ring.
        self.stats = Stereo::measure(&self.ring);
        for (i, sample) in self.work.iter_mut().enumerate() {
            *sample = self.ring[(self.cursor + i) % N] * self.window[i];
        }
        self.fft
            .process_with_scratch(&mut self.work, &mut self.scratch);
        let targets = self.buckets.iter().map(|bucket| {
            let peak = bucket.peak(&self.work);
            // Single-sided amplitude, corrected for Hann's coherent gain of 1/2.
            let power = peak * (4. / N as f32).powi(2);
            ((10. * power.max(1e-9).log10() + 90.) / 90.).clamp(0., 1.)
        });
        smooth(&mut self.levels, targets, seconds);
    }
}
struct Spectrum {
    stream: Stream,
    client: Client,
    analysis: Analysis,
    last: Instant,
    hold_until: Option<Instant>,
    connected: Instant,
    peaks: [f32; 2],
}
impl Drop for Spectrum {
    fn drop(&mut self) {
        let _ = self.stream.disconnect();
    }
}
impl Spectrum {
    fn new(source: &str) -> Result<Self, String> {
        let mut client = Client::new("FaderQ Spectrum")?;
        let spec = Spec {
            format: Format::F32le,
            rate: RATE,
            channels: 2,
        };
        let mut stream =
            Stream::new(&mut client.ctx, "Spectrum", &spec, None).ok_or("Spectrum unavailable")?;
        let attr = BufferAttr {
            maxlength: 96000,
            fragsize: RATE * 8 / 64,
            tlength: u32::MAX,
            prebuf: u32::MAX,
            minreq: u32::MAX,
        };
        stream
            .connect_record(
                Some(source),
                Some(&attr),
                FlagSet::DONT_MOVE | FlagSet::ADJUST_LATENCY,
            )
            .map_err(|e| format!("{e}"))?;
        Ok(Self {
            stream,
            client,
            last: Instant::now(),
            hold_until: None,
            connected: Instant::now(),
            peaks: [-90.; 2],
            analysis: Analysis::new(),
        })
    }
    fn poll(&mut self) -> Result<(), String> {
        for _ in 0..16 {
            match self.client.main.iterate(false) {
                IterateResult::Success(0) => break,
                IterateResult::Success(_) => (),
                _ => return Err("Spectrum disconnected".into()),
            }
        }
        match self.stream.get_state() {
            State::Ready => (),
            State::Failed | State::Terminated => return Err("Spectrum source unavailable".into()),
            _ if self.connected.elapsed() > RETRY => return Err("Spectrum timed out".into()),
            _ => return Ok(()),
        }
        let mut changed = false;
        let mut peak = [0f32; 2];
        while self.stream.readable_size().unwrap_or(0) > 0 {
            match self.stream.peek().map_err(|e| format!("{e}"))? {
                PeekResult::Empty => break,
                PeekResult::Hole(n) => {
                    for _ in 0..(n / 8).min(N) {
                        self.analysis.push(0., 0.)
                    }
                }
                PeekResult::Data(buf) => {
                    for frame in buf.as_chunks::<8>().0 {
                        let [a, b] = *frame.as_chunks::<4>().0.first_chunk::<2>().unwrap();
                        let l = f32::from_le_bytes(a);
                        let r = f32::from_le_bytes(b);
                        peak[0] = peak[0].max(l.abs());
                        peak[1] = peak[1].max(r.abs());
                        self.analysis.push(l, r);
                    }
                }
            }
            self.stream.discard().map_err(|e| format!("{e}"))?;
            changed = true;
        }
        let now = Instant::now();
        if changed {
            self.hold_until = Some(now + Duration::from_millis(250));
        } else if let Some(until) = self.hold_until {
            if now < until {
                return Ok(());
            }
            // Start the release at the end of the hold, without a 250 ms jump.
            self.last = until;
            self.hold_until = None;
            self.analysis.ring.fill(Complex32::default());
            self.analysis.silent_samples = N;
        }
        let seconds = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        for (p, amp) in self.peaks.iter_mut().zip(peak) {
            *p = (20. * amp.log10()).max(*p - seconds * 24.).max(-90.);
        }
        self.analysis.analyze(seconds);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locates_tones_and_preserves_stereo_power() {
        let mut a = Analysis::new();
        for hz in [250., 1000., 256.5 * RATE as f32 / N as f32, 12000.] {
            for right in [1., -1., 0.] {
                for i in 0..N {
                    let sample = (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin() * 0.5;
                    a.push(sample, sample * right);
                }
                a.analyze(3.);
                let stats = a.stats;
                assert_eq!(stats.correlation, (right != 0.).then_some(right));
                assert!((stats.rms_db - if right == 0. { -12.04 } else { -9.03 }).abs() < 0.05);
                let (bin, level) = a
                    .levels
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .unwrap();
                let center = crate::eq::freq((bin as f32 + 0.5) / BINS as f32);
                assert!((center / hz - 1.).abs() < 0.02, "{center} vs {hz}");
                let db = level * 90. - 90.;
                let expected = if right == 0. { -9.031 } else { -6.021 };
                assert!((db - expected).abs() < 0.05, "{hz} Hz, {db} dBFS");
            }
        }
    }

    #[test]
    fn silence_releases_peaks_and_returns_to_zero() {
        let mut a = Analysis::new();
        assert_eq!(a.stats.rms_db, Stereo::measure(&a.ring).rms_db);
        a.push(1., 1.);
        a.analyze(0.16);
        assert_eq!(a.stats.correlation, Some(1.));
        for _ in 0..N {
            a.push(0., 0.);
        }
        a.levels.fill(1.);
        a.analyze(0.16);
        assert_eq!(a.stats.correlation, None);
        assert_eq!(a.stats.rms_db, Stereo::measure(&a.ring).rms_db);
        assert!((a.levels[0] - (-1_f32).exp()).abs() < 1e-6);
        a.analyze(2.);
        assert_eq!(a.levels, [0.; BINS]);
    }

    #[test]
    fn smoothing_depends_on_elapsed_time() {
        let mut once = [0., 1.];
        let mut split = once;
        smooth(&mut once, [1., 0.].into_iter(), 0.08);
        for dt in [0.005, 0.025, 0.018, 0.032] {
            smooth(&mut split, [1., 0.].into_iter(), dt);
        }
        for (x, y) in once.into_iter().zip(split) {
            assert!((x - y).abs() < 1e-6);
        }
        assert!(once[0] > 0.9 && once[0] < 1.);
        assert!(once[1] > 0.5 && once[1] < 0.7);
    }

    #[test]
    fn busy_and_stale_frames_never_block_or_cross_sources() {
        let (tx, rx) = mpsc::sync_channel(1);
        let mut a = Analyzer {
            worker: Some(tx),
            ..Default::default()
        };
        a.update(Some("one".into()));
        let Request::Select(_, slot) = rx.try_recv().unwrap() else {
            panic!()
        };
        let mut busy = slot.lock().unwrap();
        busy.frame = Some(Frame {
            stats: Stereo::default(),
            levels: [1.; BINS],
            peaks: [-3.; 2],
        });
        a.update(Some("one".into()));
        assert!(a.levels().is_none());
        drop(busy);
        a.update(Some("one".into()));
        assert_eq!(a.peaks(), Some([-3.; 2]));
        a.update(Some("two".into()));
        assert!(a.levels().is_none());
        slot.lock().unwrap().retrying = true;
        a.update(Some("two".into()));
        assert!(!a.retrying());
        assert!(a.peaks().is_none());
    }
}

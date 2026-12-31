use crate::eq::{MAX_BANDS, Settings};
#[cfg(test)]
use std::process::{Command, Stdio};
use std::{
    ffi::{CString, c_char, c_void},
    fs::File,
    io::Write,
    os::fd::FromRawFd,
    ptr::NonNull,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum MicChannel {
    #[default]
    Stereo = 0,
    Left = 1,
    Right = 2,
}

unsafe extern "C" {
    fn pw_init(argc: *mut i32, argv: *mut *mut *mut c_char);
    fn msd_mirror_open(args: *const c_char, name: *const c_char) -> *mut c_void;
    fn msd_memfd() -> i32;
    fn msd_open(
        args: *const c_char,
        name: *const c_char,
        path: *const c_char,
        bands: usize,
    ) -> *mut c_void;
    fn msd_gain_reduction(filter: *mut c_void) -> f32;
    fn msd_filter_input_peak(filter: *mut c_void) -> f32;
    fn msd_filter_rate(filter: *mut c_void) -> u32;
    fn msd_fade_out(filter: *mut c_void) -> bool;
    fn msd_update(filter: *mut c_void, values: *const f32, count: usize) -> i32;
    fn msd_close(filter: *mut c_void);
}
struct Filter {
    handle: NonNull<c_void>,
    _module: Option<File>,
}
impl Drop for Filter {
    fn drop(&mut self) {
        // The only owner. Stop and join PipeWire's loop before freeing its context.
        unsafe { msd_close(self.handle.as_ptr()) }
    }
}
fn init_pipewire() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| unsafe { pw_init(std::ptr::null_mut(), std::ptr::null_mut()) });
}

pub struct Mirror {
    name: String,
    _filter: Filter,
}

impl Mirror {
    pub fn new(targets: &[String], id: u64) -> Result<Self, String> {
        let pid = std::process::id();
        let prefix = format!("faderq.bus.{pid}.");
        let mut rules = String::new();
        for (i, target) in targets.iter().enumerate() {
            // Only exact node names emitted by Output::bus in this process.
            let valid = target
                .strip_prefix(&prefix)
                .and_then(|n| n.parse::<u64>().ok())
                .is_some_and(|n| target == &format!("{prefix}{n}"));
            if !valid || targets[..i].contains(target) {
                return Err("Invalid or duplicate FaderQ bus".into());
            }
            rules.push_str(&format!(
                r#"
                {{
                    matches = [ {{ media.class = Audio/Sink node.name = "{target}" }} ]
                    actions = {{ create-stream = {{ target.object = "{target}" }} }}
                }}"#
            ));
        }
        if targets.len() < 2 {
            return Err("Mirroring requires at least two buses".into());
        }
        let name = format!("faderq.mirror.{pid}.{id}");
        let args = CString::new(format!(
            r#"{{
            combine.mode = sink
            node.name = "{name}"
            node.description = "FaderQ Mirror"
            audio.position = [ FL FR ]
            combine.props = {{ priority.session = 1 }}
            stream.props = {{ media.role = Filter node.dont-fallback = true stream.dont-remix = true }}
            stream.rules = [ {rules} ]
        }}"#
        ))
        .unwrap();
        let key = CString::new(name.as_str()).unwrap();
        init_pipewire();
        // The private context owns the combine module and all of its streams.
        let handle = NonNull::new(unsafe { msd_mirror_open(args.as_ptr(), key.as_ptr()) })
            .ok_or("PipeWire combine-stream unavailable")?;
        Ok(Self {
            name,
            _filter: Filter {
                handle,
                _module: None,
            },
        })
    }

    pub fn node_name(&self) -> &str {
        &self.name
    }
}

fn config(name: &str, source: Option<&str>, sink: Option<&str>, path: &str) -> String {
    let processor = if source.is_some() {
        "msd_mic"
    } else {
        "msd_output"
    };
    // Master starts closed, including the interval before the first DSP snapshot.
    let nodes = format!(
        r#"{{ type = ladspa name = trim plugin = "{path}" label = {processor}
            control = {{
                Master = 0.0 Lowpass = 20000.0 StereoWidth = 100.0 MonoBass = 0.0
                ExpThreshold = -50.0 ExpRatio = 1.0 ExpRelease = 180.0 LimitRelease = 120.0
            }}
        }}"#
    );
    let rate = if source.is_some() {
        "audio.rate = 48000"
    } else {
        ""
    };
    let target = sink
        .map(|sink| format!(r#"target.object = "{sink}" node.dont-fallback = true"#))
        .unwrap_or_default();
    let (label, capture, playback) = if let Some(source) = source {
        (
            "FaderQ Mic",
            format!(
                r#"node.name = "{name}.in" node.passive = true stream.dont-remix = false channelmix.disable = false target.object = "{source}" node.dont-fallback = true"#
            ),
            format!(
                r#"node.name = "{name}" media.class = Audio/Source audio.channels = 2 audio.position = [ FL FR ] priority.session = 1"#
            ),
        )
    } else {
        (
            "FaderQ EQ",
            format!(r#"node.name = "{name}" media.class = Audio/Sink priority.session = 1"#),
            format!(r#"node.name = "{name}.out" node.passive = true {target}"#),
        )
    };
    format!(
        r#"
{{
    node.description = "{label}"
    media.name = "{label}"
    filter.graph = {{
        nodes = [ {nodes} ]
        inputs = [ "trim:DryL" "trim:DryR" ] outputs = [ "trim:OutL" "trim:OutR" ]
    }}
    {rate}
    audio.channels = 2
    audio.position = [ FL FR ]
    capture.props = {{ {capture} }}
    playback.props = {{ {playback} }}
}}
"#
    )
}
// Band::db uses a 48 kHz preview. Preserve digital frequencies by scaling
// both axes, including the DSP's near-Nyquist clamp on bell centres.
fn wet_headroom(settings: &Settings, rate: u32) -> f32 {
    if rate == 48000 {
        return if settings.bypass {
            settings.wet_headroom()
        } else {
            settings.headroom()
        };
    }
    let scale = 48000. / rate as f32;
    let mut bands = settings.bands.clone();
    for band in &mut bands {
        band.hz = (band.hz * scale).min(0.49 * 48000.);
    }
    let response = |hz| bands.iter().map(|b| b.db(hz)).sum::<f32>();
    (0..=384)
        .map(|i| crate::eq::freq(i as f32 / 384.) * scale)
        .take_while(|&hz| hz < 24000.)
        .chain(bands.iter().map(|b| b.hz))
        .map(response)
        .fold(0., f32::max)
}

fn params(
    settings: &Settings,
    mic: bool,
    channel: MicChannel,
    rate: u32,
    previous: Option<(&Settings, u32, f32)>,
) -> Vec<f32> {
    // Wet compensation depends only on the bands and negotiated sample rate.
    // Keep it through bypass fades, mute, master and effect changes.
    let gain = match previous {
        Some((last, hz, gain)) if hz == rate && last.bands == settings.bands => gain,
        _ => 10f32.powf(-wet_headroom(settings, rate) / 20.),
    };
    let fx = settings.fx.applied();
    let mut values = Vec::with_capacity(26 + 3 * MAX_BANDS);
    values.extend([
        gain,
        settings.master,
        settings.bypass as u8 as f32,
        settings.muted as u8 as f32,
        if mic { fx.denoise } else { 0. },
        fx.highpass,
        fx.threshold,
        fx.ratio,
        fx.attack,
        fx.release,
        fx.makeup,
        fx.ceiling,
        fx.limiter as u8 as f32,
        fx.lowpass,
        fx.reverb,
        fx.decay,
        fx.predelay,
        fx.damping,
        fx.width,
        fx.stereo_width,
        fx.mono_bass,
        fx.exp_threshold,
        fx.exp_ratio,
        fx.exp_release,
        fx.limit_release,
        channel as u8 as f32,
    ]);
    for b in &settings.bands {
        values.extend([b.hz, b.q, if b.enabled { b.gain } else { 0. }]);
    }
    // A fixed graph avoids disconnecting live streams on add/remove.
    for _ in settings.bands.len()..MAX_BANDS {
        values.extend([1000., 1., 0.]);
    }
    values
}
pub struct Output {
    pub routes: Option<crate::routing::Routes>,
    mic_route: Option<crate::routing::MicRoute>,
    name: String,
    filter: Filter,
    mic: bool,
    channel: MicChannel,
    last: Option<Settings>,
    wet_gain: f32,
    rate: u32,
    next: Instant,
    processing: bool,
}
impl Output {
    pub fn refresh_delay(&self, settings: &Settings) -> Duration {
        if self.last.as_ref() == Some(settings) {
            Duration::from_millis(220)
        } else {
            self.next.saturating_duration_since(Instant::now())
        }
    }
    #[cfg(test)]
    pub fn monitor(&self) -> String {
        format!("{}.monitor", self.name)
    }
    pub fn mic_name(&self) -> &str {
        self.name.strip_suffix(".in").unwrap_or(&self.name)
    }
    pub fn node_name(&self) -> &str {
        &self.name
    }

    pub fn bus(settings: &Settings, sink: &str, id: u64) -> Result<Self, String> {
        if crate::pulse::processor_node(sink)
            || sink.ends_with(".monitor")
            || sink == "auto_null"
            || sink.parse::<u64>().is_ok()
        {
            return Err("Expected an external output device".into());
        }
        let name = format!("faderq.bus.{}.{id}", std::process::id());
        Self::spawn_named(settings, None, Some(sink), MicChannel::Stereo, name)
    }

    pub fn routed(settings: &Settings) -> Result<Self, String> {
        let original = crate::routing::output_target()?;
        let mut out = Self::spawn(settings, None, Some(&original), MicChannel::Stereo)?;
        let mut routes = crate::routing::Routes::new(&out.name, original)?;
        routes.processing(true)?;
        out.routes = Some(routes);
        Ok(out)
    }
    pub fn default_input(&mut self, input: &str, enabled: bool) -> Result<(), String> {
        if !enabled {
            self.mic_route = None;
            return Ok(());
        }
        if let Some(route) = &mut self.mic_route {
            return route.poll();
        }
        let mut route = crate::routing::MicRoute::prepare(input)?;
        route.activate(self.mic_name())?;
        self.mic_route = Some(route);
        Ok(())
    }
    #[cfg(test)]
    pub fn start(settings: &Settings, source: Option<&str>) -> Result<Self, String> {
        Self::spawn(settings, source, None, MicChannel::Stereo)
    }
    pub fn microphone(
        settings: &Settings,
        source: &str,
        channel: MicChannel,
    ) -> Result<Self, String> {
        Self::spawn(settings, Some(source), None, channel)
    }
    fn spawn(
        settings: &Settings,
        source: Option<&str>,
        sink: Option<&str>,
        channel: MicChannel,
    ) -> Result<Self, String> {
        let name = format!(
            "faderq.{}.{}",
            if source.is_some() { "mic" } else { "eq" },
            std::process::id()
        );
        Self::spawn_named(settings, source, sink, channel, name)
    }
    fn spawn_named(
        settings: &Settings,
        source: Option<&str>,
        sink: Option<&str>,
        channel: MicChannel,
        name: String,
    ) -> Result<Self, String> {
        for id in source.into_iter().chain(sink) {
            if id.is_empty()
                || !id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c))
            {
                return Err("Unsupported device name".into());
            }
        }
        init_pipewire();
        let fd = unsafe { msd_memfd() };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        // Keep the anonymous file alive until the PipeWire module is unloaded.
        let mut file = unsafe { File::from_raw_fd(fd) };
        file.write_all(include_bytes!(concat!(env!("OUT_DIR"), "/msd_dsp.so")))
            .map_err(|e| e.to_string())?;
        let path = format!("/proc/self/fd/{fd}");
        let args = CString::new(config(&name, source, sink, &path)).map_err(|e| e.to_string())?;
        let name = if source.is_some() {
            format!("{name}.in")
        } else {
            name
        };
        let key = CString::new(name.as_str()).map_err(|e| e.to_string())?;
        // msd_open copies the name and loads the config synchronously.
        let path = CString::new(path).unwrap();
        let filter = Filter {
            handle: NonNull::new(unsafe {
                msd_open(args.as_ptr(), key.as_ptr(), path.as_ptr(), MAX_BANDS)
            })
            .ok_or("PipeWire DSP unavailable. Check filter-chain and RNNoise.")?,
            _module: Some(file),
        };
        let mut out = Self {
            routes: None,
            mic_route: None,
            name,
            filter,
            mic: source.is_some(),
            channel,
            last: None,
            wet_gain: 1.,
            rate: 0,
            next: Instant::now(),
            processing: true,
        };
        out.update(settings)?;
        Ok(out)
    }
    pub fn input_peak(&self) -> f32 {
        // Atomic read from this graph's private module.
        unsafe { msd_filter_input_peak(self.filter.handle.as_ptr()) }
    }
    pub fn gain_reduction(&self) -> f32 {
        // The module remains loaded until Filter::drop. Only reads atomic telemetry.
        unsafe { msd_gain_reduction(self.filter.handle.as_ptr()) }
    }
    /// Final one-way fade before Routes restores the original destinations.
    pub fn fade_out(&mut self) {
        if !self.mic {
            unsafe { msd_fade_out(self.filter.handle.as_ptr()) };
        }
    }
    // Never move a playing stream just to toggle processing. After the fade
    // existing routes carry dry audio. Leave new players alone while off.
    pub fn playback(&mut self, settings: &Settings, enabled: bool) -> Result<Duration, String> {
        if enabled
            && !self.processing
            && let Some(routes) = &self.routes
            && routes.changed_device()
        {
            self.fade_out();
            return Err("Output device changed. Reconnecting…".into());
        }
        self.processing = enabled;
        let dry;
        let target = if enabled {
            settings
        } else {
            // Mute stays independent, including during a crossfade.
            dry = Settings {
                bypass: true,
                master: 1.,
                ..settings.clone()
            };
            &dry
        };
        self.update(target)?;
        if let Some(routes) = &mut self.routes {
            routes.processing(enabled)?;
        }
        Ok(self.refresh_delay(target))
    }
    pub fn update(&mut self, settings: &Settings) -> Result<(), String> {
        self.update_channel(settings, self.channel)
    }
    pub fn update_channel(
        &mut self,
        settings: &Settings,
        channel: MicChannel,
    ) -> Result<(), String> {
        if settings.bands.len() > MAX_BANDS {
            return Err(format!("EQ supports up to {MAX_BANDS} bands"));
        }
        // Do not defer a privacy mute behind an earlier slider change.
        let urgent = self
            .last
            .as_ref()
            .is_some_and(|s| s.muted != settings.muted || s.bypass != settings.bypass);
        // PipeWire may instantiate the plugin after the initial snapshot,
        // or reinstantiate it at another rate with identical user controls.
        let rate = match unsafe { msd_filter_rate(self.filter.handle.as_ptr()) } {
            0 => 48000,
            hz => hz,
        };
        let changed = self.channel != channel
            || self.rate != rate
            || (self.last.as_ref() != Some(settings) && (urgent || Instant::now() >= self.next));
        let values = changed.then(|| {
            let previous = self
                .last
                .as_ref()
                .map(|last| (last, self.rate, self.wet_gain));
            params(settings, self.mic, channel, rate, previous)
        });
        let (ptr, len) = values
            .as_ref()
            .map_or((std::ptr::null(), 0), |v| (v.as_ptr(), v.len()));
        // The private DSP module copies the entire snapshot before returning.
        let rc = unsafe { msd_update(self.filter.handle.as_ptr(), ptr, len) };
        if rc < 0 {
            return Err(format!(
                "PipeWire: {}",
                std::io::Error::from_raw_os_error(-rc)
            ));
        }
        if let Some(values) = values {
            self.channel = channel;
            self.wet_gain = values[0];
            self.rate = rate;
            self.last = Some(settings.clone());
            self.next = Instant::now() + Duration::from_millis(15);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn dsp_control_order() {
        let settings = crate::eq::Eq::new(&[1234.]).settings;
        for mic in [false, true] {
            let params = super::params(&settings, mic, Default::default(), 48000, None);
            assert_eq!(params.len(), 26 + 3 * crate::eq::MAX_BANDS);
            assert_eq!(
                &params[19..27],
                &[100., 0., -50., 1., 180., 120., 0., 1234.]
            );
        }
    }

    #[test]
    fn fixed_layout_preserves_eight_band_prefix_and_clears_removed_slots() {
        use crate::eq::{Eq, MAX_BANDS};
        let mut settings = Eq::new(&[500.; MAX_BANDS]).settings;
        for (i, band) in settings.bands.iter_mut().enumerate() {
            band.hz += 100. * i as f32;
            band.gain = -3.;
        }
        let all = settings.bands.clone();
        for mic in [false, true] {
            for n in [0, 8, MAX_BANDS, 7, 0] {
                settings.bands = all[..n].to_vec();
                let values = super::params(&settings, mic, Default::default(), 48000, None);
                assert_eq!(values.len(), 26 + 3 * MAX_BANDS);
                for (i, triple) in values[26..].as_chunks::<3>().0.iter().enumerate() {
                    if i < n {
                        assert_eq!(*triple, [all[i].hz, 1., -3.]);
                    } else {
                        assert_eq!(*triple, [1000., 1., 0.]);
                    }
                }
            }
        }
    }

    #[test]
    fn wet_gain_reuse_tracks_bands_and_rate() {
        let mut eq = crate::eq::Eq::new(&[500., 12000.]);
        eq.preset(&[4., 7.]);
        let last = eq.settings.clone();
        let settings = &mut eq.settings;
        settings.bypass = true;
        settings.muted = true;
        settings.master = 0.3;
        settings.fx.width = 42.;
        // A sentinel makes accidental recomputation observable even if gains match.
        let previous = Some((&last, 48000, 0.125));
        assert_eq!(
            super::params(settings, false, Default::default(), 48000, previous)[0],
            0.125
        );
        for rate in [44100, 96000] {
            assert_eq!(
                super::params(settings, false, Default::default(), rate, previous),
                super::params(settings, false, Default::default(), rate, None)
            );
        }
        settings.bands[1].gain = -3.;
        assert_eq!(
            super::params(settings, false, Default::default(), 48000, previous),
            super::params(settings, false, Default::default(), 48000, None)
        );
    }

    #[test]
    fn offline_dsp() {
        use std::process::Command;
        let dir = tempfile::tempdir_in(env!("OUT_DIR")).unwrap();
        let executable = dir.path().join("dsp-test");
        assert!(
            Command::new("cc")
                .args([
                    "-std=gnu11",
                    "-O2",
                    "tests/dsp.c",
                    "-pthread",
                    "-lrnnoise",
                    "-lm",
                    "-o"
                ])
                .arg(&executable)
                .status()
                .unwrap()
                .success()
        );
        assert!(Command::new(executable).status().unwrap().success());
    }

    #[test]
    #[ignore = "requires isolated PipeWire test server"]
    fn isolated_output() {
        let dir = std::env::var("PIPEWIRE_RUNTIME_DIR").unwrap();
        assert!(dir.ends_with("/target/pw-test"));
        let mut eq = crate::eq::Eq::new(&crate::zoom::FREQ);
        for source in [None, Some("test.input")] {
            eq.settings.bands[3].gain = 0.;
            let mut out = super::Output::start(&eq.settings, source).unwrap();
            eq.settings.bands[3].gain = 6.;
            eq.settings.fx.denoise = 73.;
            eq.settings.fx.lowpass = 8900.;
            eq.settings.fx.reverb = 42.;
            eq.settings.fx.decay = 2.5;
            eq.settings.fx.predelay = 23.;
            eq.settings.fx.damping = 5100.;
            eq.settings.fx.width = 124.;
            eq.settings.fx.stereo_width = 142.;
            eq.settings.fx.mono_bass = 115.;
            eq.settings.fx.exp_threshold = -43.;
            eq.settings.fx.exp_ratio = 3.;
            eq.settings.fx.exp_release = 240.;
            eq.settings.fx.limit_release = 77.;
            std::thread::sleep(std::time::Duration::from_millis(50));
            out.update(&eq.settings).unwrap();
            let text = super::filter_props(&out.name);
            let field = |key: &str| {
                text.split(key)
                    .nth(1)
                    .unwrap()
                    .lines()
                    .nth(1)
                    .unwrap()
                    .trim()
                    .to_owned()
            };
            assert_eq!(field("trim:b3_Gain"), "Float 6.000000");
            assert_eq!(field("trim:Lowpass"), "Float 8900.000000");
            assert_eq!(field("trim:Reverb"), "Float 42.000000");
            assert_eq!(field("trim:Decay"), "Float 2.500000");
            assert_eq!(field("trim:Predelay"), "Float 23.000000");
            assert_eq!(field("trim:Damping"), "Float 5100.000000");
            assert_eq!(field("trim:Width"), "Float 124.000000");
            assert_eq!(field("trim:StereoWidth"), "Float 142.000000");
            assert_eq!(field("trim:MonoBass"), "Float 115.000000");
            assert_eq!(field("trim:ExpThreshold"), "Float -43.000000");
            assert_eq!(field("trim:ExpRatio"), "Float 3.000000");
            assert_eq!(field("trim:LimitRelease"), "Float 77.000000");
            assert_eq!(field("trim:ExpRelease"), "Float 240.000000");
            assert_eq!(
                field("trim:Denoise"),
                if source.is_some() {
                    "Float 73.000000"
                } else {
                    "Float 0.000000"
                }
            );
            assert_eq!(field("trim:b7_Freq"), "Float 12000.000000");
            assert!(field("trim:Mult").starts_with("Float 0.501"));
        }
    }
}

#[test]
#[ignore = "uses the isolated null sink, never a hardware input"]
fn isolated_signal() {
    use std::{io::Read, sync::mpsc, thread};
    assert!(
        std::env::var("PULSE_SERVER")
            .unwrap()
            .ends_with("/target/pw-test/pulse/native")
    );
    assert_eq!(crate::pulse::default_sink().unwrap(), "MSD_Test");
    let mut eq = crate::eq::Eq::new(&crate::zoom::FREQ);
    let mut play = Command::new("pacat")
        .args([
            "--playback",
            "--client-name=msd-probe",
            "--format=float32le",
            "--rate=48000",
            "--channels=2",
            "--latency-msec=40",
        ])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = play.stdin.take().unwrap();
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let noise = Arc::new(AtomicBool::new(false));
    let use_noise = noise.clone();
    let writer = thread::spawn(move || {
        let mut buf = Vec::new();
        for i in 0..4800 {
            for hz in [250., 1000.] {
                let phase = std::f32::consts::TAU * i as f32 * hz / 48000.;
                buf.extend_from_slice(&(0.05 * phase.sin()).to_le_bytes());
            }
        }
        let mut seed = 42u32;
        while stdin.write_all(&buf).is_ok() {
            if use_noise.load(Ordering::Relaxed) {
                for sample in buf.as_chunks_mut::<4>().0 {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    sample.copy_from_slice(
                        &((seed as f32 / u32::MAX as f32 - 0.5) * 0.1).to_le_bytes(),
                    );
                }
            }
        }
    });
    thread::sleep(Duration::from_millis(300));
    let read_rms = |device: &str| {
        let bytes = capture(device, 48000, 19200);
        let mut rms = [0f64; 2];
        for (i, s) in bytes[9600 * 8..].as_chunks::<4>().0.iter().enumerate() {
            rms[i % 2] += (f32::from_le_bytes(*s) as f64).powi(2);
        }
        rms.map(|sum| (sum / 9600.).sqrt())
    };
    let measure = || read_rms("MSD_Test.monitor");
    let dry = measure();
    let mut out = Output::routed(&eq.settings).unwrap();
    thread::sleep(Duration::from_millis(350));
    assert_eq!(out.routes.as_mut().unwrap().sync(false).unwrap(), 1);
    let flat = measure();
    let mut analyzer = crate::spectrum::Analyzer::default();
    let mut sample = |out: &Output| {
        for _ in 0..32 {
            analyzer.update(Some(out.routes.as_ref().unwrap().monitor()));
            thread::sleep(Duration::from_millis(25));
        }
        let bin = (crate::eq::axis(250.) * analyzer.levels().unwrap().len() as f32) as usize;
        analyzer.levels().unwrap()[bin] * 90. - 90.
    };
    let before = sample(&out);
    eq.settings.bands[3].gain = -9.;
    out.update(&eq.settings).unwrap();
    let wet = measure();
    let after = sample(&out);
    eprintln!("250 Hz spectrum {before} -> {after} dBFS");
    assert!((after - before + 9.).abs() < 0.5);
    // Capture the same continuously playing stereo tone across both switches.
    // 192 frames span one full period at 250 Hz, even at an arbitrary phase.
    let mut rec = Command::new("parec")
        .args([
            "--device=MSD_Test.monitor",
            "--property=node.dont-reconnect=true",
            "--property=node.dont-move=true",
            "--format=float32le",
            "--rate=48000",
            "--channels=2",
            "--latency-msec=40",
        ])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stream = rec.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = vec![0u8; 48000 * 8];
        if stream.read_exact(&mut bytes).is_ok() {
            let _ = tx.send(bytes);
        }
    });
    let route = || {
        crate::pulse::playback()
            .unwrap()
            .into_iter()
            .map(|p| (p.serial, p.sink))
            .collect::<Vec<_>>()
    };
    let original = route();
    thread::sleep(Duration::from_millis(240));
    for enabled in [false, true, false, true] {
        out.playback(&eq.settings, enabled).unwrap();
        thread::sleep(Duration::from_millis(145));
        assert_eq!(route(), original);
    }
    let bytes = rx.recv_timeout(Duration::from_secs(3));
    let _ = rec.kill();
    let _ = rec.wait();
    let bytes = bytes.unwrap();
    let left: Vec<_> = bytes[4800 * 8..]
        .as_chunks::<8>()
        .0
        .iter()
        .map(|p| f32::from_le_bytes(p[..4].try_into().unwrap()))
        .collect();
    let step = left
        .windows(2)
        .map(|p| (p[1] - p[0]).abs())
        .fold(0., f32::max);
    let peaks = left
        .as_chunks::<192>()
        .0
        .iter()
        .map(|w| w.iter().copied().map(f32::abs).fold(0., f32::max));
    let (min, max) = peaks.fold((1f32, 0f32), |(a, b), v| (a.min(v), b.max(v)));
    eprintln!("Four switches, 250 Hz peak range {min:.6}..{max:.6}, max sample step {step:.6}");
    assert!(min > 0.015 && min < 0.020 && max > 0.048 && max < 0.052 && step < 0.002);
    let mut mixer = crate::mixer::Mixer::new(1, true);
    mixer.tick(false);
    assert!(mixer.strips[0].stereo);
    mixer.pan(0, 1.);
    mixer.tick(false);
    let right = measure();
    assert!(right[0] < 0.001 && right[1] > 0.01, "pan {right:?}");
    mixer.release();
    let center = measure();
    assert!((center[0] / wet[0] - 1.).abs() < 0.03 && (center[1] / wet[1] - 1.).abs() < 0.03);
    let other = Command::new("pactl")
        .args(["load-module", "module-null-sink", "sink_name=MSD_Alt"])
        .output()
        .unwrap();
    assert!(other.status.success());
    thread::sleep(Duration::from_millis(350));
    mixer.route(0, "MSD_Alt");
    thread::sleep(Duration::from_millis(100));
    assert_eq!(out.routes.as_mut().unwrap().sync(false).unwrap(), 0);
    mixer.release();
    thread::sleep(Duration::from_millis(100));
    assert_eq!(out.routes.as_mut().unwrap().sync(false).unwrap(), 1);
    eq.settings.fx.highpass = 250.;
    eq.settings.fx.makeup = 6.;
    eq.settings.fx.denoise = 100.; // Must have no effect on a playback sink.
    out.update(&eq.settings).unwrap();
    let processed = measure();
    assert!((20. * (processed[0] / wet[0]).log10() - 3.).abs() < 0.3);
    assert!((20. * (processed[1] / wet[1]).log10() - 6.).abs() < 0.3);

    eq.settings.fx.lowpass = 1000.;
    out.update(&eq.settings).unwrap();
    let cut = measure();
    assert!((20. * (cut[1] / processed[1]).log10() + 3.01).abs() < 0.1);

    // Keep the same route and exercise Processing off with an active tail.
    eq.settings.fx.reverb = 60.;
    eq.settings.master = 0.35;
    out.update(&eq.settings).unwrap();
    thread::sleep(Duration::from_millis(250));
    out.playback(&eq.settings, false).unwrap();
    let direct = measure();
    for i in 0..2 {
        assert!((direct[i] / dry[i] - 1.).abs() < 0.01);
    }

    eq.settings.bypass = true;
    eq.settings.master = 0.4;
    out.playback(&eq.settings, true).unwrap();
    let bypass = measure();
    for i in 0..2 {
        assert!((bypass[i] / dry[i] - 0.4).abs() < 0.01);
    }
    eq.settings.bypass = false;
    out.update(&eq.settings).unwrap();
    thread::sleep(Duration::from_millis(100));
    out.fade_out();
    assert!(unsafe { msd_fade_out(out.filter.handle.as_ptr()) });
    let unity = measure();
    for i in 0..2 {
        assert!((unity[i] / dry[i] - 1.).abs() < 0.01);
    }
    drop(out);
    thread::sleep(Duration::from_millis(300));
    assert!(
        Command::new("pactl")
            .args([
                "unload-module",
                String::from_utf8_lossy(&other.stdout).trim()
            ])
            .status()
            .unwrap()
            .success()
    );
    let restored = measure();

    // Derive a synthetic source from this private server's monitor.
    noise.store(true, Ordering::Relaxed);
    let input = Command::new("pactl")
        .args([
            "load-module",
            "module-remap-source",
            "source_name=MSD_DSP",
            "master=MSD_Test.monitor",
        ])
        .output()
        .unwrap();
    assert!(input.status.success());
    thread::sleep(Duration::from_millis(300));
    let mut voice = crate::eq::Eq::new(&crate::zoom::MIC_FREQ).settings;
    let mut mic = Output::start(&voice, Some("MSD_DSP")).unwrap();
    thread::sleep(Duration::from_millis(200));
    let reference = read_rms(mic.mic_name());
    voice.fx.denoise = 100.;
    mic.update(&voice).unwrap();
    let clean = read_rms(mic.mic_name());
    voice.bypass = true;
    mic.update(&voice).unwrap();
    let raw = read_rms(mic.mic_name());
    voice.muted = true;
    mic.update(&voice).unwrap();
    mic.fade_out();
    let silence = read_rms(mic.mic_name());
    eprintln!("mic {reference:?} denoised {clean:?} bypass {raw:?} muted {silence:?}");
    for i in 0..2 {
        assert!(reference[i] > 0.01 && clean[i] < reference[i] * 0.5);
        assert!((raw[i] / reference[i] - 1.).abs() < 0.05);
    }
    assert_eq!(silence, [0., 0.]);
    drop(mic);
    assert!(
        Command::new("pactl")
            .args([
                "unload-module",
                String::from_utf8_lossy(&input.stdout).trim()
            ])
            .status()
            .unwrap()
            .success()
    );
    let _ = play.kill();
    let _ = play.wait();
    writer.join().unwrap();
    eprintln!("dry {dry:?} flat {flat:?} filtered {wet:?} restored {restored:?}");
    for i in 0..2 {
        assert!(dry[i] > 0.01);
        assert!((flat[i] / dry[i] - 1.).abs() < 0.03);
        assert!((restored[i] / dry[i] - 1.).abs() < 0.03);
    }
    assert!((20. * (wet[0] / flat[0]).log10() + 9.).abs() < 0.3);
    assert!(wet[1] / flat[1] > 0.9);
}

#[cfg(test)]
fn filter_props(name: &str) -> String {
    let result = Command::new("pw-cli")
        .args(["enum-params", name, "Props"])
        .output()
        .unwrap();
    assert!(result.status.success());
    String::from_utf8(result.stdout).unwrap()
}

#[cfg(test)]
fn capture(device: &str, rate: usize, frames: usize) -> Vec<u8> {
    use std::{io::Read, sync::mpsc, thread};
    let mut rec = Command::new("parec")
        .args([
            &format!("--device={device}"),
            "--format=float32le",
            &format!("--rate={rate}"),
            "--channels=2",
            "--latency-msec=40",
        ])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stream = rec.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = vec![0u8; frames * 8];
        if stream.read_exact(&mut bytes).is_ok() {
            let _ = tx.send(bytes);
        }
    });
    let bytes = rx.recv_timeout(Duration::from_secs(3 + (frames / rate) as u64));
    let _ = rec.kill();
    let _ = rec.wait();
    bytes.unwrap()
}

#[test]
#[ignore = "requires private PipeWire server and synthetic source"]
fn isolated_spectrum() {
    use rustfft::{FftPlanner, num_complex::Complex64};
    use std::{f64::consts::TAU, thread};
    let dir = std::env::var("PIPEWIRE_RUNTIME_DIR").unwrap();
    assert!(dir.ends_with("/target/pw-test"));
    assert_eq!(
        std::env::var("PULSE_SERVER").unwrap(),
        format!("unix:{dir}/pulse/native")
    );
    assert_eq!(crate::pulse::default_sink().unwrap(), "MSD_Test");
    let rate: usize = std::env::var("MSD_RATE").unwrap().parse().unwrap();
    assert!(matches!(rate, 44100 | 48000 | 96000));
    // Fostex, neutral effects, Master 100%, Q = 1 on every band.
    let mut settings =
        crate::eq::Eq::new(&[32., 66., 122., 250., 500., 1000., 4000., 12000.]).settings;
    for (band, gain) in settings.bands.iter_mut().zip([1.1, 0.2, 1.6]) {
        band.gain = gain;
    }
    settings.fx.release = 20.;
    let n = rate / 2;
    let fft = FftPlanner::<f64>::new().plan_fft_forward(n);
    let tones = [[32, 66, 122, 998, 15002], [46, 120, 1002, 4000, 18000]];
    let measure = |label: &str, device: &str, eq: &Settings, level: f64| {
        let mut seed = 42u32;
        let input_rate = if label == "resample" { 44100 } else { rate };
        // Repeat exactly half a second. Each stimulus occupies whole bins, so
        // arbitrary monitor latency changes phase but cannot cause FFT leakage.
        let mut buf = Vec::new();
        for i in 0..input_rate / 2 {
            for (ch, hz) in tones.iter().enumerate() {
                let x = if label == "HF" {
                    (TAU * 16460. * i as f64 / input_rate as f64).sin()
                } else if label == "square" {
                    if i * [32, 122][ch] % rate < rate / 2 {
                        1.
                    } else {
                        -1.
                    }
                } else if label == "noise" {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    seed as i32 as f64 / 2147483648.
                } else if label == "quiet" && ch == 1 {
                    0.
                } else {
                    hz.iter()
                        .map(|&f| (TAU * f as f64 * i as f64 / input_rate as f64).sin())
                        .sum()
                };
                buf.extend_from_slice(&((level * x) as f32).to_le_bytes());
            }
        }
        let mut play = Command::new("pacat")
            .args([
                "--playback",
                &format!("--device={device}"),
                "--format=float32le",
                &format!("--rate={input_rate}"),
                "--channels=2",
                "--latency-msec=60",
            ])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = play.stdin.take().unwrap();
        let seconds = if label == "dual" { 5 } else { 1 };
        let writer = thread::spawn(move || {
            for _ in 0..2 * (seconds + 1) {
                if input.write_all(&buf).is_err() {
                    break;
                }
            }
            buf
        });
        let bytes = capture("MSD_Test.monitor", rate, seconds * rate);
        let _ = play.kill();
        let _ = play.wait();
        let buf = writer.join().unwrap();
        let settled = &bytes[n * 8..];
        if seconds > 1 {
            // Compare complete periods in the time domain too. Even a single
            // skipped block or phase jump between FFT windows should fail.
            let (first, rest) = settled.split_at(n * 8);
            let delta = rest
                .as_chunks::<4>()
                .0
                .iter()
                .zip(first.as_chunks::<4>().0.iter().cycle())
                .map(|(&a, &b)| (f32::from_le_bytes(a) - f32::from_le_bytes(b)).abs())
                .fold(0., f32::max);
            eprintln!("{label} maximum sample drift across 4.5 s {delta:e}");
            assert!(delta < 1e-6);
        }
        let headroom = if eq.bypass {
            0.
        } else {
            wet_headroom(eq, rate as u32)
        };
        let trim = 10f64.powf(-headroom as f64 / 20.) * eq.master as f64;
        let scale = 48000. / rate as f32;
        let mut reference_eq = eq.clone();
        for b in &mut reference_eq.bands {
            b.hz *= scale;
        }
        for (ch, hz) in tones.iter().enumerate() {
            let spectrum = |data: &[u8]| {
                let mut samples: Vec<_> = data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .skip(ch)
                    .step_by(2)
                    .map(|&s| Complex64::from(f32::from_le_bytes(s) as f64))
                    .collect();
                let peak = samples.iter().map(|s| s.re.abs()).fold(0., f64::max);
                fft.process(&mut samples);
                (samples, peak)
            };
            let (x, _) = if input_rate == rate {
                spectrum(&buf)
            } else {
                // Compare against the ideal resampled signal, allowing for
                // the server resampler's passband roll-off at high frequencies.
                let mut reference = vec![Complex64::default(); n];
                for &f in hz {
                    reference[f / 2].re = level * n as f64 / 2.;
                }
                (reference, level)
            };
            let (y, peak) = spectrum(&settled[..n * 8]);
            let mut err = 0.;
            let mut energy = 0.;
            let mut spur = 0f64;
            let mut freq = 0;

            for k in 0..=n / 2 {
                let f = k * 2;
                let db = reference_eq.db(f as f32 * scale);
                let gain = trim * 10f64.powf(db as f64 / 20.);
                let expected = x[k].norm() * gain;
                let actual = y[k].norm();
                err += (actual - expected).powi(2);
                energy += expected.powi(2);
                if !hz.contains(&f) && actual > spur {
                    spur = actual;
                    freq = f;
                }
            }
            assert!(err.is_finite());
            if energy == 0. {
                eprintln!("{rate} {label} ch{ch} silence peak {peak:e}");
                assert!(peak < 1e-12);
                continue;
            }
            let residual = 10. * (err / energy).log10();
            eprintln!("{rate} {label} ch{ch} peak {peak:.8} spectral error {residual:.1} dB");
            assert!(residual < if input_rate == rate { -110. } else { -25. });
            match label {
                "noise" => (),
                "square" => assert!(peak < 1.08 * eq.master as f64),
                "HF" => assert!(peak <= 1.0),
                _ => {
                    let db = 20. * (spur * 2. / n as f64).log10();
                    eprintln!("  largest unwanted line {db:.1} dBFS @ {freq} Hz");
                    let floor = if input_rate == rate { -130. } else { -85. };
                    assert!(db < floor + 20. * level.log10());
                }
            }
        }
    };
    let mut dry = settings.clone();
    dry.bypass = true;
    measure("direct", "MSD_Test", &dry, 0.16);
    let mut output = Output::spawn(&dry, None, Some("MSD_Test"), MicChannel::Stereo).unwrap();
    thread::sleep(Duration::from_millis(200));
    measure("bypass", &output.name, &dry, 0.16);
    output.update(&settings).unwrap();
    measure("wet", &output.name, &settings, 0.16);
    assert_eq!(output.rate as usize, rate);
    if rate != 48000 {
        settings.bands.fill(crate::eq::Band {
            hz: 15000.,
            q: 1.,
            gain: 0.,
            enabled: true,
        });
        settings.bands[0].gain = 12.;
        settings.bands[1].gain = 12.;
        settings.bands[1].hz = 18000.;
        output.update(&settings).unwrap();
        measure("HF", &output.name, &settings, 0.99);
        return;
    }
    measure("resample", "MSD_Test", &dry, 0.16);
    measure("resample", &output.name, &settings, 0.16);
    let controls = |out: &Output| {
        let props = filter_props(&out.name);
        let lines: Vec<_> = props.lines().collect();
        let values: Vec<_> = lines
            .windows(2)
            .filter(|pair| pair[0].contains("trim:"))
            .map(|pair| (pair[0].to_owned(), pair[1].to_owned()))
            .collect();
        assert_eq!(
            values.len(),
            params(&settings, false, Default::default(), 48000, None).len()
        );
        values
    };
    let before = controls(&output);
    let mut voice = crate::eq::Eq::new(&crate::zoom::MIC_FREQ).settings;
    voice.bands[0].gain = -9.;
    voice.fx.denoise = 75.;
    let mut mic = Output::start(&voice, Some("MSD_Input")).unwrap();
    thread::sleep(Duration::from_millis(200));
    let mic_name = mic.mic_name().to_owned();
    let drain = thread::spawn(move || capture(&mic_name, rate, rate * 7));
    // Poll playback with unchanged settings while editing the mic.
    // The output spectrum and its idle SPA mirror must stay stable.
    thread::scope(|scope| {
        let name = output.name.clone();
        let eq = &settings;
        let probe = scope.spawn(move || measure("dual", &name, eq, 0.16));
        for i in 0..200 {
            voice.bands[0].gain = if i % 2 == 0 { 6. } else { -9. };
            mic.update(&voice).unwrap();
            output.update(&settings).unwrap();
            thread::sleep(Duration::from_millis(25));
        }
        probe.join().unwrap();
    });
    assert_eq!(controls(&output), before);
    measure("quiet", &output.name, &settings, 1e-6);
    measure("silence", &output.name, &settings, 0.);
    let recorded = drain.join().unwrap();
    assert!(
        recorded
            .as_chunks::<4>()
            .0
            .iter()
            .any(|&v| f32::from_le_bytes(v).abs() > 1e-6)
    );
    measure("noise", &output.name, &settings, 0.25);
    measure("square", &output.name, &settings, 0.99);
    settings.master = 0.25;
    output.update(&settings).unwrap();
    measure("master", &output.name, &settings, 0.16);
    measure("square", &output.name, &settings, 0.99);
}

#[test]
#[ignore = "requires private PipeWire server and synthetic source"]
fn isolated_dual_mono() {
    let dir = std::env::var("PIPEWIRE_RUNTIME_DIR").unwrap();
    assert!(dir.ends_with("/target/pw-test"));
    assert_eq!(
        std::env::var("PULSE_SERVER").unwrap(),
        format!("unix:{dir}/pulse/native")
    );
    assert_eq!(crate::pulse::default_sink().unwrap(), "MSD_Test");
    let mut play = Command::new("pacat")
        .args([
            "--playback",
            "--device=MSD_Test",
            "--format=float32le",
            "--rate=48000",
            "--channels=2",
            "--latency-msec=40",
        ])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = play.stdin.take().unwrap();
    let writer = std::thread::spawn(move || {
        let data: Vec<_> = (0..4800)
            .flat_map(|i| {
                let x = (std::f32::consts::TAU * i as f32 / 48.).sin();
                [x * 0.125, x * 0.5].into_iter().flat_map(f32::to_le_bytes)
            })
            .collect();
        for _ in 0..80 {
            if input.write_all(&data).is_err() {
                break;
            }
        }
    });
    let settings = crate::eq::Eq::new(&crate::zoom::MIC_FREQ).settings;
    let check = |out: &Output, expected: f32| {
        let bytes = capture(out.mic_name(), 48000, 24000);
        let mut peak = 0f32;
        for frame in bytes[12000 * 8..].as_chunks::<8>().0 {
            let [l, r] = frame.as_chunks::<4>().0 else {
                unreachable!()
            };
            assert_eq!(l, r);
            peak = peak.max(f32::from_le_bytes(*l).abs());
        }
        eprintln!("dual mono peak {peak}, expected {expected}");
        assert!((out.input_peak() - expected).abs() < 0.005);
        assert!((peak - expected).abs() < 0.005);
    };
    let mut mic = Output::microphone(&settings, "MSD_Input", MicChannel::Left).unwrap();
    check(&mic, 0.125);
    mic.update_channel(&settings, MicChannel::Right).unwrap();
    check(&mic, 0.5);
    drop(mic);
    let module = Command::new("pactl")
        .args([
            "load-module",
            "module-remap-source",
            "source_name=MSD_Mono",
            "master=MSD_Test.monitor",
            "channels=1",
            "channel_map=mono",
            "master_channel_map=front-left",
            "remix=no",
        ])
        .output()
        .unwrap();
    assert!(module.status.success());
    std::thread::sleep(Duration::from_millis(300));
    let mic = Output::microphone(&settings, "MSD_Mono", MicChannel::Left).unwrap();
    check(&mic, 0.125);
    drop(mic);
    assert!(
        Command::new("pactl")
            .args([
                "unload-module",
                String::from_utf8_lossy(&module.stdout).trim()
            ])
            .status()
            .unwrap()
            .success()
    );
    let _ = play.kill();
    let _ = play.wait();
    writer.join().unwrap();
}

use crate::eq::{MAX_BANDS, Settings};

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
    fn msd_filter_soundpad(filter: *mut c_void, pcm: *const f32, frames: usize) -> usize;
    fn msd_filter_input_peak(filter: *mut c_void) -> f32;
    fn msd_eq_channels(filter: *mut c_void) -> u32;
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
            // Match literal device names only. PipeWire treats a leading tilde as a regex.
            let valid = target
                .strip_prefix(&prefix)
                .and_then(|n| n.parse::<u64>().ok())
                .is_some_and(|n| target == &format!("{prefix}{n}"))
                || target == "faderq.eq"
                || (!target.is_empty()
                    && !crate::pulse::processor_node(target)
                    && target
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)));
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
        .map(|sink| {
            format!(r#"target.object = "{sink}" node.dont-fallback = true node.linger = true"#)
        })
        .unwrap_or_default();
    let (label, capture, playback) = if let Some(source) = source {
        (
            "FaderQ Mic",
            format!(
                r#"node.name = "{name}.in" node.passive = true stream.dont-remix = false channelmix.disable = false target.object = "{source}" node.dont-fallback = true node.linger = true"#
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
    let bus_label;
    let label = if name.starts_with("faderq.bus.") {
        bus_label = format!(
            "FaderQ · Output {}",
            name.rsplit('.').next().unwrap_or_default()
        );
        &bus_label
    } else {
        label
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
    let mut values = Vec::with_capacity(29 + 3 * MAX_BANDS);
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
        (mic && fx.auto_level) as u8 as f32,
        if mic { fx.declick } else { 0. },
        if mic { fx.mic_gain } else { 100. },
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

    pub fn routed_to(settings: &Settings, master: &str) -> Result<Self, String> {
        let default = crate::routing::output_target()?;
        let original = if crate::routing::external(master)
            && master != default
            && crate::pulse::sinks()?.iter().any(|sink| sink.key == master)
        {
            master.to_owned()
        } else {
            default.clone()
        };
        let mut out = Self::spawn(settings, None, Some(&original), MicChannel::Stereo)?;
        let mut routes = crate::routing::Routes::new(&out.name, original)?;
        routes.claim(default)?;
        out.routes = Some(routes);
        Ok(out)
    }
    // Keep the virtual source and all of its recording clients alive.
    pub fn switch_input(&mut self, input: &str) -> Result<(), String> {
        use crate::pulse;
        if !self.mic
            || pulse::processor_node(input)
            || !pulse::sources()?.iter().any(|(name, _)| name == input)
        {
            return Err(crate::i18n::t("Microphone unavailable", "Микрофон недоступен").into());
        }
        crate::routing::pin_input(input)?;
        if let Some(route) = &mut self.mic_route {
            route.follow_input(input);
        }
        Ok(())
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

    pub fn microphone(
        settings: &Settings,
        source: &str,
        channel: MicChannel,
    ) -> Result<Self, String> {
        // A saved device may be offline. Never resolve a stale numeric ID,
        // a monitor, or another processor as the microphone.
        if !crate::routing::external(source) || source.parse::<u64>().is_ok() {
            return Err(crate::i18n::t("Invalid microphone", "Недопустимый микрофон").into());
        }
        Self::spawn(settings, Some(source), None, channel)
    }
    fn spawn(
        settings: &Settings,
        source: Option<&str>,
        sink: Option<&str>,
        channel: MicChannel,
    ) -> Result<Self, String> {
        // Stable names let WirePlumber and clients reuse their device selection.
        let name = if source.is_some() {
            "faderq.mic"
        } else {
            "faderq.eq"
        }
        .to_owned();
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
    /// Queue interleaved 48 kHz stereo for FaderQ Mic. Returns complete frames
    /// accepted (up to 100 ms buffered). Idle, muted or full returns zero.
    /// Keep playback time externally and skip expired frames on the next tick.
    pub fn soundpad(&mut self, pcm: &[f32]) -> usize {
        if !self.mic || pcm.len() < 2 {
            return 0;
        }
        // The module copies the accepted prefix before returning.
        unsafe { msd_filter_soundpad(self.filter.handle.as_ptr(), pcm.as_ptr(), pcm.len() / 2) }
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
            routes.processing(enabled, || {
                // SAFETY: this Output owns the live filter for the duration of the call.
                unsafe { msd_eq_channels(self.filter.handle.as_ptr()) }
            })?;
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

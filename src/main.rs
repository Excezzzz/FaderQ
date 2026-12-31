#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("FaderQ supports Linux and Windows.");

#[cfg(windows)]
#[path = "windows/audio.rs"]
mod audio;
#[cfg(target_os = "linux")]
mod calibrate;
#[cfg(target_os = "linux")]
mod capture_routes;
mod color_picker;
#[cfg(target_os = "linux")]
mod console;
#[cfg(windows)]
#[path = "windows/controller.rs"]
mod controller;
#[cfg(target_os = "linux")]
mod curve;
mod devices;
#[cfg(target_os = "linux")]
mod effects;
#[cfg(target_os = "linux")]
mod eq;
mod eyedropper;
mod i18n;
mod icons;
mod identity;
mod input;
#[cfg(target_os = "linux")]
mod io_panel;
#[cfg(target_os = "linux")]
mod jack;
mod learn;
#[cfg(target_os = "linux")]
mod matrix;
#[cfg(target_os = "linux")]
mod meter;
mod midi;
#[cfg(target_os = "linux")]
mod mixer;
mod notices;
#[cfg(target_os = "linux")]
mod output;
#[cfg(target_os = "linux")]
mod panel;
#[cfg(target_os = "linux")]
mod preferences;
#[cfg(target_os = "linux")]
mod preview;
#[cfg(target_os = "linux")]
mod pulse;
#[cfg(target_os = "linux")]
mod routing;
#[cfg(target_os = "linux")]
mod runtime;
#[cfg(target_os = "linux")]
mod scale;
#[cfg(target_os = "linux")]
mod session;
#[cfg(windows)]
#[path = "windows/session.rs"]
mod session;
#[cfg(target_os = "linux")]
mod spectrum;
mod theme;
#[cfg(target_os = "linux")]
mod transport;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(windows)]
#[path = "windows/tray.rs"]
mod tray;
#[cfg(windows)]
#[path = "windows/ui.rs"]
mod ui;
mod updater;
mod zoom;

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let Some(_instance) = tray::single_instance()? else {
        return Ok(());
    };
    updater::cleanup_setup();
    i18n::init(false);
    ui::run()?;
    Ok(())
}

#[cfg(target_os = "linux")]
use eframe::egui;
#[cfg(any(target_os = "linux", test))]
use midi::{Event, Key, Profile};
#[cfg(target_os = "linux")]
use std::time::Duration;
#[cfg(any(target_os = "linux", test))]
use std::{
    collections::{BTreeSet, VecDeque},
    time::Instant,
};

#[cfg(target_os = "linux")]
const TITLE: &str = "FaderQ";

#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
struct Monitor {
    count: usize,
    wheel: Option<i64>,
    last_step: i8,
    flashes: std::collections::BTreeMap<(u8, u8), Instant>,
    last: String,
    values: Vec<Option<Event>>,
    held: BTreeSet<(u8, u8)>,
    log: VecDeque<String>,
}

#[cfg(any(target_os = "linux", test))]
impl Monitor {
    fn new(profile: &Profile) -> Self {
        Self {
            values: vec![None; profile.controls.len()],
            ..Default::default()
        }
    }

    fn receive(&mut self, profile: &Profile, data: &[u8]) {
        self.count += 1;
        let mut label = String::new();
        if let Some((key, event)) = midi::decode(data) {
            if let Key::Note(ch, n) = key {
                if event == Event::Press {
                    self.held.insert((ch, n));
                    self.flashes.insert((ch, n), Instant::now());
                } else {
                    self.held.remove(&(ch, n));
                }
            }
            let name = if let Some(i) = profile.controls.iter().position(|(k, _)| *k == key) {
                self.values[i] = Some(event);
                &profile.controls[i].1[..]
            } else {
                ""
            };
            let detail = if let Some(step) = profile
                .panel
                .as_ref()
                .and_then(|panel| panel.step(key, event))
            {
                self.last_step = step;
                *self.wheel.get_or_insert(0) += i64::from(self.last_step);
                format!("Step {:+}", self.last_step)
            } else {
                match event {
                    Event::Absolute(v, max) => format!("{v}/{max}"),
                    Event::Press => "Press".into(),
                    Event::Release => "Release".into(),
                }
            };
            label = format!("{key:?}  {name}  {detail}");
        }
        self.last = format!("{data:02X?}   {label}");
        self.log
            .push_front(format!("{:>5}   {:02X?}   {label}", self.count, data));
        self.log.truncate(128);
    }
}

#[cfg(target_os = "linux")]
enum Source {
    Replay(VecDeque<[u8; 3]>),
    Device(Option<Box<input::Live>>),
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Mode {
    Eq,
    #[serde(alias = "Midi")]
    Mix,
    Mic,
    Effects,
    Io,
}
#[cfg(target_os = "linux")]
struct App {
    transport: transport::Controller,
    session: session::Session,
    eq: eq::Eq,
    output: Option<output::Output>,
    error: String,
    mode: Mode,
    mix: mixer::Mixer,
    mic: eq::Eq,
    mic_output: Option<output::Output>,
    journal: bool,
    profile: Profile,
    state: Monitor,
    source: Source,
    status: String,
    next: Instant,
}

#[cfg(target_os = "linux")]
impl App {
    fn stop_output(&mut self) {
        if let Some(mut out) = self.output.take() {
            out.fade_out();
        }
    }
    fn reset_pickup(&mut self) {
        self.eq.picked.fill(false);
        self.mic.picked.fill(false);
        self.mix.rearm();
        if let Source::Device(Some(l)) = &mut self.source {
            l.aux.rearm();
        }
    }
    fn focused(&mut self, focused: bool) {
        if self.session.unfocused == focused {
            // Finish packets received before the focus boundary in the former mode.
            if let Source::Device(Some(live)) = &self.source {
                let buffered: Vec<_> = live.messages.try_iter().collect();
                for data in buffered {
                    self.receive(&data);
                }
            }
            self.session.unfocused = !focused;
            self.reset_pickup();
        }
    }
    fn switch(&mut self, mode: Mode) {
        if self.session.settings_open {
            self.reset_pickup();
        }
        self.session.settings_open = false;
        if self.mode != mode {
            self.session.preview.stop();
            if mode == Mode::Effects && matches!(self.mode, Mode::Mic | Mode::Eq) {
                self.session.mic_fx = self.mode == Mode::Mic;
            }
            self.mode = mode;
            self.reset_pickup();
        }
    }
    fn learned(&mut self, action: learn::Action) {
        use learn::Action::*;
        let master = self.mix.strips.len() - 1;
        let slot = |i: Option<usize>| match i {
            Some(i) if i >= master => None,
            Some(i) => Some(i),
            None => Some(master),
        };
        let mixer = self.session.unfocused
            || self.session.settings_open
            || matches!(self.mode, Mode::Mix | Mode::Effects | Mode::Io);
        let Source::Device(Some(live)) = &mut self.source else {
            return;
        };
        match action {
            Media(label) => self.transport.media(&self.session.prefs.bindings, label),
            Volume(k, v) if !mixer => {
                let eq = if self.mode == Mode::Mic {
                    &mut self.mic
                } else {
                    &mut self.eq
                };
                if let Some(i) = eq.slot(k)
                    && live.aux.caught(
                        1000 + i,
                        if self.mode == Mode::Mic { "mic" } else { "eq" },
                        eq.target(i),
                        v,
                    )
                {
                    eq.set(i, v);
                }
            }
            Volume(k, v) => {
                if let Some(i) = slot(k) {
                    let ch = &self.mix.strips[i];
                    let is_master = i == master;
                    if !ch.ids.is_empty()
                        && (self.session.unfocused
                            || live.aux.caught(
                                2000 + i,
                                &ch.key,
                                scale::position(ch.level, is_master),
                                v,
                            ))
                    {
                        self.mix
                            .volume(i, scale::level(v, is_master), Some(ch.level), false);
                    }
                }
            }
            Pan(k, v) => {
                if let Some(i) = slot(k) {
                    let ch = &self.mix.strips[i];
                    if ch.stereo
                        && !ch.ids.is_empty()
                        && live.aux.caught(3000 + i, &ch.key, ch.pan, v)
                    {
                        self.mix.pan(i, v)
                    }
                }
            }
            Nudge(k, delta) => {
                if let Some(i) = slot(k) {
                    self.mix.pan(i, self.mix.strips[i].pan + delta)
                }
            }
            Mute(k) => {
                if let Some(i) = slot(k) {
                    self.mix.mute(i)
                }
            }
            Block => {}
        }
    }
    fn receive(&mut self, data: &[u8]) {
        // Diagnostic inspection should never write to the mixer.
        if self.session.settings_open && self.session.settings_tab == 4 && !self.session.unfocused {
            self.state.receive(&self.profile, data);
            return;
        }
        if let Source::Device(Some(live)) = &mut self.source
            && let Some((key, event)) = midi::decode(data)
            && let Some(action) = self.transport.midi.intercept(&live.name, key, event)
        {
            self.learned(action);
            return;
        }
        let mut toggle = None;
        let mut arrow = None;
        if let Some((Key::Note(ch, n), Event::Press)) = midi::decode(data)
            && !self.state.held.contains(&(ch, n))
            && matches!(self.source, Source::Device(Some(_)))
            && self.profile.panel.is_some()
            && self
                .transport
                .press(&mut self.session.prefs.bindings, ch, n)
        {
            self.state.receive(&self.profile, data);
            return;
        }
        if let Some((Key::Note(0, n), Event::Press)) = midi::decode(data)
            && !self.state.held.contains(&(0, n))
            && let Some(panel) = &self.profile.panel
        {
            let first = panel.rows[0].0;
            arrow = n.checked_sub(panel.arrows).filter(|v| *v < 4);
            toggle = panel.status.iter().position(|row| row.contains(&n));
            if !self.session.unfocused
                && let Some(i) = n.checked_sub(first)
            {
                if let Some(&mode) = [Mode::Eq, Mode::Mix, Mode::Mic, Mode::Effects].get(i as usize)
                {
                    self.switch(mode);
                } else if i == 4 {
                    crate::panel::open_settings(self, 0);
                }
            }
        }
        let mode = if self.session.unfocused || self.session.settings_open {
            Mode::Mix
        } else {
            self.mode
        };
        if let Source::Device(Some(live)) = &mut self.source
            && let Some((key, event)) = midi::decode(data)
            && let Some(action) = live.aux.action(&self.profile.extra, key, event)
        {
            match action {
                input::Action::Media(label) => {
                    self.transport.media(&self.session.prefs.bindings, label)
                }
                input::Action::Mute(i) if matches!(mode, Mode::Mix | Mode::Effects | Mode::Io) => {
                    toggle = Some(i)
                }
                input::Action::Nudge(i, v)
                    if i < self.mix.channel_count()
                        && matches!(mode, Mode::Mix | Mode::Effects | Mode::Io) =>
                {
                    if let Some(ch) = self.mix.strips.get(i) {
                        self.mix.pan(i, ch.pan + v)
                    }
                }
                input::Action::Pan(i, v)
                    if i < self.mix.channel_count()
                        && matches!(mode, Mode::Mix | Mode::Effects | Mode::Io) =>
                {
                    if let Some(ch) = self.mix.strips.get(i)
                        && ch.stereo
                        && !ch.ids.is_empty()
                        && live.aux.caught(i, &ch.key, ch.pan, v)
                    {
                        self.mix.pan(i, v)
                    }
                }
                _ => {}
            }
        }
        match mode {
            Mode::Eq => eq::receive(&mut self.state, &mut self.eq, &self.profile, data),
            Mode::Mic => eq::receive(&mut self.state, &mut self.mic, &self.profile, data),

            Mode::Mix | Mode::Effects | Mode::Io => {
                let wheel = self.state.wheel;
                let before = self.state.values.clone();
                self.state.receive(&self.profile, data);
                if let Some(dir) = arrow {
                    self.mix.select_pan(dir);
                }
                if wheel != self.state.wheel {
                    self.mix.jog(self.state.last_step, self.session.prefs.fine);
                }
                for (i, &v) in self.state.values.iter().enumerate() {
                    let master = self.profile.extra.master == Some(i);
                    let dest = if master { self.mix.strips.len() - 1 } else { i };
                    if (master || dest < self.mix.channel_count())
                        && before[i] != v
                        && let Some(t) = eq::position(v)
                        && let Some(ch) = self.mix.strips.get(dest)
                        && (self.session.unfocused
                            || ch.picked
                            || eq::crossed(
                                scale::position(ch.level, master),
                                eq::position(before[i]),
                                t,
                            ))
                    {
                        self.mix
                            .volume(dest, scale::level(t, master), Some(ch.level), false);
                    }
                }
                if let Some(i) = toggle
                    && i < self.mix.channel_count()
                {
                    self.mix.mute(i);
                }
            }
        }
    }
    fn tick(&mut self, ctx: &egui::Context) {
        if self.session.unfocused || !self.session.settings_open || self.session.settings_tab != 3 {
            self.transport.cancel_learn();
        }
        let now = Instant::now();
        let mut packets = Vec::new();
        if self.session.preview.active() {
            if let Err(e) = self.session.preview.poll() {
                self.error = e;
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        if cfg!(target_os = "linux")
            && matches!(self.source, Source::Device(_))
            && self.session.prefs.auto_eq
            && self.output.is_none()
            && now >= self.session.next_audio
        {
            self.session.next_audio = now + Duration::from_secs(5);
            match output::Output::routed(&self.eq.settings) {
                Ok(o) => {
                    self.output = Some(o);
                    self.session.audio_error.clear();
                }
                Err(e) => self.session.audio_error = format!("EQ · {e}"),
            }
        }
        // A new profile can clear Master without recreating the running output.
        if let Some(master) = self.mix.strips.last_mut()
            && (master.key.is_empty() || master.key.starts_with("faderq.eq."))
            && let Some(routes) = self.output.as_ref().and_then(|o| o.routes.as_ref())
        {
            master.key = routes.original().into();
        }
        let midi = self.session.prefs.midi && !self.session.no_midi;
        if self.session.unfocused || !self.session.settings_open || self.session.settings_tab != 5 {
            self.transport.midi.cancel();
        }
        let changed =
            midi && matches!(self.source, Source::Device(_)) && self.transport.midi.changed();
        if changed {
            self.next = now;
        }
        if (!midi || changed)
            && let Source::Device(l) = &mut self.source
            && l.take().is_some()
        {
            self.state = Monitor::new(&self.profile);
            self.reset_pickup();
        }

        match &mut self.source {
            Source::Replay(queue) => {
                if now >= self.next
                    && let Some(data) = queue.pop_front()
                {
                    packets.push(data.to_vec());
                    self.next = now + Duration::from_millis(55);
                }
                self.status = if queue.is_empty() && self.state.count == 0 && packets.is_empty() {
                    i18n::t(
                        "Demo · MIDI and audio disabled",
                        "Деморежим · MIDI и звук отключены",
                    )
                } else if queue.is_empty() {
                    i18n::t("Replay complete", "Повтор завершён")
                } else {
                    i18n::t("Replay • simulated timing", "Повтор событий MIDI")
                }
                .into();
            }
            Source::Device(live) => {
                if now >= self.next {
                    self.next = now + Duration::from_secs(2);
                    if live.as_ref().is_some_and(|l| !l.present()) {
                        *live = None;
                        self.transport.midi.disconnected();
                        self.state = Monitor::new(&self.profile);
                        self.eq.picked.fill(false);
                        self.mic.picked.fill(false);
                        self.mix.reset();
                    }
                    if midi && live.is_none() {
                        match input::Live::connect(ctx.clone(), self.transport.midi.port()) {
                            Ok((l, profile)) => {
                                self.profile = profile;
                                self.state = Monitor::new(&self.profile);
                                self.status = l.name.clone();
                                *live = Some(Box::new(l));
                            }
                            Err(e) => self.status = e,
                        }
                    }
                }
                if let Some(l) = live {
                    packets.extend(l.messages.try_iter());
                }
            }
        }
        for data in packets {
            self.receive(&data);
        }
        let inputs =
            self.mic_view() || (self.session.settings_open && self.session.settings_tab == 1);
        if matches!(self.source, Source::Device(_)) {
            self.mix.tick(inputs);
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        if !matches!(&self.source,Source::Replay(q) if q.is_empty()) {
            ctx.request_repaint_after(self.next.saturating_duration_since(Instant::now()));
        }
    }
}

#[cfg(target_os = "linux")]
impl App {
    fn mic_view(&self) -> bool {
        !self.session.settings_open
            && (self.mode == Mode::Mic || self.mode == Mode::Effects && self.session.mic_fx)
    }
    fn draw(&mut self, ctx: &egui::Context) {
        self.tick(ctx);

        self.state
            .flashes
            .retain(|_, t| t.elapsed() < Duration::from_millis(180));
        if !self.state.flashes.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        theme::animate(ctx, &self.session.prefs);
        if self.mode != Mode::Mic
            || !self.mic_view()
            || self.mic_output.is_none()
            || self.mic.settings.muted
            || self.session.preview.active()
            || self.session.unfocused
        {
            self.session.meters.calibration = Default::default();
        }
        if self.mic_view()
            && let Some(name) = self
                .mic_output
                .as_ref()
                .map(|o| o.mic_name())
                .or_else(|| self.session.preview.source())
        {
            self.session.meters.update(&self.mix.input, name);
            ctx.request_repaint_after(Duration::from_millis(32));
        } else {
            self.session.meters = Default::default();
        }
        if self.session.settings_open {
            self.session.analyzer = Default::default();
        } else if matches!(self.source, Source::Device(_)) {
            let target = if self.mic_view() {
                self.mic_output
                    .as_ref()
                    .map(|o| o.mic_name())
                    .or_else(|| self.session.preview.source())
                    .map(str::to_owned)
            } else {
                self.output
                    .as_ref()
                    .and_then(|o| o.routes.as_ref())
                    .map(routing::Routes::monitor)
                    .or_else(|| self.session.analyzer.default_monitor())
            };
            self.session.analyzer.update(target);
            let active = self
                .session
                .analyzer
                .peaks()
                .is_some_and(|p| p[0].max(p[1]) > -82.);
            ctx.request_repaint_after(Duration::from_millis(if active { 16 } else { 65 }));
        }
        panel::show(ctx, self);
        self.sync_audio(ctx);
        if self.session.notices.show(ctx) {
            self.finish_update();
        }
        match self.session.notices.accepted.take() {
            Some(notices::Action::Delete(name)) => {
                if let Err(e) = self.edit_profile("Delete", &name) {
                    self.session.notices.error(e);
                }
            }
            Some(notices::Action::Purge) => {
                self.transport.purge_on_exit = true;
                self.session.quit = true;
            }
            _ => {}
        }
    }
    fn finish_update(&mut self) {
        if let Err(e) = self.persist() {
            self.session.notices.restart = None;
            self.session.notices.error(format!(
                "{} · {e}",
                i18n::t(
                    "Update installed. Save failed, restart postponed",
                    "Обновление установлено. Не удалось сохранить профиль, перезапуск отложен"
                )
            ));
        } else {
            self.session.quit = true;
        }
    }
    fn sync_audio(&mut self, ctx: &egui::Context) {
        self.save_session(false);
        if matches!(self.source, Source::Device(_)) {
            self.sync_matrix();
        }
        if let Some(output) = &mut self.mic_output {
            if let Err(e) = output.update_channel(&self.mic.settings, self.session.mic_channel) {
                self.error = e;
                self.mic_output = None;
            } else {
                if let Err(e) =
                    output.default_input(&self.mix.input, self.session.prefs.default_mic)
                {
                    self.error = format!("Default microphone · {e}");
                    self.session.prefs.default_mic = false;
                    let _ = output.default_input(&self.mix.input, false);
                }
                ctx.request_repaint_after(output.refresh_delay(&self.mic.settings));
            }
        }
        if let Some(output) = &mut self.output {
            match output.playback(&self.eq.settings, self.session.prefs.auto_eq) {
                Ok(delay) => ctx.request_repaint_after(delay),
                Err(e) => {
                    self.session.audio_error = e;
                    self.output = None;
                    self.session.next_audio = Instant::now();
                }
            }
        }
        use i18n::t;
        let center = &mut self.session.notices;
        if !self.error.is_empty() {
            center.error(std::mem::take(&mut self.error));
        }
        center.track("audio", &self.session.audio_error, true);
        center.track("mix", &self.mix.error, true);
        center.track_warning(
            "analyzer",
            if self.session.analyzer.retrying() {
                t(
                    "Spectrum unavailable · Reconnecting…",
                    "Спектр недоступен · Переподключение…",
                )
            } else {
                ""
            },
        );
        let route = self
            .output
            .as_ref()
            .and_then(|o| o.routes.as_ref())
            .map_or("", |r| r.status.as_str());
        center.track("route", route, false);
        center.track(
            "midi",
            if self.session.prefs.midi && !self.session.no_midi {
                &self.status
            } else {
                ""
            },
            false,
        );
        center.track(
            "mic",
            if self.mic_output.is_some() {
                t("FaderQ Mic is active", "Микрофон FaderQ включён")
            } else {
                ""
            },
            false,
        );
        center.track(
            "preview",
            if self.session.preview.active() {
                t("Microphone preview", "Проверка микрофона")
            } else {
                ""
            },
            false,
        );
    }
}
#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut mode = Mode::Eq;
    let no_midi = std::env::args_os().skip(1).any(|arg| arg == "--no-midi");
    let arg = std::env::args().nth(1);
    let background = arg.as_deref() == Some("--background");
    match arg.as_deref() {
        Some("--version") => {
            println!("FaderQ {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--jack-worker") => return jack::run(),
        Some("--purge-user-data") => return Ok(runtime::clear_profiles()?),
        Some("--quit") => {
            runtime::quit()?;
            return Ok(());
        }
        None | Some("--no-midi" | "--background" | "--mixer" | "--mic" | "--effects") => {
            let command = match arg.as_deref() {
                Some("--background") => "ping",
                Some(s @ ("--mic" | "--mixer" | "--effects")) => s,
                _ => "show",
            };
            if runtime::forward(command)? {
                return Ok(());
            }
        }
        _ => (),
    }
    let demo = std::env::args().nth(1).as_deref() == Some("--demo");
    let source = match std::env::args().nth(1).as_deref() {
        Some("--demo") => Source::Replay(Default::default()),
        Some("--mixer") => {
            mode = Mode::Mix;
            Source::Device(None)
        }
        Some("--effects") => {
            mode = Mode::Effects;
            Source::Device(None)
        }
        Some("--mic") => {
            mode = Mode::Mic;
            Source::Device(None)
        }
        None | Some("--no-midi" | "--background") => Source::Device(None),
        Some("--replay") => Source::Replay(midi::recording().into()),
        _ => {
            eprintln!(
                "faderq [--no-midi | --demo | --replay | --mixer | --mic | --effects | --background | --quit | --purge-user-data]"
            );
            return Ok(());
        }
    };
    let profile = zoom::profile();
    let mut app = App {
        transport: Default::default(),
        session: Default::default(),
        eq: eq::Eq::new(&zoom::FREQ),
        output: None,
        error: String::new(),
        mode,
        mix: mixer::Mixer::new(
            mixer::DEFAULT_CHANNELS,
            matches!(source, Source::Device(_)) && cfg!(target_os = "linux"),
        ),
        mic: eq::Eq::new(&zoom::MIC_FREQ),
        mic_output: None,
        journal: false,
        state: Monitor::new(&profile),
        profile,
        source,
        status: String::new(),
        next: Instant::now(),
    };
    i18n::init(!matches!(app.source, Source::Device(_)));
    if let Err(e) = app.load_session() {
        eprintln!("{e}");
        return Err(std::io::Error::other(e).into());
    }
    if matches!(
        std::env::args().nth(1).as_deref(),
        Some("--mic" | "--mixer" | "--effects")
    ) {
        app.mode = mode;
    }
    app.session.no_midi = no_midi;
    if matches!(app.source, Source::Device(_)) {
        app.session.notices.start();
    }

    if demo {
        app.eq.preset(&[2., 4.5, -1.5, -4., 1.5, 3., -2., 4.]);
        app.mic.preset(crate::zoom::MIC_PRESETS[2].1);
        app.eq.selected = 3;
        app.mix.demo();

        for flag in std::env::args().skip(2) {
            match flag.as_str() {
                "--mixer" => app.mode = Mode::Mix,
                "--mic" => app.mode = Mode::Mic,
                "--effects" => app.mode = Mode::Effects,
                "--ru" => i18n::set_ru(true),
                "--en" => i18n::set_ru(false),
                "--voice" => {
                    app.mode = Mode::Effects;
                    app.session.mic_fx = true;
                }
                "--collapsed" => app.session.prefs.expanded = false,
                "--diagnostics" => crate::panel::open_settings(&mut app, 4),
                "--settings" => crate::panel::open_settings(&mut app, 0),
                "--bindings" => crate::panel::open_settings(&mut app, 3),
                "--expanded" => app.session.prefs.expanded = true,
                "--light" => app.session.prefs.light = true,
                _ => (),
            }
        }
    }
    let engine = std::rc::Rc::new(std::cell::RefCell::new(runtime::Engine::new(
        app, background,
    )?));
    use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
    let mut events =
        winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event().build()?;
    let _tray = matches!(engine.borrow().app.source, Source::Device(_)).then(tray::start);
    let background_on_restart = loop {
        if engine.borrow().background {
            engine.borrow_mut().app.focused(false);
            events.run_app_on_demand(&mut runtime::Host::new(engine.clone(), None))?;
        }
        if engine.borrow().app.session.quit {
            break engine.borrow().background;
        }
        let window = runtime::Window(engine.clone());
        let options = eframe::NativeOptions {
            vsync: !winit::platform::wayland::EventLoopExtWayland::is_wayland(&events),
            viewport: egui::ViewportBuilder::default()
                .with_app_id("FaderQ")
                .with_icon(identity::window_icon())
                .with_inner_size([1260., 820.])
                .with_min_inner_size([880., 600.]),
            ..Default::default()
        };
        let gui = eframe::create_native(
            TITLE,
            options,
            Box::new(move |cc| {
                theme::animate(&cc.egui_ctx, &window.0.borrow().app.session.prefs);
                let mut fonts = egui::FontDefinitions::default();
                if let Ok(bytes) = std::fs::read("/usr/share/fonts/noto/NotoSans-Regular.ttf") {
                    fonts
                        .font_data
                        .insert("Noto".into(), egui::FontData::from_owned(bytes).into());
                    fonts
                        .families
                        .get_mut(&egui::FontFamily::Proportional)
                        .unwrap()
                        .insert(0, "Noto".into());
                    if let Ok(data) = std::fs::read("/usr/share/fonts/noto/NotoSans-Bold.ttf") {
                        fonts
                            .font_data
                            .insert("Bold".into(), egui::FontData::from_owned(data).into());
                        fonts.families.insert(
                            egui::FontFamily::Name("brand".into()),
                            vec!["Bold".into(), "Noto".into()],
                        );
                    }
                }
                cc.egui_ctx.set_fonts(fonts);
                Ok(Box::new(window))
            }),
            &events,
        );
        events.run_app_on_demand(&mut runtime::Host::new(engine.clone(), Some(gui)))?;
        engine.borrow_mut().closed();
    };
    let purge = engine.borrow().app.transport.purge_on_exit;
    let restart = engine.borrow_mut().app.session.notices.restart.take();
    drop(_tray);
    drop(engine);
    drop(events);
    if let Some(updater::Installation::Restart(path)) = restart
        && !purge
    {
        return Err(updater::restart(&path, background_on_restart, no_midi).into());
    }
    if purge {
        runtime::clear_profiles()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_matches_hardware_log() {
        let profile = zoom::profile();
        let mut state = Monitor::new(&profile);
        assert_eq!(state.values, vec![None; 9]);
        let mut stats = [(0, i32::MAX, i32::MIN); 9];
        for packet in midi::recording() {
            state.receive(&profile, &packet);
            let i = (packet[0] & 15) as usize;
            let Some(Event::Absolute(v, 16383)) = state.values[i] else {
                panic!("channel {i}")
            };
            let signed = v as i32 - 8192;
            let (n, min, max) = &mut stats[i];
            *n += 1;
            *min = (*min).min(signed);
            *max = (*max).max(signed);
        }
        assert_eq!(state.count, 170);
        assert_eq!(state.log.len(), 128);
        assert_eq!(stats.map(|s| s.0), [9, 25, 14, 13, 25, 39, 15, 14, 16]);
        assert_eq!(stats.map(|s| s.1), [-8192; 9]);
        assert_eq!(
            stats.map(|s| s.2),
            [8191, 8191, 8191, 8191, 8191, 8191, 8191, 8191, 3968]
        );
    }

    #[test]
    fn two_cc_and_one_button() {
        let p = Profile {
            panel: None,
            extra: Default::default(),
            name: "Test",
            port: "Test",
            controls: vec![
                (Key::Cc(2, 7), "A".into()),
                (Key::Cc(2, 8), "B".into()),
                (Key::Note(2, 60), "C".into()),
            ],
        };
        let mut s = Monitor::new(&p);
        s.receive(&p, &[0xb2, 8, 127]);
        s.receive(&p, &[0xb2, 7, 0]);
        s.receive(&p, &[0xb0, 7, 99]);
        assert_eq!(
            s.values,
            [
                Some(Event::Absolute(0, 127)),
                Some(Event::Absolute(127, 127)),
                None
            ]
        );
        for off in [[0x82, 60, 45], [0x92, 60, 0]] {
            s.receive(&p, &[0x92, 60, 100]);
            assert_eq!(s.values[2], Some(Event::Press));
            assert!(s.held.contains(&(2, 60)));
            s.receive(&p, &off);
            assert_eq!(s.values[2], Some(Event::Release));
            assert!(s.held.is_empty());
        }
    }
}

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("FaderQ supports Linux and Windows.");

#[cfg(windows)]
#[path = "windows/audio.rs"]
mod audio;
#[cfg(target_os = "linux")]
mod banks;
#[cfg(target_os = "linux")]
mod calibrate;
#[cfg(target_os = "linux")]
mod capture_routes;
#[cfg(target_os = "linux")]
mod clip_library;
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
#[cfg(target_os = "linux")]
mod key_actions;
#[cfg(target_os = "linux")]
mod keyboard;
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
mod pad_monitor;
#[cfg(target_os = "linux")]
mod pads;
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
mod soundpad;
#[cfg(target_os = "linux")]
mod spectrum;
mod storage;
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
#[cfg(target_os = "linux")]
use midi::{Event, Key, Profile};
#[cfg(target_os = "linux")]
use std::time::Duration;
#[cfg(target_os = "linux")]
use std::{
    collections::{BTreeSet, VecDeque},
    time::Instant,
};

#[cfg(target_os = "linux")]
const TITLE: &str = "FaderQ";

#[cfg(target_os = "linux")]
#[derive(Default)]
struct Monitor {
    count: usize,
    wheel: Option<i64>,
    last_step: i8,
    flashes: std::collections::BTreeMap<(u8, u8), Instant>,
    last: String,
    values: Vec<Option<Event>>,
    #[cfg(target_os = "linux")]
    soundpad_holds: banks::SoundpadHolds,
    #[cfg(target_os = "linux")]
    reconnect: Option<(String, Instant)>,
    held: BTreeSet<(u8, u8)>,
    log: VecDeque<String>,
}

#[cfg(target_os = "linux")]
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
    Offline,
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
    Soundpad,
    Bindings,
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
        let width = self.bank_width();
        let master = self.mix.strips.len() - 1;
        let slot = |i: Option<usize>| match i {
            Some(i) if i >= master => None,
            Some(i) => Some(i),
            None => Some(master),
        };
        let mixer = self.session.unfocused
            || self.session.settings_open
            || matches!(
                self.mode,
                Mode::Mix | Mode::Effects | Mode::Io | Mode::Soundpad | Mode::Bindings
            );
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
                if let Some(i) = eq.physical_slot(k, width)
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
    pub(crate) fn soundpad_active(&self) -> bool {
        self.mode == Mode::Soundpad && !self.session.unfocused && !self.session.settings_open
    }

    fn soundpad_input(&mut self, data: &[u8]) -> bool {
        let Source::Device(Some(live)) = &self.source else {
            return false;
        };
        let Some((key, event)) = midi::decode(data) else {
            return false;
        };
        let custom = live.feedback.as_ref().is_some_and(zoom::Feedback::custom);
        let bank = match key {
            Key::Note(9, n) if custom => zoom::pad(n).unwrap_or_default() / 8,
            _ => 0,
        };
        let Some((slot, _)) = self
            .profile
            .soundpad_buttons(custom, bank)
            .find(|&(_, k)| k == key)
        else {
            return false;
        };
        let capture = self.soundpad_active()
            && !self.session.soundpad.learning()
            && !self.transport.midi.learning()
            && !self.transport.pads.learning()
            && self.soundpad_available(&live.name, custom, key);
        if self.state.soundpad_holds.consume(key, event, capture) {
            return true;
        }
        if capture && matches!(event, Event::Press | Event::Absolute(1.., _)) {
            if let Source::Device(Some(live)) = &mut self.source
                && let Some(feedback) = &mut live.feedback
            {
                feedback.observe(data);
            }
            self.button_action(pads::Action::Soundpad(
                self.session.soundpad.page() * soundpad::SLOTS + slot,
            ));
            return true;
        }
        false
    }

    fn receive(&mut self, data: &[u8]) {
        // Diagnostic inspection should never write to the mixer.
        if self.soundpad_input(data)
            || (self.session.settings_open
                && self.session.settings_tab == 3
                && !self.session.unfocused)
        {
            self.state.receive(&self.profile, data);
            return;
        }
        if let Source::Device(Some(live)) = &mut self.source
            && let Some(feedback) = &mut live.feedback
        {
            if let Some(page) = feedback.page_report(data) {
                self.controller_page(page);
                return;
            }
            let previous = feedback.bank();
            feedback.observe(data);
            if let Some(bank) = feedback.bank()
                && previous.is_some_and(|old| old != bank)
                && !self.transport.pads.learning()
                && !self.session.soundpad.learning()
                && !self.transport.midi.learning()
            {
                match self.session.prefs.bindings.banks.pads {
                    banks::Layout::Sounds => self.session.soundpad.set_page(bank),
                    banks::Layout::Normal => self.controller_page(bank),
                    _ => {}
                }
            }
        }
        let offset = self.fader_page() * self.bank_width();
        if let Source::Device(Some(live)) = &self.source
            && let Some((key, event)) = midi::decode(data)
        {
            let custom = live.feedback.as_ref().is_some_and(zoom::Feedback::custom);
            let bindings = &mut self.session.prefs.bindings;
            let group = banks::Group::from_key(key, &self.profile, custom);
            if self.transport.midi.learning() {
                let action = self.transport.midi.intercept(&live.name, key, event);
                if !self.transport.midi.learning()
                    && self.transport.midi.has_mapping(&live.name, key)
                {
                    if let Some(g) = group {
                        *g.layout(&mut bindings.banks) = banks::Layout::Custom;
                    }
                    bindings.pads.restore_default(&live.name, custom, key);
                    self.session.soundpad.unbind(&live.name, key);
                }
                if let Some(action) = action {
                    self.learned(action);
                }
                self.state.receive(&self.profile, data);
                return;
            }
            if self.session.soundpad.learning() && !matches!(key, Key::Bend(_)) {
                if matches!(event, Event::Press | Event::Absolute(1.., _)) {
                    self.transport.midi.unbind(&live.name, key);
                    if let Some(g) = group {
                        *g.layout(&mut bindings.banks) = banks::Layout::Custom;
                    }
                    bindings.pads.restore_default(&live.name, custom, key);
                }
                self.session.soundpad.midi(&live.name, custom, key, event);
                self.state.receive(&self.profile, data);
                return;
            }
            let layout = group
                .map(|g| *g.layout(&mut bindings.banks))
                .unwrap_or_default();
            let custom_map = layout == banks::Layout::Custom;
            let learn = self.transport.pads.learning();
            let route = if learn || custom_map {
                self.transport
                    .pads
                    .route(&bindings.pads, &live.name, custom, key, event)
            } else {
                pads::Route::Default
            };
            let mut action = match route {
                pads::Route::Run(a) => Some(a),
                pads::Route::Consume => {
                    self.state.receive(&self.profile, data);
                    return;
                }
                pads::Route::Default => None,
            };
            let learned = self.transport.midi.has_mapping(&live.name, key);
            if custom_map
                && action.is_none()
                && !learned
                && self.session.soundpad.midi(&live.name, custom, key, event)
            {
                self.state.receive(&self.profile, data);
                return;
            }
            if action.is_none() && (!custom_map || !learned) {
                action =
                    bindings
                        .banks
                        .preset(key, &self.profile, custom, self.session.soundpad.page());
            }
            if let Some(a) = action {
                let repeated = matches!(key,Key::Note(c,n) if self.state.held.contains(&(c,n)) && !(custom && c==9 && zoom::pad(n).is_some()));
                self.state.receive(&self.profile, data);
                if !repeated && matches!(event, Event::Press | Event::Absolute(1.., _)) {
                    self.button_action(a);
                }
                return;
            }
            if custom_map
                && let Some(action) = self.transport.midi.intercept(&live.name, key, event)
            {
                self.learned(action);
                return;
            }
            if !custom_map
                && let Key::Note(c, n) = key
                && event == Event::Press
                && !self.state.held.contains(&(c, n))
                && group == Some(banks::Group::Transport)
            {
                if let Some((_, name)) = zoom::TRANSPORT.iter().enumerate().find(|(i, _)| {
                    self.profile
                        .panel
                        .as_ref()
                        .is_some_and(|panel| panel.rows[1].0 as usize + *i == n as usize)
                }) {
                    self.transport.media(bindings, name);
                }
                self.state.receive(&self.profile, data);
                return;
            }
        }
        if let Source::Device(Some(live)) = &self.source
            && live.feedback.as_ref().is_some_and(zoom::Feedback::custom)
            && let Some((Key::Note(ch, n), event)) = midi::decode(data)
            && let Some(index) = zoom::mute_target(ch, n, self.mix.channel_count())
        {
            if matches!(event, Event::Press) && (ch == 9 || !self.state.held.contains(&(ch, n))) {
                self.mix.mute(index);
            }
            self.state.receive(&self.profile, data);
            return;
        }
        let mut toggle = None;
        let mut arrow = None;
        if let Some((Key::Note(ch, n), Event::Press)) = midi::decode(data)
            && !self.state.held.contains(&(ch, n))
            && self.profile.panel.is_some()
            && matches!(self.source, Source::Device(Some(_)))
            && banks::Group::from_key(Key::Note(ch, n), &self.profile, false).is_none_or(|g| {
                *g.layout(&mut self.session.prefs.bindings.banks) == banks::Layout::Custom
            })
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
                input::Action::Mute(i)
                    if matches!(
                        mode,
                        Mode::Mix | Mode::Effects | Mode::Io | Mode::Soundpad | Mode::Bindings
                    ) =>
                {
                    toggle = Some(i)
                }
                input::Action::Nudge(i, v)
                    if i + offset < self.mix.channel_count()
                        && matches!(
                            mode,
                            Mode::Mix | Mode::Effects | Mode::Io | Mode::Soundpad | Mode::Bindings
                        ) =>
                {
                    let i = i + offset;
                    if let Some(ch) = self.mix.strips.get(i) {
                        self.mix.pan(i, ch.pan + v)
                    }
                }
                input::Action::Pan(i, v)
                    if i + offset < self.mix.channel_count()
                        && matches!(
                            mode,
                            Mode::Mix | Mode::Effects | Mode::Io | Mode::Soundpad | Mode::Bindings
                        ) =>
                {
                    let i = i + offset;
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

            Mode::Mix | Mode::Effects | Mode::Io | Mode::Soundpad | Mode::Bindings => {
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
                    let dest = if master {
                        self.mix.strips.len() - 1
                    } else {
                        offset + i
                    };
                    if (master || dest < self.mix.channel_count())
                        && before[i] != v
                        && let Some(t) = eq::position(v)
                        && let Some(ch) = self.mix.strips.get(dest)
                        && (self.session.unfocused
                            || ch.picked
                            || input::crossed(
                                scale::position(ch.level, master),
                                eq::position(before[i]),
                                t,
                            ))
                    {
                        self.mix
                            .volume(dest, scale::level(t, master), Some(ch.level), false);
                    }
                }
                if let Some(i) = toggle.map(|i| i + offset)
                    && i < self.mix.channel_count()
                {
                    self.mix.mute(i);
                }
            }
        }
    }
    fn tick(&mut self, ctx: &egui::Context) {
        if self.mode != Mode::Soundpad || self.session.settings_open {
            self.session.soundpad.cancel_learn();
        }
        if self.session.settings_open
            || self.mode != Mode::Bindings
            || self.transport.keyboard.open
            || self.transport.controls
        {
            self.transport.pads.cancel();
        }
        let now = Instant::now();
        let mut packets = Vec::new();
        if self.session.preview.active() {
            if self.mode != Mode::Mic || self.session.settings_open || self.session.quit {
                self.session.preview.stop();
            } else if let Err(e) = self.session.preview.poll(
                &self.mix.input,
                &self.mic.settings,
                self.session.mic_channel,
            ) {
                self.error = e;
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        // A USB Master may enumerate after the desktop starts. Keep its saved
        // binding while using the fallback, then reconnect when it appears.
        let master = self.mix.strips.last().map_or("", |ch| ch.key.as_str());
        if self.session.prefs.auto_eq
            && routing::external(master)
            && let Some(routes) = self.output.as_ref().and_then(|o| o.routes.as_ref())
            && routes.original() != master
            && self.mix.sinks.iter().any(|sink| sink.key == master)
        {
            self.session.matrix.stop();
            self.stop_output();
            // Pulse reports the old EQ name briefly after the filter exits.
            self.session.next_audio = now + Duration::from_millis(200);
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        if matches!(self.source, Source::Device(_))
            && self.session.prefs.auto_eq
            && self.output.is_none()
            && now >= self.session.next_audio
        {
            self.session.next_audio = now + Duration::from_secs(1);
            let master = self.mix.strips.last().map_or("", |ch| ch.key.as_str());
            match output::Output::routed_to(&self.eq.settings, master) {
                Ok(o) => {
                    self.output = Some(o);
                    self.session.audio_error.clear();
                }
                Err(e) => self.session.audio_error = format!("EQ · {e}"),
            }
        }
        // A new profile can clear Master without recreating the running output.
        if let Some(master) = self.mix.strips.last_mut()
            && (master.key.is_empty() || pulse::processor_node(&master.key))
            && let Some(routes) = self.output.as_ref().and_then(|o| o.routes.as_ref())
        {
            master.key = routes.original().into();
        }
        let midi = self.session.prefs.midi && !self.session.no_midi;
        if self.session.settings_open
            || self.mode != Mode::Bindings
            || self.transport.keyboard.open
            || !self.transport.controls
        {
            self.transport.midi.cancel();
        }
        let changed =
            midi && matches!(self.source, Source::Device(_)) && self.transport.midi.changed();
        if changed || !midi {
            self.state.reconnect = None;
        }
        if changed {
            self.next = now;
        }
        if (!midi || changed)
            && let Source::Device(l) = &mut self.source
            && l.take().is_some()
        {
            self.transport.pads.disconnect();
            self.session.soundpad.disconnect();
            self.transport.midi.disconnected();
            self.state = Monitor::new(&self.profile);
            self.reset_pickup();
        }

        match &mut self.source {
            Source::Offline => {
                self.status = i18n::t(
                    "Demo · MIDI and audio disabled",
                    "Деморежим · MIDI и звук отключены",
                )
                .into()
            }
            Source::Device(live) => {
                if now >= self.next {
                    self.next = now + Duration::from_secs(if live.is_some() { 1 } else { 2 });
                    if let Some(lost) = live.as_ref().filter(|l| !l.present()) {
                        let name = input::stable(&lost.name).to_owned();
                        *live = None;
                        self.transport.pads.disconnect();
                        self.transport.midi.disconnected();
                        self.session.soundpad.disconnect();
                        self.state = Monitor::new(&self.profile);
                        self.state.reconnect = Some((name, now + Duration::from_secs(10)));
                        self.eq.picked.fill(false);
                        self.mic.picked.fill(false);
                        self.mix.reset();
                    }
                    if midi && live.is_none() {
                        // Give a resetting controller time to return before auto-selecting another.
                        let returning = self
                            .state
                            .reconnect
                            .as_ref()
                            .filter(|(_, until)| now < *until);
                        if returning.is_some() {
                            self.next = now + Duration::from_millis(400);
                        }
                        let selected = self
                            .transport
                            .midi
                            .port()
                            .or_else(|| returning.map(|(name, _)| name.as_str()));
                        match input::Live::connect(ctx.clone(), selected) {
                            Ok((l, profile)) => {
                                self.status = if self
                                    .state
                                    .reconnect
                                    .as_ref()
                                    .is_some_and(|(name, _)| name == input::stable(&l.name))
                                {
                                    format!(
                                        "{} · {}",
                                        profile.name,
                                        i18n::t("MIDI reconnected", "MIDI снова подключён")
                                    )
                                } else {
                                    l.name.clone()
                                };
                                self.profile = profile;
                                self.state = Monitor::new(&self.profile);
                                *live = Some(Box::new(l));
                            }
                            Err(e) => {
                                self.status = if self.state.reconnect.is_some() {
                                    format!(
                                        "{} · {}",
                                        self.profile.name,
                                        i18n::t(
                                            "MIDI disconnected · Reconnecting…",
                                            "Связь MIDI потеряна · Переподключение…"
                                        )
                                    )
                                } else {
                                    e
                                }
                            }
                        }
                    }
                }
                if let Some(l) = live {
                    packets.extend(l.messages.try_iter());
                }
            }
        }
        self.set_fader_page(self.fader_page());
        for data in packets {
            self.receive(&data);
        }
        let inputs = self.mic_view()
            || self.mode == Mode::Io
            || (self.session.settings_open && self.session.settings_tab == 1);
        if matches!(self.source, Source::Device(_)) {
            self.mix.tick(inputs);
            let offset = self.fader_page() * self.bank_width();
            let controller_page = self.current_bank();
            let sound_keys = if self.soundpad_active() {
                self.soundpad_keys().map(|keys| !keys.is_empty())
            } else {
                [false; soundpad::SLOTS]
            };
            if let Source::Device(Some(live)) = &mut self.source
                && let Some(feedback) = &mut live.feedback
            {
                feedback.sync(
                    &live.name,
                    &self.mix,
                    &self.session.soundpad,
                    &self.session.prefs.bindings,
                    (offset, controller_page),
                    sound_keys,
                );
            }
            ctx.request_repaint_after(Duration::from_millis(60));
        }
        if matches!(self.source, Source::Device(_)) {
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
        let sink = &self.session.prefs.monitor_sink;
        let monitor = if !sink.is_empty() {
            self.mix
                .sinks
                .iter()
                .find(|c| &c.key == sink && routing::external(&c.key))
                .map(|c| c.key.as_str())
        } else {
            Some(
                self.output
                    .as_ref()
                    .and_then(|o| o.routes.as_ref())
                    .map(|r| r.original())
                    .or_else(|| self.mix.strips.last().map(|ch| ch.key.as_str()))
                    .filter(|k| routing::external(k))
                    .unwrap_or(""),
            )
        };
        if matches!(self.source, Source::Device(_))
            && let Some(error) = self.session.soundpad.tick(
                self.mic_output.as_mut(),
                self.mic.settings.muted,
                monitor,
                ctx,
            )
        {
            self.session.notices.error(error);
        }
        self.save_session(false);
        if matches!(self.source, Source::Device(_)) {
            self.sync_matrix();
        }
        let now = Instant::now();
        if let Some(retry) = self.session.mic_retry
            && matches!(self.source, Source::Device(_))
            && !self.session.preview.active()
        {
            if now >= retry {
                match output::Output::microphone(
                    &self.mic.settings,
                    &self.mix.input,
                    self.session.mic_channel,
                ) {
                    Ok(out) => {
                        self.mic_output = Some(out);
                        self.session.mic_retry = None;
                    }
                    Err(e) => {
                        self.session.mic_retry = Some(now + Duration::from_secs(1));
                        self.error = e;
                    }
                }
            }
            if let Some(next) = self.session.mic_retry {
                ctx.request_repaint_after(next.saturating_duration_since(now));
            }
        }
        if let Some(output) = &mut self.mic_output {
            let overlay = self.session.soundpad.voice(&self.mic.settings);
            let active = overlay.as_ref().unwrap_or(&self.mic.settings);
            if let Err(e) = output.update_channel(active, self.session.mic_channel) {
                self.error = e;
                self.session.preview.stop();
                self.mic_output = None;
                self.session.mic_retry = Some(now + Duration::from_secs(1));
            } else {
                if now >= self.session.next_default_mic
                    && let Err(e) =
                        output.default_input(&self.mix.input, self.session.prefs.default_mic)
                {
                    self.error = format!("Default microphone · {e}");
                    self.session.next_default_mic = now + Duration::from_secs(1);
                }
                ctx.request_repaint_after(output.refresh_delay(active));
            }
        }
        if let Some(output) = &mut self.output {
            let settings = output
                .routes
                .as_ref()
                .and_then(|route| {
                    self.session.matrix.master_settings(
                        route.original(),
                        &self.mix.state.matrix,
                        &self.session.active,
                    )
                })
                .unwrap_or(&self.eq.settings);
            match output.playback(settings, self.session.prefs.auto_eq) {
                Ok(delay) => ctx.request_repaint_after(delay),
                Err(e) => {
                    self.session.audio_error = e;
                    self.session.matrix.stop();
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
        Some("--action") => {
            let id = std::env::args().nth(2).ok_or("Missing action ID")?;
            if !keyboard::valid_id(&id) || !runtime::forward(&format!("action:{id}"))? {
                return Err("Invalid action ID or FaderQ is not running".into());
            }
            return Ok(());
        }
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
            if std::env::var_os("FADERQ_ENGINE").is_none() {
                return Ok(runtime::supervise(no_midi)?);
            }
        }
        _ => (),
    }
    let source = match std::env::args().nth(1).as_deref() {
        Some("--demo") => Source::Offline,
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
        _ => {
            eprintln!(
                "faderq [--no-midi | --demo | --mixer | --mic | --effects | --background | --action ID | --quit | --purge-user-data]"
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
        app.session.soundpad.init();
        app.session.notices.start();
        if std::env::var_os("FADERQ_RECOVERED").is_some() {
            app.session.notices.info(i18n::t(
                "FaderQ restarted after an unexpected exit",
                "FaderQ восстановлен после аварийного завершения",
            ));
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

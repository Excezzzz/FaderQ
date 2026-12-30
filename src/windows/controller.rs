use crate::{
    audio::{Audio, Channel, Snapshot, version_family},
    i18n::t,
    input::Live,
    learn::Action,
    midi::{self, Event, Key, Profile},
    notices::Center,
    session::{DEFAULT_STRIPS, Locks, MAX_STRIPS},
    zoom,
};
use std::time::{Duration, Instant};

#[derive(Default, Clone)]
struct Pickup {
    key: Option<Key>,
    last: Option<f32>,
    sent: Option<f32>,
}
impl Pickup {
    fn accept(&mut self, key: Key, position: f32, current: f32) -> bool {
        if self.key != Some(key) {
            *self = Self {
                key: Some(key),
                ..Self::default()
            };
        }
        let last = self.last.replace(position);
        let caught = self.sent.is_some_and(|v| (v - current).abs() < 0.015)
            || (position - current).abs() < 0.015
            || last.is_some_and(|old| (old - current) * (position - current) <= 0.);
        self.sent = caught.then_some(position);
        caught
    }
}

// Core Audio snapshots arrive every 40 ms. Use the most recent request until
// acknowledged, and collapse bursts to one write per parameter per frame.
#[derive(Default, Clone)]
struct Pending<T> {
    value: Option<(T, Instant)>,
    dirty: bool,
}
impl<T: Copy + PartialEq> Pending<T> {
    fn current(&mut self, actual: T) -> T {
        if let Some((v, t)) = self.value {
            if self.dirty || (actual != v && t.elapsed() < Duration::from_millis(120)) {
                return v;
            }
            self.value = None;
        }
        actual
    }
    fn set(&mut self, v: T) {
        self.value = Some((v, Instant::now()));
        self.dirty = true;
    }
    fn take(&mut self) -> Option<T> {
        if std::mem::take(&mut self.dirty) {
            self.value.map(|(v, _)| v)
        } else {
            None
        }
    }
}

#[derive(Default, Clone)]
struct Strip {
    id: Option<String>,
    fader: Pickup,
    knob: Pickup,
    volume: Pending<f32>,
    pan: Pending<f32>,
    mute: Pending<bool>,
}
impl Strip {
    fn bind(&mut self, ch: Option<&Channel>) {
        if self.id.as_deref() != ch.map(|c| c.id.as_str()) {
            *self = Self {
                id: ch.map(|c| c.id.clone()),
                ..Self::default()
            };
        }
    }
    fn receive(&mut self, ch: &Channel, key: Key, action: Action, background: bool) {
        if background && let Action::Volume(_, value) = action {
            self.fader = Pickup::default();
            self.volume.set(value);
            return;
        }
        self.apply(ch, key, action);
    }
    fn apply(&mut self, ch: &Channel, key: Key, action: Action) {
        match action {
            Action::Volume(_, v) if self.fader.accept(key, v, self.volume.current(ch.volume)) => {
                self.volume.set(v)
            }
            Action::Pan(_, v) => {
                if let Some(pan) = ch.pan
                    && self.knob.accept(key, v, self.pan.current(pan))
                {
                    self.pan.set(v);
                }
            }
            Action::Nudge(_, delta) => {
                if let Some(pan) = ch.pan {
                    let v = (self.pan.current(pan) + delta).clamp(-1., 1.);
                    self.pan.set(v);
                    self.knob = Pickup::default();
                }
            }
            Action::Mute(_) => {
                let muted = self.mute.current(ch.muted);
                self.mute.set(!muted);
            }
            _ => {}
        }
    }
    fn flush(&mut self, audio: &Audio) {
        let Some(id) = &self.id else {
            return;
        };
        if let Some(v) = self.volume.take() {
            audio.volume(id, v);
        }
        if let Some(v) = self.pan.take() {
            audio.pan(id, v);
        }
        if let Some(v) = self.mute.take() {
            audio.mute(id, v);
        }
    }
}

pub struct Controller {
    profile: Profile,
    input: Option<Live>,
    next: Instant,
    pub learn: crate::learn::Learn,
    slots: Vec<Strip>,
    master: Strip,
    mic: Strip,
    pan_target: Option<String>,
}

// Exact paths win. Follow an update only when neither a sibling lock nor
// a second installed build can make the replacement ambiguous.
fn lock_targets<'a>(
    s: &'a Snapshot,
    locks: &'a Locks,
    count: usize,
) -> std::collections::BTreeMap<usize, &'a str> {
    let keys = || s.channels.iter().filter_map(|ch| ch.app_key.as_deref());
    locks
        .range(..count)
        .map(|(&i, lock)| {
            let exact = lock.key.as_str();
            if keys().any(|key| key == exact) {
                return (i, exact);
            }
            let family = version_family(exact);
            if family != exact
                && !locks
                    .values()
                    .any(|other| other.key != exact && version_family(&other.key) == family)
            {
                let mut candidates = keys().filter(|key| version_family(key) == family);
                if let Some(key) = candidates.next()
                    && candidates.all(|other| other == key)
                {
                    return (i, key);
                }
            }
            (i, exact)
        })
        .collect()
}
impl Controller {
    pub fn new() -> Self {
        let profile = zoom::profile();

        Self {
            profile,
            input: None,
            next: Instant::now(),
            learn: Default::default(),
            slots: vec![Strip::default(); DEFAULT_STRIPS],
            master: Strip::default(),
            mic: Strip::default(),
            pan_target: None,
        }
    }
    pub fn learn_ui(&mut self, ui: &mut eframe::egui::Ui, count: usize) {
        self.learn
            .ui(ui, count, self.input.as_ref().map(|l| l.name.as_str()));
    }
    pub fn count(&self) -> usize {
        self.slots.len()
    }
    pub fn resize(&mut self, count: usize) {
        self.slots
            .resize_with(count.clamp(1, MAX_STRIPS), Strip::default);
    }
    pub fn channel<'a>(&self, s: &'a Snapshot, i: usize) -> Option<&'a Channel> {
        let id = self.slots.get(i)?.id.as_ref()?;
        s.channels.iter().find(|c| &c.id == id)
    }
    fn slot(&self, id: &str) -> Option<usize> {
        self.slots.iter().position(|v| v.id.as_deref() == Some(id))
    }
    fn strip(&mut self, ch: &Channel) -> Option<&mut Strip> {
        self.slots
            .iter_mut()
            .chain([&mut self.master, &mut self.mic])
            .find(|slot| slot.id.as_ref() == Some(&ch.id))
    }
    pub fn values(&mut self, ch: &Channel) -> (f32, Option<f32>, bool) {
        let Some(strip) = self.strip(ch) else {
            return (ch.volume, ch.pan, ch.muted);
        };
        (
            strip.volume.current(ch.volume),
            ch.pan.map(|pan| strip.pan.current(pan)),
            strip.mute.current(ch.muted),
        )
    }
    pub fn set_volume(&mut self, ch: &Channel, value: f32, audio: &Audio) {
        if let Some(strip) = self.strip(ch) {
            strip.fader = Pickup::default();
            strip.volume.set(value);
            strip.flush(audio);
        }
    }
    pub fn set_pan(&mut self, ch: &Channel, value: f32, audio: &Audio) {
        if let Some(strip) = self.strip(ch) {
            strip.knob = Pickup::default();
            strip.pan.set(value);
            strip.flush(audio);
        }
    }
    pub fn set_mute(&mut self, ch: &Channel, value: bool, audio: &Audio) {
        if let Some(strip) = self.strip(ch) {
            strip.mute.set(value);
            strip.flush(audio);
        }
    }
    pub fn selected(&self, ch: &Channel) -> bool {
        self.pan_target.as_ref() == Some(&ch.id)
    }
    pub fn select(&mut self, ch: &Channel) {
        self.pan_target = ch.pan.map(|_| ch.id.clone());
    }
    fn assign(&mut self, s: &Snapshot, locks: &Locks) {
        self.master.bind(s.master.as_ref());
        self.mic.bind(s.mic.as_ref());
        let targets = lock_targets(s, locks, self.count());
        // Keep live instances first, including multiple sessions of the same app.
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if slot.id.as_ref().is_some_and(|id| {
                !s.channels.iter().any(|ch| {
                    &ch.id == id
                        && targets
                            .get(&i)
                            .is_none_or(|key| ch.app_key.as_deref() == Some(*key))
                })
            }) {
                slot.bind(None);
            }
        }
        // A restored strip can reclaim a session temporarily shown elsewhere.
        for (&i, &key) in &targets {
            if self.slots[i].id.is_some() {
                continue;
            }
            if let Some(ch) = s.channels.iter().find(|ch| {
                ch.app_key.as_deref() == Some(key)
                    && self.slot(&ch.id).is_none_or(|j| !locks.contains_key(&j))
            }) {
                if let Some(j) = self.slot(&ch.id) {
                    self.slots[j].bind(None);
                }
                self.slots[i].bind(Some(ch));
            }
        }
        for ch in &s.channels {
            if self.slot(&ch.id).is_none() {
                let Some((_, slot)) = self
                    .slots
                    .iter_mut()
                    .enumerate()
                    .find(|(i, slot)| slot.id.is_none() && !locks.contains_key(i))
                else {
                    break;
                };
                slot.bind(Some(ch));
            }
        }
        if self
            .pan_target
            .as_ref()
            .is_none_or(|id| self.slot(id).is_none() && self.mic.id.as_ref() != Some(id))
        {
            self.pan_target = self.master.id.clone();
        }
    }
    pub fn update(
        &mut self,
        enabled: bool,
        locks: &Locks,
        s: &Snapshot,
        audio: &Audio,
        ctx: &eframe::egui::Context,
        notices: &mut Center,
    ) {
        let background = ctx.input(|i| !i.focused || i.viewport().minimized == Some(true));
        self.assign(s, locks);
        if !enabled {
            self.learn.disconnected();
            self.input = None;
            notices.track("midi", t("MIDI off", "MIDI отключён"), false);
            self.next = Instant::now();
            return;
        }
        if self.learn.changed() {
            self.input = None;
            self.next = Instant::now();
        }
        if Instant::now() >= self.next {
            self.next = Instant::now() + Duration::from_secs(2);
            if !self.input.as_ref().is_some_and(Live::present) {
                self.learn.disconnected();
                self.input = None;
                for strip in self
                    .slots
                    .iter_mut()
                    .chain([&mut self.master, &mut self.mic])
                {
                    strip.fader = Pickup::default();
                    strip.knob = Pickup::default();
                }
                match Live::connect(ctx.clone(), self.learn.port()) {
                    Ok((input, profile)) => {
                        notices.track(
                            "midi",
                            &format!(
                                "{} · {}",
                                t("MIDI connected", "MIDI подключён"),
                                profile.name
                            ),
                            false,
                        );
                        self.profile = profile;
                        self.input = Some(input);
                    }
                    Err(e) => {
                        let waiting = e
                            == t(
                                "Waiting for supported MIDI input",
                                "Ожидание поддерживаемого MIDI-входа",
                            );
                        notices.track("midi", &e, !waiting);
                    }
                }
            }
        }
        let Some(input) = &mut self.input else {
            return;
        };
        for (n, data) in input.messages.try_iter().take(512).enumerate() {
            if n == 511 {
                ctx.request_repaint();
            }
            let Some((key, event)) = midi::decode(&data) else {
                continue;
            };
            let action = if let Some(action) = self.learn.intercept(&input.name, key, event) {
                action
            } else if let Some(step) = self.profile.panel.as_ref().and_then(|p| p.step(key, event))
            {
                let delta = step as f32 * 0.02;
                if let Some(ch) = &s.mic
                    && self.pan_target.as_ref() == Some(&ch.id)
                {
                    self.mic.apply(ch, key, Action::Nudge(None, delta));
                    continue;
                }
                Action::Nudge(
                    self.slots
                        .iter()
                        .position(|slot| slot.id.is_some() && slot.id == self.pan_target),
                    delta,
                )
            } else if let Some(action) = default_action(&self.profile, &mut input.aux, key, event) {
                action
            } else {
                continue;
            };
            let target = match action {
                Action::Block => continue,
                Action::Media(label) => {
                    media_key(label);
                    continue;
                }
                Action::Pan(i, _)
                | Action::Nudge(i, _)
                | Action::Volume(i, _)
                | Action::Mute(i) => i,
            };
            if let Some(i) = target {
                if let Some(slot) = self.slots.get_mut(i)
                    && let Some(id) = &slot.id
                    && let Some(ch) = s.channels.iter().find(|ch| &ch.id == id)
                {
                    slot.receive(ch, key, action, background);
                }
            } else if let Some(ch) = &s.master {
                self.master.receive(ch, key, action, background);
            }
        }
        for strip in self
            .slots
            .iter_mut()
            .chain([&mut self.master, &mut self.mic])
        {
            strip.flush(audio);
        }
    }
}

fn default_action(
    profile: &Profile,
    aux: &mut crate::input::Aux,
    key: Key,
    event: Event,
) -> Option<Action> {
    use crate::input::Action as Input;
    if let Some(action) = aux.action(&profile.extra, key, event) {
        return Some(match action {
            Input::Media(label) => Action::Media(label),
            Input::Mute(i) => Action::Mute(Some(i)),
            Input::Pan(i, v) => Action::Pan(Some(i), v),
            Input::Nudge(i, v) => Action::Nudge(Some(i), v),
        });
    }
    if let (Key::Note(0, note), Event::Press) = (key, event)
        && let Some(panel) = &profile.panel
    {
        if let Some(i) = panel.status.iter().position(|row| row.contains(&note)) {
            return Some(Action::Mute(Some(i)));
        }
        return panel
            .rows
            .iter()
            .find_map(|(start, labels)| {
                note.checked_sub(*start)
                    .and_then(|i| labels.get(i as usize))
            })
            .copied()
            .map(Action::Media);
    }
    if let Event::Absolute(v, max) = event
        && let Some(i) = profile.controls.iter().position(|(k, _)| *k == key)
    {
        let target = match profile.extra.master {
            Some(m) if i == m => None,
            Some(m) if i > m => Some(i - 1),
            _ => Some(i),
        };
        return Some(Action::Volume(target, v as f32 / max as f32));
    }
    None
}

fn media_key(label: &str) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let code = match label {
        "PLAY" => VK_MEDIA_PLAY_PAUSE,
        "STOP" => VK_MEDIA_STOP,
        "REW" => VK_MEDIA_PREV_TRACK,
        "FF" => VK_MEDIA_NEXT_TRACK,
        _ => return,
    };
    let packet = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: code,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    unsafe {
        SendInput(
            &[packet(KEYBD_EVENT_FLAGS(0)), packet(KEYEVENTF_KEYUP)],
            std::mem::size_of::<INPUT>() as i32,
        );
    }
}

#[test]
fn assignments_and_pickup() {
    let mut c = Controller::new();
    let mut s = Snapshot::default();
    for id in ["A", "B", "C"] {
        s.channels.push(Channel {
            id: id.into(),
            ..Default::default()
        });
    }
    c.assign(&s, &Locks::new());
    s.channels.remove(0);
    s.channels.push(Channel {
        id: "D".into(),
        ..Default::default()
    });
    c.assign(&s, &Locks::new());
    assert_eq!(c.slot("B"), Some(1));
    assert_eq!(c.slot("D"), Some(0));
    assert!(!c.slots[0].fader.accept(Key::Bend(0), 0.1, 0.7));
    assert!(c.slots[0].fader.accept(Key::Bend(0), 0.71, 0.7));
}

#[test]
fn app_nine_never_takes_master() {
    let mut c = Controller::new();
    let mut s = Snapshot {
        master: Some(Channel {
            id: "master".into(),
            ..Default::default()
        }),
        channels: (0..10)
            .map(|i| Channel {
                id: i.to_string(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    c.assign(&s, &Locks::new());
    assert_eq!(c.count(), 8);
    assert_eq!(c.slot("8"), None);
    c.resize(10);
    c.assign(&s, &Locks::new());
    assert_eq!(c.channel(&s, 8).unwrap().id, "8");
    assert_eq!(c.master.id.as_deref(), Some("master"));
    assert!(matches!(
        default_action(
            &c.profile,
            &mut Default::default(),
            Key::Bend(8),
            Event::Absolute(32, 127)
        ),
        Some(Action::Volume(None, _))
    ));
    s.channels.reverse();
    c.assign(&s, &Locks::new());
    assert_eq!(c.slot("8"), Some(8));
    c.resize(1);
    c.assign(&s, &Locks::new());
    assert_eq!(c.channel(&s, 0).unwrap().id, "0");
    assert_eq!(c.master.id.as_deref(), Some("master"));
}

#[test]
fn only_background_volume_skips_pickup() {
    let ch = Channel {
        volume: 0.8,
        pan: Some(0.),
        ..Default::default()
    };
    let mut slot = Strip::default();
    let key = Key::Bend(0);
    slot.receive(&ch, key, Action::Volume(None, 0.2), false);
    assert_eq!(slot.volume.take(), None);
    slot.receive(&ch, key, Action::Volume(None, 0.25), true);
    assert_eq!(slot.volume.take(), Some(0.25));
    slot.receive(&ch, key, Action::Volume(None, 0.7), false);
    assert_eq!(slot.volume.take(), None);
    slot.receive(&ch, key, Action::Pan(None, 0.8), true);
    assert_eq!(slot.pan.take(), None);
}

#[test]
fn bursts_preserve_pan_and_toggle_parity() {
    let ch = Channel {
        id: "A".into(),
        volume: 0.6,
        pan: Some(0.),
        ..Default::default()
    };
    let key = Key::Cc(0, 1);
    let mut strip = Strip::default();
    strip.bind(Some(&ch));
    strip.apply(&ch, key, Action::Pan(None, -0.5));
    assert_eq!(strip.pan.take(), None);
    strip.apply(&ch, key, Action::Pan(None, 0.25));
    assert_eq!(strip.pan.take(), Some(0.25));
    for _ in 0..2 {
        strip.apply(&ch, key, Action::Nudge(None, 0.125));
        strip.apply(&ch, key, Action::Mute(None));
    }
    assert_eq!(strip.pan.take(), Some(0.5));
    assert_eq!(strip.mute.take(), Some(false));
    strip.apply(&ch, key, Action::Volume(None, 0.6));
    strip.apply(&ch, key, Action::Volume(None, 0.9));
    assert_eq!(strip.volume.take(), Some(0.9));
    strip.apply(&ch, Key::Bend(2), Action::Volume(None, 0.1));
    assert_eq!(strip.volume.take(), None);
    strip.bind(None);
    strip.bind(Some(&ch));
    strip.apply(&ch, key, Action::Volume(None, 0.9));
    assert_eq!(strip.volume.take(), None);
}

#[test]
fn mouse_changes_rearm_pickup_before_audio_refresh() {
    let audio = Audio::offline();
    let mut c = Controller::new();
    let s = Snapshot {
        master: Some(Channel {
            id: "master".into(),
            volume: 0.5,
            pan: Some(0.),
            ..Default::default()
        }),
        ..Default::default()
    };
    c.assign(&s, &Locks::new());
    let ch = s.master.as_ref().unwrap();
    let key = Key::Bend(8);
    c.master.apply(ch, key, Action::Volume(None, 0.5));
    c.master.flush(&audio);
    c.set_volume(ch, 0.8, &audio);
    c.set_pan(ch, 0.25, &audio);
    c.set_mute(ch, true, &audio);
    c.master.apply(ch, key, Action::Volume(None, 0.55));
    assert_eq!(c.values(ch), (0.8, Some(0.25), true));
    c.master.apply(ch, key, Action::Volume(None, 0.9));
    assert_eq!(c.values(ch).0, 0.9);
}

#[test]
fn locked_strip_waits_for_its_app_and_resets_pickup() {
    let channel = |id: &str, key: &str| Channel {
        id: id.into(),
        name: "Player".into(),
        app_key: Some(key.into()),
        ..Default::default()
    };
    let mut c = Controller::new();
    c.resize(2);
    let mut s = Snapshot {
        channels: vec![channel("one", "stable"), channel("two", "beta")],
        ..Default::default()
    };
    let mut locks = Locks::new();
    locks.insert(
        0,
        crate::session::AppLock {
            key: "stable".into(),
            name: "Player".into(),
        },
    );
    c.assign(&s, &locks);
    c.slots[0].fader.last = Some(0.7);
    s.channels.remove(0);
    s.channels.push(channel("three", "portable"));
    c.assign(&s, &locks);
    assert!(c.channel(&s, 0).is_none());
    assert_eq!(c.slot("two"), Some(1));
    s.channels.push(channel("new", "stable"));
    c.assign(&s, &locks);
    assert_eq!(c.slot("new"), Some(0));
    assert!(c.slots[0].fader.last.is_none());
    locks.clear();
    s.channels.pop();
    c.assign(&s, &locks);
    assert_eq!(c.slot("three"), Some(0));
}

#[test]
fn restoring_locks_preserves_distinct_live_sessions() {
    let mut c = Controller::new();
    c.resize(1);
    let mut s = Snapshot::default();
    for id in ["one", "two"] {
        s.channels.push(Channel {
            id: id.into(),
            app_key: Some("player".into()),
            ..Default::default()
        });
    }
    let lock = crate::session::AppLock {
        key: "player".into(),
        name: "Player".into(),
    };
    let mut locks = Locks::from([(1, lock.clone())]);
    c.assign(&s, &locks);
    assert_eq!(c.slot("one"), Some(0));
    c.resize(2);
    c.assign(&s, &locks);
    assert_eq!(c.slot("one"), Some(1));
    assert_eq!(c.slot("two"), Some(0));
    locks.insert(0, lock);
    s.channels.reverse();
    c.assign(&s, &locks);
    assert_eq!(c.slot("one"), Some(1));
    s.channels.pop();
    c.assign(&s, &locks);
    assert_eq!(c.slot("two"), Some(0));
    assert!(c.channel(&s, 1).is_none());
}

#[test]
fn versioned_lock_prefers_exact_path_and_skips_ambiguous_updates() {
    let path = |v| format!("c:/player/app-{v}.0/player.exe");
    let app = |v| Channel {
        id: format!("session-{v}"),
        app_key: Some(path(v)),
        ..Default::default()
    };
    let locks = Locks::from([(
        0,
        crate::session::AppLock {
            key: path(1),
            name: "Player".into(),
        },
    )]);
    let mut c = Controller::new();
    c.resize(3);
    let mut s = Snapshot {
        channels: vec![app(2)],
        ..Default::default()
    };
    c.assign(&s, &locks);
    assert_eq!(c.slot("session-2"), Some(0));
    s.channels.push(app(3));
    c.assign(&s, &locks);
    assert!(c.channel(&s, 0).is_none());
    s.channels.push(app(1));
    c.assign(&s, &locks);
    assert_eq!(c.slot("session-1"), Some(0));
    assert_eq!(locks[&0].key, path(1));
}

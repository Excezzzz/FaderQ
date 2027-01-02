use crate::i18n::t as tr;
use crate::pulse::{self, Change, Endpoint};
use libpulse_binding::{channelmap::Map, volume::ChannelVolumes};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    time::{Duration, Instant},
};

pub const DEFAULT_CHANNELS: usize = 8;
pub const MAX_CHANNELS: usize = 64;

const REFRESH_INTERVAL: Duration = Duration::from_millis(700);

struct Query {
    mic: bool,
    default_sink: bool,
}

struct Snapshot {
    inputs: Option<Vec<(String, String)>>,
    streams: Vec<Endpoint>,
    sinks: Vec<Endpoint>,
    default_sink: Option<String>,
}

impl Query {
    fn read(self) -> Result<Snapshot, String> {
        Ok(Snapshot {
            inputs: self.mic.then(pulse::sources).transpose()?,
            streams: pulse::playback()?,
            sinks: pulse::sinks()?,
            default_sink: self.default_sink.then(pulse::default_sink).transpose()?,
        })
    }
}

// Only discovery runs here. Pulse keeps its connection thread-local, and all
// writes (including restoring new streams) stay ordered with release and undo.
struct Discovery {
    requests: SyncSender<Query>,
    results: Receiver<Result<Snapshot, String>>,
    flight: Flight,
}

enum Flight {
    Idle,
    Reading,
    Stale,
}

impl Discovery {
    fn start() -> Result<Self, String> {
        let (requests, jobs) = mpsc::sync_channel::<Query>(1);
        let (responses, results) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("mixer-discovery".into())
            .spawn(move || {
                for query in jobs {
                    if responses.send(query.read()).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| {
                format!(
                    "{}: {e}",
                    tr(
                        "Could not start mixer discovery",
                        "Не удалось запустить поиск аудиопотоков"
                    )
                )
            })?;
        Ok(Self {
            requests,
            results,
            flight: Flight::Idle,
        })
    }
}

#[derive(Default, Clone, Debug)]
pub struct Channel {
    pub key: String,
    pub label: String,
    // Preserve the saved key when the only live build has a version suffix.
    live_key: Option<String>,
    pub ids: Vec<String>,
    widths: Vec<u8>,
    serials: Vec<u64>,
    pub destination: Option<u64>,
    pub level: f32,
    pub pan: f32,
    pub stereo: bool,
    pub muted: bool,
    pub playing: bool,
    pub picked: bool,
    pending: Option<f32>,
    pending_pan: Option<f32>,
}
// Only recognize explicit dotted versions at the end of a name. IDs such
// as org.foo.Player2, edition names and beta/stable channels stay distinct.
fn version_family(key: &str) -> &str {
    let stem = key
        .strip_suffix(".exe")
        .or_else(|| key.strip_suffix(".AppImage"))
        .unwrap_or(key);
    let Some((base, tail)) = stem.rsplit_once([' ', '-', '_']) else {
        return stem;
    };
    let number = tail.strip_prefix(['v', 'V']).unwrap_or(tail);
    if !base.is_empty()
        && number.contains('.')
        && number
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    {
        base
    } else {
        stem
    }
}

impl Channel {
    pub(crate) fn endpoint_key(&self) -> &str {
        self.live_key.as_deref().unwrap_or(&self.key)
    }

    pub fn display_label(&self) -> &str {
        &self.label
    }
}
#[derive(Default, Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct MixState {
    #[serde(default)]
    pub matrix: crate::matrix::Matrix,
    // Unknown provenance in older profiles means a reserved manual binding.
    // Track application keys so moving a strip also moves its assignment mode.
    #[serde(default)]
    pub auto_keys: BTreeSet<String>,
    pub levels: BTreeMap<String, f32>,
    #[serde(default)]
    pub pans: BTreeMap<String, f32>,
    pub mutes: BTreeMap<String, bool>,
    pub empty: BTreeSet<usize>,
    #[serde(default)]
    boot: String,
    #[serde(default)]
    activity: BTreeMap<String, u64>,
}
#[derive(Default)]
pub struct Mixer {
    pub pan_target: Option<String>,
    pub scroll: crate::console::StripScroll,
    pub strips: Vec<Channel>,
    pub apps: Vec<Channel>,
    pub sinks: Vec<Channel>,
    pub inputs: Vec<(String, String)>,
    pub input: String,
    pub error: String,
    baseline: BTreeMap<String, (f32, f32, bool)>,
    pub state: MixState,
    discovery: Option<Discovery>,
    startup: bool,
    activity_tick: Option<Instant>,
    playback: BTreeMap<String, Duration>,
    rank_on_load: bool,
    pub(crate) dismissed: BTreeSet<String>,
    refresh: Option<Instant>,
    write: Option<Instant>,

    live: bool,
    changes: BTreeMap<(bool, u64, String), Undo>,
}
#[derive(Default)]
struct Undo {
    volume: Option<VolumeWrite>,
    mute: Option<(bool, bool)>,
    route: Option<(String, String)>,
}
struct VolumeWrite {
    before: ChannelVolumes,
    last: ChannelVolumes,
    map: Map,
    silent_pan: Option<f32>,
}
impl VolumeWrite {
    fn matches(&self, row: &Endpoint) -> bool {
        self.map == row.map && self.last.get() == row.raw.get()
    }
    fn prepare(
        row: &Endpoint,
        previous: Option<&Self>,
        level: Option<f32>,
        pan: Option<f32>,
        master: bool,
    ) -> Option<Self> {
        let previous = previous.filter(|write| write.matches(row));
        // Silence has no measurable balance. Remember it until the fader rises.
        let pan = pan.or_else(|| previous.and_then(|write| write.silent_pan));
        let last = row.adjusted(level, pan, master)?;
        Some(Self {
            before: previous.map_or(row.raw, |write| write.before),
            last,
            map: row.map,
            silent_pan: if last.max().0 == 0 {
                pan.or_else(|| row.pan())
            } else {
                None
            },
        })
    }
}
fn channels(rows: Vec<Endpoint>, sink: bool) -> Vec<Channel> {
    let mut res: Vec<Channel> = vec![];
    for v in rows {
        let id = if sink {
            v.key.clone()
        } else {
            v.index.to_string()
        };
        let pan = v.pan();
        let key = v.key;
        let label = v.label;
        let destination = Some(v.sink.into());
        let muted = v.muted;
        let level = v.volume;
        if let Some(ch) = res.iter_mut().find(|c| c.key == key) {
            ch.ids.push(id);
            ch.widths.push(v.channels);
            ch.serials.push(v.serial);
            if ch.destination != destination {
                ch.destination = None;
            }
            if let Some(pan) = pan
                && (!ch.stereo || level >= ch.level)
            {
                ch.pan = pan;
                ch.stereo = true;
            }
            ch.level = ch.level.max(level);
            ch.muted &= muted;
            ch.playing |= !v.corked;
        } else {
            res.push(Channel {
                key,
                label,
                ids: vec![id],
                widths: vec![v.channels],
                serials: vec![v.serial],
                destination,
                level,
                pan: pan.unwrap_or_default(),
                stereo: pan.is_some(),
                muted,
                playing: !v.corked,
                ..Default::default()
            });
        }
    }
    res
}
impl Mixer {
    pub fn new(count: usize, live: bool) -> Self {
        Self {
            strips: vec![Channel::default(); count + 1],
            startup: live,
            live,
            ..Default::default()
        }
    }
    pub fn channel_count(&self) -> usize {
        self.strips.len() - 1
    }

    pub fn add_channel(&mut self) {
        let n = self.channel_count();
        if n >= MAX_CHANNELS {
            return;
        }
        // Insert before Master so its endpoint, pickup and queued writes move together.
        self.strips.insert(n, Channel::default());
        self.scroll.reveal(n);
        self.refresh = None;
        if !self.live {
            self.fill_and_restore(Vec::new());
        }
    }

    pub fn can_remove_channel(&self) -> bool {
        let n = self.channel_count();
        n > 1 && (self.is_auto(n - 1) || self.strips[n - 1].key.is_empty())
    }

    pub fn remove_channel(&mut self) {
        if !self.can_remove_channel() {
            return;
        }
        let last = self.channel_count() - 1;
        // Forget only the slot. Keep per-app levels, balance and mute for its return.
        self.free_slot(last);
        self.state.empty.remove(&last);
        self.strips.remove(last);
        self.refresh = None;
    }

    pub fn bindings(&self) -> Vec<(String, String)> {
        self.strips
            .iter()
            .map(|c| (c.key.clone(), c.label.clone()))
            .collect()
    }
    pub fn restore(&mut self, keys: Vec<(String, String)>) {
        self.baseline.clear();
        self.state.auto_keys.clear();
        self.scroll = Default::default();
        // The serialized bindings include Master last. A new/legacy profile
        // without bindings must not inherit the previous profile's count.
        let count = if keys.is_empty() {
            DEFAULT_CHANNELS + 1
        } else {
            keys.len()
        };
        self.strips = vec![Channel::default(); count];
        for (c, (key, label)) in self.strips.iter_mut().zip(keys) {
            c.key = key;
            c.label = label;
        }
        self.reset();
    }
    pub fn selected_pan(&self) -> Option<usize> {
        let Some(key) = self.pan_target.as_ref() else {
            return self.strips.len().checked_sub(1);
        };
        self.strips
            .iter()
            .position(|c| &c.key == key && c.stereo && !c.ids.is_empty())
    }
    pub fn select_pan(&mut self, arrow: u8) {
        // Left/right walk through live stereo channels. Up centres, down releases.
        let current = self.selected_pan();
        match arrow {
            0 => {
                if let Some(i) = current {
                    self.pan(i, 0.);
                }
            }
            1 => self.pan_target = None,
            2 | 3 => {
                let mut live = self.strips[..self.strips.len() - 1]
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.stereo && !c.ids.is_empty());
                let next = if arrow == 2 {
                    live.rfind(|(i, _)| current.is_none_or(|j| *i < j))
                } else {
                    live.find(|(i, _)| self.pan_target.is_none() || current.is_none_or(|j| *i > j))
                };
                self.pan_target = next.map(|(_, c)| c.key.clone());
            }
            _ => (),
        }
    }
    pub fn jog(&mut self, direction: i8, fine: bool) {
        if let Some(i) = self.selected_pan() {
            let pan = self.strips[i].pan;
            let step = if fine { 0.005 } else { 0.02 };
            let next = pan + direction as f32 * step;
            self.pan(
                i,
                if next * pan < 0. || next.abs() < 0.0001 {
                    0.
                } else {
                    next
                },
            );
        }
    }
    // A focus change must not discard the final pan or volume packet.
    pub fn rearm(&mut self) {
        self.invalidate_read();
        for c in &mut self.strips {
            c.picked = false;
        }
        self.refresh = None;
    }
    pub fn reset(&mut self) {
        self.invalidate_read();
        for c in &mut self.strips {
            c.picked = false;
            c.pending = None;
            c.pending_pan = None;
        }
        self.refresh = None;
    }
    pub fn locked_slot(&self, key: &str) -> Option<usize> {
        (0..self.channel_count())
            .find(|&i| !key.is_empty() && self.strips[i].key == key && !self.is_auto(i))
    }
    pub fn swap_auto(&mut self, from: usize, to: usize) {
        if from == to
            || !self.is_auto(from)
            || !self.is_auto(to)
            || self.strips[from].key.is_empty()
        {
            return;
        }
        self.invalidate_read();
        self.strips.swap(from, to);
        for i in [from, to] {
            self.strips[i].picked = false;
            if !self.strips[i].key.is_empty() {
                self.set_auto(i, false);
            }
        }
    }
    pub fn assign(&mut self, i: usize, mut ch: Channel) {
        if i >= self.strips.len()
            || (i < self.channel_count()
                && ((!self.is_auto(i) && !self.strips[i].key.is_empty())
                    || self.locked_slot(&ch.key).is_some()))
        {
            return;
        }
        self.invalidate_read();
        self.state.empty.remove(&i);
        let master = self.strips.len() - 1;
        if i < master {
            // Explicitly choosing the current application pins it in place too.
            self.dismissed.remove(&ch.key);
            self.state.auto_keys.remove(&ch.key);
            if let Some(j) = self.strips[..master]
                .iter()
                .position(|c| !ch.key.is_empty() && c.key == ch.key)
            {
                if i != j {
                    self.strips.swap(i, j);
                    self.strips[i].picked = false;
                    self.strips[j].picked = false;
                }
                return;
            }
            self.state.auto_keys.remove(&self.strips[i].key);
        }
        if self.pan_target.as_ref() == Some(&self.strips[i].key) && self.strips[i].key != ch.key {
            self.pan_target = None;
        }
        ch.picked = false;
        ch.pending = None;
        ch.pending_pan = None;
        self.strips[i] = ch;
    }
    /// An empty strip is available to discovery unless deliberately cleared.
    /// Master is never part of the application pool.
    pub fn is_auto(&self, i: usize) -> bool {
        if i >= self.strips.len().saturating_sub(1) {
            return false;
        }
        let key = &self.strips[i].key;
        if key.is_empty() {
            !self.state.empty.contains(&i)
        } else {
            self.state.auto_keys.contains(key)
        }
    }

    /// Pin or release a strip without changing its application's mix settings.
    /// Releasing an offline assignment or a cleared slot makes it available now.
    pub fn set_auto(&mut self, i: usize, auto: bool) {
        if i >= self.strips.len().saturating_sub(1) || auto == self.is_auto(i) {
            return;
        }
        let c = &self.strips[i];
        if auto {
            self.state.empty.remove(&i);
            if c.ids.is_empty() {
                self.free_slot(i);
                self.refresh = None;
                if !self.live {
                    // Demo mode has no discovery worker.
                    self.fill_and_restore(Vec::new());
                }
            } else {
                self.state.auto_keys.insert(c.key.clone());
            }
        } else if c.key.is_empty() {
            self.state.empty.insert(i);
        } else {
            self.state.auto_keys.remove(&c.key);
        }
    }

    pub fn begin_session(&mut self, boot: String) {
        if self.state.boot.is_empty() {
            // Previous releases treated Clear as a permanent reservation.
            self.state.empty.clear();
        }
        if boot.is_empty() || self.state.boot != boot {
            self.state.activity.clear();
        }
        self.state.boot = boot;
        for i in 0..self.channel_count() {
            if self.is_auto(i) {
                self.free_slot(i);
            }
        }
        self.activity_tick = None;
        self.playback.clear();
        self.rank_on_load = true;
        self.dismissed.clear();
    }

    pub fn resume_profile(&mut self, dismissed: BTreeSet<String>) {
        self.activity_tick = None;
        self.playback.clear();
        self.rank_on_load = false;
        self.dismissed = dismissed;
    }

    fn observe_activity(&mut self, now: Instant) {
        // Count playback time once per application, even with multiple streams.
        // Persist in coarse intervals to avoid writing SQLite on every poll.
        let elapsed = self
            .activity_tick
            .replace(now)
            .map(|last| {
                now.saturating_duration_since(last)
                    .min(Duration::from_secs(2))
            })
            .unwrap_or_default();
        for app in self.apps.iter().filter(|a| a.playing) {
            let time = self.state.activity.entry(app.key.clone()).or_insert(1);
            let pending = self.playback.entry(app.key.clone()).or_default();
            *pending += elapsed;
            if pending.as_secs() >= 10 {
                *time = time.saturating_add(10);
                *pending -= Duration::from_secs(10);
            }
        }
        self.apps.sort_by_key(|a| {
            (
                !a.playing,
                std::cmp::Reverse(self.state.activity.get(&a.key).copied().unwrap_or_default()),
            )
        });
    }

    /// Keep manual pins and Master in place. Never reshuffle on timer ticks.
    pub fn sort_auto(&mut self) {
        let mut slots = Vec::new();
        let mut apps = Vec::new();
        for i in 0..self.strips.len() {
            if !self.is_auto(i) {
                continue;
            }
            slots.push(i);
            if !self.strips[i].key.is_empty() {
                apps.push((i, std::mem::take(&mut self.strips[i])));
            }
        }
        apps.sort_by_cached_key(|(_, c)| {
            (
                !c.playing,
                c.ids.is_empty(),
                std::cmp::Reverse(self.state.activity.get(&c.key).copied().unwrap_or_default()),
                c.label.to_lowercase(),
                c.key.clone(),
            )
        });
        for (i, (old, mut c)) in slots.into_iter().zip(apps) {
            // Pending writes belong to the application, pickup to the physical fader.
            c.picked &= old == i;
            self.strips[i] = c;
        }
    }
    fn query(&self, mic: bool) -> Query {
        Query {
            mic,
            default_sink: self.strips.last().is_some_and(|c| c.key.is_empty()),
        }
    }
    fn match_locked_builds(&mut self) {
        let slots = &self.strips[..self.channel_count()];
        for (i, slot) in slots.iter().enumerate() {
            if slot.key.is_empty() || self.is_auto(i) || self.apps.iter().any(|a| a.key == slot.key)
            {
                continue;
            }
            let family = version_family(&slot.key);
            let related = |key: &str| version_family(key) == family;
            // Do not steal a sibling build or guess between two live versions.
            if slots.iter().filter(|s| related(&s.key)).count() != 1 {
                continue;
            }
            let mut candidates = self.apps.iter_mut().filter(|a| related(&a.key));
            if let Some(app) = candidates.next()
                && candidates.next().is_none()
                && (family != slot.key || family != app.key)
                && [".exe", ".AppImage"]
                    .iter()
                    .all(|ext| slot.key.ends_with(ext) == app.key.ends_with(ext))
            {
                app.live_key = Some(std::mem::replace(&mut app.key, slot.key.clone()));
            }
        }
    }
    fn merge(&mut self, snapshot: Snapshot) {
        let Snapshot {
            inputs,
            streams,
            sinks,
            default_sink,
        } = snapshot;
        if let Some(inputs) = inputs {
            self.inputs = inputs;
        }
        self.changes.retain(|(master, serial, key), _| {
            let pool = if *master { &sinks } else { &streams };
            pool.iter().any(|e| e.serial == *serial && e.key == *key)
        });
        self.apps = channels(streams, false);
        self.match_locked_builds();
        if self.live {
            self.observe_activity(Instant::now());
        }
        self.sinks = channels(sinks, true);
        self.sinks.retain(|s| !crate::matrix::internal(&s.key));
        let master = self.strips.len() - 1;
        if let Some(key) = default_sink
            && self.strips[master].key.is_empty()
            && !pulse::processor_node(&key)
        {
            self.strips[master].key = key;
        }
        let mut restore = vec![];
        for i in 0..=master {
            let c = &mut self.strips[i];
            let pool = if i == master { &self.sinks } else { &self.apps };
            if let Some(new) = pool.iter().find(|a| a.key == c.key) {
                let same = c.ids == new.ids
                    && c.serials == new.serials
                    && c.endpoint_key() == new.endpoint_key();
                if i != master && !same {
                    let retained: Vec<_> = c
                        .ids
                        .iter()
                        .zip(&c.serials)
                        .filter(|pair| {
                            c.endpoint_key() == new.endpoint_key()
                                && new.ids.iter().zip(&new.serials).any(|live| live == *pair)
                        })
                        .map(|(id, _)| id.clone())
                        .collect();
                    if retained.len() < new.ids.len() {
                        restore.push((i, retained));
                    }
                }
                let picked = c.picked && same && (c.level - new.level).abs() < 0.002;
                let silent_pan = (new.stereo && new.level == 0. && same).then_some(c.pan);
                *c = new.clone();
                if let Some(pan) = silent_pan {
                    c.pan = pan;
                }
                c.picked = picked;
            } else {
                // Keep the profile binding, but discard all state tied to the old stream.
                if self.pan_target.as_ref() == Some(&c.key) {
                    self.pan_target = None;
                }
                self.baseline.remove(&c.key);
                if i != master
                    && self.live
                    && let Some(&muted) = self.state.mutes.get(&c.key)
                {
                    c.muted = muted;
                }
                c.playing = false;
                c.ids.clear();
                c.widths.clear();
                c.serials.clear();
                c.destination = None;
                c.pending = None;
                c.pending_pan = None;
                c.picked = false;
            }
        }
        self.fill_and_restore(restore);
        if self.rank_on_load && self.apps.iter().any(|a| a.playing) {
            self.rank_on_load = false;
            self.sort_auto();
        }
    }
    fn fill_and_restore(&mut self, mut restore: Vec<(usize, Vec<String>)>) {
        let master = self.strips.len() - 1;
        for index in 0..self.apps.len() {
            let a = &self.apps[index];
            if (self.live && (self.dismissed.contains(&a.key) || !a.playing))
                || self.strips[..master].iter().any(|c| c.key == a.key)
            {
                continue;
            }
            // Live assignments last for this run, even between short playback bursts.
            let slot = (0..master)
                .filter(|&i| {
                    self.is_auto(i)
                        && if self.live {
                            self.strips[i].key.is_empty()
                        } else {
                            self.strips[i].ids.is_empty()
                        }
                })
                .min_by_key(|&i| !self.strips[i].key.is_empty());
            if let Some(i) = slot {
                restore.retain(|(slot, _)| *slot != i);
                self.free_slot(i);
                let a = &self.apps[index];
                self.strips[i] = a.clone();
                self.state.auto_keys.insert(a.key.clone());
                restore.push((i, vec![]));
            }
        }
        for (i, existing) in restore {
            let c = &self.strips[i];
            let level = self.state.levels.get(&c.key).copied();
            let pan = self.state.pans.get(&c.key).copied().filter(|_| c.stereo);
            let mute = self.state.mutes.get(&c.key).copied();
            if level.is_none() && pan.is_none() && mute.is_none() {
                continue;
            }
            self.baseline
                .entry(c.key.clone())
                .or_insert((c.level, c.pan, c.muted));
            // A new stream must not overwrite external edits on its siblings.
            if level.is_some() || pan.is_some() {
                self.send_except(i, Change::Mix(level, pan), &existing);
            }
            if let Some(muted) = mute {
                self.send_except(i, Change::Mute(muted), &existing);
            }
            if existing.is_empty() {
                let c = &mut self.strips[i];
                c.level = level.unwrap_or(c.level);
                c.pan = pan.unwrap_or(c.pan);
                c.muted = mute.unwrap_or(c.muted);
            }
        }
    }
    fn free_slot(&mut self, i: usize) {
        let key = &self.strips[i].key;
        if self.pan_target.as_ref() == Some(key) {
            self.pan_target = None;
        }
        self.state.auto_keys.remove(key);
        self.baseline.remove(key);
        self.strips[i] = Channel::default();
    }
    pub fn clear(&mut self, i: usize) {
        if !self.is_auto(i) {
            return;
        }
        self.invalidate_read();
        let key = &self.strips[i].key;
        if self.live {
            if !key.is_empty() {
                self.dismissed.insert(key.clone());
            }
        } else {
            self.state.levels.remove(key);
            self.state.pans.remove(key);
            self.state.mutes.remove(key);
        }
        self.free_slot(i);
        if !self.live {
            self.state.empty.insert(i);
        }
    }
    pub fn can_reset(&self, i: usize) -> bool {
        self.baseline.contains_key(&self.strips[i].key) && !self.strips[i].ids.is_empty()
    }
    pub fn reset_channel(&mut self, i: usize) {
        let key = self.strips[i].key.clone();
        if let Some(&(level, pan, muted)) = self.baseline.get(&key) {
            self.invalidate_read();
            let master = i + 1 == self.strips.len();
            let c = &mut self.strips[i];
            c.pending = None;
            c.pending_pan = None;
            c.picked = false;
            c.level = level;
            c.pan = pan;
            c.muted = muted;
            if self.live {
                let actual = c.endpoint_key().to_string();
                self.undo_changes(Some((master, &actual)));
                self.refresh = None;
            }
            self.state.levels.remove(&key);
            self.state.pans.remove(&key);
            self.state.mutes.remove(&key);
            self.baseline.remove(&key);
        }
    }
    pub fn volume(&mut self, i: usize, v: f32, prev: Option<f32>, mouse: bool) {
        let is_app = i + 1 < self.strips.len();
        let Some(c) = self.strips.get_mut(i) else {
            return;
        };
        if c.ids.is_empty() {
            return;
        }
        if !v.is_finite() {
            return;
        }
        let v = v.clamp(0., if is_app { pulse::APP_MAX } else { 1. });
        if mouse || c.picked || crate::input::crossed(c.level, prev, v) {
            self.baseline
                .entry(c.key.clone())
                .or_insert((c.level, c.pan, c.muted));
            if is_app {
                self.state.levels.insert(c.key.clone(), v);
            }
            c.picked = !mouse;
            c.level = v;
            c.pending = Some(v);
            self.invalidate_read();
        }
    }
    pub fn pan(&mut self, i: usize, pan: f32) {
        let is_app = i + 1 < self.strips.len();
        let Some(c) = self.strips.get_mut(i) else {
            return;
        };
        if !c.stereo || c.ids.is_empty() || !pan.is_finite() {
            return;
        }
        let pan = pan.clamp(-1., 1.);
        self.baseline
            .entry(c.key.clone())
            .or_insert((c.level, c.pan, c.muted));
        if is_app {
            self.state.pans.insert(c.key.clone(), pan);
        }
        c.pan = pan;
        c.pending_pan = Some(pan);
        self.invalidate_read();
    }
    fn send(&mut self, i: usize, action: Change<'_>) {
        self.invalidate_read();
        self.send_except(i, action, &[]);
    }
    fn send_except(&mut self, i: usize, action: Change<'_>, existing: &[String]) {
        if !self.live {
            return;
        }
        if let Err(e) = Self::apply(
            &mut self.changes,
            &self.strips[i],
            i + 1 == self.strips.len(),
            action,
            existing,
        ) {
            self.error = e;
            self.refresh = None;
        }
    }
    pub fn output_level(&mut self, key: &str, value: f32) {
        if !value.is_finite() || pulse::processor_node(key) {
            return;
        }
        let Some(sink) = self.sinks.iter_mut().find(|c| c.key == key) else {
            return;
        };
        let value = value.clamp(0., 1.);
        if self.live
            && let Err(e) = Self::apply(
                &mut self.changes,
                sink,
                true,
                Change::Mix(Some(value), None),
                &[],
            )
        {
            self.error = e;
            self.refresh = None;
            return;
        }
        sink.level = value;
        if let Some(master) = self.strips.last_mut().filter(|ch| ch.key == key) {
            master.level = value;
            master.pending = None;
            master.picked = false;
        }
        self.invalidate_read();
    }
    fn apply(
        changes: &mut BTreeMap<(bool, u64, String), Undo>,
        c: &Channel,
        master: bool,
        action: Change<'_>,
        existing: &[String],
    ) -> Result<(), String> {
        let endpoints = if master {
            pulse::sinks()?
        } else {
            pulse::playback()?
        };
        let sinks = if matches!(action, Change::Move(..)) {
            pulse::sinks()?
        } else {
            vec![]
        };
        for row in endpoints.into_iter().filter(|v| v.key == c.endpoint_key()) {
            let id = if master {
                row.key.clone()
            } else {
                row.index.to_string()
            };
            if !c
                .ids
                .iter()
                .zip(&c.serials)
                .any(|(index, serial)| *index == id && *serial == row.serial)
                || existing.contains(&id)
            {
                continue;
            }
            let key = (master, row.serial, row.key.clone());
            let undo = changes.entry(key).or_default();
            let target = Some((id.as_str(), master, row.channels));
            match action {
                Change::Mix(level, pan) => {
                    let Some(write) =
                        VolumeWrite::prepare(&row, undo.volume.as_ref(), level, pan, master)
                    else {
                        continue;
                    };
                    if write.last.get() != row.raw.get() {
                        pulse::change(target, Change::Raw(&write.last))?;
                    }
                    undo.volume = Some(write);
                }
                Change::Mute(m) => {
                    if row.muted == m {
                        continue;
                    }
                    pulse::change(target, action)?;
                    let before = undo
                        .mute
                        .filter(|(_, last)| row.muted == *last)
                        .map_or(row.muted, |x| x.0);
                    undo.mute = Some((before, m));
                }
                Change::Move(_, dest) => {
                    let current = &sinks
                        .iter()
                        .find(|s| s.index == row.sink)
                        .ok_or(tr("Missing channel output", "Выход канала не найден"))?
                        .key;
                    pulse::change(None, Change::Move(row.index, dest))?;
                    let before = undo
                        .route
                        .take()
                        .filter(|(_, last)| current == last)
                        .map_or_else(|| current.clone(), |x| x.0);
                    undo.route = Some((before, dest.into()));
                }
                _ => unreachable!(),
            }
        }
        Ok(())
    }
    // Restore only live objects and fields that still hold our last write.
    pub fn release(&mut self) {
        self.reset();
        self.undo_changes(None);
        self.changes.clear();
    }
    fn undo_changes(&mut self, strip: Option<(bool, &str)>) {
        if self.changes.is_empty() {
            return;
        }
        let sinks = pulse::sinks().unwrap_or_default();
        let apps = pulse::playback().unwrap_or_default();
        for ((master, serial, key), undo) in &mut self.changes {
            if strip.is_some_and(|target| target != (*master, key.as_str())) {
                continue;
            }
            let pool = if *master { &sinks } else { &apps };
            let Some(row) = pool.iter().find(|v| v.serial == *serial && v.key == *key) else {
                continue;
            };
            let id = if *master {
                key.clone()
            } else {
                row.index.to_string()
            };
            let target = Some((id.as_str(), *master, row.channels));
            if let Some(write) = undo.volume.take()
                && write.matches(row)
                && write.before.get() != write.last.get()
                && let Err(e) = pulse::change(target, Change::Raw(&write.before))
            {
                self.error = e;
            }
            if let Some((before, last)) = undo.mute.take()
                && last == row.muted
                && let Err(e) = pulse::change(target, Change::Mute(before))
            {
                self.error = e;
            }
            if strip.is_none()
                && let Some((before, last)) = undo.route.take()
                && sinks.iter().any(|s| s.index == row.sink && s.key == last)
                && sinks.iter().any(|s| s.key == before)
                && let Err(e) = pulse::change(None, Change::Move(row.index, &before))
            {
                self.error = e;
            }
        }
    }
    pub fn route(&mut self, i: usize, destination: &str) {
        if i >= self.channel_count() || self.strips[i].key.is_empty() {
            return;
        }
        if !pulse::processor_node(destination)
            && let Some(sink) = self.sinks.iter().find(|c| c.key == destination)
        {
            self.state
                .matrix
                .labels
                .insert(destination.into(), sink.display_label().into());
            self.state
                .matrix
                .sends
                .insert(self.strips[i].key.clone(), [destination.to_owned()].into());
            return;
        }
        if !self.live {
            return;
        }
        self.strips[i].picked = false;
        self.strips[i].pending = None;
        self.strips[i].pending_pan = None;
        self.state.matrix.sends.remove(&self.strips[i].key);
        self.send(i, Change::Move(0, destination));
        self.refresh = None;
    }
    pub fn mute(&mut self, i: usize) {
        if self.strips[i].ids.is_empty() {
            if self.live && i < self.channel_count() && !self.strips[i].key.is_empty() {
                let c = &mut self.strips[i];
                c.muted = !c.muted;
                self.state.mutes.insert(c.key.clone(), c.muted);
            }
            return;
        }
        let c = &self.strips[i];
        self.baseline
            .entry(c.key.clone())
            .or_insert((c.level, c.pan, c.muted));
        let muted = !c.muted;
        if i + 1 < self.strips.len() {
            self.state.mutes.insert(c.key.clone(), muted);
        }
        self.send(i, Change::Mute(muted));
        self.strips[i].muted = muted;
    }
    fn flush(&mut self, now: Instant) {
        for i in 0..self.strips.len() {
            let c = &mut self.strips[i];
            if c.pending.is_some() || c.pending_pan.is_some() {
                let action = Change::Mix(c.pending.take(), c.pending_pan.take());
                self.send(i, action);
                self.write = Some(now + Duration::from_millis(32));
            }
        }
    }

    // Keep the slot occupied until we drain the old reply. Even an error
    // must not clear IDs after a newer write, binding or profile change.
    fn invalidate_read(&mut self) {
        if let Some(worker) = &mut self.discovery
            && matches!(worker.flight, Flight::Reading)
        {
            worker.flight = Flight::Stale;
        }
    }

    fn finish_read(&mut self, result: Result<Snapshot, String>) {
        self.refresh = Some(Instant::now() + REFRESH_INTERVAL);
        match result {
            Ok(snapshot) => self.merge(snapshot),
            Err(e) => {
                self.error = e;
                for c in &mut self.strips {
                    c.playing = false;
                    c.ids.clear();
                    c.picked = false;
                }
            }
        }
    }

    /// Refresh immediately when activation needs the device list before returning.
    pub fn refresh_sync(&mut self, mic: bool) {
        if !self.live {
            return;
        }
        self.startup = false;
        self.invalidate_read();
        self.flush(Instant::now());
        if mic {
            self.inputs.clear();
        }
        self.finish_read(self.query(mic).read());
    }

    pub fn tick(&mut self, mic: bool) {
        if !self.live {
            return;
        }
        // Standalone callers also expect the initial strips on the first tick.
        if self.startup {
            return self.refresh_sync(mic);
        }
        let now = Instant::now();
        if self.write.is_none_or(|t| t <= now) {
            self.flush(now);
        }
        if let Some(worker) = &mut self.discovery {
            match worker.results.try_recv() {
                Ok(result) => {
                    let flight = std::mem::replace(&mut worker.flight, Flight::Idle);
                    if matches!(flight, Flight::Reading) {
                        return self.finish_read(result);
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.discovery = None;
                    return self.finish_read(Err(tr(
                        "Mixer discovery stopped",
                        "Поиск аудиопотоков остановлен",
                    )
                    .into()));
                }
                Err(TryRecvError::Empty) if !matches!(worker.flight, Flight::Idle) => return,
                Err(TryRecvError::Empty) => (),
            }
        }
        if self.refresh.is_some_and(|t| now < t)
            || self
                .strips
                .iter()
                .any(|c| c.pending.is_some() || c.pending_pan.is_some())
        {
            return;
        }
        let query = self.query(mic);
        if self.discovery.is_none() {
            match Discovery::start() {
                Ok(worker) => self.discovery = Some(worker),
                Err(e) => return self.finish_read(Err(e)),
            }
        }
        let worker = self.discovery.as_mut().unwrap();
        if worker.requests.try_send(query).is_ok() {
            worker.flight = Flight::Reading;
            self.refresh = Some(now + REFRESH_INTERVAL);
        }
    }
}

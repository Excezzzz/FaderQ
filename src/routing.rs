// Only claim the system default on an explicit transition. A different default
// observed while running (including while dry) belongs to the user.
use crate::i18n::t;
use crate::pulse::{self, Change};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_millis(650);

pub(crate) fn external(name: &str) -> bool {
    !name.is_empty()
        && !pulse::processor_node(name)
        && !name.ends_with(".monitor")
        && name != "auto_null"
}

// The PipeWire registry and pipewire-pulse see a new filter on different ticks.
fn wait_for_device(mut present: impl FnMut() -> Result<bool, String>) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_millis(500);
    while !present()? {
        if Instant::now() >= deadline {
            return Err(t("Audio device unavailable", "Аудиоустройство недоступно").into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

pub fn output_target() -> Result<String, String> {
    let name = pulse::default_sink()?;
    if external(&name) && pulse::sinks()?.iter().any(|s| s.key == name) {
        Ok(name)
    } else {
        Err(t(
            "No default output for EQ",
            "Для эквалайзера нет выхода по умолчанию",
        )
        .into())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum DefaultState {
    Original,
    Virtual,
    User,
}

#[derive(Default)]
struct LinkWatch {
    healthy: bool,
    missing: Option<Instant>,
}
impl LinkWatch {
    fn broken(&mut self, now: Instant, observed: u32, required: u32) -> bool {
        if required == 0 || observed >= required {
            self.missing = None;
            self.healthy |= required > 0;
            return false;
        }
        // Only rebuild after a previously working connection deteriorates.
        // A newly created filter cannot enter an endless rebuild loop.
        self.healthy
            && now.duration_since(*self.missing.get_or_insert(now)) >= Duration::from_secs(2)
    }
}

pub struct Routes {
    // The saved Master can differ from the system default at startup.
    initial_default: Option<String>,
    links: LinkWatch,
    original: String,
    virtual_sink: String,
    state: DefaultState,
    enabled: bool,
    // Streams already seen outside the EQ may have been moved there by hand.
    seen: HashSet<u64>,
    pinned: HashSet<u64>,
    next: Instant,
    pub status: String,
}
impl Routes {
    pub fn original(&self) -> &str {
        &self.original
    }

    pub fn claim(&mut self, default: String) -> Result<(), String> {
        self.initial_default = Some(default);
        let result = self.processing(true, || 0);
        self.initial_default = None;
        result
    }

    pub fn changed_device(&self) -> bool {
        pulse::default_sink().is_ok_and(|name| name != self.original && name != self.virtual_sink)
    }

    pub fn monitor(&self) -> String {
        format!("{}.monitor", self.original)
    }
    pub fn new(name: &str, original: String) -> Result<Self, String> {
        if !external(&original) || name != "faderq.eq" {
            return Err(t("Invalid EQ route", "Неверный маршрут эквалайзера").into());
        }
        wait_for_device(|| Ok(pulse::sinks()?.iter().any(|s| s.key == name)))?;
        Ok(Self {
            initial_default: None,
            links: LinkWatch::default(),
            original,
            virtual_sink: name.to_owned(),
            state: DefaultState::Original,
            enabled: false,
            seen: HashSet::new(),
            pinned: HashSet::new(),
            next: Instant::now(),
            status: t("Connecting EQ…", "Подключение эквалайзера…").into(),
        })
    }

    pub fn processing(
        &mut self,
        enabled: bool,
        connected: impl FnOnce() -> u32,
    ) -> Result<(), String> {
        if Instant::now() < self.next && enabled == self.enabled {
            return Ok(());
        }
        self.next = Instant::now() + POLL;
        let sinks = pulse::sinks()?;
        let current = pulse::default_sink()?;
        // During a graph change Pulse can briefly report a placeholder.
        let required =
            if enabled && self.state == DefaultState::Virtual && current == self.virtual_sink {
                sinks
                    .iter()
                    .find(|s| s.key == self.original)
                    .map_or(0, |s| u32::from(s.channels.min(2)))
            } else {
                0
            };
        if self.links.broken(Instant::now(), connected(), required) {
            return Err(t(
                "EQ output link lost · Reconnecting…",
                "Связь с выходом EQ потеряна · Переподключение…",
            )
            .into());
        }
        if self.state == DefaultState::Virtual && current == "@DEFAULT_SINK@" {
            return Ok(());
        }
        // Keep the virtual sink and its clients alive while WirePlumber
        // waits for the named USB target. Rebuilding here adopts the fallback.
        if enabled
            && self.state == DefaultState::Virtual
            && !sinks.iter().any(|s| s.key == self.original)
            && sinks.iter().any(|s| s.key == self.virtual_sink)
            && current == self.virtual_sink
        {
            self.status = format!(
                "{} · {}",
                t("Waiting for output", "Ожидание выхода"),
                self.original
            );
            return Ok(());
        }
        let count = self.refresh(enabled, &sinks, current)?;
        self.enabled = enabled;
        self.status = match self.state {
            DefaultState::User => {
                t("EQ · System output changed", "EQ · Системный выход изменён").into()
            }
            DefaultState::Original => t("EQ · Processing off", "EQ · Обработка выключена").into(),
            DefaultState::Virtual if count == 0 => {
                t("EQ · No active streams", "EQ · Нет активных потоков").into()
            }
            DefaultState::Virtual => {
                format!("EQ · {}: {count}", t("Active streams", "Активных потоков"))
            }
        };
        Ok(())
    }

    fn refresh(
        &mut self,
        enabled: bool,
        sinks: &[pulse::Endpoint],
        current: String,
    ) -> Result<usize, String> {
        let sink = |name: &str| {
            sinks
                .iter()
                .find(|s| s.key == name)
                .ok_or_else(|| format!("{} {name}", t("Missing output", "Не найден выход")))
        };
        let eq = sink(&self.virtual_sink)?;
        if enabled && !self.enabled && self.state == DefaultState::User {
            if current != self.original {
                return Err(t(
                    "Output device changed. Reconnecting…",
                    "Устройство вывода изменилось. Переподключение…",
                )
                .into());
            }
            self.state = DefaultState::Original;
        }
        if self.state == DefaultState::User {
            return Ok(0);
        }
        let owned = self.state == DefaultState::Virtual;
        let expected = if owned {
            &self.virtual_sink
        } else {
            self.initial_default.as_ref().unwrap_or(&self.original)
        };
        // WirePlumber can promote a new sink as soon as it appears, before
        // the first Pulse snapshot. Treat this as our route, even on a null sink.
        if &current != expected && !(enabled && current == self.virtual_sink) {
            self.state = DefaultState::User;
            self.release_streams(eq.index, &current)?;
            return Ok(0);
        }
        let original = sink(&self.original)?;
        let streams = pulse::playback()?;
        let active = streams.iter().filter(|v| v.sink == eq.index);
        let count = active.clone().count();
        self.pinned
            .retain(|id| active.clone().any(|v| v.serial == *id));
        if enabled && !owned {
            // Moving before changing the default pins already-playing streams.
            // New clients then connect directly, without a polling window.
            for v in &streams {
                if (v.sink == original.index
                    || (self.initial_default.is_some() && v.sink == sink(expected)?.index))
                    && !self.seen.contains(&v.serial)
                    && pulse::change(None, Change::Move(v.index, &self.virtual_sink)).is_ok()
                {
                    self.pinned.insert(v.serial);
                }
            }
        } else if !enabled && owned {
            let pending: Vec<_> = active
                .map(|v| v.serial)
                .filter(|id| !self.pinned.contains(id))
                .collect();
            if !pending.is_empty() {
                pin(&pending, eq.serial)?;
                self.pinned.extend(pending);
            }
        }
        if enabled != owned {
            // Moving a large group of streams may have taken several round trips.
            let now = pulse::default_sink()?;
            if &now != expected && !(enabled && now == self.virtual_sink) {
                self.state = DefaultState::User;
                self.release_streams(eq.index, &now)?;
                return Ok(0);
            }
            let target = if enabled {
                &self.virtual_sink
            } else {
                &self.original
            };
            pulse::change(None, Change::Default(target))?;
            self.state = if enabled {
                DefaultState::Virtual
            } else {
                DefaultState::Original
            };
        }
        if enabled {
            self.seen = streams.iter().map(|v| v.serial).collect();
        }
        Ok(count)
    }

    fn release_streams(&mut self, eq: u32, destination: &str) -> Result<(), String> {
        if !external(destination) || self.pinned.is_empty() {
            return Ok(());
        }
        for v in pulse::playback()? {
            if v.sink == eq && self.pinned.contains(&v.serial) {
                let _ = pulse::change(None, Change::Move(v.index, destination));
            }
        }
        self.pinned.clear();
        Ok(())
    }

    pub fn sync(&mut self, restore: bool) -> Result<usize, String> {
        if !restore {
            return self.refresh(self.enabled, &pulse::sinks()?, pulse::default_sink()?);
        }
        let sinks = pulse::sinks()?;
        if self.state == DefaultState::Virtual
            && sinks.iter().any(|s| s.key == self.original)
            && pulse::default_sink()? == self.virtual_sink
        {
            pulse::change(None, Change::Default(&self.original))?;
        }
        self.state = DefaultState::User;
        if let Some(eq) = sinks.iter().find(|s| s.key == self.virtual_sink) {
            self.release_streams(eq.index, &pulse::default_sink()?)?;
        }
        Ok(0)
    }
}
impl Drop for Routes {
    fn drop(&mut self) {
        let _ = self.sync(true);
    }
}

pub struct MicRoute {
    input: String,
    previous: String,
    active: Option<String>,
    next: Instant,
}
impl MicRoute {
    pub fn follow_input(&mut self, input: &str) {
        self.input = input.to_owned();
        self.next = Instant::now();
    }

    // Only the permission-bearing Input path prepares a route. Preview never does.
    pub fn prepare(source: &str) -> Result<Self, String> {
        let previous = pulse::default_source()?;
        let sources = pulse::sources()?;
        if !external(source) {
            return Err(t(
                "Selected microphone unavailable",
                "Выбранный микрофон недоступен",
            )
            .into());
        }
        if !sources.iter().any(|(s, _)| *s == previous) && previous != "faderq.mic" {
            return Err(t(
                "No restorable default microphone",
                "Невозможно восстановить микрофон по умолчанию",
            )
            .into());
        }
        Ok(Self {
            input: source.into(),
            previous: if previous == "faderq.mic" {
                source.into()
            } else {
                previous
            },
            active: None,
            next: Instant::now(),
        })
    }

    pub fn activate(&mut self, name: &str) -> Result<(), String> {
        if name != "faderq.mic" {
            return Err(t("Invalid microphone route", "Неверный маршрут микрофона").into());
        }
        wait_for_device(|| {
            let sources = pulse::recording_devices()?;
            Ok(sources.iter().any(|(s, _)| s == name))
        })?;
        let current = pulse::default_source()?;
        if current == name {
            self.active = Some(name.into());
        } else if current == self.previous {
            pulse::change(None, Change::DefaultSource(name))?;
            self.active = Some(name.into());
        }
        Ok(())
    }

    pub fn poll(&mut self) -> Result<(), String> {
        if Instant::now() < self.next {
            return Ok(());
        }
        self.next = Instant::now() + POLL;
        let sources = pulse::recording_devices()?;
        if !sources.iter().any(|(s, _)| *s == self.input) {
            // The input node lingers, keeping clients on silence until replug.
            return Ok(());
        }
        if let Some(name) = &self.active
            && pulse::default_source()? != *name
        {
            self.active = None;
        }
        Ok(())
    }
}
impl Drop for MicRoute {
    fn drop(&mut self) {
        if let Some(name) = &self.active
            && pulse::sources()
                .is_ok_and(|sources| sources.iter().any(|(s, _)| *s == self.previous))
            && pulse::default_source().as_ref() == Ok(name)
        {
            let _ = pulse::change(None, Change::DefaultSource(&self.previous));
        }
    }
}

// A Pulse move to the *current* default tells pipewire-pulse to follow future
// defaults (-1). Pin those streams in place before switching to dry playback.
unsafe extern "C" {
    fn msd_pin(streams: *const u64, count: usize, sink: u64, input: *const std::ffi::c_char)
    -> i32;
}
pub fn pin_input(name: &str) -> Result<(), String> {
    let input = std::ffi::CString::new(name).map_err(|e| e.to_string())?;
    let (serial, _) = pulse::mic_stream()?;
    // The stream serial and exact source name are borrowed for this call only.
    if unsafe { msd_pin(&serial, 1, 0, input.as_ptr()) } < 0 {
        return Err(t(
            "Cannot switch microphone",
            "Не удалось переключить микрофон",
        )
        .into());
    }
    wait_for_device(|| {
        let (current, index) = pulse::mic_stream()?;
        Ok(current == serial
            && pulse::indexed_sources()?
                .iter()
                .any(|(id, key, _)| *id == index && key == name))
    })
}
fn pin(streams: &[u64], sink: u64) -> Result<(), String> {
    // Synchronous. The C helper borrows the serials only for this call.
    if !streams.is_empty()
        && unsafe { msd_pin(streams.as_ptr(), streams.len(), sink, std::ptr::null()) } < 0
    {
        return Err(t(
            "Cannot keep EQ streams connected",
            "Не удалось сохранить подключения потоков эквалайзера",
        )
        .into());
    }
    Ok(())
}

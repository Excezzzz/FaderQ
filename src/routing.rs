// Only claim the system default on an explicit transition. A different default
// observed while running (including while dry) belongs to the user.
use crate::i18n::t;
use crate::pulse::{self, Change};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_millis(650);

fn external(name: &str) -> bool {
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

pub struct Routes {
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

    pub fn changed_device(&self) -> bool {
        pulse::default_sink().is_ok_and(|name| name != self.original && name != self.virtual_sink)
    }

    pub fn monitor(&self) -> String {
        format!("{}.monitor", self.original)
    }
    pub fn new(name: &str, original: String) -> Result<Self, String> {
        if !external(&original) || !name.starts_with("faderq.eq.") || name.ends_with(".monitor") {
            return Err(t("Invalid EQ route", "Неверный маршрут эквалайзера").into());
        }
        wait_for_device(|| Ok(pulse::sinks()?.iter().any(|s| s.key == name)))?;
        Ok(Self {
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

    pub fn processing(&mut self, enabled: bool) -> Result<(), String> {
        if Instant::now() < self.next && enabled == self.enabled {
            return Ok(());
        }
        self.next = Instant::now() + POLL;
        let count = self.refresh(enabled)?;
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

    fn refresh(&mut self, enabled: bool) -> Result<usize, String> {
        let sinks = pulse::sinks()?;
        let sink = |name: &str| {
            sinks
                .iter()
                .find(|s| s.key == name)
                .ok_or_else(|| format!("{} {name}", t("Missing output", "Не найден выход")))
        };
        let eq = sink(&self.virtual_sink)?;
        let current = pulse::default_sink()?;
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
            &self.original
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
                if v.sink == original.index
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
            return self.refresh(self.enabled);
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
    // Only the permission-bearing Input path prepares a route. Preview never does.
    pub fn prepare(source: &str) -> Result<Self, String> {
        let previous = pulse::default_source()?;
        let sources = pulse::sources()?;
        if !external(source) || !sources.iter().any(|(s, _)| s == source) {
            return Err(t(
                "Selected microphone unavailable",
                "Выбранный микрофон недоступен",
            )
            .into());
        }
        if !sources.iter().any(|(s, _)| *s == previous) {
            return Err(t(
                "No restorable default microphone",
                "Невозможно восстановить микрофон по умолчанию",
            )
            .into());
        }
        Ok(Self {
            input: source.into(),
            previous,
            active: None,
            next: Instant::now(),
        })
    }

    pub fn activate(&mut self, name: &str) -> Result<(), String> {
        if !name.starts_with("faderq.mic.") || name.ends_with(".monitor") {
            return Err(t("Invalid microphone route", "Неверный маршрут микрофона").into());
        }
        wait_for_device(|| {
            let sources = pulse::recording_devices()?;
            Ok(sources.iter().any(|(s, _)| s == name)
                && sources.iter().any(|(s, _)| *s == self.input))
        })?;
        if pulse::default_source()? == self.previous {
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
            return Err(t(
                "Selected microphone disconnected",
                "Выбранный микрофон отключён",
            )
            .into());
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
fn pin(streams: &[u64], sink: u64) -> Result<(), String> {
    unsafe extern "C" {
        fn msd_pin(streams: *const u64, count: usize, sink: u64) -> i32;
    }
    // Synchronous. The C helper borrows the serials only for this call.
    if !streams.is_empty() && unsafe { msd_pin(streams.as_ptr(), streams.len(), sink) } < 0 {
        return Err(t(
            "Cannot keep EQ streams connected",
            "Не удалось сохранить подключения потоков эквалайзера",
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{eq::Eq, output::Output, zoom};
    use std::{
        process::{Child, Command, Stdio},
        thread,
    };

    #[test]
    fn rejects_feedback_targets() {
        for name in [
            "",
            "auto_null",
            "faderq.eq.42",
            "faderq.mic.42",
            "msd.eq.42",
            "msd.mic.42",
            "device.monitor",
        ] {
            assert!(Routes::new("faderq.eq.42", name.into()).is_err());
        }
    }

    fn command(program: &str, args: &[&str]) -> String {
        let out = Command::new(program).args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().into()
    }
    struct Probe(Child);
    impl Drop for Probe {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    fn probe(name: &str, record: bool) -> Probe {
        let mut cmd = Command::new(if record { "parec" } else { "pacat" });
        cmd.arg(format!("--client-name={name}"))
            .arg("--latency-msec=40");
        if record {
            cmd.stdout(Stdio::null());
        } else {
            cmd.stdin(std::fs::File::open("/dev/zero").unwrap());
        }
        Probe(cmd.spawn().unwrap())
    }

    // Link serials change even when a stream disconnects and reconnects to
    // the same device between two Pulse snapshots.
    fn links(from: &str, to: &str) -> Vec<u64> {
        let graph: Vec<serde_json::Value> = serde_json::from_str(&command("pw-dump", &[])).unwrap();
        let node = |name: &str| {
            graph
                .iter()
                .find(|obj| {
                    obj["type"] == "PipeWire:Interface:Node"
                        && obj["info"]["props"]["node.name"] == name
                })
                .and_then(|obj| obj["id"].as_u64())
        };
        let (Some(a), Some(b)) = (node(from), node(to)) else {
            return vec![];
        };
        let mut result = vec![];
        for obj in &graph {
            let info = &obj["info"];
            if obj["type"] == "PipeWire:Interface:Link" && info["output-node-id"] == a {
                assert_ne!(info["input-node-id"], a, "feedback on {from}");
                if info["input-node-id"] == b {
                    result.push(info["props"]["object.serial"].as_u64().unwrap());
                }
            }
        }
        result.sort_unstable();
        result
    }
    fn connected(from: &str, to: &str) -> Vec<u64> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let ids = links(from, to);
            if ids.len() == 2 {
                return ids;
            }
            assert!(
                Instant::now() < deadline,
                "Missing stereo links {from} -> {to}: {}",
                command("pw-link", &["-lI"])
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[ignore = "requires private PipeWire with MSD_Test and MSD_Input"]
    fn isolated_default_routes() {
        let dir = std::env::var("PIPEWIRE_RUNTIME_DIR").unwrap();
        assert!(dir.ends_with("/target/pw-test"));
        assert_eq!(
            std::env::var("PULSE_SERVER").unwrap(),
            format!("unix:{dir}/pulse/native")
        );
        assert!(std::env::var_os("PIPEWIRE_REMOTE").is_none());
        assert_eq!(output_target().unwrap(), "MSD_Test");
        assert_eq!(pulse::default_source().unwrap(), "MSD_Input");
        assert!(MicRoute::prepare("MSD_Test.monitor").is_err());
        let settings = Eq::new(&zoom::FREQ).settings;
        let _before = probe("before-eq", false);
        connected("before-eq", "MSD_Test");
        let mut out = Output::routed(&settings).unwrap();
        let eq = out.mic_name().to_owned();
        assert_eq!(out.routes.as_ref().unwrap().original(), "MSD_Test");
        let pre = connected("before-eq", &eq);
        assert_eq!(pulse::default_sink().unwrap(), eq);
        assert!(output_target().is_err());
        let _during = probe("during-eq", false);
        let post = connected("during-eq", &eq);
        let output = format!("{eq}.out");
        let hardware = connected(&output, "MSD_Test");
        assert!(links(&output, &eq).is_empty());
        assert_eq!(pulse::playback().unwrap().len(), 2);

        out.playback(&settings, false).unwrap();
        let _dry = probe("during-dry", false);
        connected("during-dry", "MSD_Test");
        assert_eq!(pulse::default_sink().unwrap(), "MSD_Test");
        assert_eq!(links("before-eq", &eq), pre);
        assert_eq!(links("during-eq", &eq), post);
        out.playback(&settings, true).unwrap();
        connected("during-dry", &eq);
        assert_eq!(pulse::default_sink().unwrap(), eq);
        assert_eq!(links("before-eq", &eq), pre);
        assert_eq!(links("during-eq", &eq), post);
        assert_eq!(links(&output, "MSD_Test"), hardware);

        let voice = Eq::new(&zoom::MIC_FREQ).settings;
        let mut mic = Output::start(&voice, Some("MSD_Input")).unwrap();
        let name = mic.mic_name().to_owned();
        let capture = format!("{name}.in");
        let input = connected("MSD_Input", &capture);
        mic.default_input("MSD_Input", false).unwrap();
        assert_eq!(pulse::default_source().unwrap(), "MSD_Input");
        assert!(MicRoute::prepare(&name).is_err());
        mic.default_input("MSD_Input", true).unwrap();
        let rec = probe("default-recorder", true);
        connected(&name, "default-recorder");
        assert_eq!(pulse::default_source().unwrap(), name);
        assert_eq!(links("MSD_Input", &capture), input);
        assert!(links(&name, &capture).is_empty());
        drop(rec);
        mic.default_input("MSD_Input", false).unwrap();
        wait_for_device(|| Ok(pulse::default_source()? == "MSD_Input")).unwrap();
        mic.default_input("MSD_Input", true).unwrap();
        wait_for_device(|| Ok(pulse::default_source()? == name)).unwrap();
        drop(mic);
        drop(out);
        connected("during-eq", "MSD_Test");
        assert_eq!(pulse::default_source().unwrap(), "MSD_Input");
        assert_eq!(pulse::default_sink().unwrap(), "MSD_Test");

        let alt = command(
            "pactl",
            &["load-module", "module-null-sink", "sink_name=MSD_RouteAlt"],
        );
        let alt_input = command(
            "pactl",
            &[
                "load-module",
                "module-remap-source",
                "source_name=MSD_RouteMic",
                "master=MSD_Test.monitor",
            ],
        );
        wait_for_device(|| Ok(pulse::sources()?.iter().any(|(s, _)| s == "MSD_RouteMic"))).unwrap();
        let mut mic = Output::start(&voice, Some("MSD_Input")).unwrap();
        mic.default_input("MSD_Input", true).unwrap();
        wait_for_device(|| Ok(pulse::default_source()? == mic.mic_name())).unwrap();
        pulse::change(None, Change::DefaultSource("MSD_RouteMic")).unwrap();
        wait_for_device(|| Ok(pulse::default_source()? == "MSD_RouteMic")).unwrap();
        mic.default_input("MSD_Input", true).unwrap();
        drop(mic);
        assert_eq!(pulse::default_source().unwrap(), "MSD_RouteMic");
        pulse::change(None, Change::DefaultSource("MSD_Input")).unwrap();
        command("pactl", &["unload-module", &alt_input]);

        let mut out = Output::routed(&settings).unwrap();
        wait_for_device(|| Ok(pulse::default_sink()? == out.mic_name())).unwrap();
        pulse::change(None, Change::Default("MSD_RouteAlt")).unwrap();
        wait_for_device(|| Ok(pulse::default_sink()? == "MSD_RouteAlt")).unwrap();
        out.routes.as_mut().unwrap().sync(false).unwrap();
        out.playback(&settings, false).unwrap();
        assert!(out.playback(&settings, true).is_err());
        drop(out);
        assert_eq!(output_target().unwrap(), "MSD_RouteAlt");
        let mut out = Output::routed(&settings).unwrap();
        assert_eq!(out.routes.as_ref().unwrap().original(), "MSD_RouteAlt");
        connected(&format!("{}.out", out.mic_name()), "MSD_RouteAlt");
        command("pactl", &["unload-module", &alt]);
        thread::sleep(POLL);
        assert!(out.playback(&settings, true).is_err());
        drop(out);
        wait_for_device(|| Ok(pulse::default_sink()? == "MSD_Test")).unwrap();
    }
}

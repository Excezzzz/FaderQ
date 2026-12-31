// Route only existing application streams. Never change the system default input.
use crate::pulse::{self, Change};
use std::collections::BTreeMap;

type Choices = Vec<(String, String)>;

struct Inputs {
    names: BTreeMap<u32, String>,
    choices: Choices,
}

fn inputs() -> Result<Inputs, String> {
    let mut names = BTreeMap::new();
    let mut choices = Vec::new();
    for (index, name, label) in pulse::indexed_sources()? {
        if pulse::processor_node(&name) && !name.starts_with("faderq.mic.") {
            continue;
        }
        // The native virtual source includes our PID. Persist a stable selection.
        let name = if name == format!("faderq.mic.{}", std::process::id()) {
            "faderq.mic".to_owned()
        } else {
            name
        };
        names.insert(index, name.clone());
        choices.push((name, label));
    }
    Ok(Inputs { names, choices })
}

pub fn snapshot() -> Result<(Choices, Choices), String> {
    let inputs = inputs()?;
    let mut apps = BTreeMap::new();
    for stream in pulse::recordings()? {
        if inputs.names.contains_key(&stream.source) {
            apps.entry(stream.key).or_insert(stream.label);
        }
    }
    Ok((inputs.choices, apps.into_iter().collect()))
}

struct Saved {
    app: String,
    original: String,
    assigned: String,
}

#[derive(Default)]
pub struct CaptureRoutes {
    // Pulse indices may be reused after a recorder closes.
    saved: BTreeMap<u64, Saved>,
}

impl CaptureRoutes {
    pub fn sync(&mut self, routes: &BTreeMap<String, String>) -> Result<(), String> {
        if routes.is_empty() && self.saved.is_empty() {
            return Ok(());
        }
        let inputs = inputs()?;
        let streams = pulse::recordings()?;
        self.saved.retain(|serial, saved| {
            streams
                .iter()
                .any(|s| s.serial == *serial && s.key == saved.app)
        });
        let mut failure = None;
        for stream in streams {
            let Some(current) = inputs.names.get(&stream.source) else {
                continue;
            };
            let requested = routes.get(&stream.key);
            let target = if let Some(target) = requested {
                target
            } else if let Some(saved) = self.saved.get(&stream.serial) {
                if current != &saved.assigned {
                    // Another tool or the user already changed the route.
                    self.saved.remove(&stream.serial);
                    continue;
                }
                &saved.original
            } else {
                continue;
            };
            if current == target {
                continue;
            }
            if !inputs.names.values().any(|name| name == target) {
                failure = Some(format!("Audio input unavailable · {target}"));
                continue;
            }
            let virtual_mic = format!("faderq.mic.{}", std::process::id());
            let actual = if target == "faderq.mic" {
                &virtual_mic
            } else {
                target
            };
            if let Err(e) = pulse::change(None, Change::MoveRecording(stream.index, actual)) {
                failure = Some(format!("{} · {e}", stream.label));
                continue;
            }
            if let Some(assigned) = requested
                && self
                    .saved
                    .get(&stream.serial)
                    .is_none_or(|s| &s.original != assigned)
            {
                self.saved
                    .entry(stream.serial)
                    .and_modify(|s| s.assigned.clone_from(assigned))
                    .or_insert_with(|| Saved {
                        app: stream.key,
                        original: current.clone(),
                        assigned: assigned.clone(),
                    });
            } else {
                self.saved.remove(&stream.serial);
            }
        }
        failure.map_or(Ok(()), Err)
    }

    pub fn restore(&mut self) {
        let _ = self.sync(&BTreeMap::new());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        process::{Child, Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    struct Probe(Child);
    impl Drop for Probe {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn probe(key: &str, source: &str) -> Probe {
        Probe(
            Command::new("parec")
                .arg(format!("--device={source}"))
                .arg("--client-name=Test recorder")
                .arg(format!("--property=application.id={key}"))
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        )
    }

    fn connected(key: &str, source: &str) {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let names = inputs().unwrap().names;
            if pulse::recordings()
                .unwrap()
                .iter()
                .any(|s| s.key == key && names.get(&s.source).is_some_and(|n| n == source))
            {
                return;
            }
            assert!(Instant::now() < deadline, "Missing recording on {source}");
            thread::sleep(Duration::from_millis(25));
        }
    }

    fn monitor_connected(probe: &Probe) {
        let list = |kind| {
            let output = Command::new("pactl")
                .args(["-f", "json", "list", kind])
                .output()
                .unwrap();
            serde_json::from_slice::<Vec<serde_json::Value>>(&output.stdout).unwrap()
        };
        let sources = list("sources");
        let monitor = sources
            .iter()
            .find(|s| s["name"] == "MSD_Test.monitor")
            .unwrap();
        let pid = probe.0.id().to_string();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !list("source-outputs").iter().any(|s| {
            s["properties"]["application.process.id"] == pid && s["source"] == monitor["index"]
        }) {
            assert!(Instant::now() < deadline, "Missing monitor stream");
            thread::sleep(Duration::from_millis(25));
        }
    }

    #[test]
    #[ignore = "requires private PipeWire with MSD_Test and MSD_Input"]
    fn isolated_capture_routes() {
        let dir = std::env::var("PIPEWIRE_RUNTIME_DIR").unwrap();
        assert!(dir.ends_with("/target/pw-test"));
        assert_eq!(
            std::env::var("PULSE_SERVER").unwrap(),
            format!("unix:{dir}/pulse/native")
        );
        assert!(std::env::var_os("PIPEWIRE_REMOTE").is_none());
        assert_eq!(pulse::default_source().unwrap(), "MSD_Input");
        let module = Command::new("pactl")
            .args([
                "load-module",
                "module-remap-source",
                "source_name=faderq.mic.test",
                "master=MSD_Test.monitor",
            ])
            .output()
            .unwrap();
        assert!(module.status.success());
        let _recorder = probe("test.recorder", "MSD_Input");
        let _other = probe("test.other", "MSD_Input");
        let monitor = probe("test.recorder", "MSD_Test.monitor");
        monitor_connected(&monitor);
        connected("test.other", "MSD_Input");
        connected("test.recorder", "MSD_Input");
        let (sources, apps) = snapshot().unwrap();
        assert!(sources.iter().any(|(n, _)| n == "faderq.mic.test"));
        assert!(!sources.iter().any(|(n, _)| n.ends_with(".monitor")));
        assert_eq!(
            apps,
            [
                ("test.other".into(), "Test recorder".into()),
                ("test.recorder".into(), "Test recorder".into())
            ]
        );
        let mut manager = CaptureRoutes::default();
        let routes = BTreeMap::from([("test.recorder".into(), "faderq.mic.test".into())]);
        manager.sync(&routes).unwrap();
        connected("test.recorder", "faderq.mic.test");
        manager.sync(&routes).unwrap();
        connected("test.other", "MSD_Input");
        assert_eq!(manager.saved.len(), 1);
        monitor_connected(&monitor);
        manager.sync(&BTreeMap::new()).unwrap();
        connected("test.recorder", "MSD_Input");
        manager.sync(&routes).unwrap();
        connected("test.recorder", "faderq.mic.test");
        manager.restore();
        connected("test.recorder", "MSD_Input");
        assert_eq!(pulse::default_source().unwrap(), "MSD_Input");
        assert!(
            Command::new("pactl")
                .args([
                    "unload-module",
                    std::str::from_utf8(&module.stdout).unwrap().trim()
                ])
                .status()
                .unwrap()
                .success()
        );
    }
}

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

use crate::i18n::t;
use crate::{
    devices,
    midi::{Event, Key, Profile},
};
use midir::{MidiInput, MidiInputConnection, MidiInputPort};
use std::sync::mpsc::{self, Receiver};

pub struct Live {
    pub name: String,
    pub aux: Aux,
    port: MidiInputPort,
    probe: MidiInput,
    _connection: MidiInputConnection<()>,
    pub messages: Receiver<Vec<u8>>,
}

#[derive(Default)]
pub struct Aux {
    held: Vec<Key>,
    #[cfg(any(test, not(windows)))]
    knobs: std::collections::HashMap<usize, (String, f32, Option<f32>)>,
}

pub enum Action {
    Pan(usize, f32),
    Nudge(usize, f32),
    Mute(usize),
    Media(&'static str),
}

impl Aux {
    #[cfg(not(windows))]
    pub fn rearm(&mut self) {
        self.knobs.clear();
    }
    pub fn action(&mut self, layout: &devices::Layout, key: Key, event: Event) -> Option<Action> {
        if let Some(i) = layout.pans.iter().position(|k| *k == key)
            && let Event::Absolute(v, max) = event
        {
            if layout.relative {
                return Some(Action::Nudge(i, relative(event)));
            }
            let pan = if max == 127 && (63..=64).contains(&v) {
                0.
            } else {
                v as f32 * 2. / max as f32 - 1.
            };
            return Some(Action::Pan(i, pan));
        }
        let action = layout
            .mutes
            .iter()
            .position(|k| *k == key)
            .map(Action::Mute)
            .or_else(|| {
                layout
                    .transport
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, label)| Action::Media(label))
            })?;
        if matches!(event, Event::Release | Event::Absolute(0, _)) {
            self.held.retain(|k| *k != key);
            return None;
        }
        if self.held.contains(&key) {
            return None;
        }
        self.held.push(key);
        Some(action)
    }
    #[cfg(any(test, not(windows)))]
    pub fn caught(&mut self, i: usize, id: &str, current: f32, value: f32) -> bool {
        let last = self.knobs.get(&i).filter(|(k, _, _)| k == id);
        let caught = (value - current).abs() < 0.02
            || last.is_some_and(|(_, prev, sent)| {
                sent.is_some_and(|v| (v - current).abs() < 0.02)
                    || (current - prev) * (current - value) <= 0.
            });
        self.knobs
            .insert(i, (id.into(), value, caught.then_some(value)));
        caught
    }
}

pub fn relative(event: Event) -> f32 {
    match event {
        Event::Absolute(v, 127) if v < 64 => v as f32 * 0.02,
        Event::Absolute(v, 127) => -((v - 64) as f32) * 0.02,
        _ => 0.,
    }
}
pub fn stable(port: &str) -> &str {
    #[cfg(target_os = "linux")]
    if let Some((name, address)) = port.rsplit_once(' ')
        && let Some((a, b)) = address.split_once(':')
        && a.parse::<u32>().is_ok()
        && b.parse::<u32>().is_ok()
    {
        return name;
    }
    port
}
pub fn ports() -> Result<Vec<String>, String> {
    let probe = MidiInput::new("FaderQ inputs").map_err(|e| e.to_string())?;
    let mut names: Vec<_> = probe
        .ports()
        .iter()
        .filter_map(|p| probe.port_name(p).ok())
        .map(|p| stable(&p).to_owned())
        .collect();
    names.sort();
    names.dedup();
    Ok(names)
}

impl Live {
    pub fn connect(
        ctx: eframe::egui::Context,
        selected: Option<&str>,
    ) -> Result<(Self, Profile), String> {
        let probe = MidiInput::new("FaderQ discovery").map_err(|e| e.to_string())?;
        let ports: Vec<_> = probe
            .ports()
            .into_iter()
            .filter_map(|p| {
                let name = probe.port_name(&p).ok()?;
                Some((p, name))
            })
            .collect();
        let profile = if let Some(target) = selected {
            devices::profiles()
                .into_iter()
                .find(|p| devices::matches(target, p.port))
                .unwrap_or(Profile {
                    name: t("Custom MIDI", "Свой MIDI-контроллер"),
                    port: "",
                    panel: None,
                    controls: Vec::new(),
                    extra: Default::default(),
                })
        } else {
            devices::profiles()
                .into_iter()
                .find(|m| ports.iter().any(|(_, name)| devices::matches(name, m.port)))
                .ok_or(t(
                    "Waiting for supported MIDI input",
                    "Ожидание поддерживаемого MIDI-входа",
                ))?
        };
        let mut candidates = ports.into_iter().filter(|(_, name)| match selected {
            Some(s) => stable(name) == s,
            None => devices::matches(name, profile.port),
        });
        let (port, name) = candidates
            .next()
            .ok_or(t("MIDI port disconnected", "MIDI-порт отключён"))?;
        if candidates.next().is_some() {
            return Err(format!(
                "{} {}",
                t("Multiple inputs match", "Найдено несколько входов для"),
                profile.name
            ));
        }
        let (tx, messages) = mpsc::channel();
        let input = MidiInput::new("FaderQ").map_err(|e| e.to_string())?;
        let connection = input
            .connect(
                &port,
                "FaderQ monitor",
                move |_, data, _| {
                    let _ = tx.send(data.to_vec());
                    ctx.request_repaint();
                },
                (),
            )
            .map_err(|e| e.to_string())?;
        eprintln!("MIDI IN · {name}");
        Ok((
            Self {
                aux: Aux::default(),
                name,
                port,
                probe,
                _connection: connection,
                messages,
            },
            profile,
        ))
    }

    pub fn present(&self) -> bool {
        self.probe
            .port_name(&self.port)
            .is_ok_and(|name| name == self.name)
    }
}

#[cfg(all(test, not(windows)))]
#[test]
fn match_by_port_label() {
    let target = crate::zoom::profile().port;
    assert!(devices::matches("ZOOM R8:ZOOM R8 MIDI 1 36:0", target));
    assert!(!devices::matches("ZOOM R8:ZOOM R8 MIDI 10 24:0", target));
    assert!(!devices::matches("Other:Other MIDI 1 24:0", target));
}

#[test]
fn knobs_require_pickup_after_reassignment() {
    let mut a = Aux::default();
    assert!(!a.caught(0, "one", 0., -0.8));
    assert!(a.caught(0, "one", 0., 0.1));
    assert!(a.caught(0, "one", 0.1, 0.5));
    assert!(!a.caught(0, "two", 0., -0.4));
}

#[test]
fn cc_and_note_mutes_fire_once_per_press() {
    for profile in devices::profiles() {
        let mut aux = Aux::default();
        for (i, key) in profile.extra.mutes.iter().copied().enumerate() {
            let (on, off) = match key {
                Key::Cc(..) => (Event::Absolute(127, 127), Event::Absolute(0, 127)),
                _ => (Event::Press, Event::Release),
            };
            for _ in 0..2 {
                assert!(
                    matches!(aux.action(&profile.extra,key,on),Some(Action::Mute(slot)) if slot==i)
                );
                assert!(aux.action(&profile.extra, key, on).is_none());
                assert!(aux.action(&profile.extra, key, off).is_none());
            }
        }
    }
}

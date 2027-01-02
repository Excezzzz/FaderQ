use crate::i18n::t;
use crate::{
    devices,
    midi::{Event, Key, Profile},
};
use midir::{MidiInput, MidiInputConnection, MidiInputPort};
use std::sync::mpsc::{self, Receiver};

/// Accept a fader that reaches or passes its target between MIDI events.
pub fn crossed(target: f32, prev: Option<f32>, value: f32) -> bool {
    (target - value).abs() <= 0.015 || prev.is_some_and(|p| (target - p) * (target - value) <= 0.)
}

pub struct Live {
    pub name: String,
    pub aux: Aux,
    #[cfg(target_os = "linux")]
    pub feedback: Option<crate::zoom::Feedback>,
    #[cfg(target_os = "linux")]
    subscriptions: Option<alsa::Seq>,
    port: MidiInputPort,
    probe: MidiInput,
    _connection: MidiInputConnection<()>,
    pub messages: Receiver<Vec<u8>>,
}

#[derive(Default)]
pub struct Aux {
    held: Vec<Key>,
    #[cfg(not(windows))]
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
    #[cfg(not(windows))]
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
                #[cfg(target_os = "linux")]
                feedback: crate::zoom::Feedback::enabled(profile.port),
                #[cfg(target_os = "linux")]
                subscriptions: alsa::Seq::open(None, None, true).ok().inspect(|seq| {
                    let _ = seq.set_client_name(c"FaderQ connections");
                }),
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
        if !self
            .probe
            .port_name(&self.port)
            .is_ok_and(|name| name == self.name)
        {
            return false;
        }
        // A fast USB reset can reuse both the address and the label, but ALSA
        // removes subscriptions when the old port disappears.
        #[cfg(target_os = "linux")]
        if let Some(seq) = &self.subscriptions
            && let Ok(port) = self.port.id().parse::<alsa::seq::Addr>()
        {
            use alsa::seq::{PortSubscribeIter, QuerySubsType};
            let named = |addr, name| {
                seq.get_any_port_info(addr)
                    .is_ok_and(|info| info.get_name().is_ok_and(|n| n == name))
            };
            if !PortSubscribeIter::new(seq, port, QuerySubsType::READ)
                .any(|link| named(link.get_dest(), "FaderQ monitor"))
            {
                return false;
            }
            if self
                .feedback
                .as_ref()
                .is_some_and(crate::zoom::Feedback::connected)
                && !PortSubscribeIter::new(seq, port, QuerySubsType::WRITE)
                    .any(|link| named(link.get_sender(), "FaderQ feedback"))
            {
                return false;
            }
        }
        true
    }
}

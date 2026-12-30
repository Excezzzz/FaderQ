use crate::midi::{Event, Key};
use eframe::egui::{self, Ui};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Control {
    #[default]
    Fader,
    Pan,
    Encoder,
    Mute,
    Play,
    Stop,
    Next,
    Previous,
}
impl Control {
    fn label(self) -> &'static str {
        match self {
            Self::Fader => {
                if cfg!(windows) {
                    "Volume"
                } else {
                    "Volume / EQ"
                }
            }
            Self::Pan => "Balance",
            Self::Encoder => "Balance · relative",
            Self::Mute => "Mute",
            Self::Play => "Play / Pause",
            Self::Stop => "Stop",
            Self::Next => "Next",
            Self::Previous => "Previous",
        }
    }
    fn channel(self) -> bool {
        matches!(self, Self::Fader | Self::Pan | Self::Encoder | Self::Mute)
    }
    fn button(self) -> bool {
        !matches!(self, Self::Fader | Self::Pan | Self::Encoder)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Mapping {
    device: String,
    key: Key,
    control: Control,
    slot: Option<usize>,
}
#[derive(Default, Serialize, Deserialize)]
struct Config {
    port: Option<String>,
    mappings: Vec<Mapping>,
}
#[derive(Default)]
pub struct Learn {
    config: Config,
    loaded: bool,
    changed: bool,
    ports: Vec<String>,
    control: Control,
    slot: Option<usize>,
    armed: Option<Instant>,
    held: Vec<Key>,
    message: String,
    blocked: Option<(Key, Instant)>,
}
pub enum Action {
    Block,
    Volume(Option<usize>, f32),
    Pan(Option<usize>, f32),
    Nudge(Option<usize>, f32),
    Mute(Option<usize>),
    Media(&'static str),
}
fn db() -> Result<rusqlite::Connection, String> {
    #[cfg(windows)]
    let dir = std::path::PathBuf::from(
        std::env::var_os("LOCALAPPDATA").ok_or("Missing application data folder")?,
    )
    .join("FaderQ");
    #[cfg(not(windows))]
    let dir = crate::runtime::root()
        .map_err(|e| e.to_string())?
        .join("FaderQ");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let conn = rusqlite::Connection::open(dir.join("sound.db")).map_err(|e| e.to_string())?;
    conn.execute_batch("CREATE TABLE IF NOT EXISTS midi_learn(id INTEGER PRIMARY KEY CHECK(id=1), state TEXT NOT NULL)").map_err(|e|e.to_string())?;
    Ok(conn)
}
fn label(slot: Option<usize>) -> String {
    slot.map_or_else(|| "Master".into(), |i| format!("CH {}", i + 1))
}
fn key_name(key: Key) -> String {
    match key {
        Key::Bend(c) => format!("Pitch bend · Ch {}", c + 1),
        Key::Cc(c, n) => format!("CC {n} · Ch {}", c + 1),
        Key::Note(c, n) => format!("Note {n} · Ch {}", c + 1),
    }
}
impl Learn {
    fn load(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        use rusqlite::OptionalExtension;
        let result = db().and_then(|conn| {
            conn.query_row("SELECT state FROM midi_learn WHERE id=1", [], |row| {
                row.get::<_, String>(0)
            })
            .optional()
            .map_err(|e| e.to_string())
        });
        match result {
            Ok(Some(s)) => match serde_json::from_str(&s) {
                Ok(c) => self.config = c,
                Err(_) => self.message = "Could not decode MIDI mappings".into(),
            },
            Ok(None) => {}
            Err(e) => self.message = e,
        }
    }
    fn save(&mut self) {
        let result = serde_json::to_string(&self.config)
            .map_err(|e| e.to_string())
            .and_then(|s| {
                db()?
                    .execute("INSERT OR REPLACE INTO midi_learn VALUES(1,?1)", [s])
                    .map_err(|e| e.to_string())
            });
        if let Err(e) = result {
            self.message = format!("Mapping not saved · {e}");
        }
    }
    pub fn changed(&mut self) -> bool {
        self.load();
        std::mem::take(&mut self.changed)
    }
    pub fn port(&self) -> Option<&str> {
        self.config.port.as_deref()
    }
    pub fn cancel(&mut self) {
        self.armed = None;
    }
    pub fn disconnected(&mut self) {
        self.cancel();
        self.held.clear();
        self.blocked = None;
    }
    pub fn intercept(&mut self, port: &str, key: Key, event: Event) -> Option<Action> {
        let device = crate::input::stable(port);
        let release = matches!(event, Event::Release | Event::Absolute(0, _));
        if release {
            self.held.retain(|k| *k != key);
        }
        if let Some(deadline) = self.armed {
            if Instant::now() >= deadline {
                self.cancel();
                self.message = "Learn timed out".into();
                return Some(Action::Block);
            }
            if (self.control.button() && (release || matches!(key, Key::Bend(_))))
                || (!self.control.button() && !matches!(event, Event::Absolute(..)))
            {
                return Some(Action::Block);
            }
            self.cancel();
            let slot = if self.control.channel() {
                self.slot
            } else {
                None
            };
            self.config.mappings.retain(|m| {
                m.device != device
                    || (m.key != key && (m.control != self.control || m.slot != slot))
            });
            self.config.mappings.push(Mapping {
                device: device.into(),
                key,
                control: self.control,
                slot,
            });
            self.message = format!("Mapped {}", key_name(key));
            if self.control.button() {
                self.held.push(key);
            }
            self.blocked = Some((key, Instant::now()));
            self.save();
            return Some(Action::Block);
        }
        if let Some((blocked, at)) = self.blocked
            && blocked == key
        {
            if at.elapsed() < Duration::from_millis(180) && !release {
                self.blocked = Some((key, Instant::now()));
                return Some(Action::Block);
            }
            self.blocked = None;
        }
        let m = self
            .config
            .mappings
            .iter()
            .find(|m| m.device == device && m.key == key)?;
        if m.control.button() {
            if release || self.held.contains(&key) {
                return Some(Action::Block);
            }
            self.held.push(key);
        }
        let v = match event {
            Event::Absolute(v, max) => v as f32 / max as f32,
            _ => 0.,
        };
        Some(match m.control {
            Control::Fader => Action::Volume(m.slot, v),
            Control::Pan => Action::Pan(
                m.slot,
                if (v - 0.5).abs() < 0.005 {
                    0.
                } else {
                    v * 2. - 1.
                },
            ),
            Control::Encoder => Action::Nudge(m.slot, crate::input::relative(event)),
            Control::Mute => Action::Mute(m.slot),
            Control::Play => Action::Media("PLAY"),
            Control::Stop => Action::Media("STOP"),
            Control::Next => Action::Media("FF"),
            Control::Previous => Action::Media("REW"),
        })
    }
    pub fn ui(&mut self, ui: &mut Ui, count: usize, port: Option<&str>) {
        self.load();
        ui.spacing_mut().interact_size.y = 30.;
        ui.spacing_mut().item_spacing.y = 9.;
        let old = self.config.port.clone();
        let mut refresh = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("MIDI input");
            egui::ComboBox::from_id_salt("midi-source")
                .width(240.)
                .selected_text(self.port().unwrap_or("Automatic"))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.config.port, None, "Automatic");
                    for name in &self.ports {
                        ui.selectable_value(&mut self.config.port, Some(name.clone()), name);
                    }
                });
            refresh = ui.button("Refresh").clicked();
        });
        if refresh || !ui.data(|d| d.get_temp::<bool>("midi-listed".into()).unwrap_or_default()) {
            ui.data_mut(|d| d.insert_temp("midi-listed".into(), true));
            match crate::input::ports() {
                Ok(names) => self.ports = names,
                Err(e) => self.message = e,
            }
        }
        if old != self.config.port {
            self.disconnected();
            self.changed = true;
            self.save();
            return;
        }
        let Some(port) = port else {
            ui.weak("Connect a controller and enable MIDI control. Select its input here for a custom layout.");
            return;
        };
        let device = crate::input::stable(port);
        ui.weak(device);
        ui.add_space(6.);
        ui.separator();
        if self.slot.is_some_and(|i| i >= count) {
            self.slot = None;
        }
        let armed = self.armed.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!armed, |ui| {
                use Control::*;
                egui::ComboBox::from_id_salt("learn-control")
                    .selected_text(self.control.label())
                    .width(158.)
                    .show_ui(ui, |ui| {
                        for c in [Fader, Pan, Encoder, Mute, Play, Stop, Previous, Next] {
                            ui.selectable_value(&mut self.control, c, c.label());
                        }
                    });
                if self.control.channel() {
                    egui::ComboBox::from_id_salt("learn-slot")
                        .selected_text(label(self.slot))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.slot, None, "Master");
                            for i in 0..count {
                                ui.selectable_value(&mut self.slot, Some(i), label(Some(i)));
                            }
                        });
                }
            });
            if ui.button(if armed { "Cancel" } else { "Learn" }).clicked() {
                self.message.clear();
                self.armed = if armed {
                    None
                } else {
                    Some(Instant::now() + Duration::from_secs(12))
                };
            }
        });
        if let Some(end) = self.armed {
            if Instant::now() >= end {
                self.cancel();
                self.message = "Learn timed out".into();
            }
            ui.label(if self.control.button() {
                "Press a button…"
            } else {
                "Move a fader or knob…"
            });
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        } else if !self.message.is_empty() {
            ui.label(&self.message);
        } else {
            ui.weak("Learn replaces the mapping for that control and target.");
        }
        ui.add_space(8.);
        let mut remove = None;
        for (i, m) in self
            .config
            .mappings
            .iter()
            .enumerate()
            .filter(|(_, m)| m.device == device)
        {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.monospace(key_name(m.key));
                ui.label(m.control.label());
                if m.control.channel() {
                    ui.weak(label(m.slot));
                }
                if ui.small_button("Remove").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.config.mappings.remove(i);
            self.message.clear();
            self.save();
        }
    }
}

#[test]
fn learned_bindings_are_device_specific_and_ignore_repeat_presses() {
    let mut l = Learn::default();
    let key = Key::Note(0, 21);
    l.config.mappings.push(Mapping {
        device: "Controller".into(),
        key,
        control: Control::Mute,
        slot: Some(9),
    });
    l.config = serde_json::from_str(&serde_json::to_string(&l.config).unwrap()).unwrap();
    assert!(l.intercept("Other", key, Event::Press).is_none());
    for _ in 0..2 {
        assert!(matches!(
            l.intercept("Controller", key, Event::Press),
            Some(Action::Mute(Some(9)))
        ));
        assert!(matches!(
            l.intercept("Controller", key, Event::Press),
            Some(Action::Block)
        ));
        assert!(matches!(
            l.intercept("Controller", key, Event::Release),
            Some(Action::Block)
        ));
    }
}
#[test]
fn relative_balance_and_fader_values() {
    let mut l = Learn::default();
    let key = Key::Cc(3, 18);
    l.config.mappings.push(Mapping {
        device: "Test".into(),
        key,
        control: Control::Encoder,
        slot: None,
    });
    for (v, want) in [(1, 0.02), (65, -0.02)] {
        assert!(
            matches!(l.intercept("Test",key,Event::Absolute(v,127)),Some(Action::Nudge(None,x)) if x==want)
        );
    }
    l.config.mappings[0].control = Control::Fader;
    assert!(matches!(
        l.intercept("Test", key, Event::Absolute(127, 127)),
        Some(Action::Volume(None, 1.))
    ));
}

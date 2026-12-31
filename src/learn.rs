use crate::midi::{Event, Key};
use crate::{i18n::t, notices::post};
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
                    t("Volume", "Громкость")
                } else {
                    t("Volume / EQ", "Громкость / EQ")
                }
            }
            Self::Pan => t("Balance", "Баланс"),
            Self::Encoder => t("Balance · relative", "Баланс · шагами"),
            Self::Mute => t("Mute", "Выключить звук"),
            Self::Play => t("Play / Pause", "Пуск / пауза"),
            Self::Stop => t("Stop", "Стоп"),
            Self::Next => t("Next", "Следующий трек"),
            Self::Previous => t("Previous", "Предыдущий трек"),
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
    let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(t(
        "Missing application data folder",
        "Папка данных приложения не найдена",
    ))?)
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
    slot.map_or_else(
        || t("Master", "Мастер").into(),
        |i| format!("{} {}", t("CH", "Канал"), i + 1),
    )
}
fn key_name(key: Key) -> String {
    let ch = t("Ch", "Кан.");
    match key {
        Key::Bend(c) => format!(
            "{} · {ch} {}",
            t("Pitch bend", "Изменение высоты тона"),
            c + 1
        ),
        Key::Cc(c, n) => format!("CC {n} · {ch} {}", c + 1),
        Key::Note(c, n) => format!("{} {n} · {ch} {}", t("Note", "Нота"), c + 1),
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
                Err(_) => post(
                    t(
                        "Could not decode MIDI mappings",
                        "Не удалось распознать назначения MIDI",
                    ),
                    true,
                ),
            },
            Ok(None) => {}
            Err(e) => post(
                format!(
                    "{} · {e}",
                    t(
                        "Could not load MIDI mappings",
                        "Не удалось загрузить назначения MIDI"
                    )
                ),
                true,
            ),
        }
    }
    fn save(&self) -> bool {
        let result = serde_json::to_string(&self.config)
            .map_err(|e| e.to_string())
            .and_then(|s| {
                db()?
                    .execute("INSERT OR REPLACE INTO midi_learn VALUES(1,?1)", [s])
                    .map_err(|e| e.to_string())
            });
        if let Err(e) = result {
            post(
                format!(
                    "{} · {e}",
                    t("Mapping not saved", "Назначение не сохранено")
                ),
                true,
            );
            return false;
        }
        true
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
    fn expire(&mut self) -> bool {
        if self.armed.is_some_and(|end| Instant::now() >= end) {
            self.cancel();
            post(t("Learn timed out", "Время обучения истекло"), true);
            return true;
        }
        false
    }
    pub fn disconnected(&mut self) {
        self.cancel();
        self.held.clear();
        self.blocked = None;
    }
    #[cfg(target_os = "linux")]
    pub fn fader_bound(
        &self,
        port: &str,
        profile: &crate::midi::Profile,
        slot: Option<usize>,
    ) -> bool {
        let device = crate::input::stable(port);
        let mut mappings = self.config.mappings.iter().filter(|m| m.device == device);
        if mappings
            .clone()
            .any(|m| m.control == Control::Fader && m.slot == slot)
        {
            return true;
        }
        let index = match slot {
            Some(i) if Some(i) != profile.extra.master => Some(i),
            None => profile.extra.master,
            _ => None,
        };
        index
            .and_then(|i| profile.controls.get(i))
            .is_some_and(|(key, _)| !mappings.any(|m| m.key == *key))
    }
    pub fn intercept(&mut self, port: &str, key: Key, event: Event) -> Option<Action> {
        let device = crate::input::stable(port);
        let release = matches!(event, Event::Release | Event::Absolute(0, _));
        if release {
            self.held.retain(|k| *k != key);
        }
        if self.expire() {
            return Some(Action::Block);
        }
        if self.armed.is_some() {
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
            if self.control.button() {
                self.held.push(key);
            }
            self.blocked = Some((key, Instant::now()));
            if self.save() {
                post(
                    format!("{} {}", t("Mapped", "Назначено"), key_name(key)),
                    false,
                );
            }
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
            ui.label(t("MIDI input", "MIDI-вход"));
            egui::ComboBox::from_id_salt("midi-source")
                .width(240.)
                .selected_text(self.port().unwrap_or(t("Automatic", "Автоматически")))
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.config.port,
                        None,
                        t("Automatic", "Автоматически"),
                    );
                    for name in &self.ports {
                        ui.selectable_value(&mut self.config.port, Some(name.clone()), name);
                    }
                });
            refresh = ui.button(t("Refresh", "Обновить")).clicked();
        });
        if refresh || !ui.data(|d| d.get_temp::<bool>("midi-listed".into()).unwrap_or_default()) {
            ui.data_mut(|d| d.insert_temp("midi-listed".into(), true));
            match crate::input::ports() {
                Ok(names) => self.ports = names,
                Err(e) => post(
                    format!(
                        "{} · {e}",
                        t(
                            "Could not list MIDI inputs",
                            "Не удалось получить список MIDI-входов"
                        )
                    ),
                    true,
                ),
            }
        }
        if old != self.config.port {
            self.disconnected();
            self.changed = true;
            self.save();
            return;
        }
        let Some(port) = port else {
            ui.weak(t("Connect a controller and enable MIDI control. Select its input here for a custom layout.", "Подключите контроллер и включите управление по MIDI. Чтобы настроить свои назначения, выберите здесь его вход."));
            return;
        };
        let device = crate::input::stable(port);
        ui.weak(device);
        ui.add_space(6.);
        ui.separator();
        if self.slot.is_some_and(|i| i >= count) {
            self.slot = None;
        }
        self.expire();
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
                            ui.selectable_value(&mut self.slot, None, t("Master", "Мастер"));
                            for i in 0..count {
                                ui.selectable_value(&mut self.slot, Some(i), label(Some(i)));
                            }
                        });
                }
            });
            if ui
                .button(if armed {
                    t("Cancel", "Отмена")
                } else {
                    t("Learn", "Обучить")
                })
                .clicked()
            {
                self.armed = if armed {
                    None
                } else {
                    Some(Instant::now() + Duration::from_secs(12))
                };
            }
        });
        if self.armed.is_some() {
            ui.label(if self.control.button() {
                t("Press a button…", "Нажмите кнопку…")
            } else {
                t(
                    "Move a fader or knob…",
                    "Сдвиньте фейдер или поверните регулятор…",
                )
            });
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        } else {
            ui.weak(t(
                "Learn replaces the mapping for that control and target.",
                "Обучение заменит прежние назначения для этого регулятора и выбранной функции.",
            ));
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
                if ui.small_button(t("Remove", "Удалить")).clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.config.mappings.remove(i);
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
#[cfg(target_os = "linux")]
#[test]
fn midi_zone_respects_connected_device_and_remapping() {
    let mut learn = Learn::default();
    let profile = crate::zoom::profile();
    assert!(learn.fader_bound("R8", &profile, None));
    assert!(!learn.fader_bound("R8", &profile, Some(8)));
    learn.config.mappings.push(Mapping {
        device: "R8".into(),
        key: Key::Bend(1),
        control: Control::Fader,
        slot: Some(10),
    });
    assert!(learn.fader_bound("R8 24:1", &profile, Some(10)));
    assert!(!learn.fader_bound("R8", &profile, Some(1)));
    assert!(learn.fader_bound("Other", &profile, Some(1)));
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

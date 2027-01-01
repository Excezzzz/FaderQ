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
pub fn key_name(key: Key) -> String {
    let ch = t("Ch", "Кан.");
    match key {
        Key::Bend(c) => format!("Pitch bend · {ch} {}", c + 1),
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
    #[cfg(target_os = "linux")]
    pub fn buttons<'a>(&'a self, port: &'a str) -> impl Iterator<Item = Key> + 'a {
        self.config
            .mappings
            .iter()
            .filter(move |m| m.device == port && m.control.button())
            .map(|m| m.key)
    }
    #[cfg(target_os = "linux")]
    pub fn description(&self, port: &str, key: Key) -> Option<String> {
        self.config
            .mappings
            .iter()
            .find(|m| m.device == port && m.key == key)
            .map(|m| {
                if m.control.channel() {
                    format!("{} · {}", m.control.label(), label(m.slot))
                } else {
                    m.control.label().into()
                }
            })
    }
    #[cfg(target_os = "linux")]
    pub fn learning(&mut self) -> bool {
        !self.expire() && self.armed.is_some()
    }
    #[cfg(target_os = "linux")]
    pub fn has_mapping(&self, port: &str, key: Key) -> bool {
        self.config
            .mappings
            .iter()
            .any(|m| m.device == crate::input::stable(port) && m.key == key)
    }
    #[cfg(target_os = "linux")]
    pub fn unbind(&mut self, port: &str, key: Key) {
        if self.has_mapping(port, key) {
            self.config
                .mappings
                .retain(|m| m.device != crate::input::stable(port) || m.key != key);
            self.save();
        }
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
    pub fn learned_faders<'a>(
        &'a self,
        port: &'a str,
    ) -> impl Iterator<Item = (Key, Option<usize>)> + 'a {
        let device = crate::input::stable(port);
        self.config
            .mappings
            .iter()
            .filter(move |m| m.device == device && m.control == Control::Fader)
            .map(|m| (m.key, m.slot))
    }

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
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        count: usize,
        port: Option<&str>,
        profile: &crate::midi::Profile,
        s: f32,
    ) {
        self.load();
        ui.spacing_mut().interact_size.y = 32. * s;
        ui.spacing_mut().item_spacing = egui::vec2(9., 6.) * s;
        let select = |ui: &mut Ui, key, width| {
            let r = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, 32.) * s);
            crate::theme::dropdown(ui, key, r, s)
        };
        #[cfg(target_os = "linux")]
        let choose_port = port.is_none();
        #[cfg(windows)]
        let choose_port = true;
        if choose_port {
            let old = self.config.port.clone();
            let mut refresh = false;
            ui.horizontal_wrapped(|ui| {
                ui.label(t("MIDI input", "MIDI-вход"));
                select(ui, "midi-source", 300.)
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
                refresh = ui
                    .add(crate::icons::action(
                        crate::icons::Icon::Reset,
                        t("Refresh", "Обновить"),
                        s,
                    ))
                    .clicked();
            });
            if refresh || !ui.data(|d| d.get_temp::<bool>("midi-listed".into()).unwrap_or_default())
            {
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
        }
        let Some(port) = port else {
            ui.weak(t(
                "Select the MIDI input for your controller.",
                "Выбери MIDI-вход контроллера.",
            ));
            return;
        };
        let device = crate::input::stable(port);
        let pal = crate::theme::palette(ui.ctx());
        ui.label(egui::RichText::new(device).color(pal.accent));
        ui.add_space(4. * s);
        ui.separator();
        if self.slot.is_some_and(|i| i >= count) {
            self.slot = None;
        }
        self.expire();
        let armed = self.armed.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.label(t("Action", "Действие"));
            ui.add_enabled_ui(!armed, |ui| {
                use Control::*;
                select(ui, "learn-control", 196.)
                    .selected_text(self.control.label())
                    .show_ui(ui, |ui| {
                        for c in [Fader, Pan, Encoder, Mute, Play, Stop, Previous, Next] {
                            ui.selectable_value(&mut self.control, c, c.label());
                        }
                    });
                if self.control.channel() {
                    ui.label(t("Target", "Канал"));
                    select(ui, "learn-slot", 155.)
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
                .add(crate::theme::action(
                    if armed {
                        t("Cancel", "Отмена")
                    } else {
                        t("Learn", "Обучить")
                    },
                    s,
                ))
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
                "Select a row, then choose Learn to replace its mapping.",
                "Выберите строку и нажмите «Обучить», чтобы заменить назначение.",
            ));
        }
        ui.add_space(8. * s);
        let mut remove = None;
        let mut selection = None;
        let mut rows = Vec::new();
        // A learned hardware key overrides its built-in action on this device only.
        for (i, (key, _)) in profile.controls.iter().enumerate() {
            if self
                .config
                .mappings
                .iter()
                .any(|m| m.device == device && m.key == *key)
            {
                continue;
            }
            let slot = if profile.extra.master == Some(i) {
                None
            } else if cfg!(windows) && profile.extra.master.is_some_and(|master| i > master) {
                Some(i - 1)
            } else {
                Some(i)
            };
            rows.push((*key, Control::Fader, slot, None));
        }
        for (i, m) in self
            .config
            .mappings
            .iter()
            .enumerate()
            .filter(|(_, m)| m.device == device)
        {
            rows.push((m.key, m.control, m.slot, Some(i)));
        }
        if rows.is_empty() {
            return;
        }
        rows.sort_by_key(|(_, control, slot, _)| {
            (*control != Control::Fader, slot.unwrap_or(usize::MAX))
        });
        let col = |ui: &mut Ui, width: f32, text: String, ink: egui::Color32| {
            ui.allocate_ui_with_layout(
                egui::vec2(width * s, 34. * s),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(width * s);
                    ui.add_space(12. * s);
                    ui.add(
                        egui::Label::new(egui::RichText::new(text).color(ink))
                            .selectable(false)
                            .truncate(),
                    );
                },
            );
        };
        let w = ((ui.available_width() / s - 150.) / 690.).clamp(0.65, 1.);
        ui.spacing_mut().item_spacing.y = 2. * s;
        ui.spacing_mut().interact_size.y = 34. * s;
        ui.horizontal(|ui| {
            col(ui, 132. * w, t("Target", "Канал").into(), pal.muted);
            col(ui, 185. * w, t("Action", "Действие").into(), pal.muted);
            col(
                ui,
                198. * w,
                t("MIDI message", "Сообщение MIDI").into(),
                pal.muted,
            );
            col(ui, 125. * w, t("Mapping", "Назначение").into(), pal.muted);
        });
        for (key, control, slot, custom) in rows {
            ui.separator();
            ui.push_id(key_name(key), |ui| {
                let active = self.control == control && (!control.channel() || self.slot == slot);
                let height = 34.;
                let rect = egui::Rect::from_min_size(
                    ui.cursor().min,
                    egui::vec2(640. * w + 27., height) * s,
                );
                let can_select = !armed && slot.is_none_or(|i| i < count);
                let response = ui.interact(
                    rect,
                    ui.id().with("mapping"),
                    if can_select {
                        egui::Sense::click()
                    } else {
                        egui::Sense::hover()
                    },
                );
                if can_select && response.clicked() {
                    selection = Some((control, slot));
                }
                if active || response.has_focus() {
                    ui.painter().rect_stroke(
                        rect,
                        4. * s,
                        egui::Stroke::new(1_f32, pal.accent),
                        egui::StrokeKind::Inside,
                    );
                } else if response.hovered() && can_select {
                    ui.painter().rect_filled(rect, 4. * s, pal.surface);
                }
                if can_select {
                    response.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
                ui.horizontal(|ui| {
                    col(
                        ui,
                        132. * w,
                        if control.channel() {
                            label(slot)
                        } else {
                            String::from("—")
                        },
                        pal.fg,
                    );
                    col(ui, 185. * w, control.label().into(), pal.fg);
                    col(ui, 198. * w, key_name(key), pal.muted);
                    col(
                        ui,
                        125. * w,
                        if custom.is_some() {
                            t("Custom", "Вручную")
                        } else {
                            t("Built-in", "Встроено")
                        }
                        .into(),
                        if custom.is_some() {
                            pal.accent
                        } else {
                            pal.muted
                        },
                    );
                    if let Some(index) = custom
                        && ui
                            .add_enabled(
                                !armed,
                                crate::icons::action(
                                    crate::icons::Icon::Remove,
                                    t("Remove", "Удалить"),
                                    s,
                                ),
                            )
                            .clicked()
                    {
                        remove = Some(index);
                    }
                });
            });
        }
        if let Some((control, slot)) = selection {
            self.control = control;
            self.slot = slot;
        }
        if let Some(i) = remove {
            self.config.mappings.remove(i);
            self.save();
        }
    }
}

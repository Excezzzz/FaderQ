use crate::banks::{Group, Layout};
use crate::{
    i18n::t,
    input, learn,
    midi::{Event, Key},
    soundpad::Board,
    theme, zoom,
};
use eframe::egui::{self, Ui, vec2};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Source {
    R8(usize),
    Midi(String, Key),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Action {
    Mute(usize),
    Soundpad(usize),
    Master,
    PrevFaders,
    NextFaders,
    PrevSounds,
    NextSounds,
    TogglePads,
    PlayPause,
    Stop,
    Previous,
    Next,
}

impl Action {
    pub fn media(self) -> &'static str {
        match self {
            Self::PlayPause => "PLAY",
            Self::Stop => "STOP",
            Self::Previous => "REW",
            Self::Next => "FF",
            Self::Master => "MASTER",
            Self::PrevFaders => "CH -",
            Self::NextFaders => "CH +",
            Self::PrevSounds => "PAD -",
            Self::NextSounds => "PAD +",
            Self::TogglePads => "MODE",
            _ => unreachable!(),
        }
    }

    fn label(self, board: &Board) -> String {
        match self {
            Self::Master => t("Mute Master", "Мьют мастера").into(),
            Self::PrevFaders => t("Faders −", "Фейдеры −").into(),
            Self::NextFaders => t("Faders +", "Фейдеры +").into(),
            Self::PrevSounds => t("Sounds −", "Звуки −").into(),
            Self::NextSounds => t("Sounds +", "Звуки +").into(),
            Self::TogglePads => t("Switch pads", "Режим пэдов").into(),
            Self::Mute(i) => format!(
                "{} {}",
                t("Mute channel", "Мьют канала"),
                i.saturating_add(1)
            ),
            Self::Soundpad(i) if i < crate::soundpad::TOTAL => {
                format!(
                    "Soundpad {} / {:02} · {}",
                    i / 9 + 1,
                    i % 9 + 1,
                    if board.assigned(i) {
                        board.name(i)
                    } else {
                        t("Empty", "Пусто")
                    }
                )
            }
            Self::Soundpad(_) => "—".into(),
            Self::PlayPause => t("Play / Pause", "Пуск / пауза").into(),
            Self::Stop => t("Stop", "Стоп").into(),
            Self::Previous => t("Previous track", "Предыдущий трек").into(),
            Self::Next => t("Next track", "Следующий трек").into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mappings(Vec<(Source, Action)>);

impl Mappings {
    pub fn slot_button(&self, port: &str, custom: bool, slot: usize) -> Option<Key> {
        self.0.iter().find_map(|(src, action)| {
            let same = match src {
                Source::R8(_) => custom,
                Source::Midi(name, _) => name == input::stable(port),
            };
            (same && *action == Action::Soundpad(slot)).then(|| src.key())
        })
    }
    pub fn restore_default(&mut self, port: &str, custom: bool, key: Key) {
        if let Key::Note(9, n) = key
            && custom
            && let Some(i) = zoom::pad(n)
        {
            self.set(Source::R8(i), None);
        }
        self.set(Source::Midi(input::stable(port).into(), key), None);
    }
    fn get(&self, source: &Source) -> Option<Action> {
        self.0.iter().find(|(k, _)| k == source).map(|(_, a)| *a)
    }
    pub fn r8(&self, i: usize) -> Option<Action> {
        self.get(&Source::R8(i))
    }
    fn set(&mut self, source: Source, action: Option<Action>) {
        if let Some(action) = action
            && let Some((_, old)) = self.0.iter_mut().find(|(k, _)| *k == source)
        {
            *old = action;
            return;
        }
        self.0.retain(|(k, _)| *k != source);
        if let Some(action) = action {
            self.0.push((source, action));
        }
    }
}

#[derive(Default)]
pub struct Editor {
    bank: usize,
    status_bank: Option<usize>,
    selected: Option<Source>,
    until: Option<Instant>,
    held: Vec<Key>,
    scroll_to_selected: bool,
    pub open_slot: Option<usize>,
}

pub enum Route {
    Default,
    Consume,
    Run(Action),
}

impl Editor {
    pub fn cancel(&mut self) {
        self.until = None;
    }
    pub fn disconnect(&mut self) {
        self.cancel();
        self.held.clear();
        self.selected = None;
    }
    pub fn learning(&mut self) -> bool {
        if self.until.is_some_and(|end| Instant::now() >= end) {
            self.cancel();
            crate::notices::post(t("Learn timed out", "Время обучения истекло"), true);
        }
        self.until.is_some()
    }
    pub fn route(
        &mut self,
        mappings: &Mappings,
        port: &str,
        custom: bool,
        key: Key,
        event: Event,
    ) -> Route {
        if matches!(key, Key::Bend(_)) {
            return Route::Default;
        }
        let pad = match key {
            Key::Note(9, n) if custom => zoom::pad(n),
            _ => None,
        };
        let pressed = matches!(event, Event::Press | Event::Absolute(1.., _));
        if !pressed && let Some(i) = self.held.iter().position(|k| *k == key) {
            self.held.swap_remove(i);
            return Route::Consume;
        }
        let learning = self.learning();
        if !learning && mappings.0.is_empty() {
            return Route::Default;
        }
        let port = input::stable(port);
        if learning && pressed {
            self.cancel();
            if let Some(i) = pad {
                self.bank = i / 8;
            }
            self.selected = Some(
                pad.map(Source::R8)
                    .unwrap_or_else(|| Source::Midi(port.into(), key)),
            );
            self.scroll_to_selected = true;
            if matches!(key, Key::Cc(..)) && !self.held.contains(&key) {
                self.held.push(key);
            }
            return Route::Consume;
        }
        if self.held.contains(&key) {
            return Route::Consume;
        }
        let action = match pad {
            Some(i) => mappings.r8(i),
            None => mappings.0.iter().find_map(|(source, a)| match source {
                Source::Midi(name, k) if name == port && *k == key => Some(*a),
                _ => None,
            }),
        };
        let Some(action) = action else {
            return Route::Default;
        };
        // Drum pads may send a stream of hits without any Note Off.
        if !pressed {
            return Route::Consume;
        }
        if matches!(key, Key::Cc(..)) {
            self.held.push(key);
        }
        Route::Run(action)
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        bindings: &mut crate::transport::Bindings,
        board: &mut Board,
        s: f32,
        device: Device<'_>,
        inspector: &mut crate::transport::Inspector<'_>,
    ) -> Option<(Key, bool)> {
        let pal = theme::palette(ui.ctx());
        let port = input::stable(device.port);
        let learning = self.learning();
        ui.horizontal_wrapped(|ui| {
            let title = if learning {
                t("Cancel", "Отмена")
            } else {
                t("Learn button", "Определить кнопку")
            };
            let (r, _) = ui.allocate_exact_size(vec2(176., 34.) * s, egui::Sense::hover());
            if theme::button(ui, r, title, learning, s).clicked() {
                self.until = (!learning).then(|| Instant::now() + Duration::from_secs(15));
            }
            if let Some(end) = self.until {
                ui.ctx()
                    .request_repaint_after(end.saturating_duration_since(Instant::now()));
                ui.colored_label(
                    pal.accent,
                    if device.custom {
                        t(
                            "R8 · Switch to MIXER and press a button",
                            "R8 · Откройте MIXER и нажмите кнопку",
                        )
                    } else {
                        t(
                            "Press a button on your controller…",
                            "Нажмите кнопку на контроллере…",
                        )
                    },
                );
            } else {
                ui.weak(port);
            }
        });
        ui.add_space(12. * s);
        if self.scroll_to_selected
            && let Some(panel) = &device.profile.panel
            && let Some(Source::Midi(_, Key::Note(0, n))) = &self.selected
            && let Some(index) = panel
                .status
                .iter()
                .find_map(|row| row.iter().position(|v| v == n))
        {
            self.status_bank = Some(index);
        }
        let status_bank = self.status_bank.unwrap_or(2);
        let mut groups = groups(device, status_bank);
        if device.custom
            && let Some((_, row)) = groups.last_mut()
        {
            row.push((zoom::MASTER, "MASTER".into()));
        }
        let mut extra = Vec::new();
        let mut append = |src: &Source| {
            if let Source::Midi(name, k) = src
                && !(device.custom && *k == zoom::REPEAT)
                && name == port
                && !groups
                    .iter()
                    .any(|(_, row)| row.iter().any(|(key, _)| key == k))
                && !extra.iter().any(|(key, _)| key == k)
            {
                let name = match k {
                    Key::Note(_, n) => format!("N {n}"),
                    Key::Cc(_, n) => format!("CC {n}"),
                    _ => return,
                };
                extra.push((*k, name));
            }
        };
        for (src, _) in &bindings.pads.0 {
            append(src);
        }
        if device.profile.panel.is_some() {
            for (key, _) in bindings.notes() {
                append(&Source::Midi(port.to_owned(), key));
            }
        }
        for key in inspector
            .midi
            .buttons(port)
            .chain(board.buttons(port).map(|(key, _)| key))
        {
            if !matches!(key,Key::Note(9,n) if device.custom && zoom::pad(n).is_some()) {
                append(&Source::Midi(port.to_owned(), key));
            }
        }
        if let Some(src) = &self.selected {
            append(src);
        }
        if !extra.is_empty() {
            groups.push((t("Other buttons", "Другие кнопки"), extra));
        }
        if self.selected.is_none() {
            self.selected = groups
                .iter()
                .flat_map(|(_, row)| row)
                .next()
                .map(|(key, _)| Source::Midi(port.into(), *key));
        }
        let mut change = None;
        let gap = 22. * s;
        let width = ui.available_width();
        let left = (width * 0.55).min(620. * s);
        let vertical = width < 735. * s;
        let layout = if vertical {
            egui::Layout::top_down(egui::Align::Min)
        } else {
            egui::Layout::left_to_right(egui::Align::Min)
        };
        ui.with_layout(layout, |ui| {
            ui.spacing_mut().item_spacing = vec2(gap, 10. * s);
            ui.allocate_ui_with_layout(
                vec2(if vertical { width } else { left }, 0.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(if vertical { width } else { left });
                    ui.spacing_mut().item_spacing = vec2(6., 6.) * s;
                    let side = ((ui.available_width() - 42. * s) / 8.).min(66. * s);
                    for (title, row) in &groups {
                        if let Some(g) = row
                            .first()
                            .and_then(|(k, _)| Group::from_key(*k, device.profile, device.custom))
                        {
                            if group_header(ui, title, g, &mut bindings.banks, s)
                                && !row.iter().any(|(key, _)| {
                                    self.selected.as_ref().is_some_and(|src| src.key() == *key)
                                })
                            {
                                self.selected = Some(Source::Midi(port.to_owned(), row[0].0));
                            }
                        } else {
                            heading(ui, title, s);
                        }
                        if bindings.banks.tracks == Layout::Custom
                            && let Some(panel) = &device.profile.panel
                            && *title == t("Tracks", "Дорожки")
                            && let (Some(first), Some(last)) =
                                (panel.status.first(), panel.status.last())
                        {
                            ui.horizontal(|ui| {
                                ui.weak(t("Notes", "Ноты"));
                                let names: Vec<_> = first
                                    .iter()
                                    .zip(last)
                                    .map(|(a, b)| format!("{a}–{b}"))
                                    .collect();
                                let labels: Vec<_> = names.iter().map(String::as_str).collect();
                                let (r, _) = ui.allocate_exact_size(
                                    vec2(
                                        (60. * labels.len() as f32 * s).min(ui.available_width()),
                                        26. * s,
                                    ),
                                    egui::Sense::hover(),
                                );
                                let i = theme::segments(
                                    ui,
                                    r,
                                    ui.id().with("note-bank"),
                                    &labels,
                                    status_bank,
                                    s,
                                );
                                if i != status_bank {
                                    self.status_bank = Some(i);
                                    if let Some(Source::Midi(_, Key::Note(0, n))) =
                                        &mut self.selected
                                        && let Some(row) =
                                            panel.status.iter().find(|row| row[status_bank] == *n)
                                    {
                                        *n = row[i];
                                    }
                                }
                            });
                        }
                        for chunk in row.chunks(8) {
                            ui.horizontal(|ui| {
                                for (key, name) in chunk {
                                    let src = Source::Midi(port.to_owned(), *key);
                                    if tile(
                                        ui,
                                        name,
                                        bindings.pads.get(&src).filter(|_| {
                                            Group::from_key(
                                                src.key(),
                                                device.profile,
                                                device.custom,
                                            )
                                            .is_none_or(|g| {
                                                *g.layout(&mut bindings.banks) == Layout::Custom
                                            })
                                        }),
                                        self.selected.as_ref() == Some(&src),
                                        side,
                                        s,
                                    )
                                    .on_hover_text(learn::key_name(*key))
                                    .clicked()
                                    {
                                        self.selected = Some(src);
                                        self.cancel();
                                    }
                                }
                            });
                        }
                        ui.add_space(6. * s);
                    }
                    if device.custom {
                        if group_header(ui, t("Pads", "Пэды"), Group::Pads, &mut bindings.banks, s)
                            && !matches!(
                                self.selected,
                                Some(Source::R8(_) | Source::Midi(_, zoom::REPEAT))
                            )
                        {
                            self.selected = Some(Source::R8(self.bank * 8));
                        }
                        if bindings.banks.pads == Layout::Custom {
                            ui.horizontal(|ui| {
                                ui.weak(t("Bank", "Банк"));
                                let (r, _) = ui.allocate_exact_size(
                                    vec2((256. * s).min(ui.available_width()), 26. * s),
                                    egui::Sense::hover(),
                                );
                                let i = theme::segments(
                                    ui,
                                    r,
                                    ui.id().with("pad-bank"),
                                    &["1", "2", "3", "4", "5", "6", "7", "8"],
                                    self.bank,
                                    s,
                                );
                                if self.bank != i {
                                    self.bank = i;
                                    if let Some(Source::R8(n)) = &mut self.selected {
                                        *n = i * 8 + *n % 8;
                                    }
                                }
                            });
                        }
                        ui.horizontal(|ui| {
                            let side = ((ui.available_width() - 48. * s) / 9.).min(side);
                            for i in 0..9 {
                                let (src, name) = if i == 8 {
                                    (
                                        Source::Midi(port.to_owned(), zoom::REPEAT),
                                        "RPT".to_string(),
                                    )
                                } else {
                                    (Source::R8(self.bank * 8 + i), format!("{:02}", i + 1))
                                };
                                let tip = if i == 8 {
                                    "REPEAT / STOP · ".to_owned()
                                } else {
                                    String::new()
                                } + &learn::key_name(src.key());
                                if tile(
                                    ui,
                                    &name,
                                    bindings.pads.get(&src).filter(|_| {
                                        Group::from_key(src.key(), device.profile, device.custom)
                                            .is_none_or(|g| {
                                                *g.layout(&mut bindings.banks) == Layout::Custom
                                            })
                                    }),
                                    self.selected.as_ref() == Some(&src),
                                    side,
                                    s,
                                )
                                .on_hover_text(tip)
                                .clicked()
                                {
                                    self.selected = Some(src);
                                    self.cancel();
                                }
                            }
                        });
                    }
                    if groups.is_empty() && !device.custom {
                        ui.weak(t(
                            "Choose Learn button, then press a key on the controller.",
                            "Выберите «Определить кнопку» и нажмите её на контроллере.",
                        ));
                    }
                },
            );
            let Some(selected) = self.selected.clone() else {
                return;
            };
            let k = selected.key();
            let title = match selected {
                Source::Midi(_, zoom::REPEAT) if device.custom => "09  /  REPEAT · STOP".into(),
                Source::R8(i) if bindings.banks.pads != Layout::Custom => format!(
                    "{} {}  /  {} {}",
                    t("Page", "Страница"),
                    if bindings.banks.pads == Layout::Sounds {
                        board.page() + 1
                    } else {
                        bindings.banks.faders + 1
                    },
                    t("Pad", "Пэд"),
                    i % 8 + 1
                ),
                Source::R8(i) => format!(
                    "{} {}  /  {} {}",
                    t("Bank", "Банк"),
                    i / 8 + 1,
                    t("Pad", "Пэд"),
                    i % 8 + 1
                ),
                _ => groups
                    .iter()
                    .find_map(|(title, row)| {
                        row.iter()
                            .find(|(key, _)| *key == k)
                            .map(|(_, label)| format!("{title}  /  {label}"))
                    })
                    .unwrap_or_default(),
            };
            let right = if vertical { width } else { width - left - gap };
            ui.allocate_ui_with_layout(
                vec2(right, 0.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(right);
                    ui.spacing_mut().item_spacing = vec2(6., 7.) * s;
                    let line = ui.label(
                        egui::RichText::new(title)
                            .font(crate::panel::bold(ui.ctx(), 18. * s))
                            .color(pal.fg),
                    );
                    if self.scroll_to_selected {
                        line.scroll_to_me(None);
                        self.scroll_to_selected = false;
                    }
                    ui.weak(learn::key_name(k));
                    ui.add_space(6. * s);
                    ui.separator();
                    ui.add_space(6. * s);
                    let group = Group::from_key(k, device.profile, device.custom);
                    let custom =
                        group.is_none_or(|g| *g.layout(&mut bindings.banks) == Layout::Custom);
                    let current = bindings.pads.get(&selected).filter(|_| custom);
                    let preset =
                        bindings
                            .banks
                            .preset(k, device.profile, device.custom, board.page());
                    let fallback = if device.profile.panel.is_some() {
                        bindings.notes().find(|(key, _)| *key == k).map(|(_, a)| a)
                    } else {
                        None
                    };
                    let label = current.map(|a| a.label(board)).unwrap_or_else(|| {
                        if !custom && let Some(g) = group {
                            return preset.map_or_else(
                                || normal_action(device.profile, g, k, bindings.banks.faders),
                                |a| a.label(board),
                            );
                        }
                        if let Some(a) = inspector.midi.description(port, k) {
                            return a;
                        }
                        if let Some((_, i)) = board.buttons(port).find(|(key, _)| *key == k) {
                            return Action::Soundpad(i).label(board);
                        }
                        if custom
                            && let Source::R8(i) = selected
                            && let Some((name, _)) = board.feedback(i)
                        {
                            return name.to_owned();
                        }
                        if let Some(a) = preset {
                            return a.label(board);
                        }
                        if device.custom && k == zoom::MASTER {
                            return t("Mute Master", "Мьют мастера").into();
                        }
                        if let Some(i) = device.profile.extra.mutes.iter().position(|key| *key == k)
                        {
                            return Action::Mute(
                                i + bindings.banks.faders
                                    * device.profile.controls.len().saturating_sub(usize::from(
                                        device.profile.extra.master.is_some(),
                                    )),
                            )
                            .label(board);
                        }
                        if let Some((_, name)) = device
                            .profile
                            .extra
                            .transport
                            .iter()
                            .find(|(key, _)| *key == k)
                        {
                            return name.to_string();
                        }
                        if let Some(panel) = &device.profile.panel
                            && let Key::Note(0, n) = k
                            && let Some(i) = panel.status.iter().position(|row| row.contains(&n))
                        {
                            return Action::Mute(
                                i + bindings.banks.faders
                                    * device.profile.controls.len().saturating_sub(usize::from(
                                        device.profile.extra.master.is_some(),
                                    )),
                            )
                            .label(board);
                        }
                        fallback
                            .unwrap_or_else(|| t("Default", "По умолчанию"))
                            .into()
                    });
                    ui.add(
                        egui::Label::new(egui::RichText::new(label).color(pal.accent)).truncate(),
                    );
                    if !custom {
                        if let Some(g) = group {
                            let row = groups
                                .iter()
                                .find(|(_, row)| row.iter().any(|(key, _)| *key == k));
                            let keys = if g == Group::Pads {
                                (0..9)
                                    .map(|i| {
                                        if i == 8 {
                                            (zoom::REPEAT, "RPT".to_string())
                                        } else {
                                            (
                                                zoom::pad_key(self.bank * 8 + i),
                                                format!("{:02}", i + 1),
                                            )
                                        }
                                    })
                                    .collect()
                            } else {
                                row.map(|(_, r)| r.clone()).unwrap_or_default()
                            };
                            ui.add_space(5. * s);
                            for (key, name) in keys {
                                if Group::from_key(key, device.profile, device.custom) != Some(g) {
                                    continue;
                                }
                                let action = bindings.banks.preset(
                                    key,
                                    device.profile,
                                    device.custom,
                                    board.page(),
                                );
                                let text = match action {
                                    Some(Action::Soundpad(i)) => {
                                        if board.assigned(i) {
                                            board.name(i).to_owned()
                                        } else {
                                            t("Empty", "Пусто").to_string()
                                        }
                                    }
                                    Some(Action::Mute(i)) if i >= device.channels => {
                                        t("No channel", "Нет канала").to_owned()
                                    }
                                    Some(a) => a.label(board),
                                    None => {
                                        normal_action(device.profile, g, key, bindings.banks.faders)
                                            .to_owned()
                                    }
                                };
                                let (r, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 27. * s),
                                    egui::Sense::click(),
                                );
                                let color = if key == k || resp.hovered() {
                                    pal.accent
                                } else {
                                    pal.muted
                                };
                                ui.painter().text(
                                    r.left_center(),
                                    egui::Align2::LEFT_CENTER,
                                    name,
                                    egui::FontId::monospace(13. * s),
                                    color,
                                );
                                let galley = egui::WidgetText::from(text).into_galley(
                                    ui,
                                    Some(egui::TextWrapMode::Truncate),
                                    r.width() - 70. * s,
                                    egui::FontId::proportional(14. * s),
                                );
                                ui.painter().galley(
                                    r.left_center() + vec2(65. * s, -galley.size().y / 2.),
                                    galley,
                                    if key == k { pal.accent } else { pal.fg },
                                );
                                if resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    self.selected = Some(
                                        if g == Group::Pads
                                            && key != zoom::REPEAT
                                            && let Key::Note(9, n) = key
                                        {
                                            Source::R8(zoom::pad(n).unwrap())
                                        } else {
                                            Source::Midi(port.to_owned(), key)
                                        },
                                    );
                                }
                            }
                        }
                        if let Some(Action::Soundpad(i)) = preset
                            && !board.assigned(i)
                            && ui
                                .add(theme::action(
                                    t("Choose sound or effect", "Выбрать звук или эффект"),
                                    s,
                                ))
                                .clicked()
                        {
                            self.open_slot = Some(i);
                        }
                        if let Some(g) = group
                            && ui
                                .add(crate::icons::action(
                                    crate::icons::Icon::Edit,
                                    t("Customize group", "Настроить группу"),
                                    s,
                                ))
                                .clicked()
                        {
                            *g.layout(&mut bindings.banks) = Layout::Custom;
                        }
                        return;
                    }
                    let changed =
                        assignment(ui, &selected, &mut bindings.pads, board, device.channels, s);

                    if let Some(Action::Soundpad(i)) = bindings.pads.get(&selected)
                        && i < crate::soundpad::TOTAL
                        && !board.assigned(i)
                        && ui
                            .add(theme::action(
                                t("Choose sound or effect", "Выбрать звук или эффект"),
                                s,
                            ))
                            .clicked()
                    {
                        self.open_slot = Some(i);
                    }
                    if changed {
                        self.cancel();
                    }
                    let legacy =
                        device.profile.panel.is_some() && matches!(selected, Source::Midi(..));
                    let changed = if legacy {
                        inspector.command(ui, bindings, k, changed, s)
                    } else {
                        changed
                    };

                    change = Some((k, changed));
                },
            );
        });
        change
    }
}

#[derive(Clone, Copy)]
pub struct Device<'a> {
    pub profile: &'a crate::midi::Profile,
    pub port: &'a str,
    pub custom: bool,
    pub channels: usize,
}
type ButtonRow = (&'static str, Vec<(Key, String)>);
fn groups(device: Device<'_>, status_bank: usize) -> Vec<ButtonRow> {
    let p = device.profile;
    let mut groups: Vec<ButtonRow> = vec![];
    if let Some(panel) = &p.panel {
        for (index, title) in [
            (1, t("Transport", "Транспорт")),
            (0, t("Function", "Функции")),
        ] {
            let (first, keys) = panel.rows[index];
            groups.push((
                title,
                keys.iter()
                    .enumerate()
                    .map(|(i, name)| (Key::Note(0, first + i as u8), name.to_string()))
                    .collect(),
            ));
        }
        groups[1].1.extend(
            panel
                .screen
                .iter()
                .enumerate()
                .map(|(i, n)| (Key::Note(0, *n), format!("LCD {}", i + 1))),
        );
        groups.push((
            t("Tracks", "Дорожки"),
            panel
                .status
                .iter()
                .enumerate()
                .map(|(i, notes)| (Key::Note(0, notes[status_bank]), format!("{:02}", i + 1)))
                .collect(),
        ));
        groups.push((
            t("Navigation", "Навигация"),
            ["UP", "DOWN", "LEFT", "RIGHT"]
                .iter()
                .enumerate()
                .map(|(i, name)| (Key::Note(0, panel.arrows + i as u8), name.to_string()))
                .collect(),
        ));
    } else {
        if !p.extra.transport.is_empty() {
            groups.push((
                t("Transport", "Транспорт"),
                p.extra
                    .transport
                    .iter()
                    .map(|(k, n)| (*k, n.to_string()))
                    .collect(),
            ));
        }
        if !p.extra.mutes.is_empty() {
            groups.push((
                t("Mute", "Мьют"),
                p.extra
                    .mutes
                    .iter()
                    .enumerate()
                    .map(|(i, k)| (*k, format!("{:02}", i + 1)))
                    .collect(),
            ));
        }
    }
    groups
}
impl Source {
    fn key(&self) -> Key {
        match self {
            Self::R8(i) => zoom::pad_key(*i),
            Self::Midi(_, k) => *k,
        }
    }
}

fn heading(ui: &mut Ui, title: &str, s: f32) {
    let pal = theme::palette(ui.ctx());
    ui.label(egui::RichText::new(title).color(pal.muted).size(13. * s));
}

fn tile(
    ui: &mut Ui,
    name: &str,
    action: Option<Action>,
    selected: bool,
    side: f32,
    s: f32,
) -> egui::Response {
    use egui::{Align2, FontId, Stroke, StrokeKind};
    let pal = theme::palette(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(side, side), egui::Sense::click());
    let over = theme::motion(ui.ctx(), resp.id.with("over"), resp.hovered(), 0.12);
    let p = ui.painter();
    let ink = if selected { pal.accent } else { pal.fg };
    p.rect(
        r,
        6. * s,
        theme::blend(pal.surface, pal.line, over),
        Stroke::new(
            1_f32,
            if selected || resp.has_focus() {
                pal.accent
            } else {
                pal.line
            },
        ),
        StrokeKind::Inside,
    );
    let center = r.center();
    let unit = s.min(side / 54.);
    let tri = |dx: f32, dir: f32| {
        let at = center + vec2(dx, 0.) * unit;
        p.add(egui::Shape::convex_polygon(
            vec![
                at + vec2(-4. * dir, -7.) * unit,
                at + vec2(6. * dir, 0.) * unit,
                at + vec2(-4. * dir, 7.) * unit,
            ],
            ink,
            Stroke::NONE,
        ));
    };
    match name {
        "UP" | "DOWN" | "LEFT" | "RIGHT" => {
            let d = match name {
                "UP" => vec2(0., -1.),
                "DOWN" => vec2(0., 1.),
                "LEFT" => vec2(-1., 0.),
                _ => vec2(1., 0.),
            };
            let v = vec2(-d.y, d.x);
            let stroke = Stroke::new(1.5 * unit, ink);
            let tip = center + d * 7. * unit;
            p.line_segment([center - d * 7. * unit, tip], stroke);
            for sign in [-1., 1.] {
                p.line_segment([tip, center + (d + sign * v * 6.) * unit], stroke);
            }
        }
        "REW" | "FF" => {
            let d = if name == "REW" { -1. } else { 1. };
            tri(-5.5, d);
            tri(5.5, d);
        }
        "PLAY" => tri(0., 1.),
        "STOP" => {
            p.rect_filled(
                egui::Rect::from_center_size(center, vec2(13., 13.) * unit),
                2.,
                ink,
            );
        }
        "REC" => {
            p.circle_filled(center, 7. * unit, ink);
        }
        _ => {
            p.text(
                center,
                Align2::CENTER_CENTER,
                name,
                FontId::proportional(if name.len() > 3 { 12. } else { 15. } * unit),
                ink,
            );
        }
    }
    if action.is_some() {
        p.circle_filled(
            r.center_bottom() - vec2(0., 7.) * unit,
            2. * unit,
            pal.accent,
        );
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            name,
        )
    });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn assignment(
    ui: &mut Ui,
    source: &Source,
    mappings: &mut Mappings,
    board: &mut Board,
    channels: usize,
    s: f32,
) -> bool {
    let current = mappings.get(source);
    let mut action = current;
    let fallback = match source {
        Source::R8(i) => i % 8,
        Source::Midi(_, zoom::REPEAT) => 8,
        _ => 0,
    };
    let choices = [
        (
            t("Mute", "Мьют"),
            Action::Mute(fallback.min(channels.saturating_sub(1))),
        ),
        ("Soundpad", Action::Soundpad(board.page() * 9 + fallback)),
        (t("Play / pause", "Пуск / пауза"), Action::PlayPause),
        (t("Stop", "Стоп"), Action::Stop),
        (t("Previous", "Назад"), Action::Previous),
        (t("Next", "Далее"), Action::Next),
    ];
    let gap = 6. * s;
    let width = (ui.available_width() - gap) / 2.;
    ui.add_space(4. * s);
    for row in choices.chunks(2) {
        ui.horizontal(|ui| {
            for &(label, option) in row {
                let active = current
                    .is_some_and(|a| std::mem::discriminant(&a) == std::mem::discriminant(&option));
                let (r, _) = ui.allocate_exact_size(vec2(width, 36. * s), egui::Sense::hover());
                if theme::button(ui, r, label, active, s).clicked() && !active {
                    action = Some(option);
                }
            }
        });
    }
    ui.horizontal_wrapped(|ui| {
        for a in [
            Action::PrevFaders,
            Action::NextFaders,
            Action::PrevSounds,
            Action::NextSounds,
            Action::Master,
            Action::TogglePads,
        ] {
            let title = a.label(board);
            let width = ui
                .painter()
                .layout_no_wrap(
                    title.to_string(),
                    egui::FontId::proportional(14. * s),
                    theme::palette(ui.ctx()).fg,
                )
                .size()
                .x
                + 28. * s;
            let (r, _) = ui.allocate_exact_size(vec2(width, 30. * s), egui::Sense::hover());
            if theme::button(ui, r, &title, action == Some(a), s).clicked() {
                action = Some(a);
            }
        }
    });
    if let Some(a @ (Action::Mute(_) | Action::Soundpad(_))) = action {
        let mute = matches!(a, Action::Mute(_));
        ui.add_space(8. * s);
        heading(
            ui,
            if mute {
                t("Channel", "Канал")
            } else {
                t("Soundpad slot", "Слот Soundpad")
            },
            s,
        );
        if !mute {
            ui.horizontal_wrapped(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(292., 30.) * s, egui::Sense::hover());
                let pages = (1..=crate::soundpad::PAGES)
                    .map(|p| p.to_string())
                    .collect::<Vec<_>>();
                let labels = pages.iter().map(String::as_str).collect::<Vec<_>>();
                let n = theme::segments(
                    ui,
                    rect,
                    ui.id().with("choose-page"),
                    &labels,
                    board.page(),
                    s,
                );
                if n != board.page() {
                    board.set_page(n);
                }
            });
        }
        let count = if mute {
            channels
        } else {
            crate::soundpad::SLOTS
        };
        let cols = if mute { 4 } else { 3 };
        let side = ((ui.available_width() - gap * (cols - 1) as f32) / cols as f32).min(54. * s);
        let width = (ui.available_width() - gap * 2.) / 3.;
        for start in (0..count).step_by(cols) {
            ui.horizontal(|ui| {
                for i in start..(start + cols).min(count) {
                    let i = if mute { i } else { board.page() * 9 + i };
                    let target = if mute {
                        Action::Mute(i)
                    } else {
                        Action::Soundpad(i)
                    };
                    let resp = if mute {
                        tile(ui, &format!("{:02}", i + 1), None, a == target, side, s)
                    } else {
                        let (r, _) =
                            ui.allocate_exact_size(vec2(width, 47. * s), egui::Sense::hover());
                        let resp = theme::button(ui, r, "", a == target, s);
                        let pal = theme::palette(ui.ctx());
                        ui.painter().text(
                            r.center() - vec2(0., 9.) * s,
                            egui::Align2::CENTER_CENTER,
                            format!("{:02}", i % 9 + 1),
                            egui::FontId::monospace(12. * s),
                            if a == target { pal.accent } else { pal.muted },
                        );
                        let g = egui::WidgetText::from(if board.assigned(i) {
                            board.name(i)
                        } else {
                            t("Empty", "Пусто")
                        })
                        .into_galley(
                            ui,
                            Some(egui::TextWrapMode::Truncate),
                            width - 10. * s,
                            egui::FontId::proportional(13. * s),
                        );
                        ui.painter().galley(
                            r.center() + vec2(0., 9.) * s - g.size() * 0.5,
                            g,
                            pal.fg,
                        );
                        resp
                    };
                    if resp.on_hover_text(target.label(board)).clicked() {
                        if !mute {
                            board.preview_slot(i);
                        }
                        action = Some(target);
                    }
                }
            });
        }
    }
    ui.add_space(8. * s);
    let reset = ui
        .add(crate::icons::action(
            crate::icons::Icon::Reset,
            t("Restore default", "Сбросить назначение"),
            s,
        ))
        .clicked();
    if reset {
        action = None;
    }
    if action != current || reset {
        mappings.set(source.clone(), action);
    }
    reset || action != current
}

fn normal_action(profile: &crate::midi::Profile, g: Group, k: Key, page: usize) -> String {
    let (Some(panel), Key::Note(0, n)) = (&profile.panel, k) else {
        return String::new();
    };
    let (base, labels): (u8, &[&str]) = match g {
        Group::Functions => (
            panel.rows[0].0,
            &[
                t("Equalizer", "Эквалайзер"),
                t("Mixer", "Микшер"),
                t("Microphone", "Микрофон"),
                t("Effects", "Эффекты"),
                t("Settings", "Настройки"),
            ],
        ),
        Group::Navigation => (
            panel.arrows,
            &[
                t("Center pan", "Панорама по центру"),
                t("Release selection", "Снять выбор"),
                t("Previous channel", "Предыдущий канал"),
                t("Next channel", "Следующий канал"),
            ],
        ),
        Group::Transport => (
            panel.rows[1].0,
            &[
                t("Previous", "Назад"),
                t("Next", "Далее"),
                t("Stop", "Стоп"),
                t("Play / pause", "Пуск / пауза"),
                t("Unassigned", "Не назначено"),
            ],
        ),
        Group::Tracks => {
            return panel.status.iter().position(|row| row.contains(&n)).map_or(
                String::new(),
                |i| {
                    format!(
                        "{} {}",
                        t("Mute channel", "Мьют канала"),
                        page * panel.status.len() + i + 1
                    )
                },
            );
        }
        _ => return String::new(),
    };
    labels
        .get(n.wrapping_sub(base) as usize)
        .unwrap_or(&"")
        .to_string()
}

fn group_header(ui: &mut Ui, title: &str, g: Group, b: &mut crate::banks::Banks, s: f32) -> bool {
    let before = *b;
    let mode = g.layout(b);
    ui.horizontal_wrapped(|ui| {
        heading(ui, title, s);
        ui.add_space(8. * s);
        let (second, label) = if matches!(g, Group::Pads | Group::Tracks) {
            (Layout::Sounds, "Soundpad")
        } else {
            (Layout::Pages, t("Pages", "Страницы"))
        };
        let modes = [Layout::Normal, second, Layout::Custom];
        let selected = modes.iter().position(|v| v == mode).unwrap_or_default();
        let (rect, _) = ui.allocate_exact_size(vec2(300., 30.) * s, egui::Sense::hover());
        let next = theme::segments(
            ui,
            rect,
            ui.id().with(title),
            &[g.normal(), label, t("Custom", "Свои")],
            selected,
            s,
        );
        if next != selected {
            *mode = modes[next];
        }
    });
    *b != before
}

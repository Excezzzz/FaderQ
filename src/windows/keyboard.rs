use super::{App, Page};
use crate::{
    audio::Snapshot,
    controller::media_key,
    i18n::t,
    icons::{self, Icon},
    session::Preferences,
    theme,
    tray::Tray,
};
use eframe::egui::*;
use std::collections::BTreeMap;
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_SHIFT};

#[derive(Clone, Copy)]
enum Target {
    Master,
    Mic,
    Slot(usize),
}

#[derive(Clone, Copy)]
enum Operation {
    Mute,
    Volume(f32),
    Pan(f32),
    Center,
    Select,
}

#[derive(Clone, Copy)]
enum Command {
    Mixer,
    Media(&'static str),
    Mix(Target, Operation),
}

struct Entry {
    id: String,
    label: String,
    command: Command,
}

fn catalogue(count: usize) -> Vec<Entry> {
    use Operation::*;
    let mut entries = Vec::new();
    for (id, label, command) in [
        (
            "view.mix",
            t("Show mixer", "Открыть микшер"),
            Command::Mixer,
        ),
        (
            "media.play",
            t("Play / Pause", "Пуск / пауза"),
            Command::Media("PLAY"),
        ),
        ("media.stop", t("Stop", "Стоп"), Command::Media("STOP")),
        (
            "media.previous",
            t("Previous track", "Предыдущий трек"),
            Command::Media("REW"),
        ),
        (
            "media.next",
            t("Next track", "Следующий трек"),
            Command::Media("FF"),
        ),
    ] {
        entries.push(Entry {
            id: id.into(),
            label: label.into(),
            command,
        });
    }
    for target in [Target::Master, Target::Mic]
        .into_iter()
        .chain((0..count).map(Target::Slot))
    {
        let (prefix, name) = match target {
            Target::Master => ("master".into(), t("Master", "Мастер").to_owned()),
            Target::Mic => ("mic".into(), t("Microphone", "Микрофон").to_owned()),
            Target::Slot(i) => (
                format!("slot.{}", i + 1),
                format!("{} {}", t("Channel", "Канал"), i + 1),
            ),
        };
        for (suffix, label, op) in [
            ("mute", t("Toggle mute", "Вкл. / выкл. звук"), Mute),
            ("up", t("Volume +1%", "Громкость +1%"), Volume(0.01)),
            ("down", t("Volume −1%", "Громкость −1%"), Volume(-0.01)),
            ("left", t("Pan left", "Панорама влево"), Pan(-0.02)),
            ("right", t("Pan right", "Панорама вправо"), Pan(0.02)),
            ("center", t("Center pan", "Панорама по центру"), Center),
            (
                "select",
                t("Select for jog wheel", "Выбрать для колеса"),
                Select,
            ),
        ] {
            entries.push(Entry {
                id: format!("{prefix}.{suffix}"),
                label: format!("{name} · {label}"),
                command: Command::Mix(target, op),
            });
        }
    }
    entries
}

// Use Win32 virtual keys, independent of the current UI language.
fn virtual_key(key: Key) -> Option<u16> {
    Some(match key {
        Key::Space => 0x20,
        Key::PageUp => 0x21,
        Key::PageDown => 0x22,
        Key::End => 0x23,
        Key::Home => 0x24,
        Key::ArrowLeft => 0x25,
        Key::ArrowUp => 0x26,
        Key::ArrowRight => 0x27,
        Key::ArrowDown => 0x28,
        Key::Insert => 0x2d,
        Key::Delete => 0x2e,
        Key::Minus => 0xbd,
        Key::Equals => 0xbb,
        Key::Comma => 0xbc,
        Key::Period => 0xbe,
        Key::Slash => 0xbf,
        // F12 is reserved for the debugger.
        Key::F12 => return None,
        k if (Key::F1..=Key::F24).contains(&k) => 0x70 + (k as u16 - Key::F1 as u16),
        k if k.name().len() == 1 && k.name().as_bytes()[0].is_ascii_alphanumeric() => {
            k.name().as_bytes()[0].into()
        }
        _ => return None,
    })
}

fn chord(key: Key, mods: Modifiers) -> u16 {
    let mask = (u32::from(mods.ctrl) * MOD_CONTROL.0)
        | (u32::from(mods.alt) * MOD_ALT.0)
        | (u32::from(mods.shift) * MOD_SHIFT.0);
    ((mask as u16) << 8) | virtual_key(key).unwrap_or_default()
}

fn chord_name(chord: u16) -> Option<String> {
    let mods = u32::from(chord >> 8);
    let ctrl = mods & MOD_CONTROL.0 != 0;
    let alt = mods & MOD_ALT.0 != 0;
    let shift = mods & MOD_SHIFT.0 != 0;
    let key = Key::ALL
        .iter()
        .find(|&&k| virtual_key(k) == Some(chord & 255))?;
    if mods > 7 || !(ctrl || alt) || (ctrl && !alt && !shift && *key == Key::Q) {
        return None;
    }
    Some(format!(
        "{}{}{}{}",
        if ctrl { "Ctrl+" } else { "" },
        if alt { "Alt+" } else { "" },
        if shift { "Shift+" } else { "" },
        key.name()
    ))
}

#[derive(Default)]
pub(super) struct Keyboard {
    count: usize,
    entries: Vec<Entry>,
    active: BTreeMap<u16, usize>,
    capture: Option<usize>,
    manual_mods: Modifiers,
    manual_key: Option<Key>,
    search: String,
    assigned: bool,
    message: String,
}

impl Keyboard {
    pub(super) fn clear(&mut self, tray: &Tray) {
        for &chord in self.active.keys() {
            tray.unregister(chord);
        }
        self.active.clear();
    }

    pub(super) fn sync(&mut self, prefs: &Preferences, tray: &Tray) -> Option<String> {
        if self.count == prefs.app_strips {
            return None;
        }
        self.capture = None;
        self.count = prefs.app_strips;
        self.entries = catalogue(self.count);
        // Keep assignments for removed slots on disk, but release their keys.
        self.active.retain(|&chord, index| {
            if *index < self.entries.len() {
                return true;
            }
            tray.unregister(chord);
            false
        });
        let mut failure = None;
        for (index, entry) in self.entries.iter().enumerate() {
            let Some(&chord) = prefs.shortcuts.get(&entry.id) else {
                continue;
            };
            if self.active.get(&chord) == Some(&index) {
                continue;
            }
            if chord_name(chord).is_none()
                || self.active.contains_key(&chord)
                || tray.register(chord).is_err()
            {
                failure = Some(format!(
                    "{} · {}",
                    entry.label,
                    t("Shortcut unavailable", "Сочетание недоступно")
                ));
            } else {
                self.active.insert(chord, index);
            }
        }
        failure
    }

    fn assign(
        &mut self,
        index: usize,
        new: Option<u16>,
        prefs: &mut Preferences,
        tray: &Tray,
    ) -> Result<(), String> {
        let entry = &self.entries[index];
        let old = prefs.shortcuts.get(&entry.id).copied();
        if let Some(chord) = new {
            if let Some(owner) = self
                .entries
                .iter()
                .find(|e| e.id != entry.id && prefs.shortcuts.get(&e.id) == Some(&chord))
            {
                return Err(format!(
                    "{} · {}",
                    t("Already assigned", "Уже назначено"),
                    owner.label
                ));
            }
            if self.active.get(&chord) == Some(&index) {
                return Ok(());
            }
            tray.register(chord).map_err(|err| {
                format!(
                    "{} · {err}",
                    t("Shortcut unavailable", "Сочетание недоступно")
                )
            })?;
        }
        // Keep the previous registration until both registration and persistence succeed.
        let mut next = prefs.clone();
        if let Some(chord) = new {
            next.shortcuts.insert(entry.id.clone(), chord);
        } else {
            next.shortcuts.remove(&entry.id);
        }
        if let Err(err) = next.save() {
            if let Some(chord) = new {
                tray.unregister(chord);
            }
            return Err(format!(
                "{} · {err}",
                t("Could not save settings", "Не удалось сохранить настройки")
            ));
        }
        if let Some(chord) = old
            && self.active.get(&chord) == Some(&index)
        {
            tray.unregister(chord);
            self.active.remove(&chord);
        }
        if let Some(chord) = new {
            self.active.insert(chord, index);
        }
        *prefs = next;
        Ok(())
    }
}

impl App {
    pub(super) fn hotkey(&mut self, ctx: &Context, s: &Snapshot, chord: u16) {
        let Some(&index) = self.keyboard.active.get(&chord) else {
            return;
        };
        if let Some(target) = self.keyboard.capture {
            self.keyboard.message = if target == index {
                String::new()
            } else {
                format!(
                    "{} · {}",
                    t("Already assigned", "Уже назначено"),
                    self.keyboard.entries[index].label
                )
            };
            self.keyboard.capture = None;
            return;
        }
        match self.keyboard.entries[index].command {
            Command::Mixer => {
                self.page = Page::Mixer;
                self.controller.learn.cancel();
                Self::show_window(ctx);
            }
            Command::Media(label) => media_key(label),
            Command::Mix(target, op) => {
                let controller = &mut self.controller;
                let Some(ch) = (match target {
                    Target::Master => s.master.as_ref(),
                    Target::Mic => s.mic.as_ref(),
                    Target::Slot(i) => controller.channel(s, i),
                }) else {
                    return;
                };
                let (volume, pan, muted) = controller.values(ch);
                match op {
                    Operation::Mute => controller.set_mute(ch, !muted, &self.audio),
                    Operation::Volume(step) => {
                        controller.set_volume(ch, (volume + step).clamp(0., 1.), &self.audio)
                    }
                    Operation::Pan(step) => {
                        if let Some(value) = pan {
                            controller.set_pan(ch, (value + step).clamp(-1., 1.), &self.audio);
                        }
                    }
                    Operation::Center if pan.is_some() => controller.set_pan(ch, 0., &self.audio),
                    Operation::Select if pan.is_some() => controller.select(ch),
                    _ => {}
                }
            }
        }
    }
}

impl Keyboard {
    pub(super) fn cancel(&mut self) {
        self.capture = None;
    }

    pub(super) fn input(&mut self, ctx: &Context, prefs: &mut Preferences, tray: &Tray) {
        let Some(index) = self.capture else { return };
        if !ctx.input(|i| i.focused && !i.viewport().close_requested()) {
            self.cancel();
            return;
        }
        let mut press = None;
        ctx.input_mut(|input| {
            input.events.retain(|e| match e {
                Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } => {
                    if !repeat {
                        press.get_or_insert((*key, *modifiers));
                    }
                    false
                }
                Event::Text(_) | Event::Cut | Event::Copy | Event::Paste(_) => false,
                _ => true,
            })
        });
        let Some((key, m)) = press else { return };
        if key == Key::Escape {
            self.cancel();
            return;
        }
        self.bind(index, chord(key, m), prefs, tray);
    }

    fn bind(&mut self, index: usize, chord: u16, prefs: &mut Preferences, tray: &Tray) {
        self.cancel();
        self.message = if chord_name(chord).is_some() {
            self.assign(index, Some(chord), prefs, tray)
                .err()
                .unwrap_or_default()
        } else {
            t(
                "Use Ctrl or Alt with a supported key. Ctrl+Q and F12 are reserved.",
                "Нажмите Ctrl или Alt с доступной клавишей. Ctrl+Q и F12 зарезервированы.",
            )
            .into()
        };
    }

    fn toolbar(&mut self, ui: &mut Ui) {
        let pal = theme::palette(ui.ctx());
        let width = ui.available_width().min(514.);
        let (bar, _) = ui.allocate_exact_size(vec2(width, 32.), Sense::hover());
        let search = bar.with_max_x(bar.right() - 214.);
        ui.painter().rect_filled(search, 6., pal.surface);
        let c = search.left_center() + vec2(17., -1.);
        let pen = Stroke::new(1.6_f32, pal.muted);
        ui.painter().circle_stroke(c, 5.5, pen);
        ui.painter()
            .line_segment([c + Vec2::splat(4.), c + Vec2::splat(9.)], pen);
        let edit = ui.place(
            search.shrink2(vec2(32., 0.)),
            TextEdit::singleline(&mut self.search)
                .frame(false)
                .margin(0)
                .vertical_align(Align::Center)
                .desired_width(f32::INFINITY)
                .font(FontId::proportional(15.))
                .hint_text(t("Search actions", "Поиск действий")),
        );
        if ui
            .interact(
                search.with_max_x(search.left() + 32.),
                ui.id().with("lens"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::Text)
            .clicked()
        {
            edit.request_focus();
        }
        if !self.search.is_empty()
            && icons::icon_button(
                ui,
                search.with_min_x(search.right() - 32.),
                ui.id().with("clear"),
                Icon::Close,
                t("Clear search", "Очистить поиск"),
                1.,
            )
            .clicked()
        {
            self.search.clear();
            edit.request_focus();
        }
        ui.painter().rect_stroke(
            search,
            6.,
            Stroke::new(
                1_f32,
                if edit.has_focus() {
                    pal.accent
                } else {
                    pal.line
                },
            ),
            StrokeKind::Inside,
        );
        for (i, label) in [t("All", "Все"), t("Assigned", "Назначено")]
            .iter()
            .enumerate()
        {
            let rect = Rect::from_min_size(
                bar.min + vec2(width - 204. + i as f32 * 102., 0.),
                vec2(100., 32.),
            );
            let selected = self.assigned == (i == 1);
            let ink = if selected { pal.accent } else { pal.muted };
            if ui
                .place(
                    rect,
                    Button::new(RichText::new(*label).size(14.).color(ink)).frame(false),
                )
                .clicked()
            {
                self.assigned = i == 1;
            }
            if selected {
                ui.painter().rect_stroke(
                    rect,
                    6.,
                    Stroke::new(1_f32, pal.accent),
                    StrokeKind::Inside,
                );
            }
        }
    }

    pub(super) fn ui(&mut self, ui: &mut Ui, prefs: &mut Preferences, tray: &Tray) {
        let pal = theme::palette(ui.ctx());
        let help = t(
            "Press Ctrl or Alt with a key. Esc cancels. Shortcuts work in the tray. Pan requires stereo.",
            "Нажмите Ctrl или Alt с клавишей. Esc отменяет назначение. Сочетания работают и в трее. Панорама доступна для стерео.",
        );
        self.toolbar(ui);
        if !self.message.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, &self.message);
        }
        ui.add_space(4.);
        let query = self.search.trim().to_lowercase();
        let mut remove = None;
        ScrollArea::vertical().id_salt("shortcuts").show(ui, |ui| {
            for (index, entry) in self.entries.iter().enumerate() {
                let current = prefs.shortcuts.get(&entry.id).copied();
                if (self.assigned && current.is_none())
                    || (!query.is_empty() && !entry.label.to_lowercase().contains(&query))
                {
                    continue;
                }
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
                let id = ui.id().with(&entry.id);
                ui.painter()
                    .hline(row.x_range(), row.bottom(), Stroke::new(0.6_f32, pal.line));
                let inactive = current.is_some_and(|c| self.active.get(&c) != Some(&index));
                let mut keys = current.and_then(chord_name);
                let tip = if inactive {
                    keys.get_or_insert_with(|| t("Assign", "Назначить").into())
                        .insert_str(0, "! ");
                    t(
                        "Unavailable. Click to retry or reassign.",
                        "Недоступно. Нажмите, чтобы повторить или заменить.",
                    )
                } else {
                    help
                };
                let (shortcut, name) = icons::shortcut(ui, row, id, keys.as_deref(), tip, 1.);
                ui.place(
                    name,
                    Label::new(RichText::new(&entry.label).size(15.))
                        .truncate()
                        .halign(Align::Min),
                );
                if shortcut.clicked() {
                    self.message.clear();
                    self.capture = Some(index);
                    self.manual_mods = Modifiers::CTRL | Modifiers::ALT;
                    self.manual_key = None;
                }
                let action =
                    Rect::from_center_size(row.right_center() - vec2(15., 0.), Vec2::splat(30.));
                if current.is_some()
                    && icons::icon_button(
                        ui,
                        action,
                        id.with("remove"),
                        Icon::Remove,
                        t("Remove shortcut", "Снять сочетание"),
                        1.,
                    )
                    .clicked()
                {
                    remove = Some(index);
                }
            }
        });
        if let Some(index) = remove {
            self.message = self
                .assign(index, None, prefs, tray)
                .err()
                .unwrap_or_default();
        }
        if let Some(index) = self.capture {
            let response = Modal::new(Id::new("assign-key")).show(ui.ctx(), |ui| {
                ui.heading(&self.entries[index].label);
                ui.label(t(
                    "Press Ctrl or Alt with a key. Shift is optional.",
                    "Нажмите Ctrl или Alt с клавишей. Можно добавить Shift.",
                ));
                ui.separator();
                ui.label(t(
                    "Or choose the combination manually",
                    "Или выберите сочетание вручную",
                ));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.manual_mods.ctrl, "Ctrl");
                    ui.checkbox(&mut self.manual_mods.alt, "Alt");
                    ui.checkbox(&mut self.manual_mods.shift, "Shift");
                    ComboBox::from_id_salt("key")
                        .selected_text(self.manual_key.map_or(t("Key", "Клавиша"), |k| k.name()))
                        .show_ui(ui, |ui| {
                            for &key in Key::ALL {
                                if virtual_key(key).is_some() {
                                    ui.selectable_value(
                                        &mut self.manual_key,
                                        Some(key),
                                        key.name(),
                                    );
                                }
                            }
                        });
                });
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.manual_key.is_some(),
                            Button::new(t("Assign", "Назначить")),
                        )
                        .clicked()
                        && let Some(key) = self.manual_key
                    {
                        self.bind(index, chord(key, self.manual_mods), prefs, tray);
                    }
                    let (cancel, _) = ui.allocate_exact_size(Vec2::splat(30.), Sense::hover());
                    if icons::icon_button(
                        ui,
                        cancel,
                        ui.id().with("cancel"),
                        Icon::Close,
                        t("Cancel (Esc)", "Отмена (Esc)"),
                        1.,
                    )
                    .clicked()
                    {
                        self.cancel();
                    }
                });
            });
            if response.should_close() {
                self.cancel();
            }
        }
    }
}

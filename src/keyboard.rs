mod wayland;
use crate::{App, Mode, i18n::t, key_actions, theme};
use eframe::egui::*;

#[derive(Default)]
pub struct Editor {
    global: Option<bool>,
    pub open: bool,
    pub capture: Option<String>,
    search: String,
    assigned: bool,
    notice: String,
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
}
fn chord(m: Modifiers, k: Key) -> String {
    format!(
        "{}{}{}{}",
        if m.ctrl { "Ctrl+" } else { "" },
        if m.alt { "Alt+" } else { "" },
        if m.shift { "Shift+" } else { "" },
        k.name()
    )
}
fn bindable(m: Modifiers, k: Key) -> bool {
    // Letters and digits alone are reserved for typing and the Soundpad grid.
    m.ctrl || m.alt || ((Key::F1..=Key::F24).contains(&k) && m.shift)
}
mod portal;
mod x11;
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};
type Map = BTreeMap<String, String>;
#[derive(Default)]
pub struct Global {
    current: Map,
    worker: Option<thread::JoinHandle<()>>,
    stop: Arc<AtomicBool>,
    events: Option<mpsc::Receiver<Result<String, String>>>,
}
impl Drop for Global {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
fn register(
    map: Map,
    tx: mpsc::Sender<Result<String, String>>,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("WAYLAND_SOCKET").is_some()
    {
        match wayland::run(&map, tx.clone(), &stop) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(e) => {
                let _ = tx.send(Err(e.clone()));
                return Err(e);
            }
        }
        portal::run(map, tx, stop)
    } else if std::env::var_os("DISPLAY").is_some() {
        x11::run(map, tx, stop)
    } else {
        portal::run(map, tx, stop)
    }
}
impl Global {
    // All registration, compositor roundtrips and portal dialogs stay off the audio/UI loop.
    fn replace(&mut self, map: &Map) {
        self.stop.store(true, Ordering::Release);
        self.current = map.clone();
        let previous = self.worker.take();
        self.events = None;
        if map.is_empty() {
            self.worker = previous;
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.events = Some(rx);
        self.stop = Arc::new(AtomicBool::new(false));
        let stop = self.stop.clone();
        let bindings = map.clone();
        self.worker = Some(thread::spawn(move || {
            if let Some(old) = previous {
                let _ = old.join();
            }
            if stop.load(Ordering::Acquire) {
                return;
            }
            let _ = register(bindings, tx, stop);
        }));
    }
    pub fn poll(&mut self, app: &mut App) -> bool {
        let map = &app.session.prefs.shortcuts;
        if *map != self.current {
            self.replace(map);
            app.transport.keyboard.global = None;
        }
        let Some(rx) = &self.events else { return false };
        let mut show = false;
        for event in rx.try_iter().take(64) {
            match event {
                Err(e) => {
                    app.transport.keyboard.global = Some(false);
                    app.session.notices.error(format!(
                        "{} · {e}",
                        t("Global shortcuts", "Глобальные сочетания")
                    ));
                }
                Ok(id) if id.is_empty() => {
                    app.transport.keyboard.global.get_or_insert(true);
                }
                Ok(id) if self.current.contains_key(&id) => {
                    if app.mode == Mode::Bindings
                        && !app.session.unfocused
                        && app.transport.keyboard.capture.is_some()
                    {
                        app.transport.keyboard.notice = format!(
                            "{} · {}",
                            t("Already assigned", "Уже назначено"),
                            self.current[&id]
                        );
                        continue;
                    }
                    key_actions::run(app, &id);
                    show |= id.starts_with("view.");
                }
                _ => {}
            }
        }
        show
    }
}
pub fn input(ctx: &Context, app: &mut App) {
    let editor = &mut app.transport.keyboard;
    if app.mode != Mode::Bindings || app.session.settings_open || !ctx.input(|i| i.focused) {
        editor.capture = None;
    }
    if ctx.memory(|m| m.top_modal_layer().is_some())
        || Popup::is_any_open(ctx)
        || !ctx.input(|i| i.focused)
    {
        return;
    }
    let map = &mut app.session.prefs.shortcuts;
    if let Some(id) = editor.capture.clone() {
        let mut press = None;
        ctx.input_mut(|input| {
            input.events.retain(|e| match e {
                Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat: false,
                    ..
                } => {
                    press.get_or_insert((*key, *modifiers));
                    false
                }
                Event::Text(_) | Event::Paste(_) | Event::Copy | Event::Cut => false,
                _ => true,
            })
        });
        let Some((key, m)) = press else { return };
        editor.notice.clear();
        if key == Key::Escape {
            editor.capture = None;
            return;
        }
        if !bindable(m, key) {
            editor.notice = t(
                "Use Ctrl or Alt with a key",
                "Добавьте Ctrl или Alt к клавише",
            )
            .into();
            return;
        }
        let name = chord(m, key);
        if let Some((other, _)) = map.iter().find(|(k, v)| **v == name && **k != id) {
            let other = other.clone();
            let owner = key_actions::actions(app)
                .into_iter()
                .find(|a| a.0 == other)
                .map_or_else(|| other.clone(), |a| a.1);
            app.transport.keyboard.notice = format!("{name} · {owner}");
            return;
        }
        map.insert(id, name);
        editor.capture = None;
        app.save_session(true);
        return;
    }
    if ctx.wants_keyboard_input() || map.is_empty() {
        return;
    }
    let mut jobs = Vec::new();
    ctx.input_mut(|input| {
        input.events.retain(|e| {
            if let Event::Key {
                key,
                modifiers,
                pressed: true,
                repeat,
                ..
            } = e
                && bindable(*modifiers, *key)
            {
                let name = chord(*modifiers, *key);
                if let Some((id, _)) = map.iter().find(|(_, value)| **value == name) {
                    if !repeat {
                        jobs.push(id.clone())
                    }
                    return false;
                }
            }
            true
        })
    });
    for id in jobs {
        key_actions::run(app, &id)
    }
}

pub fn show(ui: &mut Ui, app: &mut App, s: f32) {
    let pal = theme::palette(ui.ctx());
    let mut actions = key_actions::actions(app);
    let editor = &mut app.transport.keyboard;
    let map = &mut app.session.prefs.shortcuts;
    ui.horizontal(|ui| {
        ui.add_sized(
            vec2(300., 32.) * s,
            TextEdit::singleline(&mut editor.search)
                .hint_text(t("Search actions", "Поиск действий")),
        );
        let (r, _) = ui.allocate_exact_size(vec2(225., 30.) * s, Sense::hover());
        editor.assigned = theme::segments(
            ui,
            r,
            ui.id().with("assigned"),
            &[t("All", "Все"), t("Assigned", "Назначено")],
            usize::from(editor.assigned),
            s,
        ) == 1;
        if !map.is_empty() {
            let (label, color) = match editor.global {
                Some(true) => (t("Active in background", "Работают в фоне"), pal.accent),
                Some(false) => (t("Check notifications", "Проверьте уведомления"), pal.muted),
                None => (t("Registering…", "Подключение…"), pal.muted),
            };
            ui.colored_label(color, label);
        }
        if !editor.notice.is_empty() {
            ui.add(
                eframe::egui::Label::new(RichText::new(&editor.notice).color(pal.accent))
                    .truncate(),
            )
            .on_hover_text(&editor.notice);
        }
    });
    ui.add_space(6. * s);
    ui.label(
        RichText::new(t(
            "Press Ctrl or Alt with a key. Esc cancels. Shortcuts stay active in the tray.",
            "Нажмите Ctrl или Alt и клавишу. Esc отменяет назначение. Сочетания работают и в трее.",
        ))
        .color(pal.muted)
        .size(13. * s),
    );
    ui.add_space(8. * s);
    let query = editor.search.trim().to_lowercase();
    actions.retain(|(id, name)| {
        (!editor.assigned || map.contains_key(id))
            && (name.to_lowercase().contains(&query)
                || id.contains(&query)
                || map
                    .get(id)
                    .is_some_and(|k| k.to_lowercase().contains(&query)))
    });
    if actions.is_empty() {
        ui.label(t("No matching actions", "Нет подходящих действий"));
        return;
    }
    let mut changed = false;
    ScrollArea::vertical()
        .id_salt(("keyboard-actions", &query, editor.assigned))
        .show_rows(ui, 42. * s, actions.len(), |ui, range| {
            for i in range {
                let (id, label) = &actions[i];
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 42. * s), Sense::hover());
                let cell = |x, w| {
                    Rect::from_center_size(row.right_center() - vec2(x * s, 0.), vec2(w, 30.) * s)
                };
                let name = Rect::from_min_max(row.min, row.right_bottom() - vec2(249. * s, 0.));
                ui.painter().with_clip_rect(name).text(
                    name.left_center(),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(15. * s),
                    pal.fg,
                );
                ui.painter()
                    .hline(row.x_range(), row.bottom(), Stroke::new(0.6_f32, pal.line));
                let armed = editor.capture.as_ref() == Some(id);
                let title = if armed {
                    t("Press keys…", "Нажмите клавиши…")
                } else {
                    map.get(id).map_or(t("Assign", "Назначить"), String::as_str)
                };
                if theme::button(ui, cell(143., 182.), title, armed, s).clicked() {
                    editor.capture = (!armed).then(|| id.clone());
                    editor.notice.clear();
                }
                if map.contains_key(id)
                    && theme::button(ui, cell(24., 38.), "×", false, s)
                        .on_hover_text(t("Remove shortcut", "Снять сочетание"))
                        .clicked()
                {
                    map.remove(id);
                    editor.capture = None;
                    editor.notice.clear();
                    changed = true
                }
            }
        });
    if changed {
        app.save_session(true)
    }
}

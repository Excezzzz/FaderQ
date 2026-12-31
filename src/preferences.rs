use crate::i18n::t;
// Settings controls share a fixed label edge and a right-aligned value edge.
use crate::{App, Source, theme};
use eframe::egui::*;

fn row(ui: &mut Ui, height: f32, s: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), height * s), Sense::hover())
        .0
}
fn caption(ui: &Ui, at: Pos2, text: &str, size: f32, color: Color32) {
    ui.painter().text(
        at,
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(size),
        color,
    );
}
pub fn section(ui: &mut Ui, s: f32, name: &str) {
    let pal = theme::palette(ui.ctx());
    ui.add_space(10. * s);
    let r = row(ui, 27., s);
    let title = ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        name,
        crate::panel::bold(ui.ctx(), 14. * s),
        pal.fg,
    );
    ui.painter().hline(
        title.right() + 12. * s..=r.right(),
        r.center().y,
        Stroke::new(1_f32, pal.line),
    );
}
pub fn toggle(ui: &mut Ui, s: f32, title: &str, detail: &str, value: &mut bool) -> bool {
    let pal = theme::palette(ui.ctx());
    let indent = 42. * s;
    let width = (ui.available_width() - indent).max(1.);
    let help = ui.painter().layout(
        detail.into(),
        FontId::proportional(13. * s),
        pal.muted,
        width,
    );
    let height = if detail.is_empty() {
        32.
    } else {
        28. + help.size().y / s
    };
    let r = row(ui, height, s);
    let resp = ui
        .interact(r, ui.id().with(title), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if resp.clicked() {
        *value = !*value;
    }
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *value, title));
    let hover = resp.hovered() || resp.has_focus();
    let t = theme::motion(ui.ctx(), resp.id.with("enabled"), *value, 0.14);
    let y = if detail.is_empty() {
        r.center().y
    } else {
        r.top() + 14. * s
    };
    let c = pos2(r.left() + 16. * s, y);
    let p = ui.painter();
    p.rect_filled(
        Rect::from_center_size(c, vec2(30., 16.) * s),
        8. * s,
        theme::blend(pal.track, pal.accent, t),
    );
    p.circle_filled(
        c + vec2(lerp(-7.0..=7.0, t), 0.) * s,
        5.8 * s,
        theme::blend(pal.fg, pal.bg, t),
    );
    caption(
        ui,
        pos2(r.left() + indent, y),
        title,
        14. * s,
        if hover { pal.accent } else { pal.fg },
    );
    if !detail.is_empty() {
        p.galley(pos2(r.left() + indent, y + 10. * s), help, pal.muted);
    }
    resp.clicked()
}
fn choice(ui: &mut Ui, s: f32, title: &str, labels: [&str; 2], value: &mut bool) {
    let pal = theme::palette(ui.ctx());
    let r = row(ui, 36., s);
    caption(ui, r.left_center(), title, 14. * s, pal.fg);
    let start = r.right_center() - vec2(222. * s, 0.);
    let at = |i: f32| start + vec2((56. + 110. * i) * s, 0.);
    let id = ui.id().with(title);
    let t = theme::motion(ui.ctx(), id.with("position"), *value, 0.15);
    let p = ui.painter();
    p.rect_filled(
        Rect::from_center_size(at(0.5), vec2(222., 30.) * s),
        6. * s,
        pal.surface,
    );
    p.rect_filled(
        Rect::from_center_size(at(t), vec2(108., 26.) * s),
        5. * s,
        theme::blend(pal.surface, pal.fg, 0.095),
    );
    for (i, name) in labels.into_iter().enumerate() {
        let c = at(i as f32);
        let hit = ui
            .interact(
                Rect::from_center_size(c, vec2(110., 36.) * s),
                id.with(i),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if hit.clicked() {
            *value = i == 1;
        }
        let active = *value == (i == 1);
        hit.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, true, active, name));
        p.text(
            c,
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(14. * s),
            if active {
                pal.accent
            } else if hit.hovered() {
                pal.fg
            } else {
                pal.muted
            },
        );
    }
}
fn motion_speed(ui: &mut Ui, s: f32, speed: &mut u16) {
    let pal = theme::palette(ui.ctx());
    let r = row(ui, 36., s);
    let id = ui.id().with("motion-speed");
    let track = Rect::from_center_size(r.right_center() - vec2(144. * s, 0.), vec2(156., 34.) * s);
    let reset = ui
        .interact(
            Rect::from_center_size(r.right_center() - vec2(26. * s, 0.), vec2(52., 32.) * s),
            id.with("reset"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    let resp = ui
        .interact(track.expand2(vec2(7. * s, 0.)), id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    let previous = *speed;
    if reset.clicked() || resp.double_clicked() {
        *speed = 125;
    } else if (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        *speed = remap_clamp(pos.x, track.x_range(), 2.0..=8.0).round() as u16 * 25;
    } else if resp.has_focus() {
        let dir = ui.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::ArrowRight) as i32
                - i.consume_key(Modifiers::NONE, Key::ArrowLeft) as i32
        });
        *speed = (*speed as i32 + 25 * dir).clamp(50, 200) as u16;
    }
    if previous != *speed {
        ui.ctx().request_repaint();
    }
    resp.widget_info(|| {
        WidgetInfo::slider(
            ui.is_enabled(),
            *speed as f64,
            t("Animation speed (%)", "Скорость (%)"),
        )
    });
    reset.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            ui.is_enabled(),
            t("Reset animation speed", "Сбросить скорость"),
        )
    });
    let p = ui.painter().clone();
    caption(
        ui,
        r.left_center(),
        t("Animation speed", "Скорость анимации"),
        15. * s,
        pal.fg,
    );
    let value = theme::glide(ui.ctx(), id, (*speed).clamp(50, 200) as f32, resp.dragged());
    let x = remap(value, 50.0..=200.0, track.x_range());
    let y = track.center().y;
    p.hline(track.x_range(), y, Stroke::new(1.6 * s, pal.track));
    p.hline(track.left()..=x, y, Stroke::new(1.6 * s, pal.accent));
    for n in 0..=6 {
        let at = pos2(lerp(track.x_range(), n as f32 / 6.), y);
        p.circle_filled(at, 2. * s, if at.x <= x { pal.accent } else { pal.track });
    }
    p.circle_filled(
        pos2(x, y),
        5. * s,
        if resp.has_focus() || resp.hovered() {
            pal.accent
        } else {
            pal.fg
        },
    );
    p.text(
        r.right_center(),
        Align2::RIGHT_CENTER,
        format!("{}%", *speed),
        FontId::monospace(14. * s),
        if reset.hovered() || reset.has_focus() {
            pal.accent
        } else {
            pal.fg
        },
    );

    // One complete pass after a change. The preview also works from the keyboard.
    let demo = row(ui, 36., s);
    let preview = ui
        .interact(demo, id.with("preview"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    preview.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            ui.is_enabled(),
            t("Preview animation", "Просмотр анимации"),
        )
    });
    let key = preview.id.with("side");
    let mut right = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    if preview.clicked() || resp.drag_stopped() || (previous != *speed && !resp.dragged()) {
        right = !right;
        ui.data_mut(|d| d.insert_temp(key, right));
    }
    let t = theme::motion(ui.ctx(), preview.id, right, 0.36);
    caption(
        ui,
        demo.left_center(),
        crate::i18n::t("Preview motion", "Проверить"),
        13. * s,
        if preview.hovered() || preview.has_focus() {
            pal.accent
        } else {
            pal.muted
        },
    );
    let rail = Rect::from_center_size(
        demo.right_center() - vec2(111. * s, 0.),
        vec2(222., 22.) * s,
    );
    p.rect_filled(rail, 5. * s, pal.surface);
    p.rect_filled(
        Rect::from_center_size(
            pos2(lerp(rail.x_range().shrink(21. * s), t), rail.center().y),
            vec2(36., 4.) * s,
        ),
        2. * s,
        pal.accent,
    );
}

pub fn general(ui: &mut Ui, app: &mut App, s: f32) {
    let pal = theme::palette(ui.ctx());
    ui.spacing_mut().item_spacing.x = 36. * s;
    ui.columns(2, |cols| {
        let ui = &mut cols[0];
        section(ui, s, t("Appearance", "Оформление"));
        let prefs = &mut app.session.prefs;
        let mut russian = crate::i18n::ru();
        choice(
            ui,
            s,
            t("Language", "Язык"),
            ["English", "Русский"],
            &mut russian,
        );
        if russian != crate::i18n::ru() {
            crate::i18n::set_ru(russian);
            ui.ctx().request_repaint();
        }
        choice(
            ui,
            s,
            t("Theme", "Тема"),
            [t("Dark", "Тёмная"), t("Light", "Светлая")],
            &mut prefs.light,
        );
        choice(
            ui,
            s,
            t("Density", "Плотность"),
            [t("Standard", "Обычный"), t("Compact", "Компактный")],
            &mut prefs.compact,
        );
        crate::color_picker::show(ui, &mut prefs.accent, s);
        section(ui, s, t("Level meters", "Индикаторы уровня"));
        choice(
            ui,
            s,
            t("Display", "Шкала"),
            [t("Segmented", "Сегменты"), t("Continuous", "Сплошная")],
            &mut prefs.continuous_meters,
        );
        toggle(
            ui,
            s,
            t("Peak hold", "Удержание пика"),
            t(
                "Hold the highest peak for 700 ms.",
                "Показывать максимальный пик 700 мс.",
            ),
            &mut prefs.peak_hold,
        );
        let preview = row(ui, 37., s);
        caption(
            ui,
            preview.left_center(),
            t("Preview", "Пример"),
            13. * s,
            pal.muted,
        );
        for (dy, level) in [(-6., -13.), (6., -21.)] {
            let rail = Rect::from_center_size(
                preview.right_center() + vec2(-111., dy) * s,
                vec2(222., 7.) * s,
            );
            crate::panel::meter_rail(ui.painter(), rail, s, level, level + 9., prefs);
        }
        section(ui, s, t("Updates", "Обновления"));
        ui.spacing_mut().item_spacing.x = 8. * s;
        ui.add_enabled_ui(!matches!(app.source, Source::Offline), |ui| {
            app.session.notices.updates(ui, s)
        });
        let ui = &mut cols[1];
        section(ui, s, t("Startup", "Запуск"));
        let live = !matches!(app.source, Source::Offline);
        ui.add_enabled_ui(live, |ui| {
            toggle(
                ui,
                s,
                t("Close to tray", "Сворачивать в трей"),
                t(
                    "Keep audio processing active when the window closes.",
                    "Обрабатывать звук при закрытом окне.",
                ),
                &mut app.session.prefs.background,
            );
            let mut start = app.session.autostart;
            if toggle(
                ui,
                s,
                t("Launch at login", "Автозапуск"),
                t(
                    "Start in the tray when you sign in.",
                    "Запускать в трее при входе в систему.",
                ),
                &mut start,
            ) && let Err(e) = app.session.autostart(start)
            {
                app.error = e.to_string();
            }
        });
        section(ui, s, t("Faders & MIDI", "Фейдеры и MIDI"));
        ui.add_enabled_ui(live && !app.session.no_midi, |ui| {
            if toggle(
                ui,
                s,
                t("MIDI control", "Управление по MIDI"),
                if app.session.no_midi {
                    t(
                        "Disabled by --no-midi for this session.",
                        "Отключено параметром --no-midi.",
                    )
                } else {
                    t(
                        "Connect automatically when a controller is available.",
                        "Автоматически подключать контроллер.",
                    )
                },
                &mut app.session.prefs.midi,
            ) {
                app.next = std::time::Instant::now();
            }
        });
        toggle(
            ui,
            s,
            t("Fine adjustment", "Точная настройка"),
            t(
                "Drag at 10% speed. Hold Shift to invert.",
                "Скорость 10 %. Shift меняет режим.",
            ),
            &mut app.session.prefs.fine,
        );
        section(ui, s, t("Motion", "Анимация"));
        toggle(
            ui,
            s,
            t("Reduce motion", "Без анимации"),
            t(
                "Skip transitions and keep meters live.",
                "Отключить переходы, оставить индикаторы.",
            ),
            &mut app.session.prefs.reduced_motion,
        );
        ui.add_enabled_ui(!app.session.prefs.reduced_motion, |ui| {
            motion_speed(ui, s, &mut app.session.prefs.motion_speed);
        });
    });
}

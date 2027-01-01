use crate::i18n::t as tr;
use crate::icons::{Icon, action, icon_button};
use crate::{App, Event, Key, Monitor, Source};
use eframe::egui::{Color32 as C, *};

fn label(p: &Painter, at: Pos2, text: impl ToString, size: f32, color: C) {
    p.text(
        at,
        Align2::CENTER_CENTER,
        text.to_string(),
        FontId::proportional(size),
        color,
    );
}
fn lit(m: &Monitor, n: u8) -> bool {
    m.held.contains(&(0, n)) || m.flashes.contains_key(&(0, n))
}

fn strip(
    p: &Painter,
    r: Rect,
    name: &str,
    value: Option<Event>,
    master: bool,
    pressed: bool,
    s: f32,
) {
    let pal = crate::theme::palette(p.ctx());
    let x = r.center().x;
    let ink = if pressed { pal.accent } else { pal.fg };
    let secondary = pal.muted;
    let bg = pal.bg;
    if master {
        p.vline(r.left(), r.y_range(), Stroke::new(1_f32, pal.line));
    }
    let header = pos2(x, r.top() + 30. * s);
    if pressed {
        p.rect_filled(
            Rect::from_center_size(header, vec2(79., 32.) * s),
            16. * s,
            ink,
        );
    }
    label(p, header, name, 15. * s, if pressed { bg } else { ink });
    let level = match value {
        Some(Event::Absolute(v, max)) => Some(v as f32 / max as f32),
        _ => None,
    };
    let top = r.top() + 77. * s;
    let bottom = r.bottom() - 88. * s;
    let track = Rect::from_min_max(pos2(x - 3. * s, top), pos2(x + 3. * s, bottom));
    if let Some(t) = level {
        crate::curve::fader(p, track, t, 0., ink, f32::from(pressed), s);
    } else {
        p.vline(x, top..=bottom, Stroke::new(3. * s, pal.line));
    }
    let text = level.map_or_else(|| "—".into(), |v| format!("{:.1}%", v * 100.));
    label(
        p,
        pos2(x, r.bottom() - 36. * s),
        text,
        23. * s,
        if level.is_some() { ink } else { secondary },
    );
}
fn key(p: &Painter, r: Rect, name: &str, active: bool, s: f32) {
    let pal = crate::theme::palette(p.ctx());
    let fg = if active { pal.bg } else { pal.fg };
    p.rect_filled(r, 9. * s, if active { pal.fg } else { pal.surface });
    let c = r.center();
    let triangle = |center: Pos2, axis: Vec2| {
        let d = axis * s;
        let t = d.rot90();
        p.add(Shape::convex_polygon(
            vec![
                center + d * 9.,
                center - d * 6. + t * 9.,
                center - d * 6. - t * 9.,
            ],
            fg,
            Stroke::NONE,
        ));
    };
    match name {
        "PLAY" => triangle(c, Vec2::RIGHT),
        "STOP" => {
            p.rect_filled(Rect::from_center_size(c, Vec2::splat(15. * s)), 2., fg);
        }
        "REC" => {
            p.circle_filled(c, 8. * s, fg);
        }
        "REW" | "FF" => {
            for k in [-1., 1.] {
                triangle(
                    c + vec2(k * 5. * s, 0.),
                    if name == "REW" {
                        Vec2::LEFT
                    } else {
                        Vec2::RIGHT
                    } * 0.75,
                );
            }
        }
        "up" | "down" | "left" | "right" => {
            let d = match name {
                "up" => Vec2::UP,
                "down" => Vec2::DOWN,
                "left" => Vec2::LEFT,
                _ => Vec2::RIGHT,
            } * s;
            p.add(Shape::line(
                vec![
                    c - d * 3. + d.rot90() * 6.,
                    c + d * 3.,
                    c - d * 3. - d.rot90() * 6.,
                ],
                Stroke::new(1.8 * s, fg),
            ));
        }
        _ => label(p, c, name, 15. * s, fg),
    }
}

fn controls(ui: &mut Ui, app: &App, s: f32) {
    let pal = crate::theme::palette(ui.ctx());
    let Some(layout) = &app.profile.panel else {
        return;
    };
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 106. * s), Sense::hover());
    let p = ui.painter();
    let step = (r.width() - 158. * s) / 11.;
    for (row, (first, names)) in layout.rows.iter().rev().enumerate() {
        for (i, name) in names.iter().enumerate() {
            let at = r.min + vec2(step * (i as f32 + 0.5), (24. + row as f32 * 58.) * s);
            key(
                p,
                Rect::from_center_size(at, vec2(step - 7. * s, 48. * s)),
                name,
                lit(&app.state, *first + i as u8),
                s,
            );
        }
    }
    let start = r.left() + step * 5. + 24. * s;
    for (i, name) in ["up", "down", "left", "right"].iter().enumerate() {
        let offset = [1, 2, 0, 3][i];
        let at = pos2(start + step * (offset as f32 + 0.5), r.top() + 24. * s);
        key(
            p,
            Rect::from_center_size(at, vec2(step - 7. * s, 48. * s)),
            name,
            lit(&app.state, layout.arrows + i as u8),
            s,
        );
    }
    for (i, n) in layout.screen.iter().enumerate() {
        let at = pos2(start + step * (2. * i as f32 + 1.), r.bottom() - 24. * s);
        key(
            p,
            Rect::from_center_size(at, vec2(step * 2. - 7. * s, 48. * s)),
            &format!("{}  /  {n}", tr("Display", "Экран")),
            lit(&app.state, *n),
            s,
        );
    }
    let x = start + 4. * step + 32. * s;
    let c = pos2(x + 48. * s, r.center().y);
    p.rect_stroke(
        Rect::from_center_size(c, vec2(88., 48.) * s),
        7. * s,
        Stroke::new(1_f32, pal.line),
        StrokeKind::Inside,
    );
    label(
        p,
        c,
        app.state.wheel.map_or("—".into(), |n| format!("{n:+}")),
        17. * s,
        pal.fg,
    );
    let caption = pos2((c.x + 50. * s + r.right()) / 2., c.y);
    label(p, caption - vec2(0., 11. * s), "JOG", 15. * s, pal.muted);
    label(
        p,
        caption + vec2(0., 12. * s),
        match app.state.last_step {
            1 => "+1",
            -1 => "−1",
            _ => "—",
        },
        19. * s,
        pal.fg,
    );
}

pub fn show(ctx: &Context, app: &mut App) {
    let pal = crate::theme::palette(ctx);
    let size = ctx.screen_rect().size();
    let expanded = app.session.prefs.expanded;
    let amount = crate::theme::motion(ctx, Id::new("sidebar-open"), expanded, 0.22);
    let width = 56. + 154. * amount;
    // Reserve enough room for the open sidebar at either endpoint.
    let s = (size.x / 1374.).min(size.y / 770.).clamp(
        0.63,
        if app.session.prefs.compact {
            1.08
        } else {
            1.55
        },
    );
    let gap = 14. * s;
    crate::keyboard::input(ctx, app);
    sidebar(ctx, app, s, width);
    CentralPanel::default()
        .frame(Frame::new().fill(pal.bg).inner_margin(Margin {
            left: (24. * s) as i8,
            right: (24. * s) as i8,
            top: (10. * s) as i8,
            bottom: (10. * s) as i8,
        }))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = vec2(10. * s, 0.);
            let page = if app.session.settings_open {
                usize::MAX
            } else {
                app.mode as usize
            };
            crate::theme::reveal(ui, Id::new("workspace-page"), page);
            if !app.session.settings_open {
                header(ui, app, s);
            }
            ui.add_space(gap);
            if app.session.settings_open {
                settings(ui, app, s);
                return;
            }
            if app.mode == crate::Mode::Bindings {
                let (custom, port) = match &app.source {
                    Source::Device(Some(live)) => (
                        live.feedback
                            .as_ref()
                            .is_some_and(crate::zoom::Feedback::custom),
                        Some(live.name.as_str()),
                    ),
                    Source::Offline => (true, None),
                    _ => (false, None),
                };
                {
                    let only_keys = matches!(app.source, Source::Device(None));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tr("Bindings", "Привязки")).size(22. * s));
                        ui.add_space(8. * s);
                        if !only_keys {
                            let selected = if app.transport.keyboard.open {
                                2
                            } else {
                                usize::from(app.transport.controls)
                            };
                            let (r, _) =
                                ui.allocate_exact_size(vec2(402., 32.) * s, Sense::hover());
                            let next = crate::theme::segments(
                                ui,
                                r,
                                Id::new("binding-tabs"),
                                &[
                                    tr("Buttons", "Кнопки"),
                                    tr("MIDI Learn", "Обучение MIDI"),
                                    tr("Keyboard", "Клавиатура"),
                                ],
                                selected,
                                s,
                            );
                            if next != selected {
                                app.transport.controls = next == 1;
                                app.transport.keyboard.open = next == 2;
                                app.transport.keyboard.capture = None;
                            }
                        }
                    });
                    ui.add_space(10. * s);
                    if only_keys || app.transport.keyboard.open {
                        crate::keyboard::show(ui, app, s);
                        return;
                    }
                    let before = app.session.prefs.bindings.clone();
                    ScrollArea::vertical()
                        .id_salt(("controller-bindings", app.transport.controls))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            if app.transport.controls {
                                ui.add_space(16. * s);
                                app.transport.midi.ui(
                                    ui,
                                    app.mix.channel_count(),
                                    port,
                                    &app.profile,
                                    s,
                                );
                                return;
                            }
                            app.transport.ui(
                                ui,
                                &mut app.session.prefs.bindings,
                                &mut app.session.soundpad,
                                s,
                                crate::pads::Device {
                                    profile: &app.profile,
                                    port: port.unwrap_or("Demo"),
                                    custom,
                                    channels: app.mix.channel_count(),
                                },
                            );
                        });
                    if let Some(i) = app.transport.pads.open_slot.take() {
                        app.session.soundpad.edit(i);
                        app.switch(crate::Mode::Soundpad);
                    }
                    if before != app.session.prefs.bindings {
                        app.save_session(true);
                    }
                }
                return;
            }
            if app.mode == crate::Mode::Soundpad {
                crate::soundpad::show(ui, app, s);
                return;
            }
            if app.mode == crate::Mode::Io {
                crate::io_panel::show(ui, app, s);
                return;
            }
            if app.mode == crate::Mode::Effects {
                crate::effects::show(ui, app, s);
                return;
            }
            if app.mode == crate::Mode::Mix {
                let (title, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 42. * s), Sense::hover());
                ui.painter().text(
                    title.min + vec2(0., 16. * s),
                    Align2::LEFT_CENTER,
                    tr("Mixer", "Микшер"),
                    FontId::proportional(22. * s),
                    pal.fg,
                );
                let sort = Rect::from_center_size(
                    title.right_center() - vec2(17., 4.) * s,
                    Vec2::splat(34. * s),
                );
                if icon_button(
                    ui,
                    sort,
                    ui.id().with("sort-mixer"),
                    Icon::Sort,
                    tr("Sort by activity", "Сортировать по активности"),
                    s,
                )
                .clicked()
                {
                    app.mix.sort_auto();
                }
                crate::console::mixer(ui, app, s);
            } else {
                crate::console::show(ui, app, s);
            }
            ui.add_space(gap);
            ui.painter().hline(
                ui.available_rect_before_wrap().x_range(),
                ui.cursor().top(),
                Stroke::new(1_f32, pal.line),
            );
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 40. * s),
                Layout::left_to_right(Align::Center),
                |ui| {
                    if app.mode == crate::Mode::Mic
                        && app.mic_output.is_some()
                        && app.session.meters.levels.is_some()
                        && !app.mic.settings.muted
                        && !app.session.preview.active()
                        && !app.session.unfocused
                    {
                        app.session.meters.calibration.show(
                            ui,
                            &mut app.mic.settings.fx,
                            s,
                            app.session.mic_channel,
                        );
                        return;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if app.mode == crate::Mode::Eq
                            && let Some(stats) = app.session.analyzer.stereo()
                        {
                            let (area, _) =
                                ui.allocate_exact_size(vec2(390., 36.) * s, Sense::hover());
                            stereo_readout(ui.painter(), area.right_center(), s, stats);
                        }
                    });
                },
            );
        });
}
fn journal(ui: &mut Ui, app: &mut App) {
    ui.spacing_mut().item_spacing.y = 12.;
    if ui
        .button(tr("Back to MIDI monitor", "К монитору MIDI"))
        .clicked()
    {
        app.journal = false;
    }
    if ui
        .button(tr(
            "Copy last 128 events",
            "Скопировать последние 128 событий",
        ))
        .clicked()
    {
        ui.ctx().copy_text(
            app.state
                .log
                .iter()
                .rev()
                .cloned()
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    ui.label(format!(
        "{}   {:?}",
        tr("Held (channel, note)", "Нажатые клавиши (канал, нота)"),
        app.state.held
    ));
    ScrollArea::both().show(ui, |ui| {
        for row in &app.state.log {
            ui.monospace(row);
        }
    });
}
pub fn bold(ctx: &Context, size: f32) -> FontId {
    let brand = FontFamily::Name("brand".into());
    FontId::new(
        size,
        if ctx.fonts(|f| f.families().contains(&brand)) {
            brand
        } else {
            FontFamily::Proportional
        },
    )
}
fn sidebar(ctx: &Context, app: &mut App, s: f32, width: f32) {
    use crate::icons::Icon;
    use crate::{
        Mode,
        theme::{blend, motion},
    };
    use eframe::egui::Key as K;
    let shortcuts = ctx.memory(|m| m.top_modal_layer().is_none()) && !Popup::is_any_open(ctx);
    let pal = crate::theme::palette(ctx);
    SidePanel::left("sidebar")
        .resizable(false)
        .exact_width(width * s)
        .frame(Frame::new().fill(pal.bg))
        .show(ctx, |ui| {
            let r = ui.max_rect();
            let p = ui.painter().clone();
            let at = |x: f32, y: f32| r.min + vec2(x, y) * s;
            let bottom = r.height() / s;
            let row = |y| Rect::from_center_size(at(width * 0.5, y), vec2(width - 16., 40.) * s);
            p.vline(r.right() - s, r.y_range(), Stroke::new(s, pal.line));
            crate::identity::mark(
                &p,
                Rect::from_center_size(at(28., 38.), vec2(30., 30.) * s),
                pal.fg,
                pal.accent,
            );
            let mut clip =
                p.with_clip_rect(Rect::from_min_max(at(49., 0.), r.max - vec2(6. * s, 0.)));
            clip.set_opacity(remap_clamp(width, 75.0..=185.0, 0.0..=1.0));
            if width > 64. {
                clip.text(
                    at(52., 29.),
                    Align2::LEFT_CENTER,
                    "FaderQ",
                    bold(ctx, 17. * s),
                    pal.fg,
                );
                clip.text(
                    at(53., 49.),
                    Align2::LEFT_CENTER,
                    "by Maltronic",
                    FontId::proportional(12. * s),
                    pal.muted,
                );
            }
            let item = |ui: &mut Ui, i: usize, y: f32| {
                ui.interact(row(y), Id::new(("navigation", i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
            };
            let expand = item(ui, 10, bottom - 131.);
            let brand = ui
                .interact(row(38.), Id::new("brand"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if expand.clicked()
                || brand.clicked()
                || (shortcuts
                    && !ctx.wants_keyboard_input()
                    && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, K::B)))
            {
                app.session.prefs.expanded ^= true;
            }
            let tabs = [
                (
                    Mode::Eq,
                    tr("Equalizer", "Эквалайзер"),
                    Icon::Equalizer,
                    K::F1,
                ),
                (Mode::Mix, tr("Mixer", "Микшер"), Icon::Mixer, K::F2),
                (Mode::Mic, tr("Microphone", "Микрофон"), Icon::Mic, K::F3),
                (
                    Mode::Effects,
                    tr("Effects", "Эффекты"),
                    Icon::Effects,
                    K::F4,
                ),
                (Mode::Soundpad, "Soundpad", Icon::Pads, K::F8),
                (
                    Mode::Io,
                    tr("Inputs / Outputs", "Входы / выходы"),
                    Icon::Routing,
                    K::F7,
                ),
                (
                    Mode::Bindings,
                    tr("Bindings", "Привязки"),
                    Icon::Bindings,
                    K::F9,
                ),
            ];
            let active = tabs
                .iter()
                .position(|v| v.0 == app.mode)
                .unwrap_or_default();
            let y = |i: f32| 99. + i * 48.;
            let t = crate::theme::transition(ctx, Id::new("selection-y"), active as f32, 0.175);
            let outline = |y| {
                p.rect_stroke(
                    row(y),
                    7. * s,
                    Stroke::new(1_f32, crate::theme::blend(pal.bg, pal.accent, 0.68)),
                    StrokeKind::Inside,
                );
            };
            if !app.session.settings_open {
                outline(y(t));
            }
            let paint = |resp: &Response, y: f32, icon: Icon, name: &str, on: bool| {
                let h = motion(ctx, resp.id.with("hover"), resp.hovered(), 0.11);
                let f = motion(ctx, resp.id.with("focus"), on, 0.14);
                if h > 0. && !on {
                    p.rect_filled(row(y), 6. * s, pal.hover.gamma_multiply(h * 0.55));
                }
                let col = blend(blend(pal.muted, pal.fg, h), pal.accent, f);
                let pressed = motion(
                    ctx,
                    resp.id.with("press"),
                    resp.is_pointer_button_down_on(),
                    0.085,
                );
                let scale = s * (1. + 0.045 * h - 0.085 * pressed);
                let center = at(28., y);
                match icon {
                    Icon::Moon | Icon::Sun | Icon::Expand | Icon::Collapse => {
                        let (first, second, forward) = match icon {
                            Icon::Moon | Icon::Sun => {
                                (Icon::Sun, Icon::Moon, matches!(icon, Icon::Moon))
                            }
                            _ => (Icon::Expand, Icon::Collapse, matches!(icon, Icon::Collapse)),
                        };
                        let t = motion(ctx, resp.id.with("swap"), forward, 0.16);
                        for (symbol, amount) in [(first, 1. - t), (second, t)] {
                            if amount > 0. {
                                crate::icons::draw(
                                    &p,
                                    center,
                                    symbol,
                                    scale * (0.78 + 0.22 * amount),
                                    col.gamma_multiply(amount),
                                );
                            }
                        }
                    }
                    _ => crate::icons::draw(&p, center, icon, scale, col),
                }
                if width > 64. {
                    clip.text(
                        at(52., y),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(14.5 * s),
                        col,
                    );
                }
            };
            for (i, (mode, name, icon, key)) in tabs.into_iter().enumerate() {
                let y = y(i as f32);
                let resp = item(ui, i, y);
                if resp.clicked()
                    || (shortcuts
                        && ctx.input(|v| v.key_pressed(key) || (i == 3 && v.key_pressed(K::F6))))
                {
                    app.switch(mode);
                }
                paint(
                    &resp,
                    y,
                    icon,
                    name,
                    !app.session.settings_open && app.mode == mode,
                );
            }
            let bell = item(ui, 13, bottom - 179.);
            app.session.notices.handle_bell(&bell, r.right());
            let title = tr("Notifications", "Уведомления");
            paint(
                &bell,
                bottom - 179.,
                Icon::Bell,
                title,
                app.session.notices.is_open(),
            );
            app.session.notices.badge(&p, at(35., bottom - 186.), s);
            if width > 205.
                && let Some(version) = app.session.notices.version()
            {
                let font = FontId::proportional(11. * s);
                let tag = clip.layout_no_wrap(version.to_string(), font, pal.accent);
                if tag.size().x <= (width - 164.) * s {
                    let c = at(width - 14., bottom - 179.) - vec2(tag.size().x * 0.5, 0.);
                    let r = Rect::from_center_size(c, tag.size() + vec2(10., 4.) * s);
                    clip.rect_filled(r, 4., pal.accent.gamma_multiply(0.13));
                    clip.galley(c - tag.size() * 0.5, tag, pal.accent);
                }
            }
            let expanded = app.session.prefs.expanded;
            paint(
                &expand,
                bottom - 131.,
                if expanded {
                    Icon::Collapse
                } else {
                    Icon::Expand
                },
                tr("Collapse", "Свернуть"),
                false,
            );
            let light = app.session.prefs.light;
            let theme = item(ui, 11, bottom - 83.);
            if theme.clicked() {
                app.session.prefs.light ^= true;
                ctx.request_repaint();
            }
            paint(
                &theme,
                bottom - 83.,
                if light { Icon::Moon } else { Icon::Sun },
                if light {
                    tr("Dark mode", "Тёмная тема")
                } else {
                    tr("Light mode", "Светлая тема")
                },
                false,
            );
            let settings = item(ui, 12, bottom - 35.);
            if settings.clicked() || (shortcuts && ctx.input(|v| v.key_pressed(K::F5))) {
                if app.session.settings_open {
                    app.session.settings_open = false;
                    app.reset_pickup();
                } else {
                    open_settings(app, 0);
                }
            }
            if app.session.settings_open {
                outline(bottom - 35.);
            }
            paint(
                &settings,
                bottom - 35.,
                Icon::Settings,
                tr("Settings", "Настройки"),
                app.session.settings_open,
            );
        });
}
pub fn meter_rail(
    p: &Painter,
    rail: Rect,
    s: f32,
    shown: f32,
    peak: f32,
    prefs: &crate::session::Preferences,
) {
    let pal = crate::theme::palette(p.ctx());
    let pos = |v: f32| lerp(rail.x_range(), ((v + 60.) / 60.).clamp(0., 1.));
    let color = |v: f32| {
        if v >= -0.1 {
            C::from_rgb(241, 86, 66)
        } else if v > -6. {
            C::from_rgb(226, 162, 63)
        } else {
            pal.accent
        }
    };
    let hold = prefs.peak_hold && peak > -60.;
    if prefs.continuous_meters {
        let strip = rail.shrink2(vec2(0., 1.5 * s));
        p.rect_filled(strip, 1. * s, pal.line);
        if shown > -60. {
            p.rect_filled(
                Rect::from_min_max(strip.min, pos2(pos(shown), strip.bottom())),
                1. * s,
                color(shown),
            );
        }
        if hold {
            p.vline(
                pos(peak),
                rail.y_range(),
                Stroke::new(1.35 * s, color(peak)),
            );
        }
    } else {
        // Use whole physical pixels so all gaps keep the same weight at fractional scaling.
        let px = p.ctx().pixels_per_point();
        let gap = (1.35 * s * px).round().max(1.);
        let pitch = (5.4 * s * px).round().max(gap + 2.);
        let cells = (rail.width() * px / pitch).floor();
        let left = ((rail.center().x * px) - (cells * pitch - gap) * 0.5).round();
        let index = |db: f32| ((db + 60.) / 60. * cells).ceil().clamp(0., cells) as usize;
        let peak_cell = index(peak);
        for k in 0..cells as usize {
            let x0 = left + k as f32 * pitch;
            let cell = Rect::from_min_max(
                pos2(x0 / px, rail.top()),
                pos2((x0 + pitch - gap) / px, rail.bottom()),
            );
            let db = -60. + 60. * (k + 1) as f32 / cells;
            let ink = if k < index(shown) || hold && peak_cell == k + 1 {
                color(db)
            } else {
                pal.line
            };
            p.rect_filled(cell, 0., ink);
        }
    }
}

pub fn stereo_readout(p: &Painter, right: Pos2, s: f32, stats: crate::spectrum::Stereo) {
    let pal = crate::theme::palette(p.ctx());
    let at = |x| right - vec2(x * s, 0.);
    let corr = stats.correlation;
    let ink = if corr.is_some_and(|v| v < -0.1) {
        C::from_rgb(225, 136, 68)
    } else {
        pal.accent
    };
    let axis = |v| lerp(at(160.).x..=at(57.).x, 0.5 + 0.5 * v);
    let y = right.y;
    p.hline(axis(-1.)..=axis(1.), y, Stroke::new(1.5 * s, pal.track));
    for v in [-1., 0., 1.] {
        p.vline(axis(v), y - 3. * s..=y + 3. * s, Stroke::new(s, pal.muted));
    }
    if let Some(v) = corr {
        p.circle_filled(pos2(axis(v), y), 3.7 * s, ink);
    }
    let rms = if stats.rms_db < -90. {
        "−∞".to_owned()
    } else {
        format!("{:.1}", stats.rms_db)
    };
    for (x, name) in [(344., "RMS"), (174., tr("Correlation", "Корреляция"))] {
        p.text(
            at(x),
            Align2::RIGHT_CENTER,
            name,
            FontId::proportional(13. * s),
            pal.muted,
        );
    }
    for (x, value) in [
        (260., format!("{rms} dBFS")),
        (0., corr.map_or_else(|| "—".into(), |v| format!("{v:+.2}"))),
    ] {
        p.text(
            at(x),
            Align2::RIGHT_CENTER,
            value,
            FontId::monospace(12.5 * s),
            pal.fg,
        );
    }
}
fn header(ui: &mut Ui, app: &mut App, s: f32) {
    let pal = crate::theme::palette(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58. * s), Sense::hover());
    let p = ui.painter().clone();
    let at = |x: f32, y: f32| r.left_center() + vec2(x, y) * s;
    let demo = matches!(app.source, Source::Offline);
    let live = matches!(app.source, Source::Device(Some(_)));
    let name = if demo {
        tr("Demo", "Демо")
    } else if live {
        app.profile.name
    } else {
        tr("No MIDI", "Нет MIDI")
    };
    p.circle_filled(
        at(6., 0.),
        4. * s,
        if live { pal.accent } else { pal.muted },
    );
    p.text(
        at(20., 0.),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(15. * s),
        pal.fg,
    );
    let mic = app.mic_view();
    let meters = &app.session.meters;
    use crate::output::MicChannel;
    let channel = if mic && app.mic_output.is_some() {
        app.session.mic_channel
    } else {
        MicChannel::Stereo
    };
    let levels = if mic {
        meters.levels.map(|mut levels| {
            if channel != MicChannel::Stereo
                && let Some(output) = &app.mic_output
            {
                // The raw Pulse meter measures both inputs, including the unused side.
                let db = (20. * output.input_peak().log10()).max(-90.);
                levels[0] = ui.data_mut(|data| {
                    let id = Id::new(("mic-input", channel as u8));
                    let (last, time) =
                        data.get_temp_mut_or_insert_with(id, || (db, std::time::Instant::now()));
                    *last = db.max(*last - 24. * time.elapsed().as_secs_f32());
                    *time = std::time::Instant::now();
                    *last
                });
            }
            levels
        })
    } else {
        app.session.analyzer.peaks()
    };
    let labels = if mic {
        let input = match channel {
            MicChannel::Stereo => tr("MIC IN", "ВХОД"),
            MicChannel::Left => tr("MIC L", "ВХОД L"),
            MicChannel::Right => tr("MIC R", "ВХОД R"),
        };
        [input, tr("POST FX", "ПОСЛЕ FX")]
    } else {
        ["L", "R"]
    };
    // Keep the paired meters on the output edge, independent of title width.
    let rail_width = (r.width() / s * 0.144).clamp(152., 236.);
    let stride = rail_width + if mic { 148. } else { 119. };
    for (i, name) in labels.into_iter().enumerate() {
        let x = r.width() / s - (1 - i) as f32 * stride - rail_width * 0.5 - 55.;
        let y = -5.;
        let level = levels.map(|v| v[i]);
        p.text(
            at(x - rail_width * 0.5 - 12., y),
            Align2::RIGHT_CENTER,
            name,
            FontId::proportional(12.5 * s),
            pal.muted,
        );
        let id = Id::new(("peak", mic, channel as u8, i));
        let db = level.unwrap_or(-90.);
        let time = ui.input(|i| i.time);
        let (shown, peak, readout) = ui.data_mut(|d| {
            let state = d.get_temp_mut_or_insert_with(id, || (db, db, time, time, db, time));
            let dt = (time - state.3).clamp(0., 0.2) as f32;
            if time - state.3 > 0.5 || level.is_none() {
                *state = (db, db, time, time, db, time);
            }
            state.3 = time;
            state.0 += (db - state.0) * (1. - (-dt * if db > state.0 { 34. } else { 10. }).exp());
            if db >= state.1 {
                state.1 = db;
                state.2 = time;
            } else if time - state.2 > 0.7 {
                state.1 = (state.1 - 20. * dt).max(db);
            }
            if time - state.5 >= 0.12 || db >= -0.1 {
                state.4 = db;
                state.5 = time;
            }
            (state.0, state.1, state.4)
        });
        let value = match level.map(|_| readout) {
            Some(v) if v <= -90. => "−∞".into(),
            Some(v) => format!("{v:.1}"),
            None if mic && meters.failed() => tr("Error", "Ошибка").into(),
            None => tr("Off", "Выкл.").into(),
        };

        let rail = Rect::from_center_size(at(x, y), vec2(rail_width, 8.) * s);
        meter_rail(&p, rail, s, shown, peak, &app.session.prefs);
        let pos = |v: f32| lerp(rail.x_range(), ((v + 60.) / 60.).clamp(0., 1.));
        for v in [-60., -36., -24., -12., 0.] {
            p.text(
                pos2(pos(v), rail.bottom() + 11. * s),
                Align2::CENTER_CENTER,
                format!("{v:.0}"),
                FontId::monospace(10. * s),
                pal.muted,
            );
        }
        p.text(
            at(x + rail_width * 0.5 + 55., y),
            Align2::RIGHT_CENTER,
            value,
            FontId::monospace(13. * s),
            pal.fg,
        );
    }
    p.hline(r.x_range(), r.bottom() + 4. * s, Stroke::new(s, pal.line));
    if app.session.profiles.is_empty() {
        return;
    }
    p.vline(
        at(133., 0.).x,
        r.y_range().shrink(14. * s),
        Stroke::new(s, pal.line),
    );
    let rect = Rect::from_center_size(at(308., 0.), vec2(172., 34.) * s);
    ui.painter().text(
        rect.left_center() - vec2(12. * s, 0.),
        Align2::RIGHT_CENTER,
        tr("Profile", "Профиль"),
        FontId::proportional(14. * s),
        pal.muted,
    );
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));

    let mut selected = app.session.active.clone();
    crate::theme::dropdown(&mut child, "profiles", rect, s)
        .selected_text(RichText::new(&selected).size(15. * s))
        .show_ui(&mut child, |ui| {
            for name in &app.session.profiles {
                ui.selectable_value(&mut selected, name.clone(), name);
            }
        });
    if selected != app.session.active
        && let Err(e) = app.switch_profile(&selected)
    {
        app.error = e;
    }
    let manage = Rect::from_center_size(at(420., 0.), Vec2::splat(34. * s));
    if icon_button(
        ui,
        manage,
        ui.id().with("manage-profiles"),
        Icon::Settings,
        tr("Manage profiles", "Управление профилями"),
        s,
    )
    .clicked()
    {
        open_settings(app, 2);
        app.session.draft.clear();
    }
}

pub fn open_settings(app: &mut App, tab: usize) {
    app.session.preview.stop();
    app.reset_pickup();
    app.session.settings_open = true;
    app.session.settings_tab = tab;
}
pub(crate) fn field(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    edit: TextEdit<'_>,
    hint: &str,
    s: f32,
) -> Response {
    let pal = crate::theme::palette(ui.ctx());
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.shrink_clip_rect(rect);
    child.add(
        edit.id(id)
            .frame(false)
            .clip_text(true)
            .desired_width(f32::INFINITY)
            .min_size(rect.size())
            .margin(Margin::symmetric((12. * s).round() as i8, 0))
            .vertical_align(Align::Center)
            .font(FontId::proportional(15. * s))
            .text_color(pal.fg)
            .hint_text(RichText::new(hint).color(pal.muted)),
    )
}

pub(crate) fn text_field(
    ui: &mut Ui,
    width: f32,
    id: Id,
    edit: TextEdit<'_>,
    hint: &str,
    s: f32,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(
        vec2(width.min(ui.available_width()), 36. * s),
        Sense::hover(),
    );
    ui.painter()
        .rect_filled(rect, 6. * s, crate::theme::palette(ui.ctx()).surface);
    let response = field(ui, rect, id, edit, hint, s);
    field_border(ui, rect, &response, s);
    response
}

fn field_border(ui: &Ui, rect: Rect, response: &Response, s: f32) {
    let pal = crate::theme::palette(ui.ctx());
    let stroke = if response.has_focus() {
        Stroke::new((1.5 * s).max(1.), pal.accent)
    } else {
        Stroke::new(
            1_f32,
            if response.hovered() {
                pal.muted
            } else {
                pal.line
            },
        )
    };
    ui.painter()
        .rect_stroke(rect, 6. * s, stroke, StrokeKind::Inside);
}

pub(crate) fn search_field(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    query: &mut String,
    hint: &str,
    s: f32,
) -> Response {
    let pal = crate::theme::palette(ui.ctx());
    let p = ui.painter().clone();
    p.rect_filled(rect, 6. * s, pal.surface);
    let c = rect.left_center() + vec2(17., -1.) * s;
    let pen = Stroke::new(1.6 * s, pal.muted);
    p.circle_stroke(c, 5.5 * s, pen);
    p.line_segment([c + Vec2::splat(4. * s), c + Vec2::splat(9. * s)], pen);
    let mut inner = rect;
    inner.min.x += 21. * s;
    inner.max.x -= 32. * s;
    let mut response = field(
        ui,
        inner,
        id,
        TextEdit::singleline(query).char_limit(96),
        hint,
        s,
    );
    let lens = Rect::from_min_max(rect.min, inner.left_bottom());
    if ui
        .interact(lens, id.with("lens"), Sense::click())
        .on_hover_cursor(CursorIcon::Text)
        .clicked()
    {
        response.request_focus();
    }
    if !query.is_empty() {
        let clear = Rect::from_min_max(inner.right_top(), rect.max);
        let hit = ui
            .interact(clear, id.with("clear"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        hit.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                true,
                tr("Clear search", "Очистить поиск"),
            )
        });
        let ink = if hit.hovered() || hit.has_focus() {
            pal.accent
        } else {
            pal.muted
        };
        for dy in [-5., 5.] {
            let d = vec2(5., dy) * s;
            p.line_segment(
                [clear.center() - d, clear.center() + d],
                Stroke::new(1.6 * s, ink),
            );
        }
        if hit.clicked() {
            query.clear();
            response.mark_changed();
            response.request_focus();
        }
    }
    field_border(ui, rect, &response, s);
    response
}

const TABS: [(&str, &str); 5] = [
    ("General", "Общие"),
    ("Audio", "Звук"),
    ("Profiles", "Профили"),
    ("Diagnostics", "Диагностика"),
    ("MIDI input", "MIDI-вход"),
];

fn settings_match(query: &str) -> Option<usize> {
    let query = query.trim().to_lowercase().replace('ё', "е");
    if query.is_empty() {
        return None;
    }
    let keywords = [
        "general density close to tray плотность сворачивать language english russian updates check github notifications язык русский английский обновления проверить уведомления appearance accent color colour rgb theme dark light layout standard compact level meters display segmented continuous peak hold startup run in background launch at login tray midi control fine adjustment reduce motion animation speed preview общие внешний вид оформление акцентный цвет акцента тема темная светлая интерфейс стандартный компактный индикаторы уровня шкала сегменты непрерывная удержание пиков запуск автозапуск входе систему удержание пика без анимации фоновый режим трей управление по midi точная настройка анимация скорость движения просмотр",
        "audio playback output processing default eq input restore source channels microphone mic device routing источник mono stereo left right звук аудио воспроизведение выход обработка звука на выходе по умолчанию эквалайзер вход восстанавливать восстановление микрофон устройство маршрутизация моно стерео левый правый каналы",
        "profiles saved create new duplicate rename delete load профили сохраненные создать новый копия копию переименовать удалить загрузить локальные данные",
        "diagnostics midi monitor event log journal controller диагностика монитор журнал событий контроллер",
        "midi learn controller mapping fader knob encoder pan обучение midi контроллер назначения фейдер энкодер панорама",
    ];
    TABS.iter()
        .position(|(en, ru)| {
            en.to_lowercase().starts_with(&query) || ru.to_lowercase().starts_with(&query)
        })
        .or_else(|| {
            keywords
                .iter()
                .position(|terms| query.split_whitespace().all(|word| terms.contains(word)))
        })
}

fn settings_search(ui: &mut Ui, bar: Rect, app: &mut App, s: f32) {
    use eframe::egui::Key as K;
    let id = Id::new("settings-search");
    let mut query = ui
        .data_mut(|d| d.remove_temp::<String>(id))
        .unwrap_or_default();
    if ui.memory(|m| m.top_modal_layer().is_none())
        && !Popup::is_any_open(ui.ctx())
        && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, K::F))
    {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let width = (bar.width() - 280. * s).min(310. * s);
    let rect = Rect::from_center_size(
        bar.right_center() - vec2(width / 2., 0.),
        vec2(width, 36. * s),
    );
    let response = search_field(
        ui,
        rect,
        id,
        &mut query,
        tr("Search settings", "Поиск по настройкам"),
        s,
    );
    let target =
        Rect::from_center_size(rect.left_center() - vec2(102., 0.) * s, vec2(180., 34.) * s);
    if let Some(tab) = settings_match(&query) {
        if crate::console::button(ui, target, tr(TABS[tab].0, TABS[tab].1), false, s).clicked()
            || (response.lost_focus() && ui.input(|i| i.key_pressed(K::Enter)))
        {
            open_settings(app, tab);
            app.journal = false;
            query.clear();
            response.surrender_focus();
        }
    } else if !query.trim().is_empty() {
        label(
            ui.painter(),
            target.center(),
            tr("No results", "Ничего не найдено"),
            14. * s,
            crate::theme::palette(ui.ctx()).muted,
        );
    }
    ui.data_mut(|d| d.insert_temp(id, query));
}

fn profiles(ui: &mut Ui, app: &mut App, s: f32) {
    if app.session.profiles.is_empty() {
        ui.weak(tr(
            "Profiles are unavailable in demo mode.",
            "В деморежиме профили недоступны.",
        ));
        return;
    }
    crate::preferences::section(ui, s, tr("Saved profiles", "Сохранённые профили"));
    let id = Id::new("profile-filter");
    let mut query = ui
        .data_mut(|d| d.remove_temp::<String>(id))
        .unwrap_or_default();
    let mut list = ScrollArea::vertical()
        .id_salt("saved-profiles")
        .max_height(268. * s)
        .auto_shrink([false, true]);
    if app.session.profiles.len() > 3 || !query.is_empty() {
        let (r, _) = ui.allocate_exact_size(
            vec2(ui.available_width().min(380. * s), 36. * s),
            Sense::hover(),
        );
        if search_field(
            ui,
            r,
            id,
            &mut query,
            tr("Filter profiles", "Поиск по профилям"),
            s,
        )
        .changed()
        {
            list = list.vertical_scroll_offset(0.);
        }
    }
    let filter = query.trim().to_lowercase();
    ui.data_mut(|d| d.insert_temp(id, query));
    let names: Vec<_> = app
        .session
        .profiles
        .iter()
        .filter(|name| filter.is_empty() || name.to_lowercase().contains(&filter))
        .cloned()
        .collect();
    if names.is_empty() {
        ui.weak(tr("No matching profiles", "Профили не найдены"));
    } else {
        list.show_rows(ui, 44. * s, names.len(), |ui, range| {
            for name in &names[range] {
                profile_row(ui, app, name, s);
            }
        });
    }
    profile_editor(ui, app, s);
}

fn profile_row(ui: &mut Ui, app: &mut App, name: &str, s: f32) {
    let pal = crate::theme::palette(ui.ctx());
    let active = name == app.session.active;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44. * s), Sense::hover());
    let hit = Rect::from_min_max(r.min, r.max - vec2(46. * s, 0.));
    let resp = ui
        .interact(hit, Id::new(("profile-row", name)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if active || resp.hovered() {
        ui.painter().rect_filled(r, 4. * s, pal.surface);
    }
    ui.painter().circle_stroke(
        r.left_center() + vec2(16. * s, 0.),
        5. * s,
        Stroke::new(s, if active { pal.accent } else { pal.muted }),
    );
    if active {
        ui.painter()
            .circle_filled(r.left_center() + vec2(16. * s, 0.), 2.5 * s, pal.accent);
    }
    let text_rect = Rect::from_min_max(r.min + vec2(34. * s, 0.), hit.max - vec2(106. * s, 0.));
    ui.painter().with_clip_rect(text_rect).text(
        text_rect.left_center(),
        Align2::LEFT_CENTER,
        name,
        FontId::proportional(14. * s),
        pal.fg,
    );
    if active {
        ui.painter().text(
            r.right_center() - vec2(14. * s, 0.),
            Align2::RIGHT_CENTER,
            tr("Active", "Активный"),
            FontId::proportional(14. * s),
            pal.accent,
        );
    } else {
        let delete =
            Rect::from_center_size(r.right_center() - vec2(20. * s, 0.), Vec2::splat(32. * s));
        if icon_button(
            ui,
            delete,
            ui.id().with(("delete-profile", name)),
            Icon::Remove,
            tr("Delete profile", "Удалить профиль"),
            s,
        )
        .clicked()
        {
            app.session.notices.confirm(
                format!("{} «{name}»?", tr("Delete profile", "Удалить профиль")),
                crate::notices::Action::Delete(name.into()),
            );
        }
        ui.painter().text(
            hit.right_center() - vec2(14. * s, 0.),
            Align2::RIGHT_CENTER,
            tr("Load", "Загрузить"),
            FontId::proportional(14. * s),
            pal.muted,
        );
    }
    if resp.clicked() && !active {
        if let Err(e) = app.switch_profile(name) {
            app.error = e;
        }
        app.session.draft.clear();
    }
}

fn profile_editor(ui: &mut Ui, app: &mut App, s: f32) {
    let pal = crate::theme::palette(ui.ctx());
    ui.add_space(6. * s);
    crate::preferences::section(ui, s, tr("Create or rename", "Создание и переименование"));
    ui.label(
        RichText::new(
            tr("New starts flat. Duplicate copies the active profile. Changes save automatically.", "В новом профиле все полосы эквалайзера настроены на 0 дБ. Можно создать копию активного профиля. Изменения сохраняются автоматически."),
        )
        .size(14. * s)
        .color(pal.muted),
    );
    ui.horizontal_wrapped(|ui| {
        text_field(
            ui,
            340. * s,
            Id::new("profile-name"),
            TextEdit::singleline(&mut app.session.draft).char_limit(40),
            tr("Profile name", "Название профиля"),
            s,
        );
        let name = app.session.draft.trim().to_owned();
        for (operation, icon, caption) in [
            ("New", Icon::Add, tr("New", "Создать")),
            ("Duplicate", Icon::Copy, tr("Duplicate", "Создать копию")),
            ("Rename", Icon::Edit, tr("Rename", "Переименовать")),
        ] {
            let enabled = !name.is_empty() && !app.session.profiles.contains(&name);
            if ui.add_enabled(enabled, action(icon, caption, s)).clicked() {
                match app.edit_profile(operation, &name) {
                    Ok(()) => app.session.draft.clear(),
                    Err(e) => app.error = e,
                }
            }
        }
    });
}
fn mic_channels(ui: &mut Ui, app: &mut App, s: f32) {
    use crate::output::MicChannel;

    let modes = [
        (MicChannel::Stereo, tr("Stereo", "Стерео")),
        (MicChannel::Left, tr("Mono from left", "Моно из левого")),
        (MicChannel::Right, tr("Mono from right", "Моно из правого")),
    ];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 12. * s;
        ui.label(tr("Source", "Источник"));
        let rect = Rect::from_min_size(ui.cursor().min, vec2(320., 32.) * s);
        if let Err(e) = crate::console::input_picker(
            ui,
            rect,
            s,
            &mut app.mix,
            app.mic_output.as_mut(),
            &mut app.session,
        ) {
            app.error = e;
        }
        ui.label(tr("Channels", "Каналы"));
        ui.add_enabled_ui(!app.session.preview.active(), |ui| {
            let rect = Rect::from_min_size(ui.cursor().min, vec2(190., 32.) * s);
            let name = match app.session.mic_channel {
                MicChannel::Stereo => modes[0].1,
                MicChannel::Left => modes[1].1,
                MicChannel::Right => modes[2].1,
            };
            crate::theme::dropdown(ui, "mic-mode", rect, s)
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for (channel, label) in modes {
                        if ui
                            .selectable_value(&mut app.session.mic_channel, channel, label)
                            .changed()
                        {
                            app.session.meters = Default::default();
                        }
                    }
                });
        });
    });
    ui.add_space(6. * s);
}

fn settings(ui: &mut Ui, app: &mut App, s: f32) {
    let pal = crate::theme::palette(ui.ctx());
    let editor = ui.data(|d| d.get_temp::<Id>(Id::new("settings-editor")));
    if ui.memory(|m| {
        m.top_modal_layer().is_none() && !editor.is_some_and(|id| m.had_focus_last_frame(id))
    }) && !ui.ctx().wants_keyboard_input()
        && !Popup::is_any_open(ui.ctx())
        && ui.input(|i| i.key_pressed(eframe::egui::Key::Escape))
    {
        app.session.settings_open = false;
        app.reset_pickup();
    }
    let mut r = ui.available_rect_before_wrap();
    r.max.x = r.right().min(r.left() + 944. * s);
    ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
        ui.style_mut().override_font_id = Some(FontId::proportional(14. * s));
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56. * s), Sense::hover());
        let p = ui.painter().clone();
        p.text(
            bar.left_center(),
            Align2::LEFT_CENTER,
            tr("Settings", "Настройки"),
            FontId::proportional(23. * s),
            pal.fg,
        );
        settings_search(ui, bar, app, s);
        let (tabs, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36. * s), Sense::hover());
        let pitch = (tabs.width() / TABS.len() as f32).min(130. * s);
        for (i, (en, ru)) in TABS.into_iter().enumerate() {
            let title = tr(en, ru);
            let rect = Rect::from_min_size(
                tabs.min + vec2(i as f32 * pitch, 0.),
                vec2(pitch, tabs.height()),
            );
            let resp = ui
                .interact(rect, Id::new(("settings-tab", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() && app.session.settings_tab != i {
                app.session.settings_tab = i;
                app.reset_pickup();
            }
            let active = app.session.settings_tab == i;
            let col = crate::theme::blend(
                if resp.hovered() { pal.fg } else { pal.muted },
                pal.fg,
                crate::theme::motion(ui.ctx(), resp.id.with("focus"), active, 0.12),
            );
            label(&p, rect.center(), title, 14. * s, col);
        }
        let offset = crate::theme::transition(
            ui.ctx(),
            Id::new("settings-position"),
            app.session.settings_tab as f32,
            0.17,
        );
        let x = tabs.left() + pitch * offset;
        let selected = Rect::from_min_size(pos2(x, tabs.top()), vec2(pitch, tabs.height()));
        p.rect_stroke(selected.shrink(s), 6. * s, Stroke::new(1_f32, pal.accent), StrokeKind::Inside);
        ui.add_space(8.*s);
        ui.spacing_mut().item_spacing=vec2(8.,3.)*s;
        ui.spacing_mut().interact_size.y = 30.*s;
        crate::theme::reveal(ui, Id::new("settings-page"), app.session.settings_tab);
        if app.session.settings_tab == 3 {
            diagnostics(ui, app, s);
            return;
        }
        let demo = matches!(app.source, Source::Offline);
        ScrollArea::vertical()
            .id_salt(("settings", app.session.settings_tab))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                use crate::preferences::{section, toggle};
                match app.session.settings_tab {
                    0 => crate::preferences::general(ui, app, s),
                    1 => {
                        section(ui, s, tr("Playback", "Воспроизведение"));
                        if demo {
                            ui.weak(tr("Audio routing is unavailable in demo mode.", "В деморежиме нельзя изменить маршрутизацию звука."));
                            section(ui, s, tr("Microphone", "Микрофон"));
                            mic_channels(ui, app, s);
                            return;
                        }
                        let output = app.output.as_ref().and_then(|o| o.routes.as_ref());
                        let original = output.map(|r| r.original()).unwrap_or_default();
                        let device = app
                            .mix
                            .sinks
                            .iter()
                            .find(|sink| sink.key == original)
                            .map_or(original, |c| c.label.as_str());
                        if output.is_some() {
                            ui.label(
                                RichText::new(device)
                                    .color(pal.accent)
                                    .size(14. * s),
                            );
                            ui.add_space(8. * s);
                        }
                        if toggle(
                            ui,
                            s,
                            tr("Route system audio through EQ", "Пропускать системный звук через EQ"),
                            tr("Make FaderQ EQ the default output while processing.", "Пока обработка включена, использовать FaderQ EQ как выход по умолчанию."),
                            &mut app.session.prefs.auto_eq,
                        ) {
                            app.session.audio_error.clear();
                            app.session.next_audio = std::time::Instant::now();
                        }
                        section(ui, s, tr("Microphone", "Микрофон"));
                        mic_channels(ui,app,s);
                        toggle(
                            ui,
                            s,
                            tr("Restore microphone on startup", "Включать микрофон при запуске"),
                            tr("Resume a previously enabled microphone on launch or profile change.", "При запуске или смене профиля снова включать микрофон, если он был включён."),
                            &mut app.session.prefs.restore_mic,
                        );
                        toggle(
                            ui,
                            s,
                            tr("Default microphone", "Микрофон по умолчанию"),
                            tr("Use FaderQ Mic as the system input while Input is on.", "Пока вход включён, использовать FaderQ Mic как системный микрофон."),
                            &mut app.session.prefs.default_mic,
                        );
                    }
                    2 => {
                        ui.spacing_mut().item_spacing.y = 5. * s;
                        ui.spacing_mut().interact_size.y = 34. * s;
                        profiles(ui, app, s);
                        if !demo{
                            ui.add_space(20.*s);
                            ui.separator();
                            if ui.add(crate::theme::action(tr("Clear local data…", "Удалить локальные данные…"),s)).clicked(){
                                app.session.notices.confirm(tr("Delete all profiles, MIDI mappings and login settings? This cannot be undone.", "Удалить все профили, привязки MIDI и настройки автозапуска? Это действие необратимо.").into(),crate::notices::Action::Purge);
                            }
                        }
                    }
                    4=>{
                        section(ui,s,tr("Controller", "Контроллер"));
                        if demo || app.session.no_midi {
                            ui.weak(tr("MIDI is unavailable in this session.", "В этом сеансе MIDI недоступен."));
                            return;
                        }
                        if !app.session.prefs.midi {
                            if ui.add(crate::theme::action(tr("Enable MIDI control","Включить MIDI"),s)).clicked(){
                                app.session.prefs.midi=true;
                                app.next=std::time::Instant::now();
                            }
                            return;
                        }
                        let port=None;
                        app.transport.midi.ui(ui,app.mix.strips.len()-1,port,&app.profile,s);
                    }
                    _=>{}
                }
            });
    });
    // Escape clears egui focus before the next panel pass.
    if let Some(id) = ui.memory(|m| m.focused()) {
        ui.data_mut(|d| d.insert_temp(Id::new("settings-editor"), id));
    }
}

fn diagnostics(ui: &mut Ui, app: &mut App, s: f32) {
    let pal = crate::theme::palette(ui.ctx());
    let gap = 10. * s;
    if app.journal {
        journal(ui, app);
        return;
    }
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48. * s), Sense::hover());
    ui.painter().text(
        row.left_center(),
        Align2::LEFT_CENTER,
        format!(
            "{}   /   {} {}",
            app.profile.name,
            tr("Events", "Событий"),
            app.state.count
        ),
        FontId::proportional(14. * s),
        pal.muted,
    );
    if crate::console::button(
        ui,
        Rect::from_center_size(row.right_center() - vec2(78. * s, 0.), vec2(156., 32.) * s),
        tr("Event log", "Журнал событий"),
        false,
        s,
    )
    .clicked()
    {
        app.journal = true;
    }
    if matches!(app.source, Source::Device(None)) {
        return;
    }
    let h = ui.available_height()
        - if app.profile.panel.is_some() {
            106. * s + gap
        } else {
            0.
        }
        - gap
        - 40. * s;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let step = (r.width() + 8. * s) / app.profile.controls.len().max(1) as f32;
    for (i, (k, name)) in app.profile.controls.iter().enumerate() {
        let left = r.left() + i as f32 * step;
        let rect = Rect::from_min_size(pos2(left, r.top()), vec2(step - 8. * s, h));
        let value = app.state.values[i];
        if matches!(k, Key::Note(..)) {
            key(ui.painter(), rect, name, value == Some(Event::Press), s);
            continue;
        }
        let panel = app.profile.panel.as_ref();
        let master = app.profile.extra.master == Some(i);
        let active = panel
            .and_then(|p| p.status.get(i))
            .is_some_and(|keys| keys.iter().any(|&n| lit(&app.state, n)));
        strip(ui.painter(), rect, name, value, master, active, s);
    }
    if app.profile.panel.is_some() {
        ui.add_space(gap);
        controls(ui, app, s);
    }

    ui.add_space(12. * s);
    ui.monospace(&app.state.last);
}

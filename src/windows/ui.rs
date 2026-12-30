use crate::{
    audio::{Audio, Channel, Snapshot},
    controller::Controller,
    i18n::t,
    icons::{self, Icon},
    identity,
    notices::Center,
    session::{AppLock, Locks, MAX_STRIPS, Preferences},
    theme::{self, Palette},
    tray::{Action, Tray},
};
use eframe::egui::*;
use std::time::Duration;

pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_icon(identity::window_icon())
            .with_inner_size([1000., 590.])
            .with_min_inner_size([680., 440.]),
        ..Default::default()
    };
    eframe::run_native(
        "FaderQ",
        options,
        Box::new(|cc| {
            let tray = Tray::new(cc.egui_ctx.clone());
            let mut notices = Center::default();
            notices.start();
            if let Err(err) = &tray {
                notices.error(format!(
                    "{} · {err}",
                    t("System tray unavailable", "Системный трей недоступен")
                ));
            }
            let flag = |name: &str| std::env::args_os().any(|arg| arg == name);
            Ok(Box::new(App {
                start_hidden: flag("--background") && tray.is_ok(),
                no_midi: flag("--no-midi"),
                tray,
                prefs: Preferences::load(),
                audio: Audio::new(),
                controller: Controller::new(),
                settings: false,
                notices,
                quitting: false,
            }))
        }),
    )
}

struct App {
    audio: Audio,
    controller: Controller,
    tray: Result<Tray, String>,
    prefs: Preferences,
    start_hidden: bool,
    no_midi: bool,
    settings: bool,
    notices: Center,
    quitting: bool,
}

impl App {
    fn window_events(&mut self, ctx: &Context) {
        use ViewportCommand as Cmd;
        if std::mem::take(&mut self.start_hidden) {
            ctx.send_viewport_cmd(Cmd::Visible(false));
        }
        if let Ok(tray) = &self.tray {
            while let Some(action) = tray.poll() {
                match action {
                    Action::Show => {
                        ctx.send_viewport_cmd(Cmd::Visible(true));
                        ctx.send_viewport_cmd(Cmd::Minimized(false));
                        ctx.send_viewport_cmd(Cmd::Focus);
                    }
                    Action::Quit => self.quitting = true,
                }
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Q)) {
            self.quitting = true;
        }
        if self.quitting {
            ctx.send_viewport_cmd(Cmd::Close);
        } else if self.prefs.background
            && self.tray.is_ok()
            && ctx.input(|i| i.viewport().close_requested())
        {
            self.controller.learn.cancel();
            ctx.send_viewport_cmd(Cmd::CancelClose);
            ctx.send_viewport_cmd(Cmd::Visible(false));
        }
    }

    fn sidebar(&mut self, ctx: &Context, c: Palette) {
        SidePanel::left("sidebar")
            .exact_width(154.)
            .resizable(false)
            .frame(Frame::NONE.fill(c.bg))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let p = ui.painter();
                let at = |x, y| r.min + vec2(x, y);
                p.vline(r.right() - 1., r.y_range(), Stroke::new(1_f32, c.line));
                identity::mark(
                    p,
                    Rect::from_center_size(at(28., 38.), vec2(30., 30.)),
                    c.fg,
                    c.accent,
                );
                p.text(
                    at(52., 29.),
                    Align2::LEFT_CENTER,
                    "FaderQ",
                    FontId::proportional(17.),
                    c.fg,
                );
                p.text(
                    at(53., 49.),
                    Align2::LEFT_CENTER,
                    "by Maltronic",
                    FontId::proportional(12.),
                    c.muted,
                );

                for (settings, icon, name, key) in [
                    (false, Icon::Mixer, t("Mixer", "Микшер"), Key::F2),
                    (true, Icon::Settings, t("Settings", "Настройки"), Key::F5),
                ] {
                    let y = if settings { r.height() - 36. } else { 99. };
                    let row = Rect::from_center_size(at(77., y), vec2(138., 40.));
                    let response = ui
                        .interact(row, Id::new(("sidebar", settings)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if response.clicked() || ctx.input(|i| i.key_pressed(key)) {
                        self.settings = settings;
                    }
                    let active = self.settings == settings;
                    let ink = if active { c.accent } else { c.fg };
                    if response.hovered() || response.has_focus() {
                        p.rect_filled(row, 7., c.hover);
                    }
                    if active {
                        p.rect_stroke(
                            row,
                            7.,
                            Stroke::new(1_f32, theme::blend(c.bg, c.accent, 0.68)),
                            StrokeKind::Inside,
                        );
                    }
                    icons::draw(p, at(28., y), icon, 0.9, ink);
                    p.text(
                        at(43., y),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(14.),
                        ink,
                    );
                    p.text(
                        at(139., y),
                        Align2::RIGHT_CENTER,
                        key.name(),
                        FontId::monospace(11.),
                        c.muted,
                    );
                }
            });
    }

    fn save(&mut self) {
        if let Err(err) = self.prefs.save() {
            self.notices.error(format!(
                "{} · {err}",
                t("Could not save settings", "Не удалось сохранить настройки")
            ));
        }
    }

    fn preferences(&mut self, ui: &mut Ui, c: Palette) {
        let prefs = &mut self.prefs;
        let mut changed = false;
        ui.spacing_mut().item_spacing = vec2(12., 12.);
        self.notices.settings(ui);
        ui.separator();
        ui.label(RichText::new(t("Appearance", "Оформление")).strong());
        ui.horizontal(|ui| {
            ui.label(t("Theme", "Тема"));
            changed |= ui
                .selectable_value(&mut prefs.light, false, t("Dark", "Тёмная"))
                .changed();
            changed |= ui
                .selectable_value(&mut prefs.light, true, t("Light", "Светлая"))
                .changed();
        });
        let before = prefs.accent;
        crate::color_picker::show(ui, &mut prefs.accent, 1.);
        changed |= before != prefs.accent;
        changed |= ui
            .checkbox(
                &mut prefs.reduced_motion,
                t("Reduce motion", "Сократить анимацию"),
            )
            .changed();
        changed |= ui
            .add_enabled(
                !prefs.reduced_motion,
                Slider::new(&mut prefs.motion_speed, 50..=200)
                    .suffix("%")
                    .text(t("Animation speed", "Скорость анимации")),
            )
            .changed();
        ui.separator();
        ui.label(RichText::new(t("Mixer", "Микшер")).strong());
        let old_count = prefs.app_strips;
        ui.horizontal(|ui| {
            ui.label(t("App channels", "Каналы приложений"));
            let count = ui.add(
                DragValue::new(&mut prefs.app_strips)
                    .range(1..=MAX_STRIPS)
                    .speed(0.1),
            );
            changed |= count.drag_stopped() || (count.changed() && !count.dragged());
            if ui
                .add_enabled(
                    prefs.app_strips < MAX_STRIPS,
                    Button::new(t("+ Add channel", "+ Добавить канал")),
                )
                .clicked()
            {
                prefs.app_strips += 1;
                changed = true;
            }
        });
        changed |= ui
            .add_enabled(
                self.tray.is_ok(),
                Checkbox::new(
                    &mut prefs.background,
                    t(
                        "Keep running in the system tray when closed",
                        "При закрытии окна оставлять FaderQ в трее",
                    ),
                ),
            )
            .changed();
        ui.label(
            RichText::new(t(
                "Press Ctrl+Q to quit FaderQ.",
                "Для выхода из FaderQ нажмите Ctrl+Q.",
            ))
            .color(c.muted),
        );
        let mut midi = prefs.midi && !self.no_midi;
        if ui
            .add_enabled(
                !self.no_midi,
                Checkbox::new(
                    &mut midi,
                    t("Enable MIDI control", "Включить управление по MIDI"),
                ),
            )
            .on_disabled_hover_text(t(
                "MIDI disabled for this session by --no-midi",
                "MIDI отключён для этого сеанса параметром --no-midi",
            ))
            .changed()
        {
            prefs.midi = midi;
            changed = true;
        }
        if old_count != prefs.app_strips {
            self.controller.learn.cancel();
        }
        if prefs.midi && !self.no_midi {
            ui.separator();
            self.controller.learn_ui(ui, prefs.app_strips);
        } else {
            self.controller.learn.cancel();
        }
        if changed {
            self.save();
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.window_events(ctx);
        // Keep polling MIDI even with the mixer hidden or Settings open.
        let snapshot = self.audio.snapshot();
        self.controller.resize(self.prefs.app_strips);
        self.controller.update(
            self.prefs.midi && !self.no_midi,
            &self.prefs.locks,
            &snapshot,
            &self.audio,
            ctx,
            &mut self.notices,
        );
        self.notices
            .track("audio", snapshot.error.as_deref().unwrap_or_default(), true);
        ctx.request_repaint_after(Duration::from_millis(33));
        theme::animate(ctx, &self.prefs);
        let c = theme::palette(ctx);
        let was_settings = self.settings;
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.settings = false;
        }
        self.sidebar(ctx, c);
        if was_settings && !self.settings {
            self.controller.learn.cancel();
        }
        let mut added = false;
        CentralPanel::default()
            .frame(Frame::NONE.fill(c.bg).inner_margin(20))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(if self.settings {
                        t("Settings", "Настройки")
                    } else {
                        t("Mixer", "Микшер")
                    });
                    if !self.settings {
                        added = ui
                            .add_enabled(
                                self.prefs.app_strips < MAX_STRIPS,
                                Button::new(t("+ Add channel", "+ Добавить канал")),
                            )
                            .clicked();
                        if added {
                            self.prefs.app_strips += 1;
                            self.controller.resize(self.prefs.app_strips);
                            self.save();
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        self.notices.bell(ui);
                    });
                });
                ui.add_space(10.);
                ui.separator();
                ui.add_space(10.);
                theme::reveal(ui, Id::new("page"), self.settings as usize);
                if self.settings {
                    ScrollArea::vertical().show(ui, |ui| self.preferences(ui, c));
                } else if mixer(
                    ui,
                    &snapshot,
                    &self.audio,
                    c,
                    &mut self.controller,
                    added,
                    &mut self.prefs.locks,
                ) {
                    self.save();
                }
            });
        let hidden = snapshot.channels.len().saturating_sub(
            (0..self.controller.count())
                .filter(|&i| self.controller.channel(&snapshot, i).is_some())
                .count(),
        );
        let message = if hidden == 0 {
            String::new()
        } else {
            format!(
                "{} · {hidden}. {}",
                t("Hidden audio sessions", "Скрытые аудиосеансы"),
                t(
                    "Add channels to show them.",
                    "Добавьте каналы, чтобы их увидеть."
                )
            )
        };
        self.notices.track_warning("hidden_sessions", &message);
        if self.notices.show(ctx) {
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

fn mixer(
    ui: &mut Ui,
    snapshot: &Snapshot,
    audio: &Audio,
    c: Palette,
    controller: &mut Controller,
    added: bool,
    locks: &mut Locks,
) -> bool {
    let mut changed = false;
    let area = ui.available_rect_before_wrap();
    let width = 110.;
    let height = area.height() - 16.;
    let mut right = area.right();
    for (channel, title) in [
        (&snapshot.master, t("Master", "Мастер")),
        (&snapshot.mic, t("Microphone", "Микрофон")),
    ] {
        if let Some(ch) = channel {
            right -= width;
            let rect = Rect::from_min_size(pos2(right, area.top()), vec2(width, height));
            strip(ui, rect, ch, title, audio, c, controller);
        }
    }
    if right < area.right() {
        ui.painter()
            .vline(right, area.y_range(), Stroke::new(1_f32, c.line));
        right -= 8.;
    }
    let apps = Rect::from_min_max(area.min, pos2(right, area.bottom()));
    ui.scope_builder(UiBuilder::new().max_rect(apps), |ui| {
        ui.style_mut().always_scroll_the_only_direction = true;
        let count = controller.count();
        let w = (apps.width() / count as f32).clamp(94., 124.);
        let mut scroll = ScrollArea::horizontal()
            .id_salt("app-channels")
            .auto_shrink([false, false]);
        if added {
            scroll = scroll.horizontal_scroll_offset((w * count as f32 - apps.width()).max(0.));
        }
        scroll.show(ui, |ui| {
            let (row, _) = ui.allocate_exact_size(vec2(w * count as f32, height), Sense::hover());
            for i in 0..count {
                let rect = Rect::from_min_size(row.min + vec2(i as f32 * w, 0.), vec2(w, height));
                if !ui.is_rect_visible(rect) {
                    continue;
                }
                let title = format!("{} {:02}", t("CH", "КН"), i + 1);
                let channel = controller.channel(snapshot, i);
                let locked = locks.contains_key(&i);
                if locked || channel.is_some_and(|ch| ch.app_key.is_some()) {
                    let button = Rect::from_center_size(
                        rect.right_top() + vec2(-13., 10.),
                        Vec2::splat(22.),
                    );
                    let response = ui
                        .interact(button, Id::new(("app-lock", i)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(if locked {
                            t("Unlock channel", "Открепить приложение")
                        } else {
                            t("Lock app to channel", "Закрепить приложение за каналом")
                        });
                    let color = if locked || response.hovered() || response.has_focus() {
                        c.accent
                    } else {
                        c.muted
                    };
                    icons::channel_lock(ui.painter(), button.center(), 1., color, locked);
                    if response.clicked() {
                        if locked {
                            locks.remove(&i);
                        } else if let Some(ch) = channel
                            && let Some(key) = &ch.app_key
                        {
                            locks.insert(
                                i,
                                AppLock {
                                    key: key.clone(),
                                    name: ch.name.clone(),
                                },
                            );
                        }
                        changed = true;
                    }
                }
                if let Some(ch) = channel {
                    strip(ui, rect, ch, &title, audio, c, controller);
                } else {
                    let status = if let Some(lock) = locks.get(&i) {
                        let name = Rect::from_center_size(
                            rect.center_top() + vec2(0., 33.),
                            vec2(w - 10., 22.),
                        );
                        ui.place(
                            name,
                            Label::new(RichText::new(&lock.name).size(14.).strong())
                                .truncate()
                                .halign(Align::Center),
                        )
                        .on_hover_text(&lock.name);
                        (60., t("Offline", "Неактивно"), 13.)
                    } else {
                        (33., t("Available", "Свободен"), 13.)
                    };
                    for (dy, label, size) in [(10., title.as_str(), 12.), status] {
                        ui.painter().text(
                            rect.center_top() + vec2(0., dy),
                            Align2::CENTER_CENTER,
                            label,
                            FontId::proportional(size),
                            c.muted,
                        );
                    }
                    ui.painter().vline(
                        rect.center().x,
                        rect.top() + 96.0..=rect.bottom() - 76.,
                        Stroke::new(1_f32, c.line),
                    );
                }
            }
        });
    });
    changed
}

fn strip(
    ui: &mut Ui,
    rect: Rect,
    ch: &Channel,
    title: &str,
    audio: &Audio,
    c: Palette,
    controller: &mut Controller,
) {
    let id = Id::new(("channel", &ch.id));
    let (current_volume, current_pan, muted) = controller.values(ch);
    let x = rect.center().x;
    let top = rect.top();
    let bottom = rect.bottom();
    let p = ui.painter().clone();
    let mut select = Rect::from_center_size(pos2(x, top + 10.), vec2(rect.width() - 6., 22.));
    if ch.app_key.is_some() {
        select.max.x = rect.right() - 24.;
    }
    if ch.pan.is_some()
        && ui
            .interact(select, id.with("select"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
    {
        controller.select(ch);
    }
    let focus = theme::motion(ui.ctx(), id.with("focus"), controller.selected(ch), 0.14);
    p.text(
        pos2(x, top + 10.),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(12.),
        theme::blend(c.muted, c.accent, focus),
    );
    let name = Rect::from_center_size(pos2(x, top + 33.), vec2(rect.width() - 10., 22.));
    ui.place(
        name,
        Label::new(RichText::new(&ch.name).size(14.).strong())
            .truncate()
            .halign(Align::Center),
    )
    .on_hover_text(&ch.name);

    if let Some(pan) = current_pan {
        let r = Rect::from_center_size(pos2(x, top + 66.), vec2(70., 26.));
        let response = ui
            .interact(r, id.with("pan"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::ResizeHorizontal);
        let mut value = pan;
        let range = r.shrink(5.).x_range();
        if response.double_clicked() {
            value = 0.;
        } else if (response.clicked() || response.dragged_by(PointerButton::Primary))
            && let Some(pos) = response.interact_pointer_pos()
        {
            value = remap_clamp(pos.x, range, -1.0..=1.);
        } else if response.has_focus() {
            value = (pan + arrow_step(ui, Key::ArrowRight, Key::ArrowLeft) * 0.02).clamp(-1., 1.);
        }
        if value != pan {
            controller.select(ch);
            controller.set_pan(ch, value, audio);
        }
        let y = r.center().y;
        let color = if response.has_focus() || response.hovered() {
            c.accent
        } else {
            c.fg
        };
        p.hline(range, y, Stroke::new(1.5_f32, c.track));
        p.vline(x, y - 4.0..=y + 4., Stroke::new(1_f32, c.muted));
        p.circle_filled(pos2(lerp(range, (value + 1.) / 2.), y), 4., color);
        response.on_hover_text(format!(
            "{} {:+.0}% · {}",
            t("Pan", "Панорама"),
            value * 100.,
            t(
                "Double-click to center",
                "Дважды щёлкните для возврата в центр"
            )
        ));
    }

    let track = Rect::from_min_max(pos2(x - 24., top + 96.), pos2(x + 20., bottom - 76.));
    let response = ui
        .interact(
            track.expand2(vec2(0., 6.)),
            id.with("volume"),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(CursorIcon::ResizeVertical);
    let mut volume = current_volume;
    if (response.clicked() || response.dragged_by(PointerButton::Primary))
        && let Some(pos) = response.interact_pointer_pos()
    {
        volume = remap_clamp(pos.y, track.y_range(), 1.0..=0.);
    } else if response.has_focus() {
        volume = (volume + arrow_step(ui, Key::ArrowUp, Key::ArrowDown) * 0.01).clamp(0., 1.);
    }
    if volume != current_volume {
        controller.set_volume(ch, volume, audio);
    }
    let focus = theme::motion(
        ui.ctx(),
        response.id,
        response.hovered() || response.dragged() || response.has_focus(),
        0.11,
    );
    let ink = if muted { c.muted } else { c.accent };
    let y = |v| lerp(track.bottom()..=track.top(), v);
    // Ease external level changes only. Local edits and MIDI need immediate feedback.
    let volume = theme::glide(
        ui.ctx(),
        id.with("volume"),
        volume,
        response.dragged() || response.clicked() || volume != ch.volume,
    );
    let rail = track.center().x;
    for tick in 0..=10 {
        let length = if tick % 5 == 0 { 8. } else { 4. };
        p.hline(
            rail - 19. - length..=rail - 19.,
            y(tick as f32 / 10.),
            Stroke::new(1_f32, c.track),
        );
    }
    p.vline(rail, track.y_range(), Stroke::new(1.5_f32, c.track));
    p.vline(rail, y(volume)..=track.bottom(), Stroke::new(2_f32, ink));
    let thumb = Rect::from_center_size(pos2(rail, y(volume)), vec2(28. + 4. * focus, 7.));
    p.rect_filled(thumb.expand(2.), 5., c.bg);
    p.rect_filled(thumb, 4., ink);
    if let Some(peak) = ch.peak {
        let meter = Rect::from_min_max(pos2(x + 25., track.top()), pos2(x + 29., track.bottom()));
        p.rect_filled(meter, 2., c.line);
        let db = 20. * peak.log10();
        let level = remap_clamp(db, -60.0..=0., 0.0..=1.);
        if level > 0. {
            let mut fill = meter;
            fill.set_top(y(level));
            p.rect_filled(
                fill,
                2.,
                if db >= -1. {
                    ui.visuals().error_fg_color
                } else {
                    c.accent
                },
            );
        }
        ui.interact(meter.expand(3.), id.with("meter"), Sense::hover())
            .on_hover_text(format!("{} {db:.1} dBFS", t("Peak", "Пик")));
    }
    p.text(
        pos2(x, bottom - 49.),
        Align2::CENTER_CENTER,
        format!("{:.0}%", volume * 100.),
        FontId::monospace(14.),
        ink,
    );
    let mute = Rect::from_center_size(pos2(x, bottom - 16.), vec2(74., 29.));
    let response = ui
        .interact(mute, id.with("mute"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let (label, fill, text) = if muted {
        (t("Muted", "Заглушён"), ui.visuals().error_fg_color, c.bg)
    } else {
        (
            t("Mute", "Без звука"),
            if response.hovered() {
                c.hover
            } else {
                c.surface
            },
            c.fg,
        )
    };
    p.rect_filled(mute, 5., fill);
    if response.has_focus() || response.hovered() {
        p.rect_stroke(mute, 5., Stroke::new(1_f32, c.accent), StrokeKind::Inside);
    }
    p.text(
        mute.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.),
        text,
    );
    if response.clicked() {
        controller.set_mute(ch, !muted, audio);
    }
}

fn arrow_step(ui: &Ui, up: Key, down: Key) -> f32 {
    ui.input_mut(|i| {
        f32::from(i.consume_key(Modifiers::NONE, up))
            - f32::from(i.consume_key(Modifiers::NONE, down))
    })
}

#[test]
fn horizontal_scroll_keeps_master_fixed() {
    let ctx = Context::default();
    let mut controller = Controller::new();
    let audio = Audio::offline();
    let snapshot = Snapshot {
        master: Some(Channel {
            id: "master".into(),
            ..Default::default()
        }),
        mic: Some(Channel {
            id: "mic".into(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let frame = |controller: &mut Controller, events, added| {
        let result = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(486., 340.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    mixer(
                        ui,
                        &snapshot,
                        &audio,
                        theme::palette(ctx),
                        controller,
                        added,
                        &mut Locks::new(),
                    );
                });
            },
        );
        result
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some((t.galley.text().to_owned(), t.pos.x)),
                _ => None,
            })
            .collect::<std::collections::HashMap<_, _>>()
    };
    let start = frame(&mut controller, vec![], false);
    assert!(start.contains_key(t("CH 01", "КН 01")));
    assert!(!start.contains_key(t("CH 08", "КН 08")));
    let wheel = vec![
        Event::PointerMoved(pos2(100., 140.)),
        Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(0., -180.),
            modifiers: Modifiers::NONE,
        },
    ];
    frame(&mut controller, wheel, false);
    let scrolled = frame(&mut controller, vec![], false);
    assert!(scrolled[t("CH 02", "КН 02")] < start[t("CH 02", "КН 02")]);
    controller.resize(9);
    let end = frame(&mut controller, vec![], true);
    assert!(end.contains_key(t("CH 09", "КН 09")));
    for label in [t("Master", "Мастер"), t("Microphone", "Микрофон")] {
        assert_eq!(start[label], end[label]);
    }
}

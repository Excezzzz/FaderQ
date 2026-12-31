use crate::i18n::t as tr;
use crate::{App, Source, eq, output::Output};
use eframe::egui::{Color32 as C, *};
fn text(p: &Painter, pos: Pos2, align: Align2, t: impl ToString, size: f32, c: C) {
    p.text(pos, align, t.to_string(), FontId::proportional(size), c);
}
pub fn button(ui: &mut Ui, r: Rect, title: &str, active: bool, s: f32) -> Response {
    let pal = crate::theme::palette(ui.ctx());
    let resp = ui
        .interact(
            r,
            ui.id()
                .with(("eq-button", r.left().to_bits(), r.top().to_bits())),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    let hover = crate::theme::motion(ui.ctx(), resp.id.with("hover"), resp.hovered(), 0.11);
    let lit = crate::theme::motion(ui.ctx(), resp.id.with("active"), active, 0.135);
    let press = crate::theme::motion(
        ui.ctx(),
        resp.id.with("press"),
        resp.is_pointer_button_down_on(),
        0.075,
    );
    let fill = crate::theme::blend(
        crate::theme::blend(pal.surface, pal.line, hover),
        crate::theme::blend(pal.bg, pal.accent, 0.15),
        lit,
    );
    let r = r.shrink2(r.size() * (0.02 * press));
    ui.painter().rect_filled(r, 4. * s, fill);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            r,
            4. * s,
            Stroke::new(1_f32, pal.accent),
            StrokeKind::Inside,
        );
    }
    text(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        title,
        14. * s,
        crate::theme::blend(pal.fg, pal.accent, lit),
    );
    resp
}
pub fn show(ui: &mut Ui, app: &mut App, s: f32) {
    let pal = crate::theme::palette(ui.ctx());
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), ui.available_height() - 54. * s),
        Sense::hover(),
    );
    let mic = app.mode == crate::Mode::Mic;
    let (eq, output) = if mic {
        (&mut app.mic, &mut app.mic_output)
    } else {
        (&mut app.eq, &mut app.output)
    };
    let presets = if mic {
        &crate::zoom::MIC_PRESETS[..]
    } else {
        &crate::zoom::PRESETS[..]
    };
    let current = eq.preset_index(presets);
    let title = match current {
        None => tr("Custom", "Свой"),
        Some(0) => tr("Flat", "Ровная АЧХ"),
        Some(i) => eq::preset_label(presets[i].0),
    };
    text(
        ui.painter(),
        r.min + vec2(0., 16.) * s,
        Align2::LEFT_CENTER,
        if mic {
            tr("Microphone", "Микрофон")
        } else {
            tr("Equalizer", "Эквалайзер")
        },
        22. * s,
        pal.fg,
    );
    let menu = Rect::from_min_size(
        r.min + vec2(148., 0.) * s,
        vec2(if mic { 126. } else { 152. }, 33.) * s,
    );
    let mut child = ui.new_child(UiBuilder::new().max_rect(menu));
    crate::theme::dropdown(&mut child, "preset", menu, s)
        .selected_text(RichText::new(title).size(15. * s).color(pal.fg))
        .show_ui(&mut child, |ui| {
            for (i, &(name, _, _)) in presets.iter().enumerate().skip(1) {
                if ui
                    .selectable_label(
                        current == Some(i),
                        RichText::new(eq::preset_label(name)).size(15. * s),
                    )
                    .clicked()
                {
                    eq.select_preset(presets, Some(i));
                }
            }
            if (current.is_none() || eq.custom.bands.is_some())
                && ui
                    .selectable_label(
                        current.is_none(),
                        RichText::new(tr("Custom", "Свой")).size(15. * s),
                    )
                    .clicked()
            {
                eq.select_preset(presets, None);
            }
        });
    let reset = Rect::from_min_size(menu.right_top() + vec2(9. * s, 0.), vec2(76., 33.) * s);
    if reset_action(ui, reset, "Reset", tr("Reset", "Сброс"), s) {
        eq.select_preset(presets, Some(0));
    }
    let x = reset.right();
    if mic
        && button(
            ui,
            Rect::from_min_size(r.right_top() - vec2(579. * s, 0.), vec2(92., 33.) * s),
            tr("Voice FX", "Эффекты"),
            false,
            s,
        )
        .clicked()
    {
        app.switch(crate::Mode::Effects);
        return;
    }
    if mic {
        let name = app
            .mix
            .inputs
            .iter()
            .find(|(k, _)| *k == app.mix.input)
            .map(|v| v.1.as_str())
            .unwrap_or(tr("Select input", "Выбрать вход"));
        let mr = Rect::from_min_size(
            pos2(x + 10. * s, r.top()),
            vec2((r.right() - x - 599. * s).min(320. * s), 33. * s),
        );
        let mut input_ui = ui.new_child(UiBuilder::new().max_rect(mr));
        input_ui.add_enabled_ui(output.is_none() && !app.session.preview.active(), |ui| {
            crate::theme::dropdown(ui, "microphone", mr, s)
                .selected_text(
                    RichText::new(name.strip_suffix(" Analog Stereo").unwrap_or(name))
                        .size(14. * s),
                )
                .show_ui(ui, |ui| {
                    for (id, label) in &app.mix.inputs {
                        ui.selectable_value(&mut app.mix.input, id.clone(), label);
                    }
                });
        });
    }
    if button(
        ui,
        Rect::from_min_size(r.right_top() - vec2(344. * s, 0.), vec2(86., 33.) * s),
        tr("Mute", "Без звука"),
        eq.settings.muted,
        s,
    )
    .clicked()
    {
        eq.settings.muted = !eq.settings.muted;
    }
    let bypass = &mut eq.settings.bypass;
    if button(
        ui,
        Rect::from_min_size(r.right_top() - vec2(250. * s, 0.), vec2(88., 33.) * s),
        tr("Bypass", "Обход"),
        *bypass,
        s,
    )
    .clicked()
    {
        *bypass = !*bypass;
    }
    let live = if mic {
        output.is_some()
    } else {
        app.session.prefs.auto_eq
    };
    if mic && !matches!(app.source, Source::Replay(_)) {
        let trial = Rect::from_min_size(r.right_top() - vec2(478. * s, 0.), vec2(126., 33.) * s);
        if button(
            ui,
            trial,
            if app.session.preview.active() && crate::i18n::ru() {
                "Остановить"
            } else {
                app.session.preview.label()
            },
            app.session.preview.active(),
            s,
        )
        .on_hover_text(app.session.preview.label())
        .clicked()
        {
            if app.session.preview.active() {
                app.session.preview.stop();
            } else if eq.settings.muted {
                app.error = tr("Unmute to preview", "Для теста включите звук").into();
            } else if let Some(o) = output {
                if let Err(e) = app.session.preview.start(o.mic_name()) {
                    app.error = e;
                }
            } else if app.mix.inputs.iter().any(|(id, _)| id == &app.mix.input) {
                if let Err(e) = app.session.preview.temporary(
                    &app.mix.input,
                    &eq.settings,
                    app.session.mic_channel,
                ) {
                    app.error = e;
                }
            } else {
                app.error = tr(
                    "Choose a microphone to preview",
                    "Выберите микрофон для теста",
                )
                .into();
            }
        }
    }

    let button_r = Rect::from_min_size(r.right_top() - vec2(154. * s, 0.), vec2(154., 33.) * s);
    if !cfg!(target_os = "linux") || matches!(app.source, Source::Replay(_)) {
        text(
            ui.painter(),
            button_r.center(),
            Align2::CENTER_CENTER,
            tr("Preview", "Просмотр"),
            14. * s,
            pal.muted,
        );
    } else if {
        let resp = ui
            .interact(button_r, Id::new("engine"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let p = ui.painter();
        let c = button_r.right_center() - vec2(22. * s, 0.);
        let track = Rect::from_center_size(c, vec2(44., 24.) * s);
        let t = crate::theme::motion(ui.ctx(), resp.id.with(mic), live, 0.16);
        p.rect_filled(
            track,
            12. * s,
            crate::theme::blend(pal.track, pal.accent, t),
        );
        p.circle_filled(
            c + vec2(lerp(-10.0..=10.0, t), 0.) * s,
            9. * s,
            if live { pal.bg } else { pal.fg },
        );
        text(
            p,
            c - vec2(34. * s, 0.),
            Align2::RIGHT_CENTER,
            if mic {
                tr("Input", "Вход")
            } else {
                tr("Processing", "Обработка")
            },
            15. * s,
            pal.fg,
        );
        resp
    }
    .clicked()
    {
        if mic {
            app.session.preview.stop();
        }
        if !mic {
            app.session.prefs.auto_eq = !live;
            app.session.audio_error.clear();
            app.session.next_audio = std::time::Instant::now();
            ui.ctx().request_repaint();
        } else if live {
            *output = None;
        } else if !app.mix.inputs.iter().any(|(key, _)| key == &app.mix.input) {
            app.error = tr("Select a microphone first", "Сначала выберите микрофон").into();
        } else {
            match Output::microphone(&eq.settings, &app.mix.input, app.session.mic_channel) {
                Ok(out) => *output = Some(out),
                Err(e) => app.error = e,
            }
        }
    }
    let bank_height = (r.height() * 0.32).clamp(170. * s, 220. * s);
    let graph_r = Rect::from_min_max(
        pos2(r.left(), r.top() + 49. * s),
        pos2(r.right(), r.bottom() - bank_height - 14. * s),
    );
    crate::curve::bank(
        ui,
        Rect::from_min_max(pos2(r.left(), graph_r.bottom() + 9. * s), r.max),
        app,
        s,
    );
    let eq = if mic { &mut app.mic } else { &mut app.eq };
    let mut graph_ui = ui.new_child(UiBuilder::new().id_salt(("graph", mic)).max_rect(graph_r));
    crate::curve::graph(
        &mut graph_ui,
        graph_r,
        eq,
        s,
        app.session.prefs.fine,
        app.session.analyzer.levels(),
    );
}

#[test]
fn secondary_click_removes_a_bound_factory_band() {
    let ctx = Context::default();
    let mut eq = eq::Eq::new(&[1000.]);
    let mut point = Id::NULL;
    for pressed in [None, Some(true), Some(false)] {
        let mut input = RawInput::default();
        if let Some(pressed) = pressed {
            let pos = ctx.read_response(point).unwrap().rect.center();
            input.events = vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Secondary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ];
        }
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                point = ui
                    .id()
                    .with("response-cache")
                    .with(1usize)
                    .with(("point", 0usize));
                let r = Rect::from_min_size(ui.cursor().min, vec2(1116., 360.));
                crate::curve::graph(ui, r, &mut eq, 1., false, None);
            });
        });
    }
    assert!(eq.settings.bands.is_empty());
    assert_eq!(eq.picked.len(), 1);
    assert_eq!(eq.selected, 0);
}

#[test]
fn edit_eq_without_device() {
    let ctx = Context::default();
    let profile = crate::zoom::profile();
    let mut app = App {
        transport: Default::default(),
        session: Default::default(),
        eq: eq::Eq::new(&crate::zoom::FREQ),
        output: None,
        error: String::new(),
        mode: crate::Mode::Eq,
        mix: crate::mixer::Mixer::new(8, false),
        mic: eq::Eq::new(&crate::zoom::MIC_FREQ),
        mic_output: None,
        journal: false,
        state: crate::Monitor::new(&profile),
        profile,
        source: Source::Replay(Default::default()),
        status: String::new(),
        next: std::time::Instant::now(),
    };
    app.session.prefs.expanded = true;
    let frame = |app: &mut App, events| {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1374., 770.))),
                events,
                ..Default::default()
            },
            |ctx| crate::panel::show(ctx, app),
        );
    };
    frame(&mut app, vec![]);
    let click = |app: &mut App, pos| {
        for pressed in [true, false] {
            frame(
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    };
    click(&mut app, pos2(28., 686.));
    assert!(app.session.prefs.light);
    crate::theme::apply(&ctx, true);
    assert_eq!(crate::theme::palette(&ctx).bg, C::WHITE);
    click(&mut app, pos2(28., 738.));
    assert!(app.session.settings_open);
    click(&mut app, pos2(28., 95.));
    assert!(!app.session.settings_open);
    frame(&mut app, vec![]);
    click(&mut app, pos2(28., 147.));
    assert_eq!(app.mode, crate::Mode::Mix);
    click(&mut app, pos2(28., 95.));
    assert_eq!(app.mode, crate::Mode::Eq);
    frame(&mut app, vec![]);
    click(&mut app, pos2(424., 102.));
    frame(&mut app, vec![]);
    click(&mut app, pos2(424., 131.));
    assert_eq!(app.eq.settings.bands[1].gain, 5.);
    click(&mut app, pos2(1149., 102.));
    assert!(app.eq.settings.bypass);
    click(&mut app, pos2(421., 579.));
    assert_eq!(app.eq.selected, 1);
    assert!(app.eq.settings.bands[1].gain > 5.);
    assert!(app.output.is_none());
    frame(&mut app, vec![]);
    let original = app.eq.settings.bands[1];
    let track = pos2(758., 463.);
    let press = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(
        &mut app,
        vec![Event::PointerMoved(track), press(track, true)],
    );
    let lowered = track - vec2(15., 0.);
    frame(&mut app, vec![Event::PointerMoved(lowered)]);
    frame(&mut app, vec![press(lowered, false)]);
    assert!(app.eq.settings.bands[1].gain < original.gain);
    assert_eq!(app.eq.settings.bands[1].hz, original.hz);
    click(&mut app, pos2(873., 463.));
    frame(
        &mut app,
        vec![
            Event::Text("3.5".into()),
            Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    frame(&mut app, vec![]);
    assert_eq!(app.eq.settings.bands[1].gain, 3.5);
    click(&mut app, pos2(294., 463.));
    assert!(!app.eq.settings.bands[1].enabled);
    click(&mut app, pos2(294., 463.));
    assert!(app.eq.settings.bands[1].enabled);
    let eq = app.eq.settings.clone();
    app.receive(&[0x90, 56, 127]);
    assert_eq!(app.mode, crate::Mode::Mic);
    app.receive(&[0xe0, 0, 64]);
    app.receive(&[0xe0, 0, 96]);
    assert!(app.mic.settings.bands[0].gain > 5.);
    assert_eq!(app.eq.settings, eq);
    frame(&mut app, vec![]);
    app.receive(&[0x90, 55, 127]);
    assert_eq!(app.mode, crate::Mode::Mix);
    app.mix.strips[0].ids.push("test".into());
    app.mix.strips[0].level = 0.25;
    app.receive(&[0xe0, 0, 85]);
    assert_eq!(app.mix.strips[0].level, 0.25);
    app.receive(&[0xe0, 0, 18]);
    assert!(app.mix.strips[0].picked);
    app.receive(&[0x90, 16, 127]);
    app.receive(&[0x90, 16, 127]);
    assert!(app.mix.strips[0].muted);
    frame(&mut app, vec![]);
    app.receive(&[0x90, 57, 127]);
    app.receive(&[0xe0, 0, 0]);
    assert!(app.mix.strips[0].picked); // Effects keeps mixer controls.
    assert_eq!(app.eq.settings, eq);
    assert!(app.mic.settings.bands[0].gain > 5.);
    assert_eq!(app.mode, crate::Mode::Effects);
    crate::panel::open_settings(&mut app, 4);
    app.receive(&[0xe0, 0, 64]);
    assert!(!app.mix.strips[0].picked);
    frame(&mut app, vec![]);
    app.switch(crate::Mode::Eq);
    app.focused(false);
    app.receive(&[0xe0, 0, 0]); // Pick up the level set in Effects.
    app.receive(&[0xe0, 0, 80]);
    assert_eq!(app.mode, crate::Mode::Eq);
    assert_eq!(app.eq.settings, eq);
    assert!(app.mix.strips[0].level > 0.6);
    app.focused(true);
    assert!(!app.mix.strips[0].picked);
    assert!(!app.eq.picked[0]);
    crate::panel::open_settings(&mut app, 0);
    app.receive(&[0xe0, 0, 79]);
    app.receive(&[0xe0, 0, 40]);
    assert!(app.mix.strips[0].level < 0.5);
    assert_eq!(app.eq.settings, eq);

    app.mix.demo();
    app.focused(false);
    let wheel = |app: &mut App, v| app.receive(&[0xb0, 60, v]);
    let key = |app: &mut App, n| {
        app.receive(&[0x90, n, 127]);
        app.receive(&[0x90, n, 127]);
        app.receive(&[0x80, n, 0]);
    };
    wheel(&mut app, 1);
    assert_eq!(app.mix.strips[8].pan, 0.02);
    key(&mut app, 99);
    assert_eq!(app.mix.selected_pan(), Some(0));
    wheel(&mut app, 65);
    assert_eq!(app.mix.strips[0].pan, -0.02);
    app.receive(&[0x80, 16, 0]);
    key(&mut app, 16);
    assert!(app.mix.strips[0].muted);
    key(&mut app, 96);
    assert_eq!(app.mix.strips[0].pan, 0.);
    key(&mut app, 97);
    wheel(&mut app, 65);
    assert_eq!(app.mix.strips[8].pan, 0.);
    app.receive(&[0xe8, 0, 0]);
    app.receive(&[0xe8, 127, 127]);
    assert_eq!(app.mix.strips[8].level, 1.);
    assert_eq!(app.eq.settings, eq);
}

fn choose(
    ui: &mut Ui,
    r: Rect,
    index: usize,
    current: &str,
    items: &[crate::mixer::Channel],
    mixer: Option<&crate::mixer::Mixer>,
    s: f32,
) -> Option<crate::mixer::Channel> {
    let pal = crate::theme::palette(ui.ctx());
    let mut child = ui.new_child(UiBuilder::new().max_rect(r).id_salt(("select", index)));

    let mut picked = None;
    let short = if current == "FaderQ EQ" {
        "EQ"
    } else {
        current
            .strip_suffix(" Analog Stereo")
            .or_else(|| current.strip_suffix(" Digital Stereo (HDMI)"))
            .unwrap_or(current)
    };
    if let Some(m) = mixer
        && !m.is_auto(index)
        && !m.strips[index].key.is_empty()
    {
        let font = FontId::proportional(14. * s);
        let mut job = text::LayoutJob::simple(short.to_owned(), font, pal.fg, r.width() - 10. * s);
        job.wrap.max_rows = 1;
        let galley = ui.painter().layout_job(job);
        ui.painter()
            .galley(r.center() - galley.size() * 0.5, galley, pal.fg);
        child
            .allocate_rect(r, Sense::hover())
            .on_hover_text(format!(
                "{} · {}\n{}",
                current,
                m.strips[index].key,
                tr(
                    "Unlock to change application",
                    "Снимите замок, чтобы сменить приложение"
                )
            ));
        return None;
    }
    crate::theme::dropdown(&mut child, index, r, s)
        .selected_text(
            RichText::new(short)
                .size(14. * s)
                .color(if current.starts_with('+') {
                    pal.muted
                } else {
                    pal.fg
                }),
        )
        .show_ui(&mut child, |ui| {
            ui.set_min_width(218. * s);
            if items.is_empty() {
                ui.label(tr("No active streams", "Нет активных потоков"));
            }
            for item in items {
                let locked = mixer.and_then(|m| m.locked_slot(&item.key));
                let name = item.display_label();
                let mut label = name.to_string();
                if items
                    .iter()
                    .any(|a| a.key != item.key && a.display_label() == name)
                {
                    label.push_str(&format!(" · {}", item.key));
                }
                if let Some(slot) = locked {
                    label.push_str(&format!(" · {} {:02}", tr("CH", "Канал"), slot + 1));
                }
                let selected = mixer.map_or(name == current, |m| m.strips[index].key == item.key);
                let button = Button::selectable(selected, RichText::new(label).size(14. * s));
                if ui
                    .add_enabled(locked.is_none(), button)
                    .on_hover_text(&item.key)
                    .clicked()
                {
                    picked = Some(item.clone());
                }
            }
        });
    picked
}

/// Offset in strip widths keeps the same channels visible across window resizes.
#[derive(Default)]
pub(crate) struct StripScroll {
    offset: f32,
    selected: Option<usize>,
    reveal: Option<usize>,
}

impl StripScroll {
    pub fn reveal(&mut self, i: usize) {
        self.reveal = Some(i);
    }

    pub fn layout(
        &mut self,
        ui: &mut Ui,
        id: Id,
        r: Rect,
        count: usize,
        selected: Option<usize>,
        s: f32,
    ) -> StripLayout {
        let slots = count.clamp(1, crate::mixer::DEFAULT_CHANNELS);
        let width = r.width() / (slots + 1) as f32;
        let mut viewport = r;
        viewport.max.x -= width;
        let limit = count.saturating_sub(slots) as f32;
        let changed = self.selected != selected;
        self.selected = selected;
        let target = self.reveal.take().or(selected.filter(|_| changed));
        if let Some(i) = target.filter(|&i| i < count) {
            self.offset = self.offset.clamp((i + 1) as f32 - slots as f32, i as f32);
        }
        self.offset = self.offset.clamp(0., limit);
        if limit > 0. {
            let bar = Rect::from_min_max(viewport.left_bottom() - vec2(0., 14. * s), viewport.max);
            let resp = ui
                .interact(bar, id, Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::Grab);
            let fraction = slots as f32 / count as f32;
            let unit = bar.width() / count as f32;
            if resp.dragged() {
                self.offset += resp.drag_delta().x / unit;
            } else if resp.clicked()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                self.offset = (pos.x - bar.left()) / unit - slots as f32 / 2.;
            } else if ui.rect_contains_pointer(r) && !Popup::is_any_open(ui.ctx()) {
                let delta = ui.input_mut(|input| {
                    if input.modifiers.alt || input.pointer.any_down() {
                        return Vec2::ZERO;
                    }
                    std::mem::take(&mut input.smooth_scroll_delta)
                });
                self.offset -= if delta.x.abs() > delta.y.abs() {
                    delta.x
                } else {
                    delta.y
                } / width;
            }
            self.offset = self.offset.clamp(0., limit);
            let pal = crate::theme::palette(ui.ctx());
            let track = Rect::from_center_size(bar.center(), vec2(bar.width(), 4. * s));
            let thumb = Rect::from_min_size(
                track.min + vec2(self.offset * unit, 0.),
                vec2(track.width() * fraction, track.height()),
            );
            ui.painter().rect_filled(track, 3. * s, pal.line);
            ui.painter().rect_filled(
                thumb,
                3. * s,
                if resp.hovered() || resp.dragged() {
                    pal.accent
                } else {
                    pal.muted
                },
            );
        }
        StripLayout {
            width,
            viewport,
            offset: self.offset,
            count,
            slots,
        }
    }
}

#[derive(Clone)]
struct StripDrag {
    bank: Id,
    slot: usize,
    label: String,
}

pub(crate) fn drag_header(response: &Response, bank: Id, slot: usize, label: &str) {
    if response.drag_started_by(PointerButton::Primary) {
        response.dnd_set_drag_payload(StripDrag {
            bank,
            slot,
            label: label.into(),
        });
    }
}
pub(crate) fn midi_zone(ui: &Ui, rect: Rect, s: f32) {
    let pal = crate::theme::palette(ui.ctx());
    ui.painter()
        .rect_filled(rect, 0., pal.accent.gamma_multiply(0.055));
    ui.painter().hline(
        rect.x_range(),
        rect.top() + s,
        Stroke::new(1.5 * s, pal.accent.gamma_multiply(0.65)),
    );
}
impl StripLayout {
    pub(crate) fn drop_strip(
        &self,
        ui: &Ui,
        bank: Id,
        scroll: &mut StripScroll,
        s: f32,
        allowed: impl Fn(usize, usize) -> bool,
    ) -> Option<(usize, usize)> {
        let ctx = ui.ctx();
        let drag = DragAndDrop::payload::<StripDrag>(ctx)?;
        if drag.bank != bank || drag.slot >= self.count {
            return None;
        }
        let pos = ctx.pointer_interact_pos()?;
        let pal = crate::theme::palette(ctx);
        let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, bank));
        let offset = (pos.x - self.viewport.left()) / self.width;
        let dest = (offset + self.offset).floor() as usize;
        let valid = self.viewport.contains(pos) && dest < self.count && allowed(drag.slot, dest);
        if valid {
            let rect = Rect::from_min_size(
                self.viewport.min + vec2((dest as f32 - self.offset) * self.width, 0.),
                vec2(self.width, self.viewport.height()),
            )
            .shrink(2. * s);
            let p = painter.with_clip_rect(self.viewport);
            p.rect_filled(rect, 5. * s, pal.accent.gamma_multiply(0.12));
            p.rect_stroke(
                rect,
                5. * s,
                Stroke::new(1.4 * s, pal.accent),
                StrokeKind::Inside,
            );
        }
        ctx.set_cursor_icon(if valid {
            CursorIcon::Grabbing
        } else {
            CursorIcon::NotAllowed
        });
        let galley =
            painter.layout_no_wrap(drag.label.clone(), FontId::proportional(14. * s), pal.bg);
        let badge =
            Rect::from_min_size(pos + vec2(12., 12.) * s, galley.size() + vec2(20., 10.) * s);
        painter.rect_filled(badge, 5. * s, if valid { pal.accent } else { pal.muted });
        painter.galley(badge.min + vec2(10., 5.) * s, galley, pal.bg);
        if ctx.input(|i| i.pointer.primary_released()) {
            DragAndDrop::take_payload::<StripDrag>(ctx);
            return (valid && dest != drag.slot).then_some((drag.slot, dest));
        }
        if self.overflow() && self.viewport.contains(pos) {
            let dir = if offset < 0.24 {
                -1.
            } else if offset > self.slots as f32 - 0.24 {
                1.
            } else {
                0.
            };
            if dir != 0. {
                scroll.offset = (self.offset + dir * ctx.input(|i| i.stable_dt.min(0.05)) * 5.)
                    .clamp(0., (self.count - self.slots) as f32);
                ctx.request_repaint();
            }
        }
        None
    }
}

pub(crate) struct StripLayout {
    pub width: f32,
    viewport: Rect,
    offset: f32,
    count: usize,
    slots: usize,
}

impl StripLayout {
    pub fn overflow(&self) -> bool {
        self.count > self.slots
    }

    // Include partial strips, clipping both painting and pointer interaction.
    // Master always occupies the final column outside the scrolling viewport.
    pub fn columns(&self, clip: Rect) -> impl Iterator<Item = (usize, f32, Rect)> + '_ {
        let first = self.offset.floor() as usize;
        let end = (self.offset.ceil() as usize + self.slots).min(self.count);
        let visible = clip.intersect(self.viewport);
        (first..end)
            .map(move |i| {
                (
                    i,
                    self.viewport.left() + (i as f32 + 0.5 - self.offset) * self.width,
                    visible,
                )
            })
            .chain([(self.count, self.viewport.right() + self.width / 2., clip)])
    }
}

fn channel_toolbar(ui: &mut Ui, m: &mut crate::mixer::Mixer, origin: Pos2, s: f32) {
    use crate::mixer::MAX_CHANNELS;
    let pal = crate::theme::palette(ui.ctx());
    let at = |x| origin + vec2(x * s, 0.);
    let control = |ui: &mut Ui, x, id, symbol: &str, hint: &str, enabled| {
        let r = Rect::from_center_size(at(x), vec2(34., 31.) * s);
        let hit = ui.interact(
            r,
            Id::new(id),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, hint));
        let hot = enabled && (hit.hovered() || hit.has_focus());
        ui.painter()
            .rect_filled(r, 4. * s, if hot { pal.hover } else { pal.surface });
        text(
            ui.painter(),
            r.center(),
            Align2::CENTER_CENTER,
            symbol,
            19. * s,
            if hot {
                pal.accent
            } else if enabled {
                pal.fg
            } else {
                pal.track
            },
        );
        let hit = hit.on_hover_text(hint);
        enabled && hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
    };
    let n = m.channel_count();
    let remove_hint = if n == 1 {
        tr("Keep at least one channel", "Нужен хотя бы один канал").to_owned()
    } else if m.can_remove_channel() {
        format!("{} {n}", tr("Remove channel", "Удалить канал"))
    } else if crate::i18n::ru() {
        format!("Перед удалением открепите канал {n}")
    } else {
        format!("Unpin channel {n} before removing it")
    };
    if control(
        ui,
        0.,
        "channel-remove",
        "−",
        &remove_hint,
        m.can_remove_channel(),
    ) {
        m.remove_channel();
    }
    if control(
        ui,
        156.,
        "channel-add",
        "+",
        tr("Add channel", "Добавить канал"),
        n < MAX_CHANNELS,
    ) {
        m.add_channel();
    }
    let n = m.channel_count();
    text(
        ui.painter(),
        at(78.),
        Align2::CENTER_CENTER,
        if crate::i18n::ru() {
            let noun = match (n % 100, n % 10) {
                (11..=14, _) => "каналов",
                (_, 1) => "канал",
                (_, 2..=4) => "канала",
                _ => "каналов",
            };
            format!("{n} {noun}")
        } else if n == 1 {
            "1 channel".into()
        } else {
            format!("{n} channels")
        },
        14. * s,
        pal.fg,
    );
}

fn level_label(level: f32) -> String {
    let label = crate::scale::label(level);
    if crate::i18n::ru() {
        label.replace("dB", "дБ")
    } else {
        label
    }
}

pub fn mixer(ui: &mut Ui, app: &mut App, s: f32) {
    let pal = crate::theme::palette(ui.ctx());
    let (mut r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), ui.available_height() - 54. * s),
        Sense::hover(),
    );
    let p = ui.painter().clone();
    let bank = ui.id().with("mix-drag");
    let m = &mut app.mix;
    // Use the free space between the Mixer heading and Sort auto in the title row.
    channel_toolbar(ui, m, r.min + vec2(124., -25.) * s, s);
    let n = m.channel_count();
    let mut assign = None;
    let mut route = None;
    let scope = Rect::from_min_size(r.min, vec2(r.width(), 62. * s));
    for f in [
        20., 50., 100., 200., 500., 1000., 2000., 5000., 10000., 20000.,
    ] {
        let x = lerp(scope.x_range(), eq::axis(f));
        p.vline(x, scope.y_range(), Stroke::new(s, pal.grid(23)));
        let name = if f >= 1000. {
            format!("{}k", f / 1000.)
        } else {
            f.to_string()
        };
        p.text(
            pos2(
                x.clamp(scope.left() + 10. * s, scope.right() - 11. * s),
                scope.bottom() + 13. * s,
            ),
            Align2::CENTER_CENTER,
            name,
            FontId::monospace(11. * s),
            pal.muted,
        );
    }
    for i in 0..=2 {
        p.hline(
            scope.x_range(),
            lerp(scope.y_range(), i as f32 / 2.),
            Stroke::new(s, pal.grid(22)),
        );
    }
    if let Some(levels) = app.session.analyzer.levels() {
        crate::curve::spectrum(&p.with_clip_rect(scope), scope, s, levels);
    }
    r.min.y += 92. * s;
    let selected = m.selected_pan();
    let layout = m
        .scroll
        .layout(ui, Id::new("mix-scroll"), r, n, selected, s);
    let step = layout.width;
    // Keep room for the readouts, reset buttons and scale inside each strip.
    let s = s.min(step / 116.).min(r.height() / 460.);
    for (i, x, clip) in layout.columns(ui.clip_rect()) {
        ui.set_clip_rect(clip);
        let p = ui.painter().clone();
        let master = i == n;
        let hardware = if master {
            app.profile.extra.master
        } else {
            (app.profile.extra.master != Some(i)).then_some(i)
        };
        let position = hardware
            .and_then(|index| app.state.values.get(index))
            .copied()
            .and_then(eq::position);
        let col = Rect::from_min_max(
            pos2(x - step / 2., r.top()),
            pos2(x + step / 2., r.bottom()),
        );
        let stereo = m.strips[i].stereo && !m.strips[i].ids.is_empty();
        let selected = stereo && m.selected_pan() == Some(i);
        let highlight =
            crate::theme::motion(ui.ctx(), Id::new(("pan-highlight", i)), selected, 0.15);
        p.rect_filled(
            col.shrink(1.),
            5. * s,
            crate::theme::blend(pal.bg, pal.surface, if master { 1. } else { highlight }),
        );
        if !master {
            p.vline(
                col.right(),
                col.y_range().shrink(6. * s),
                Stroke::new(s, pal.line),
            );
        }
        if let Source::Device(Some(live)) = &app.source
            && app
                .transport
                .midi
                .fader_bound(&live.name, &app.profile, (!master).then_some(i))
        {
            midi_zone(ui, col, s);
        }
        let select =
            Rect::from_center_size(pos2(x, r.top() + 23. * s), vec2(step - 56. * s, 36. * s));
        let movable = !master && m.is_auto(i) && !m.strips[i].key.is_empty();
        if stereo || movable {
            let press = ui
                .interact(
                    select,
                    Id::new(("select-wheel", i)),
                    if movable {
                        Sense::click_and_drag()
                    } else {
                        Sense::click()
                    },
                )
                .on_hover_cursor(if movable {
                    CursorIcon::Grab
                } else {
                    CursorIcon::PointingHand
                });
            if movable {
                drag_header(&press, bank, i, m.strips[i].display_label());
            }
            if stereo && press.clicked() {
                m.pan_target = if master || selected {
                    None
                } else {
                    Some(m.strips[i].key.clone())
                };
            }
            if selected || press.hovered() {
                p.hline(
                    col.x_range().shrink(12. * s),
                    col.top() + s,
                    Stroke::new(1.5 * s, if selected { pal.accent } else { pal.track }),
                );
            }
        }
        let at = |y| pos2(x, r.top() + y * s);
        let row = |y| Rect::from_center_size(pos2(x, y), vec2(step - 14. * s, 34. * s));
        let color = crate::theme::blend(pal.fg, pal.accent, highlight);
        let title = if master {
            tr("MASTER", "МАСТЕР").into()
        } else {
            format!("{} {:02}", tr("CH", "Канал"), i + 1)
        };
        text(
            &p,
            at(24.),
            Align2::CENTER_CENTER,
            title,
            13. * s,
            if m.strips[i].ids.is_empty() {
                pal.muted
            } else {
                color
            },
        );
        if !master {
            let pinned = !m.is_auto(i);
            let center = at(24.) - vec2(step / 2. - 16. * s, 0.);
            let pin = ui
                .interact(
                    Rect::from_center_size(center, vec2(24., 28.) * s),
                    Id::new(("pin", i)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(if pinned {
                    tr("Unlock channel", "Открепить канал")
                } else {
                    tr("Lock channel", "Закрепить канал")
                });
            if pinned || ui.rect_contains_pointer(col) || pin.has_focus() {
                let ink = if pin.hovered() {
                    pal.fg
                } else if pinned {
                    pal.accent
                } else {
                    pal.muted
                };
                crate::icons::channel_lock(&p, center, s, ink, pinned);
            }
            if pin.clicked() {
                m.set_auto(i, pinned);
            }
        }
        if !master || m.can_reset(i) {
            let hit =
                Rect::from_center_size(at(24.) + vec2(step / 2. - 16. * s, 0.), vec2(26., 30.) * s);
            let options = ui
                .interact(hit, Id::new(("menu", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            for dy in [-5., 0., 5.] {
                p.circle_filled(
                    hit.center() + vec2(0., dy * s),
                    1.35 * s,
                    if options.hovered() { pal.fg } else { pal.muted },
                );
            }
            crate::theme::menu(&options, s, 238. * s, |ui| {
                if ui
                    .add_enabled(
                        m.can_reset(i),
                        Button::new(tr(
                            "Restore level, pan and mute",
                            "Сбросить громкость, панораму и заглушение",
                        )),
                    )
                    .clicked()
                {
                    m.reset_channel(i);
                    ui.close();
                }
                if !master
                    && ui
                        .button(if m.is_auto(i) {
                            tr("Lock channel", "Закрепить канал")
                        } else {
                            tr("Unlock channel", "Открепить канал")
                        })
                        .clicked()
                {
                    m.set_auto(i, !m.is_auto(i));
                    ui.close();
                }
                if !master
                    && m.is_auto(i)
                    && !m.strips[i].key.is_empty()
                    && ui
                        .button(tr("Unassign channel", "Снять назначение"))
                        .clicked()
                {
                    m.clear(i);
                    ui.close();
                }
            });
        }
        let c = &m.strips[i];
        if let Some(ch) = choose(
            ui,
            row(at(64.).y),
            i,
            if c.key.is_empty() {
                if m.is_auto(i) {
                    tr("+ Assign", "+ Выбрать")
                } else {
                    tr("Reserved", "Резерв")
                }
            } else {
                c.display_label()
            },
            if master { &m.sinks } else { &m.apps },
            (!master).then_some(&*m),
            s,
        ) {
            assign = Some((i, ch));
        }
        let top = at(182.).y;
        let bottom = r.bottom() - 159. * s;
        if c.ids.is_empty() {
            if !c.key.is_empty() {
                text(
                    &p,
                    at(109.),
                    Align2::CENTER_CENTER,
                    if m.is_auto(i) {
                        tr("Available", "Свободен")
                    } else {
                        tr("Offline", "Неактивен")
                    },
                    13. * s,
                    pal.muted,
                );
            }
            let rail = x - 11. * s;
            p.vline(rail, top..=bottom, Stroke::new(s, pal.grid(28)));
            for mark in [0., crate::scale::UNITY, 1.] {
                p.hline(
                    rail + 19. * s..=rail + 26. * s,
                    lerp(bottom..=top, mark),
                    Stroke::new(s, pal.line),
                );
            }
            if let Some(t) = position {
                p.rect_stroke(
                    Rect::from_center_size(pos2(rail, lerp(bottom..=top, t)), vec2(27., 8.) * s),
                    3. * s,
                    Stroke::new(s, pal.track),
                    StrokeKind::Inside,
                );
            }
            continue;
        }

        let mut pan = None;
        if c.stereo {
            let reset = reset_button(
                ui,
                Id::new(("reset-pan", i)),
                at(97.),
                tr("Center pan", "Панорама по центру"),
                c.pan.abs() < 0.005,
                s,
            );
            let center = at(121.);
            let half = (step * 0.5 - 24. * s).min(55. * s);
            let line = Rect::from_center_size(center, vec2(half * 2., 20. * s));
            let drag = ui
                .interact(line, Id::new(("pan", i)), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::ResizeHorizontal);
            if drag.dragged() || drag.clicked() {
                m.pan_target = (!master).then(|| c.key.clone());
            }
            if reset || drag.double_clicked() {
                pan = Some(0.);
            } else if (drag.dragged() || drag.clicked())
                && let Some(pos) = drag.interact_pointer_pos()
            {
                let v = if drag.dragged() {
                    crate::curve::horizontal(
                        &drag,
                        0.5 + 0.5 * c.pan,
                        half * 2.,
                        app.session.prefs.fine,
                    ) * 2.
                        - 1.
                } else {
                    ((pos.x - center.x) / half).clamp(-1., 1.)
                };
                pan = Some(if v.abs() < 0.04 { 0. } else { v });
            }
            let v = pan.unwrap_or(c.pan);
            let display = crate::theme::glide(ui.ctx(), drag.id, v, pan.is_some());
            let dot = center + vec2(half * display, 0.);
            p.hline(line.x_range(), center.y, Stroke::new(s, pal.track));
            p.hline(
                dot.x.min(center.x)..=dot.x.max(center.x),
                center.y,
                Stroke::new(1.5 * s, pal.accent),
            );
            p.vline(
                center.x,
                center.y - 4. * s..=center.y + 4. * s,
                Stroke::new(s, pal.muted),
            );
            p.circle_filled(
                dot,
                4. * s,
                if drag.hovered() { pal.accent } else { pal.fg },
            );
            for (dx, txt) in [
                (-half - 12. * s, tr("L", "Л")),
                (half + 12. * s, tr("R", "П")),
            ] {
                text(
                    &p,
                    center + vec2(dx, 0.),
                    Align2::CENTER_CENTER,
                    txt,
                    10. * s,
                    pal.muted,
                );
            }
            let v = if v.abs() < 0.005 {
                tr("Pan  C", "Пан.  Ц").into()
            } else {
                format!(
                    "{}  {}{:.0}",
                    tr("Pan", "Пан."),
                    if v < 0. { tr("L", "Л") } else { tr("R", "П") },
                    v.abs() * 100.
                )
            };
            text(&p, at(97.), Align2::CENTER_CENTER, v, 13. * s, pal.muted);
        }
        let reset_level = reset_button(
            ui,
            Id::new(("reset-volume", i)),
            at(148.),
            tr("Reset volume to 0 dB", "Вернуть громкость к 0 дБ"),
            (60. * c.level.log10()).abs() < 0.05,
            s,
        );
        if reset_level {
            m.volume(i, 1., None, true);
        }
        let c = &m.strips[i];
        let t = crate::scale::position(c.level, master);
        let fx = x - 11. * s;
        let y = |v| lerp(bottom..=top, v);
        let unity = if master { 1. } else { crate::scale::UNITY };
        if !master {
            p.vline(
                fx,
                top..=y(unity),
                Stroke::new(2. * s, pal.accent.gamma_multiply(0.3)),
            );
        }
        for (db, caption) in [
            (12., "+12"),
            (6., "+6"),
            (0., "0"),
            (-5., "−5"),
            (-10., "−10"),
            (-20., "−20"),
            (-40., "−40"),
            (-80., "−∞"),
        ] {
            if master && db > 0. {
                continue;
            }
            let py = y(crate::scale::position(10f32.powf(db / 60.), master));
            let col = if db == 0. { pal.fg } else { pal.muted };
            p.hline(
                fx + 21. * s..=fx + if db == 0. { 32. } else { 27. } * s,
                py,
                Stroke::new(s, col),
            );
            p.text(
                pos2(fx + 36. * s, py),
                Align2::LEFT_CENTER,
                caption,
                FontId::monospace(11. * s),
                col,
            );
        }
        let hit = Rect::from_min_max(
            pos2(col.left() + 6. * s, top - 18. * s),
            pos2(col.right() - 6. * s, bottom + 18. * s),
        );
        let resp = ui
            .interact(hit, Id::new(("volume", i)), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::ResizeVertical);
        if layout.overflow() {
            resp.clone().on_hover_text(tr(
                "Scroll to browse channels · Alt + scroll to adjust volume",
                "Колесо — прокрутка каналов · Alt + колесо — громкость",
            ));
        }
        let ink = if c.muted { pal.muted } else { color };
        p.text(
            at(148.),
            Align2::CENTER_CENTER,
            level_label(c.level),
            FontId::monospace(14. * s),
            if c.level > 1. && !c.muted {
                C::from_rgb(223, 166, 81)
            } else {
                ink
            },
        );
        crate::curve::fader(
            &p,
            Rect::from_min_max(pos2(fx - 20. * s, top), pos2(fx + 20. * s, bottom)),
            crate::theme::glide(ui.ctx(), resp.id, t, reset_level || resp.dragged()),
            unity,
            ink,
            crate::theme::motion(
                ui.ctx(),
                resp.id.with("thumb"),
                resp.hovered() || master,
                0.115,
            ),
            s,
        );
        if let Some(v) = position {
            let picked = c.picked || (v - t).abs() <= 0.015;
            if !picked {
                p.circle_filled(pos2(x - 33. * s, lerp(bottom..=top, v)), 3. * s, pal.accent);
            }
            let hint = if picked {
                "MIDI"
            } else if v < t {
                tr("Up", "Вверх")
            } else {
                tr("Down", "Вниз")
            };
            text(
                &p,
                pos2(x, bottom + 26. * s),
                Align2::CENTER_CENTER,
                format!("{} {}", hint, level_label(crate::scale::level(v, master))),
                12. * s,
                pal.muted,
            );
        }
        let y = r.bottom() - 65. * s;
        if master {
            text(
                &p,
                pos2(x, y),
                Align2::CENTER_CENTER,
                tr("Output", "Выход"),
                13. * s,
                pal.muted,
            );
            text(
                &p,
                pos2(x, y + 30. * s),
                Align2::CENTER_CENTER,
                tr("System", "Система"),
                15. * s,
                pal.fg,
            );
        } else {
            text(
                &p,
                pos2(x, y),
                Align2::CENTER_CENTER,
                tr("Route to", "Выход"),
                13. * s,
                pal.muted,
            );
            let current = if m.state.matrix.sends.contains_key(&c.key) {
                tr("I/O matrix", "Матрица")
            } else {
                m.sinks
                    .iter()
                    .find(|dest| dest.destination == c.destination)
                    .map_or(tr("Mixed", "Разные"), |d| d.display_label())
            };
            if let Some(item) = choose(ui, row(y + 30. * s), n + 1 + i, current, &m.sinks, None, s)
            {
                route = Some((i, item.key));
            }
        }
        let mute = row(r.bottom() - 106. * s);
        let action = ui
            .interact(mute, Id::new(("channel-mute", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let red = C::from_rgb(235, 90, 75);
        p.rect_filled(
            mute,
            4. * s,
            if c.muted {
                red
            } else if action.hovered() {
                pal.hover
            } else {
                pal.surface
            },
        );
        p.rect_stroke(
            mute,
            4. * s,
            Stroke::new(s, if c.muted { red } else { pal.line }),
            StrokeKind::Inside,
        );
        text(
            &p,
            mute.center(),
            Align2::CENTER_CENTER,
            if c.muted {
                tr("Muted", "Заглушён")
            } else {
                tr("Mute", "Без звука")
            },
            14. * s,
            if c.muted { C::BLACK } else { pal.fg },
        );
        if action.clicked() {
            m.mute(i);
        }
        let scroll = if resp.hovered() && (!layout.overflow() || ui.input(|v| v.modifiers.alt)) {
            ui.input(|v| v.raw_scroll_delta.y.signum() * f32::from(v.raw_scroll_delta.y != 0.))
        } else {
            0.
        };
        if scroll != 0. {
            let delta = if app.session.prefs.fine != ui.input(|v| v.modifiers.shift) {
                0.1
            } else {
                0.5
            };
            let db = (60. * m.strips[i].level.log10()).max(-80.) + scroll * delta;
            m.volume(
                i,
                if db <= -80. { 0. } else { 10f32.powf(db / 60.) },
                None,
                true,
            );
        }
        if (resp.dragged() || resp.clicked())
            && let Some(at) = resp.interact_pointer_pos()
        {
            let absolute = (bottom - at.y) / (bottom - top);
            let value = if resp.dragged() {
                crate::curve::drag_position(
                    &resp,
                    t,
                    absolute,
                    bottom - top,
                    s,
                    app.session.prefs.fine,
                )
            } else {
                absolute
            };
            let level = if resp.double_clicked()
                || (value - unity).abs() < 0.008
                    && app.session.prefs.fine == ui.input(|v| v.modifiers.shift)
            {
                1.
            } else {
                crate::scale::level(value, master)
            };
            m.volume(i, level, None, true);
        }
        if let Some(value) = pan {
            m.pan(i, value);
        }
    }
    let allowed: Vec<_> = (0..n).map(|i| m.is_auto(i)).collect();
    if let Some((from, to)) =
        layout.drop_strip(ui, bank, &mut m.scroll, s, |a, b| allowed[a] && allowed[b])
    {
        m.swap_auto(from, to);
    }
    if let Some((i, key)) = route {
        m.route(i, &key);
    }
    if let Some((i, ch)) = assign {
        m.assign(i, ch);
    }
}

fn return_arrow(p: &Painter, center: Pos2, s: f32, color: C) {
    let pen = Stroke::new(1.35 * s, color);
    let tip = center + vec2(-5.4, -2.) * s;
    p.add(Shape::line(
        (0..=32)
            .map(|k| center + Vec2::angled((200. + 300. * k as f32 / 32.).to_radians()) * (5.7 * s))
            .collect(),
        pen,
    ));
    p.add(Shape::line(
        vec![tip + vec2(0., -4.5) * s, tip, tip + vec2(4.5, 0.) * s],
        pen,
    ));
}
pub(super) fn reset_action(ui: &mut Ui, r: Rect, id: &str, title: &str, s: f32) -> bool {
    let pal = crate::theme::palette(ui.ctx());
    let resp = ui
        .interact(r, ui.id().with(("reset", id)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), title));
    let hover = crate::theme::motion(ui.ctx(), resp.id, resp.hovered() || resp.has_focus(), 0.12);
    let ink = crate::theme::blend(pal.muted, pal.fg, hover);
    ui.painter()
        .rect_filled(r, 5. * s, pal.hover.gamma_multiply(hover));
    return_arrow(ui.painter(), r.left_center() + vec2(15. * s, 0.), s, ink);
    text(
        ui.painter(),
        r.left_center() + vec2(29. * s, 0.),
        Align2::LEFT_CENTER,
        title,
        14. * s,
        ink,
    );
    resp.clicked()
}

pub(super) fn reset_button(
    ui: &mut Ui,
    id: Id,
    center: Pos2,
    hint: &str,
    neutral: bool,
    s: f32,
) -> bool {
    let pal = crate::theme::palette(ui.ctx());
    let rect = Rect::from_center_size(center, vec2(102., 23.) * s);
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(hint);
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), hint));
    let hover = crate::theme::motion(
        ui.ctx(),
        id.with("reveal"),
        resp.hovered() || resp.has_focus(),
        0.11,
    );
    if hover > 0. {
        let p = ui.painter();
        p.rect_filled(rect, 4. * s, pal.hover.gamma_multiply(hover));
        return_arrow(
            p,
            center + vec2(42. * s, 0.),
            s,
            if neutral { pal.muted } else { pal.accent }.gamma_multiply(hover),
        );
    }
    resp.clicked()
}

#[test]
fn independent_reset_buttons_at_minimum_window_size() {
    let ctx = Context::default();
    let profile = crate::zoom::profile();
    let mut app = App {
        transport: Default::default(),
        session: Default::default(),
        eq: eq::Eq::new(&crate::zoom::FREQ),
        output: None,
        error: String::new(),
        mode: crate::Mode::Mix,
        mix: crate::mixer::Mixer::new(crate::zoom::FREQ.len(), false),
        mic: eq::Eq::new(&crate::zoom::MIC_FREQ),
        mic_output: None,
        journal: false,
        state: crate::Monitor::new(&profile),
        profile,
        source: Source::Replay(Default::default()),
        status: String::new(),
        next: std::time::Instant::now(),
    };
    app.session.prefs.expanded = true;
    app.mix.demo();
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(880., 600.));
    let frame = |app: &mut App, events| {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| crate::panel::show(ctx, app),
        );
    };
    let rect = |id| ctx.read_response(id).unwrap().rect;
    let click = |app: &mut App, id| {
        let button = rect(id);
        assert!(screen.contains_rect(button));
        let pos = button.center();
        for pressed in [true, false] {
            frame(
                app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    };
    frame(&mut app, vec![]);
    let master = app.mix.strips.len() - 1;
    for i in [0, master] {
        let pan = Id::new(("reset-pan", i));
        let level = Id::new(("reset-volume", i));
        let slider = rect(Id::new(("pan", i)));
        assert!(rect(pan).bottom() < slider.top());
        assert!(slider.bottom() < rect(level).top());
        assert!(rect(level).bottom() < rect(Id::new(("volume", i))).top());

        app.mix.mute(i);
        app.mix.pan(i, -0.75);
        app.mix.strips[i].picked = true;
        let before = app.mix.strips[i].level;
        click(&mut app, pan);
        assert_eq!(app.mix.strips[i].pan, 0.);
        assert_eq!(app.mix.strips[i].level, before);
        assert!(app.mix.strips[i].picked);
        app.mix.pan(i, 0.25);
        click(&mut app, level);
        assert_eq!(app.mix.strips[i].level, 1.);
        assert_eq!(app.mix.strips[i].pan, 0.25);
        assert!(!app.mix.strips[i].picked);
        assert!(app.mix.strips[i].muted);
        assert_eq!(app.mix.selected_pan(), Some(master));
    }
    assert_eq!(app.mix.state.levels.len(), 1);
    assert_eq!(app.mix.state.pans.len(), 1);
    assert_eq!(app.mix.strips[1].level, app.mix.apps[1].level);

    let master_position = rect(Id::new(("volume", master)));
    click(&mut app, Id::new("channel-add"));
    assert_eq!(app.mix.channel_count(), 9);
    let master_id = Id::new(("volume", 9usize));
    assert_eq!(rect(master_id), master_position);
    assert_eq!(app.mix.scroll.offset, 1.);
    assert!(screen.contains_rect(rect(Id::new(("pin", 8usize)))));
    let fader = Id::new(("volume", 2usize));
    let before = app.mix.strips[2].level;
    let wheel = |delta| {
        vec![
            Event::PointerMoved(rect(fader).center()),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    frame(&mut app, wheel(vec2(0., 8.)));
    assert!((0. ..1.).contains(&app.mix.scroll.offset));
    assert_eq!(app.mix.strips[2].level, before);
    let partial = app.mix.scroll.offset;
    frame(&mut app, wheel(vec2(5., 0.)));
    assert!(app.mix.scroll.offset < partial);
    assert_eq!(rect(master_id), master_position);
    let bar = rect(Id::new("mix-scroll"));
    let start = bar.center();
    let end = bar.left_center();
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(
        &mut app,
        vec![Event::PointerMoved(start), button(start, true)],
    );
    frame(&mut app, vec![Event::PointerMoved(end)]);
    frame(&mut app, vec![button(end, false)]);
    assert_eq!(app.mix.scroll.offset, 0.);
    assert_eq!(rect(master_id), master_position);
    click(&mut app, Id::new("channel-remove"));
    assert_eq!(app.mix.channel_count(), 8);
    assert_eq!(app.mix.scroll.offset, 0.);

    let mut panel = Id::NULL;
    let _ = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| panel = ui.id());
    });
    for mic in [false, true] {
        app.mode = if mic {
            crate::Mode::Mic
        } else {
            crate::Mode::Eq
        };
        let eq = if mic { &mut app.mic } else { &mut app.eq };
        eq.settings.master = 0.3;
        eq.settings.bands[0].enabled = false;
        eq.settings.bands[0].q = 2.5;
        eq.settings.bands[0].hz = 80.;
        for band in &mut eq.settings.bands {
            band.gain = -6.;
        }
        eq.picked.fill(true);
        let mut expected = eq.settings.clone();
        frame(&mut app, vec![]);
        let bank = panel.with(("eq-bank", mic, expected.bands.len()));
        for i in 0..=expected.bands.len() {
            let id = bank.with(("reset-gain", i));
            assert!(rect(id).bottom() < rect(bank.with(("eqf", i))).top());
            if let Some(band) = expected.bands.get_mut(i) {
                assert!(rect(bank.with(("band", i))).bottom() < rect(id).top());
                band.gain = 0.;
            } else {
                expected.master = 1.;
            }
            click(&mut app, id);
            let eq = if mic { &app.mic } else { &app.eq };
            assert_eq!(eq.settings, expected);
            assert!(!eq.picked[i]);
        }
        let master = rect(bank.with(("eqf", expected.bands.len())));
        let eq = if mic { &mut app.mic } else { &mut app.eq };
        assert!(eq.append_band());
        frame(&mut app, vec![]);
        let bank = panel.with(("eq-bank", mic, 9usize));
        assert_eq!(rect(bank.with(("eqf", 9usize))), master);
        assert!(rect(bank.with(("eqf", 8usize))).right() < master.left());
        let eq = if mic { &mut app.mic } else { &mut app.eq };
        assert_eq!(eq.scroll.offset, 1.);
        frame(
            &mut app,
            vec![
                Event::PointerMoved(master.center()),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(7., 0.),
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        let eq = if mic { &mut app.mic } else { &mut app.eq };
        assert!(eq.scroll.offset > 0. && eq.scroll.offset < 1.);
        eq.selected = 0;
        frame(&mut app, vec![]);
        let eq = if mic { &app.mic } else { &app.eq };
        assert_eq!(eq.scroll.offset, 0.);
        assert_eq!(rect(bank.with(("eqf", 9usize))), master);
    }
}

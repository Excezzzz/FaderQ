use crate::i18n::t as tr;
use crate::{
    App, Mode, Source,
    console::button,
    eq::{Eq, Fx},
    theme::palette,
};
use eframe::egui::*;

fn presets(mic: bool) -> [(&'static str, Fx); 6] {
    let dry = Fx::default();
    let room = Fx {
        highpass: if mic { 75. } else { 30. },
        reverb: 12.,
        decay: 0.72,
        predelay: 13.,
        damping: 7800.,
        limiter: true,
        ..dry
    };
    [
        (tr("Dry", "Без эффектов"), dry),
        (
            if mic {
                tr("Voice focus", "Чёткая речь")
            } else {
                tr("Dialogue", "Диалоги")
            },
            Fx {
                denoise: if mic { 70. } else { 0. },
                highpass: 78.,
                lowpass: 16000.,
                ratio: 2.5,
                threshold: -20.,
                attack: 8.,
                release: 140.,
                limit_release: 140.,
                limiter: true,
                ..dry
            },
        ),
        (
            tr("Low rumble cut", "Без гула"),
            Fx {
                highpass: if mic { 90. } else { 38. },
                ..dry
            },
        ),
        (
            tr("Night listening", "Ночной режим"),
            Fx {
                highpass: 50.,
                threshold: -26.,
                ratio: 3.,
                attack: 5.,
                release: 250.,
                limit_release: 250.,
                makeup: 3.,
                limiter: true,
                ceiling: -3.,
                ..dry
            },
        ),
        (tr("Studio room", "Студия"), room),
        (
            tr("Concert hall", "Концертный зал"),
            Fx {
                reverb: 21.,
                decay: 2.8,
                predelay: 38.,
                damping: 5300.,
                width: 122.,
                ..room
            },
        ),
    ]
}

pub(crate) fn select_preset(eq: &mut Eq, mic: bool, index: Option<usize>) {
    let options = presets(mic);
    let factory = options.iter().any(|(_, fx)| *fx == eq.settings.fx);
    if let Some(i) = index {
        if !factory {
            eq.custom.fx = Some(eq.settings.fx);
        }
        eq.settings.fx = options[i].1;
    } else if factory && let Some(fx) = eq.custom.fx {
        eq.settings.fx = fx;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Stage {
    Filters,
    Expander,
    Compressor,
    Reverb,
    Imaging,
    Limiter,
}
use Stage::*;

const STAGES: [Stage; 6] = [Filters, Expander, Compressor, Reverb, Imaging, Limiter];

impl Stage {
    fn title(self, mic: bool) -> &'static str {
        match self {
            Filters if mic => tr("Voice cleanup", "Очистка голоса"),
            Filters => tr("Filters", "Фильтры"),
            Expander => tr("Expander", "Экспандер"),
            Compressor => tr("Compressor", "Компрессор"),
            Imaging => tr("Stereo imaging", "Стереобаза"),
            Reverb => tr("Reverb", "Реверберация"),
            Limiter => tr("Peak limiter", "Лимитер"),
        }
    }

    fn active(self, f: &Fx, mic: bool) -> bool {
        match self {
            Filters => f.highpass > 0. || f.lowpass < 20000. || (mic && f.denoise > 0.),
            Expander => f.exp_ratio > 1.,
            Compressor => f.ratio > 1. || f.makeup != 0.,
            Imaging => f.stereo_width != 100. || f.mono_bass > 0.,
            Reverb => f.reverb > 0.,
            Limiter => f.limiter,
        }
    }

    fn reset(self, f: &mut Fx) {
        let d = Fx::default();
        match self {
            Filters => {
                f.highpass = d.highpass;
                f.lowpass = d.lowpass;
                f.denoise = d.denoise;
            }
            Expander => {
                f.exp_threshold = d.exp_threshold;
                f.exp_ratio = d.exp_ratio;
                f.exp_release = d.exp_release;
            }
            Compressor => {
                f.threshold = d.threshold;
                f.ratio = d.ratio;
                f.attack = d.attack;
                f.release = d.release;
                f.makeup = d.makeup;
            }
            Imaging => {
                f.stereo_width = d.stereo_width;
                f.mono_bass = d.mono_bass;
            }
            Reverb => {
                f.reverb = d.reverb;
                f.predelay = d.predelay;
                f.decay = d.decay;
                f.damping = d.damping;
                f.width = d.width;
            }
            Limiter => {
                f.limiter = d.limiter;
                f.ceiling = d.ceiling;
                f.limit_release = d.limit_release;
            }
        }
    }
}

// Keep the stored controls intact. Only the audio engine gets neutral values.
impl Fx {
    pub fn enable_calibrated_stages(&mut self) {
        for stage in [Filters, Compressor, Limiter] {
            self.bypassed[stage as usize] = false;
        }
    }
    pub fn applied(self) -> Fx {
        let mut f = self;
        for stage in STAGES {
            if self.bypassed[stage as usize] {
                match stage {
                    Filters | Imaging => stage.reset(&mut f),
                    Expander => f.exp_ratio = 1.,
                    Compressor => {
                        f.ratio = 1.;
                        f.makeup = 0.;
                    }
                    Reverb => f.reverb = 0.,
                    Limiter => f.limiter = false,
                }
            }
        }
        f
    }
}

fn transfer(stage: Stage, f: &Fx, input: f32) -> f32 {
    match stage {
        Expander => input - ((f.exp_threshold - input).max(0.) * (f.exp_ratio - 1.)).min(80.),
        Compressor => input - (input - f.threshold).max(0.) * (1. - f.ratio.recip()) + f.makeup,
        Limiter if f.limiter => input.min(f.ceiling),
        _ => input,
    }
}

fn dynamics(p: &Painter, r: Rect, s: f32, stage: Stage, f: &mut Fx, pointer: Option<Pos2>) {
    let pal = palette(p.ctx());
    let (min, max, step) = match stage {
        Expander => (-90., 0., 15),
        Compressor => (-72., 12., 12),
        _ => (-18., 6., 3),
    };
    let x = |v| lerp(r.x_range(), (v - min) / (max - min));
    let y = |v| lerp(r.bottom()..=r.top(), (v - min) / (max - min));
    for n in (min as i32..=max as i32).step_by(step) {
        let v = n as f32;
        let pen = Stroke::new(s, if n == 0 { pal.track } else { pal.line });
        p.hline(r.x_range(), y(v), pen);
        p.vline(x(v), r.y_range(), pen);
        p.text(
            pos2(r.left() - 10. * s, y(v)),
            Align2::RIGHT_CENTER,
            n.to_string(),
            FontId::monospace(12. * s),
            pal.muted,
        );
        p.text(
            pos2(x(v), r.bottom() + 18. * s),
            Align2::CENTER_CENTER,
            n.to_string(),
            FontId::monospace(12. * s),
            pal.muted,
        );
    }
    if let Some(pt) = pointer {
        let value = |t| (lerp(min..=max, t) * 10.).round() / 10.;
        match stage {
            Expander => f.exp_threshold = value(pt.x).clamp(-80., 0.),
            Compressor => f.threshold = value(pt.x).clamp(-60., 0.),
            _ => {
                f.ceiling = value(pt.y).clamp(-12., 0.);
                f.limiter = true;
            }
        }
    }
    let knee = match stage {
        Expander => f.exp_threshold,
        Compressor => f.threshold,
        _ => f.ceiling,
    };
    let plot = p.with_clip_rect(r);
    plot.line_segment([r.left_bottom(), r.right_top()], Stroke::new(s, pal.muted));
    if stage == Limiter {
        plot.hline(r.x_range(), y(knee), Stroke::new(s, pal.accent));
    } else {
        plot.vline(x(knee), r.y_range(), Stroke::new(s, pal.accent));
    }
    let point = |v| pos2(x(v), y(transfer(stage, f, v)));
    plot.add(Shape::line(
        (0..=360)
            .map(|i| point(lerp(min..=max, i as f32 / 360.)))
            .collect(),
        Stroke::new(2. * s, pal.fg),
    ));
    p.circle(
        r.clamp(point(knee)),
        5. * s,
        pal.accent,
        Stroke::new(1.5 * s, pal.bg),
    );
}

// Bilinear transform at the same 48 kHz reference rate as the EQ preview.
fn warp(hz: f32) -> f32 {
    (std::f32::consts::PI * hz / 48000.).tan()
}

fn side_percent(f: &Fx, hz: f32) -> f32 {
    f.stereo_width / (1. + (warp(f.mono_bass) / warp(hz)).powi(4)).sqrt()
}

fn frequency(
    p: &Painter,
    r: Rect,
    s: f32,
    f: &mut Fx,
    imaging: bool,
    pointer: Option<Pos2>,
    levels: Option<&[f32]>,
) {
    let pal = palette(p.ctx());
    let plot = p.with_clip_rect(r);
    let x = |hz: f32| lerp(r.x_range(), crate::eq::axis(hz.max(20.)));
    let y = |v: f32| {
        lerp(
            r.bottom()..=r.top(),
            if imaging { v / 200. } else { (v + 48.) / 54. },
        )
    };
    if let Some(pt) = pointer {
        let hz = if pt.x == 0. {
            0.
        } else {
            crate::eq::freq(pt.x).round()
        };
        if imaging {
            f.mono_bass = hz.min(300.);
            f.stereo_width = (pt.y * 200.).round();
        } else if hz < 500. {
            f.highpass = hz.min(250.);
        } else {
            f.lowpass = hz.clamp(1000., 20000.);
        }
    }
    for n in 0..=4 {
        let v = if imaging { n * 50 } else { (n - 4) * 12 };
        p.hline(
            r.x_range(),
            y(v as f32),
            Stroke::new(
                s,
                if imaging && n == 2 {
                    pal.muted
                } else {
                    pal.line
                },
            ),
        );
        p.text(
            pos2(r.left() - 10. * s, y(v as f32)),
            Align2::RIGHT_CENTER,
            v.to_string(),
            FontId::monospace(12. * s),
            pal.muted,
        );
    }
    for (hz, label) in [
        (20., "20"),
        (50., "50"),
        (100., "100"),
        (200., "200"),
        (500., "500"),
        (1000., "1k"),
        (2000., "2k"),
        (5000., "5k"),
        (10000., "10k"),
        (20000., "20k"),
    ] {
        p.vline(x(hz), r.y_range(), Stroke::new(s, pal.line));
        p.text(
            pos2(x(hz), r.bottom() + 18. * s),
            Align2::CENTER_CENTER,
            label,
            FontId::monospace(12. * s),
            pal.muted,
        );
    }
    if imaging {
        let point = |hz| pos2(x(hz), y(side_percent(f, hz)));
        plot.add(Shape::line(
            (0..=384)
                .map(|i| point(crate::eq::freq(i as f32 / 384.)))
                .collect(),
            Stroke::new(2. * s, pal.fg),
        ));
        plot.vline(x(f.mono_bass), r.y_range(), Stroke::new(s, pal.accent));
        plot.hline(
            r.x_range(),
            y(f.stereo_width),
            Stroke::new(s, pal.accent.gamma_multiply(0.55)),
        );
        p.circle(
            pos2(x(f.mono_bass), y(f.stereo_width)),
            5. * s,
            pal.accent,
            Stroke::new(1.5 * s, pal.bg),
        );
        return;
    }
    if let Some(levels) = levels {
        crate::curve::spectrum(&plot, r, s, levels);
    }
    let lo = warp(f.highpass);
    let hi = warp(f.lowpass);
    let point = |hz| {
        let w = warp(hz);
        let attenuation = (1. + (lo / w).powi(4))
            * if f.lowpass < 20000. {
                1. + (w / hi).powi(4)
            } else {
                1.
            };
        pos2(x(hz), y(-10. * attenuation.log10()))
    };
    plot.add(Shape::line(
        (0..=384)
            .map(|i| point(crate::eq::freq(i as f32 / 384.)))
            .collect(),
        Stroke::new(2. * s, pal.fg),
    ));
    for hz in [f.highpass, f.lowpass] {
        let node = point(hz.max(20.));
        p.circle(node, 5. * s, pal.accent, Stroke::new(1.5 * s, pal.bg));
    }
}

fn envelope(p: &Painter, r: Rect, s: f32, f: &mut Fx, pointer: Option<Pos2>) {
    let pal = palette(p.ctx());
    if let Some(pt) = pointer {
        f.reverb = (pt.y * 100.).round();
    }
    let start = f.predelay * 0.001;
    let end = (start + f.decay).max(1.).ceil();
    let scale = 100.;
    let x = |t| lerp(r.x_range(), t / end);
    let y = |v| lerp(r.bottom()..=r.top(), v);
    for n in 0..=4 {
        let v = n as f32 / 4.;
        p.hline(r.x_range(), y(v), Stroke::new(s, pal.line));
        p.text(
            pos2(r.left() - 10. * s, y(v)),
            Align2::RIGHT_CENTER,
            format!("{:.0}%", v * scale),
            FontId::monospace(12. * s),
            pal.muted,
        );
        p.vline(x(end * v), r.y_range(), Stroke::new(s, pal.line));
        p.text(
            pos2(x(end * v), r.bottom() + 18. * s),
            Align2::CENTER_CENTER,
            format!("{:.2}", end * v),
            FontId::monospace(12. * s),
            pal.muted,
        );
    }
    let top = pos2(x(start), y(f.reverb / scale));
    p.line_segment(
        [pos2(top.x, r.bottom()), top],
        Stroke::new(1.5 * s, pal.accent),
    );
    p.add(Shape::line(
        (0..=300)
            .map(|i| {
                let t = i as f32 / 300. * (end - start);
                pos2(
                    x(t + start),
                    y(f.reverb / scale * 10f32.powf(-3. * t / f.decay)),
                )
            })
            .collect(),
        Stroke::new(2. * s, pal.fg),
    ));
    p.circle(top, 5. * s, pal.accent, Stroke::new(2. * s, pal.bg));
}

pub fn show(ui: &mut Ui, app: &mut App, s: f32) {
    let pal = palette(ui.ctx());
    let p = ui.painter().clone();
    let r = ui.available_rect_before_wrap();
    let at = |x: f32, y: f32| r.min + vec2(x, y) * s;
    let w = r.width() / s;
    let h = r.height() / s;
    let rect = |x, y, l| Rect::from_min_size(at(x, y), vec2(l, 33.) * s);
    let text = |x, y, t: &str| {
        p.text(
            at(x, y),
            Align2::LEFT_CENTER,
            t,
            FontId::proportional(14. * s),
            pal.muted,
        );
    };
    p.text(
        at(0., 16.),
        Align2::LEFT_CENTER,
        tr("Effects", "Эффекты"),
        FontId::proportional(22. * s),
        pal.fg,
    );
    for (i, title) in [tr("Output", "Выход"), tr("Microphone", "Микрофон")]
        .iter()
        .enumerate()
    {
        if button(
            ui,
            rect(125. + i as f32 * 119., 0., 111.),
            title,
            app.session.mic_fx == (i == 1),
            s,
        )
        .clicked()
        {
            app.session.mic_fx = i == 1;
        }
    }
    let mic = app.session.mic_fx;
    let active = if mic {
        app.mic_output.is_some()
    } else {
        app.session.prefs.auto_eq
    };
    if !matches!(app.source, Source::Replay(_))
        && button(
            ui,
            rect(w - 158., 0., 158.),
            if mic {
                if active {
                    tr("Input on", "Вход включён")
                } else {
                    tr("Select input", "Выбрать вход")
                }
            } else if active {
                tr("Processing on", "Обработка включена")
            } else {
                tr("Enable output", "Включить выход")
            },
            active,
            s,
        )
        .clicked()
    {
        if mic {
            app.switch(Mode::Mic);
            return;
        }
        app.session.prefs.auto_eq = !active;
        app.session.next_audio = std::time::Instant::now();
        app.session.audio_error.clear();
    }
    let output = if mic { &app.mic_output } else { &app.output };
    let reduction = output.as_ref().map(|o| o.gain_reduction());
    let eq = if mic { &mut app.mic } else { &mut app.eq };
    if button(
        ui,
        rect(w - 272., 0., 105.),
        tr("Bypass all", "Обход всего"),
        eq.settings.bypass,
        s,
    )
    .on_hover_text(tr(
        "Bypass EQ and all effects",
        "Обойти эквалайзер и все эффекты",
    ))
    .clicked()
    {
        eq.settings.bypass ^= true;
    }
    let mut choice = crate::console::reset_action(
        ui,
        rect(w - 390., 0., 110.),
        "Reset FX",
        tr("Reset FX", "Сброс FX"),
        s,
    )
    .then_some(Some(0));
    let presets = presets(mic);
    let current = presets.iter().position(|(_, fx)| *fx == eq.settings.fx);
    let menu = rect(376., 0., 182.);
    let mut child = ui.new_child(UiBuilder::new().max_rect(menu));
    crate::theme::dropdown(&mut child, "fx-preset", menu, s)
        .selected_text(current.map_or(tr("Custom", "Свой"), |i| presets[i].0))
        .show_ui(&mut child, |ui| {
            for (i, (name, _)) in presets.iter().enumerate() {
                if ui.selectable_label(current == Some(i), *name).clicked() {
                    choice = Some(Some(i));
                }
            }
            if (current.is_none() || eq.custom.fx.is_some())
                && ui
                    .selectable_label(current.is_none(), tr("Custom", "Свой"))
                    .clicked()
            {
                choice = Some(None);
            }
        });
    if let Some(index) = choice {
        select_preset(eq, mic, index);
    }
    let f = &mut eq.settings.fx;
    let rack_id = Id::new(("fx-rack", &app.session.active, mic));
    let tab_id = Id::new(("fx-section", mic));
    let mut module =
        ui.data(|d| d.get_temp::<Stage>(tab_id))
            .unwrap_or(if mic { Filters } else { Compressor });
    let tw = w / STAGES.len() as f32;
    p.hline(r.x_range(), at(0., 86.).y, Stroke::new(s, pal.line));
    for (i, stage) in STAGES.into_iter().enumerate() {
        let x = tw * i as f32;
        let row = Rect::from_min_max(at(x, 45.), at(x + tw, 86.));
        let resp = ui
            .interact(row, tab_id.with(stage), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let title = stage.title(mic);
        resp.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::SelectableLabel,
                ui.is_enabled(),
                module == stage,
                title,
            )
        });
        if resp.clicked() {
            module = stage;
            ui.data_mut(|d| d.insert_temp(tab_id, stage));
        }
        let hover = crate::theme::motion(
            ui.ctx(),
            resp.id.with("hover"),
            resp.hovered() || resp.has_focus(),
            0.11,
        );
        let selected =
            crate::theme::motion(ui.ctx(), resp.id.with("selected"), stage == module, 0.14);
        if hover > 0. {
            p.rect_filled(row, 2., pal.hover.gamma_multiply(hover));
        }
        let ink = crate::theme::blend(pal.muted, pal.fg, selected.max(hover));
        p.text(
            at(x + 8., 65.),
            Align2::LEFT_CENTER,
            format!("{:02}", i + 1),
            FontId::monospace(12. * s),
            pal.muted,
        );
        p.text(
            at(x + 34., 65.),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(14. * s),
            ink,
        );
        let dot = at(x + tw - 15., 65.);
        if f.bypassed[stage as usize] {
            p.line_segment(
                [dot - vec2(4., 0.) * s, dot + vec2(4., 0.) * s],
                Stroke::new(2. * s, pal.muted),
            );
        } else if stage.active(f, mic) {
            p.circle_filled(dot, 3.4 * s, pal.accent);
        } else {
            p.circle_stroke(dot, 3.4 * s, Stroke::new(s, pal.track));
        }
    }
    let offset = crate::theme::transition(ui.ctx(), tab_id, module as usize as f32, 0.17) * tw;
    p.hline(
        at(offset, 0.).x..=at(offset + tw, 0.).x,
        at(0., 86.).y,
        Stroke::new(2. * s, pal.accent),
    );
    let split = w * 0.55;
    let col = split + 28.;
    let (graph, axis, hint) = match module {
        Filters => (
            tr("Filter response  /  dB", "АЧХ фильтров  /  дБ"),
            tr("Frequency  /  Hz", "Частота  /  Гц"),
            tr(
                "Drag the low or high cut. Both slopes are 12 dB/oct.",
                "Перетащите границу среза НЧ или ВЧ. Крутизна обоих — 12 дБ/окт.",
            ),
        ),
        Expander => (
            tr("Output  /  dBFS", "Выход  /  dBFS"),
            tr("Input  /  dBFS", "Вход  /  dBFS"),
            tr(
                "Drag the threshold. Quieter signals fall below the diagonal.",
                "Сдвиньте порог. Тихие сигналы окажутся ниже диагонали.",
            ),
        ),
        Compressor => (
            tr("Output  /  dBFS", "Выход  /  dBFS"),
            tr("Input  /  dBFS", "Вход  /  dBFS"),
            tr(
                "Drag the threshold to set where compression starts.",
                "Сдвиньте порог, чтобы задать начало компрессии.",
            ),
        ),
        Imaging => (
            tr("Side gain  /  %", "Уровень Side  /  %"),
            tr("Frequency  /  Hz", "Частота  /  Гц"),
            tr(
                "Drag left or right for mono bass and up or down for width.",
                "По горизонтали — частота баса в моно, по вертикали — ширина.",
            ),
        ),
        Reverb => (
            tr("Wet envelope  /  %", "Огибающая эффекта  /  %"),
            tr("Time  /  seconds", "Время  /  с"),
            tr(
                "Drag vertically for mix. Decay is the time to fall by 60 dB.",
                "По вертикали — доля эффекта. Затухание — время спада на 60 дБ.",
            ),
        ),
        Limiter => (
            tr("Output  /  dBFS", "Выход  /  dBFS"),
            tr("Input  /  dBFS", "Вход  /  dBFS"),
            tr(
                "Drag vertically to enable limiting and set the peak ceiling.",
                "Ведите вверх или вниз, чтобы включить лимитер и задать предел.",
            ),
        ),
    };
    for (x, title) in [(0., graph), (col, module.title(mic))] {
        p.text(
            at(x, 125.),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(16. * s),
            pal.fg,
        );
    }
    let bypass = &mut f.bypassed[module as usize];
    if button(
        ui,
        rect(w - 222., 108., 94.),
        if *bypass {
            tr("Bypassed", "В обход")
        } else {
            tr("Bypass", "Обход")
        },
        *bypass,
        s,
    )
    .on_hover_text(tr(
        "Bypass this stage and keep its controls in the profile.",
        "Обойти этот эффект, сохранив его настройки в профиле.",
    ))
    .clicked()
    {
        *bypass ^= true;
    }
    if crate::console::reset_action(
        ui,
        rect(w - 116., 108., 116.),
        "Reset stage",
        tr("Reset stage", "Сброс"),
        s,
    ) {
        module.reset(f);
        f.bypassed[module as usize] = false;
    }
    text(col, 165., hint);
    p.vline(
        at(split, 0.).x,
        at(0., 110.).y..=at(0., h - 72.).y,
        Stroke::new(s, pal.line),
    );
    let area = Rect::from_min_max(at(49., 174.), at(split - 35., h - 133.));
    let edit = ui
        .interact(
            area.expand(6. * s),
            rack_id.with(module),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(match module {
            Limiter | Reverb => CursorIcon::ResizeVertical,
            Imaging => CursorIcon::Crosshair,
            _ => CursorIcon::ResizeHorizontal,
        });
    // Keep the grabbed filter edge even if the pointer crosses the other half.
    let low_edge = ui
        .input(|i| i.pointer.press_origin())
        .or_else(|| edit.interact_pointer_pos())
        .is_some_and(|pos| pos.x < lerp(area.x_range(), crate::eq::axis(500.)));
    let pointer = edit
        .interact_pointer_pos()
        .filter(|_| edit.clicked() || edit.dragged())
        .map(|pt| {
            pos2(
                {
                    let t = ((pt.x - area.left()) / area.width()).clamp(0., 1.);
                    match module {
                        Filters if low_edge => t.min(crate::eq::axis(250.)),
                        Filters => t.max(crate::eq::axis(1000.)),
                        _ => t,
                    }
                },
                ((area.bottom() - pt.y) / area.height()).clamp(0., 1.),
            )
        });
    match module {
        Filters | Imaging => frequency(
            &p,
            area,
            s,
            f,
            module == Imaging,
            pointer,
            app.session.analyzer.levels(),
        ),
        Reverb => envelope(&p, area, s, f, pointer),
        _ => dynamics(&p, area, s, module, f, pointer),
    }
    p.text(
        area.center_bottom() + vec2(0., 46.) * s,
        Align2::CENTER_CENTER,
        axis,
        FontId::proportional(13. * s),
        pal.muted,
    );
    let step = ((h - 315.) / 4.).clamp(38., 72.);
    text(split - 358., 125., tr("Total reduction", "Ослабление"));
    let bar = Rect::from_min_size(at(split - 242., 121.), vec2(144., 8.) * s);
    p.rect_filled(bar, 1., pal.line);
    if let Some(db) = reduction {
        p.rect_filled(
            Rect::from_min_max(
                pos2(
                    bar.right() - bar.width() * (db / 24.).clamp(0., 1.),
                    bar.top(),
                ),
                bar.max,
            ),
            1.,
            pal.accent,
        );
    }
    p.text(
        at(split - 20., 125.),
        Align2::RIGHT_CENTER,
        reduction.map_or(tr("— dB", "— дБ").into(), |v| {
            format!("{v:.1}{}", tr(" dB", " дБ"))
        }),
        FontId::monospace(13. * s),
        pal.fg,
    );
    let field = |ui: &mut Ui,
                 n: f32,
                 (name, label): (&'static str, &'static str),
                 v: &mut f32,
                 (low, high, init): (f32, f32, f32),
                 unit: &str| {
        let y = 214. + n * step;
        text(col, y, tr(name, label));
        let rail = Rect::from_min_max(at(col + 120., y - 13.), at(w - 112., y + 13.));
        let drag = ui
            .interact(
                rail,
                Id::new(("fx", mic, module, name)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::ResizeHorizontal);
        let quantum = if name == "Decay" {
            0.01
        } else if high >= 100. {
            1.
        } else {
            0.1
        };
        if drag.double_clicked() {
            *v = init;
        } else if (drag.clicked() || drag.dragged())
            && let Some(pt) = drag.interact_pointer_pos()
        {
            *v = ((lerp(
                low..=high,
                if drag.dragged() {
                    crate::curve::horizontal(
                        &drag,
                        (*v - low) / (high - low),
                        rail.width(),
                        app.session.prefs.fine,
                    )
                } else {
                    ((pt.x - rail.left()) / rail.width()).clamp(0., 1.)
                },
            ) / quantum)
                .round()
                * quantum)
                .clamp(low, high);
        }
        let x = |val: f32| lerp(rail.x_range(), (val - low) / (high - low));
        let value = crate::theme::glide(ui.ctx(), drag.id, *v, drag.dragged());
        let base = x(init);
        p.hline(
            rail.x_range(),
            rail.center().y,
            Stroke::new(2. * s, pal.line),
        );
        p.hline(
            base.min(x(value))..=base.max(x(value)),
            rail.center().y,
            Stroke::new(2. * s, pal.accent),
        );
        p.circle_filled(pos2(x(value), rail.center().y), 4.5 * s, pal.fg);
        let mut sub = ui.new_child(
            UiBuilder::new()
                .max_rect(rect(w - 94., y - 14., 94.))
                .id_salt((rack_id, module, name)),
        );
        sub.spacing_mut().interact_size = vec2(94., 28.) * s;
        sub.style_mut().override_font_id = Some(FontId::monospace(13. * s));
        sub.add(
            DragValue::new(v)
                .speed(quantum)
                .range(low..=high)
                .fixed_decimals(if quantum < 0.1 {
                    2
                } else {
                    usize::from(quantum < 1.)
                })
                .suffix(unit),
        );
    };
    match module {
        Filters => {
            field(
                ui,
                0.,
                ("Low cut", "Срез НЧ"),
                &mut f.highpass,
                (0., 250., 0.),
                tr(" Hz", " Гц"),
            );
            field(
                ui,
                1.,
                ("High cut", "Срез ВЧ"),
                &mut f.lowpass,
                (1000., 20000., 20000.),
                tr(" Hz", " Гц"),
            );
            if mic {
                field(
                    ui,
                    2.,
                    ("RNNoise", "RNNoise"),
                    &mut f.denoise,
                    (0., 100., 0.),
                    " %",
                );
                text(
                    col,
                    214. + step * 3.,
                    if f.denoise > 0. {
                        tr(
                            "RNNoise enabled   /   30 ms latency at 48 kHz",
                            "RNNoise включён   /   Задержка 30 мс при 48 кГц",
                        )
                    } else {
                        tr(
                            "RNNoise off   /   Increase to suppress background noise",
                            "RNNoise выключен   /   Увеличьте значение для подавления шума",
                        )
                    },
                );
            } else {
                text(
                    col,
                    214. + step * 2.,
                    tr(
                        "12 dB/octave   ·   Set to 0 Hz and 20 kHz to disable.",
                        "12 дБ/окт.   ·   Для отключения задайте 0 Гц и 20 кГц.",
                    ),
                );
            }
        }
        Expander => {
            field(
                ui,
                0.,
                ("Threshold", "Порог"),
                &mut f.exp_threshold,
                (-80., 0., -50.),
                tr(" dB", " дБ"),
            );
            field(
                ui,
                1.,
                ("Ratio", "Отношение"),
                &mut f.exp_ratio,
                (1., 8., 1.),
                " : 1",
            );
            field(
                ui,
                2.,
                ("Release", "Спад"),
                &mut f.exp_release,
                (20., 1000., 180.),
                tr(" ms", " мс"),
            );
            text(
                col,
                214. + step * 3.,
                tr(
                    "Downward expansion   /   1 ms attack   /   80 dB max cut",
                    "Экспандер   /   Атака 1 мс   /   Ослабление до 80 дБ",
                ),
            );
        }
        Imaging => {
            field(
                ui,
                0.,
                ("Width", "Ширина"),
                &mut f.stereo_width,
                (0., 200., 100.),
                " %",
            );
            field(
                ui,
                1.,
                ("Mono bass", "Бас в моно"),
                &mut f.mono_bass,
                (0., 300., 0.),
                tr(" Hz", " Гц"),
            );
            text(
                col,
                214. + step * 2.,
                tr(
                    "Mid stays at unity. Width scales the Side channel.",
                    "Ширина меняет уровень Side. Уровень Mid остаётся прежним.",
                ),
            );
            text(
                col,
                214. + step * 3.,
                tr(
                    "0% is mono. Set mono bass to 0 Hz to disable the cut.",
                    "0% — моно. При 0 Гц бас остаётся в стерео.",
                ),
            );
        }
        Compressor => {
            field(
                ui,
                0.,
                ("Threshold", "Порог"),
                &mut f.threshold,
                (-60., 0., -18.),
                tr(" dB", " дБ"),
            );
            field(
                ui,
                1.,
                ("Ratio", "Отношение"),
                &mut f.ratio,
                (1., 12., 1.),
                " : 1",
            );
            field(
                ui,
                2.,
                ("Attack", "Атака"),
                &mut f.attack,
                (1., 100., 10.),
                tr(" ms", " мс"),
            );
            field(
                ui,
                3.,
                ("Release", "Спад"),
                &mut f.release,
                (20., 1000., 120.),
                tr(" ms", " мс"),
            );
            field(
                ui,
                4.,
                ("Makeup", "Компенсация"),
                &mut f.makeup,
                (-12., 12., 0.),
                tr(" dB", " дБ"),
            );
        }
        Reverb => {
            field(
                ui,
                0.,
                ("Mix", "Доля эффекта"),
                &mut f.reverb,
                (0., 100., 0.),
                " %",
            );
            field(
                ui,
                1.,
                ("Pre-delay", "Предзадержка"),
                &mut f.predelay,
                (0., 120., 18.),
                tr(" ms", " мс"),
            );
            field(
                ui,
                2.,
                ("Decay", "Затухание"),
                &mut f.decay,
                (0.2, 6., 1.4),
                tr(" s", " с"),
            );
            field(
                ui,
                3.,
                ("Damping", "Гашение ВЧ"),
                &mut f.damping,
                (1000., 18000., 6500.),
                tr(" Hz", " Гц"),
            );
            field(
                ui,
                4.,
                ("Stereo width", "Стереобаза"),
                &mut f.width,
                (0., 150., 100.),
                " %",
            );
        }
        Limiter => {
            text(col, 214., tr("Peak limiter", "Лимитер"));
            if button(
                ui,
                rect(w - 94., 198., 94.),
                if f.limiter {
                    tr("On", "Вкл.")
                } else {
                    tr("Off", "Выкл.")
                },
                f.limiter,
                s,
            )
            .clicked()
            {
                f.limiter ^= true;
            }
            field(
                ui,
                1.,
                ("Ceiling", "Предел"),
                &mut f.ceiling,
                (-12., 0., -1.),
                tr(" dB", " дБ"),
            );
            field(
                ui,
                2.,
                ("Release", "Спад"),
                &mut f.limit_release,
                (20., 1000., 120.),
                tr(" ms", " мс"),
            );
            text(
                col,
                214. + step * 3.,
                tr(
                    "Sample peak ceiling applies before Master.",
                    "Лимитер ограничивает пики отсчётов до мастер-фейдера.",
                ),
            );
        }
    }
    p.hline(r.x_range(), at(0., h - 46.).y, Stroke::new(s, pal.line));
    if let Some(stats) = app.session.analyzer.stereo() {
        crate::panel::stereo_readout(&p, at(w, h - 21.), s, stats);
    }
}
#[test]
fn transfer_curve() {
    let mut fx = Fx {
        threshold: -20.,
        ratio: 4.,
        makeup: 2.,
        ..Fx::default()
    };
    assert_eq!(transfer(Compressor, &fx, -12.), -16.);
    fx.limiter = true;
    fx.ceiling = -8.;
    fx.ratio = 1.;
    assert_eq!(transfer(Limiter, &fx, -3.), -8.);
}

#[test]
fn custom_fx_survives_factory_presets_and_dry() {
    for mic in [false, true] {
        let mut eq = Eq::new(&[200.]);
        eq.settings.master = 0.6;
        eq.settings.bands[0].gain = -4.;
        eq.settings.bypass = true;
        eq.settings.muted = true;
        select_preset(&mut eq, mic, Some(1));
        assert!(eq.custom.fx.is_none());
        eq.settings.fx.reverb = 28.;
        let custom = eq.settings.clone();
        for i in [3, 5, 0] {
            select_preset(&mut eq, mic, Some(i));
            assert_eq!(eq.settings.fx, presets(mic)[i].1);
        }
        assert_eq!(eq.settings.fx, Fx::default());
        select_preset(&mut eq, mic, None);
        assert_eq!(eq.settings, custom);
        eq.settings.fx.release = 180.;
        select_preset(&mut eq, mic, Some(0));
        select_preset(&mut eq, mic, None);
        assert_eq!(eq.settings.fx.release, 180.);
    }
}

#[test]
fn preset_routing_and_independent_resets() {
    for mic in [false, true] {
        let options = presets(mic);
        let mut f = options[1].1;
        assert_eq!(f.denoise > 0., mic);
        assert!(f.limiter && f.ratio > 1.);
        Filters.reset(&mut f);
        assert_eq!(f.denoise, 0.);
        assert_eq!(f.lowpass, 20000.);
        assert_eq!(f.ratio, 2.5);
        for (_, mut f) in options {
            if !mic {
                assert_eq!(f.denoise, 0.);
            }
            for stage in STAGES {
                stage.reset(&mut f);
            }
            assert_eq!(f, Fx::default());
        }
    }
}

#[test]
fn expander_and_side_response() {
    let mut f = Fx {
        exp_ratio: 3.,
        mono_bass: 120.,
        stereo_width: 150.,
        ..Fx::default()
    };
    assert_eq!(transfer(Expander, &f, -40.), -40.);
    assert_eq!(transfer(Expander, &f, -60.), -80.);
    assert_eq!(transfer(Expander, &f, -100.), -180.);
    assert!((side_percent(&f, 120.) - 150. / 2f32.sqrt()).abs() < 0.001);
    assert!(side_percent(&f, 20.) < 5.);
    assert!((side_percent(&f, 2000.) - 150.).abs() < 0.01);
    Imaging.reset(&mut f);
    assert_eq!(side_percent(&f, 20.), 100.);
    assert_eq!(f.exp_ratio, 3.);
    Expander.reset(&mut f);
    assert_eq!(f, Fx::default());
}

#[test]
fn bypass_keeps_edits_and_independent_releases() {
    let mut rack = Fx {
        exp_ratio: 2.,
        highpass: 80.,
        denoise: 50.,
        makeup: 2.,
        ratio: 3.,
        release: 300.,
        reverb: 12.,
        stereo_width: 130.,
        mono_bass: 120.,
        limiter: true,
        ..Fx::default()
    };
    for stage in STAGES {
        rack.bypassed[stage as usize] = true;
        let applied = rack.applied();
        for other in STAGES {
            assert_eq!(other.active(&applied, true), other != stage);
        }
        assert_eq!(applied.release, 300.);
        assert_eq!(applied.limit_release, 120.);
        rack.bypassed[stage as usize] = false;
        assert_eq!(rack.applied(), rack);
    }
    rack.bypassed[Expander as usize] = true;
    rack.bypassed[Imaging as usize] = true;
    rack.exp_ratio = 5.;
    assert_eq!(rack.applied().exp_ratio, 1.);
    rack.bypassed[Expander as usize] = false;
    assert_eq!(rack.applied().exp_ratio, 5.);
    assert_eq!(rack.applied().stereo_width, 100.);
    rack.bypassed[Imaging as usize] = false;
    assert_eq!(rack.applied().mono_bass, 120.);
}

#[test]
fn edit_effects_without_audio() {
    let ctx = Context::default();
    let profile = crate::zoom::profile();
    let mut app = App {
        transport: Default::default(),
        session: Default::default(),
        eq: Eq::new(&crate::zoom::FREQ),
        output: None,
        error: String::new(),
        mode: Mode::Effects,
        mix: crate::mixer::Mixer::new(8, false),
        mic: Eq::new(&crate::zoom::MIC_FREQ),
        mic_output: None,
        journal: false,
        state: crate::Monitor::new(&profile),
        profile,
        source: Source::Replay(Default::default()),
        status: String::new(),
        next: std::time::Instant::now(),
    };
    let frame = |app: &mut App, events| {
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1116., 678.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| show(ui, app, 1.));
            },
        );
    };
    let click = |app: &mut App, x, y| {
        let pos = pos2(x, y);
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
    click(&mut app, 270., 65.);
    click(&mut app, 314., 300.);
    assert_eq!(app.eq.settings.fx.exp_threshold, -45.);
    click(&mut app, 830., 286.);
    let ratio = app.eq.settings.fx.exp_ratio;
    assert!(ratio > 1.);
    click(&mut app, 930., 125.);
    let persisted = serde_json::to_string(&app.eq.settings.fx).unwrap();
    app.eq.settings.fx = serde_json::from_str(&persisted).unwrap();
    assert_eq!(app.eq.settings.fx.exp_ratio, ratio);
    assert_eq!(app.eq.settings.fx.applied().exp_ratio, 1.);
    click(&mut app, 290., 16.);
    click(&mut app, 840., 65.);
    click(&mut app, 180., 260.);
    assert!(app.mic.settings.fx.mono_bass > 0.);
    assert!(app.mic.settings.fx.stereo_width > 100.);
    assert_eq!(app.eq.settings.fx.mono_bass, 0.);
    click(&mut app, 1050., 125.);
    assert_eq!(app.mic.settings.fx, Fx::default());
    click(&mut app, 170., 16.);
    click(&mut app, 930., 125.);
    assert_eq!(app.eq.settings.fx.applied().exp_ratio, ratio);
}

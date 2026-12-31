use crate::i18n::t as tr;
use crate::{
    App, Mode,
    eq::{self, Eq},
};
use eframe::egui::{Color32 as C, *};
fn label(p: &Painter, at: Pos2, text: impl ToString, size: f32, c: C) {
    p.text(
        at,
        Align2::CENTER_CENTER,
        text.to_string(),
        FontId::proportional(size),
        c,
    );
}
fn grid(p: &Painter, area: Rect, s: f32, range: f32) {
    let pal = crate::theme::palette(p.ctx());
    for n in 1..=20 {
        for factor in [10., 100., 1000.] {
            if !(n < 10 || matches!(n, 10 | 20) && factor == 1000.) {
                continue;
            }
            let f = n as f32 * factor;
            if f < 20. {
                continue;
            }
            let x = area.left() + area.width() * eq::axis(f);
            let major = matches!(n, 1 | 2 | 5 | 10 | 20);
            p.vline(
                x,
                area.y_range(),
                Stroke::new(s, pal.grid(if major { 25 } else { 10 })),
            );
            if major {
                label(
                    p,
                    pos2(x, area.bottom() + 18. * s),
                    if f >= 1000. {
                        format!("{}k", f / 1000.)
                    } else {
                        f.to_string()
                    },
                    13. * s,
                    pal.muted,
                );
            }
        }
    }
    for i in -4..=4 {
        let y = area.center().y - area.height() * i as f32 / 8.;
        let db = i as f32 * range / 4.;
        p.hline(
            area.x_range(),
            y,
            Stroke::new(s, pal.grid(if i == 0 { 70 } else { 15 })),
        );
        label(
            p,
            pos2(area.right() + 27. * s, y),
            if i == 0 {
                "0".into()
            } else {
                format!("{db:+.0}")
            },
            12. * s,
            pal.muted,
        );
    }
}
#[derive(Clone, Default)]
struct ResponseCache {
    bands: Vec<eq::Band>,
    anchors: Vec<f32>,
    departures: Vec<(Pos2, f64)>,
    projection: Option<(Rect, f32)>,
    points: Vec<Pos2>,
}

const GAIN_RANGE: f32 = 12.;

impl ResponseCache {
    fn update(&mut self, settings: &eq::Settings) {
        if self.bands != settings.bands {
            self.projection = None;
            self.bands.clone_from(&settings.bands);
            self.anchors.clear();
            self.anchors.extend(self.bands.iter().map(|b| b.gain));
        }
    }

    fn path(&mut self, area: Rect, pixels: f32) -> Vec<Pos2> {
        let key = (area, pixels);
        if self.projection != Some(key) {
            self.project(area, pixels);
            self.projection = Some(key);
        }
        self.points.clone()
    }

    // Control spline in log frequency, independent of DSP summation and headroom.
    // Sort only the drawing order so crossing handles never swaps MIDI channels.
    fn project(&mut self, area: Rect, pixels: f32) {
        let mut knots: Vec<_> = self
            .bands
            .iter()
            .filter(|b| b.enabled)
            .map(|b| (eq::axis(b.hz), b.gain, b.q))
            .collect();
        knots.sort_by(|a, b| a.0.total_cmp(&b.0));
        let points = &mut self.points;
        points.clear();
        let point = |x, gain| {
            pos2(
                lerp(area.x_range(), x),
                area.center().y - gain * area.height() / (2. * GAIN_RANGE),
            )
        };
        let Some(&(first, _, _)) = knots.first() else {
            points.extend([point(0., 0.), point(1., 0.)]);
            return;
        };
        let last = knots.last().unwrap().0;
        // Outside the outer handles follow the bell down to its natural tail.
        let tail = |x: f32, k: (f32, f32, f32)| {
            let b = eq::Band {
                hz: eq::freq(k.0),
                gain: k.1,
                q: k.2,
                enabled: true,
            };
            point(x, b.db(eq::freq(x)))
        };
        let steps = |span: f32| ((span * pixels).ceil() as usize).max(1);
        let n = steps(first);
        for j in 0..n {
            points.push(tail(first * j as f32 / n as f32, knots[0]));
        }
        points.push(point(first, knots[0].1));
        // Harmonic mean slopes keep a common tangent without ringing at extrema.
        let tangent = |i: usize| {
            if i == 0 || i + 1 == knots.len() {
                return 0.;
            }
            let (x, y, _) = knots[i];
            let (l, a, _) = knots[i - 1];
            let (r, b, _) = knots[i + 1];
            if x <= l || r <= x {
                return 0.;
            }
            let u = (y - a) / (x - l);
            let v = (b - y) / (r - x);
            if u * v <= 0. {
                0.
            } else {
                2. * u * v / (u + v)
            }
        };
        // A higher Q shortens the horizontal Bezier handle at that band.
        let reach = |q: f32| (1. / (3. * q.sqrt())).clamp(0.055, 0.49);
        for (i, pair) in knots.windows(2).enumerate() {
            let [(x, a, q), (end, b, r)] = [pair[0], pair[1]];
            let span = end - x;
            let left = span * reach(q);
            let right = span * reach(r);
            let c = a + left * tangent(i);
            let d = b - right * tangent(i + 1);
            let n = steps(span);
            for j in 1..n {
                let t = j as f32 / n as f32;
                let u = 1. - t;
                let cubic =
                    |a, b, c, d| u * u * u * a + 3. * u * t * (u * b + t * c) + t * t * t * d;
                points.push(point(
                    cubic(x, x + left, end - right, end),
                    cubic(a, c, d, b),
                ));
            }
            points.push(point(end, b));
        }
        let n = steps(1. - last);
        for j in 1..=n {
            points.push(tail(
                lerp(last..=1., j as f32 / n as f32),
                *knots.last().unwrap(),
            ));
        }
    }
}

fn band_values(area: Rect, at: Pos2) -> (f32, f32) {
    let hz = eq::freq(remap_clamp(at.x, area.x_range(), 0.0..=1.0)).round();
    let gain = remap_clamp(at.y, area.y_range(), GAIN_RANGE..=-GAIN_RANGE);
    (hz, (gain * 10.).round() / 10.)
}

fn add_button(ui: &mut Ui, inspector: Rect, s: f32, enabled: bool) -> bool {
    let pal = crate::theme::palette(ui.ctx());
    let center = inspector.right_center() - vec2(29. * s, 0.);
    let rect = Rect::from_center_size(center, Vec2::splat(34. * s));
    let resp = ui.interact(
        rect,
        ui.id().with("append-band"),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(tr("Add band at the end", "Добавить полосу в конец"))
    } else {
        resp.on_hover_text(format!(
            "{} {}",
            tr("Band limit:", "Максимум полос:"),
            eq::MAX_BANDS
        ))
    };
    resp.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            enabled,
            tr("Add band", "Добавить полосу"),
        )
    });
    let hot = crate::theme::motion(
        ui.ctx(),
        resp.id,
        enabled && (resp.hovered() || resp.has_focus()),
        0.1,
    );
    let ink = if enabled { pal.accent } else { pal.muted };
    let p = ui.painter();
    p.rect_filled(rect, 7. * s, ink.gamma_multiply(0.10 + 0.12 * hot));
    for v in [vec2(7., 0.), vec2(0., 7.)] {
        p.line_segment([center - v * s, center + v * s], Stroke::new(1.9 * s, ink));
    }
    enabled && resp.clicked()
}

pub fn graph(ui: &mut Ui, r: Rect, eq: &mut Eq, s: f32, fine: bool, spectrum: Option<&[f32]>) {
    let pal = crate::theme::palette(ui.ctx());
    let p = ui.painter().clone();
    let inspector = Rect::from_min_max(pos2(r.left(), r.bottom() - 58. * s), r.max);
    let r = Rect::from_min_max(r.min, inspector.right_top());
    let area = Rect::from_min_max(r.min + vec2(25., 27.) * s, r.max - vec2(55., 41.) * s);
    let id = ui.id().with("response-cache");
    let display = |settings: &eq::Settings, ctx: &Context, changed: bool| {
        let mut visual = settings.clone();
        let direct = changed || ctx.input(|v| v.pointer.primary_down());
        for (i, b) in visual.bands.iter_mut().enumerate() {
            b.gain = crate::theme::glide(ctx, id.with(("gain", i)), b.gain, direct);
        }
        visual
    };
    let before = eq.settings.clone();
    let mut cache = ui.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<ResponseCache>(id)));
    let count = before.bands.len();
    let controls = id.with(count);
    cache.update(&display(&eq.settings, ui.ctx(), cache.bands.len() != count));
    let range = GAIN_RANGE;
    let x = |f: f32| area.left() + area.width() * eq::axis(f);
    let y = |db: f32| area.center().y - db * area.height() / (2. * range);
    let mut hovered = None;
    let canvas = ui.interact(area, controls.with("canvas"), Sense::click_and_drag());
    let mut add = canvas.interact_pointer_pos().filter(|&pos| {
        canvas.clicked_by(PointerButton::Primary)
            && area.contains(pos)
            && count < eq::MAX_BANDS
            && !Popup::is_any_open(ui.ctx())
    });
    let mut remove = None;
    let mut reveal = false;
    let last_click = id.with("last-point-click");
    if canvas.clicked() {
        ui.data_mut(|d| d.remove::<usize>(last_click));
    }
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        eq.editor = false;
    }
    for (i, b) in eq.settings.bands.iter_mut().enumerate() {
        let at = pos2(
            x(b.hz),
            y(cache.anchors[i]).clamp(area.top(), area.bottom()),
        );
        let hit = Rect::from_center_size(at, Vec2::splat(30. * s));
        if add.is_some_and(|pos| hit.contains(pos)) {
            add = None;
        }
        let resp = ui
            .interact(hit, controls.with(("point", i)), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Grab);
        let dragging = resp.dragged_by(PointerButton::Primary);
        if resp.clicked() || dragging {
            reveal = true;
            eq.selected = i;
            eq.editor = true;
        }
        if resp.clicked_by(PointerButton::Secondary) && !Popup::is_any_open(ui.ctx()) {
            remove = Some((i, at));
        }
        if dragging && let Some(at) = resp.interact_pointer_pos() {
            let origin = ui.input(|v| v.pointer.press_origin().unwrap_or(at));
            let handle = pos2(x(b.hz), y(cache.anchors[i]));
            let fine = resp.ctx.input(|v| v.modifiers.shift) != fine;
            let point = ui.data_mut(|d| {
                let drag =
                    d.get_temp_mut_or_insert_with(resp.id.with("origin"), || (handle, origin));
                if resp.drag_started() {
                    *drag = (handle, origin);
                }
                drag.0 += (at - drag.1) * if fine { 0.1 } else { 1. };
                drag.1 = at;
                drag.0
            });
            (b.hz, b.gain) = band_values(area, point);
            eq.picked[i] = false;
        }
        if resp.hovered() {
            hovered = Some(i);
            let scroll = ui.input(|v| v.raw_scroll_delta.y);
            if scroll != 0. {
                b.q = (b.q * (scroll * 0.003).exp()).clamp(0.2, 10.);
                reveal = true;
                eq.selected = i;
                eq.editor = true;
            }
        }
        if resp.clicked() {
            // egui counts clicks across widgets, including the click that added a point.
            if resp.double_clicked() && ui.data(|d| d.get_temp::<usize>(last_click)) == Some(i) {
                b.gain = 0.;
                eq.picked[i] = false;
            }
            ui.data_mut(|d| d.insert_temp(last_click, i));
        }
    }
    if reveal {
        eq.reveal_selected();
    }
    let now = ui.input(|v| v.time);
    let append = add_button(ui, inspector, s, count < eq::MAX_BANDS);
    let added = if let Some((i, at)) = remove {
        if eq.remove_band(i) {
            cache.departures.push((at, now));
            hovered = None;
        }
        false
    } else if append {
        eq.append_band()
    } else if let Some(at) = add {
        let (hz, gain) = band_values(area, at);
        eq.add_band(hz, gain)
    } else {
        false
    };
    if count != eq.settings.bands.len() {
        ui.data_mut(|d| d.remove::<usize>(last_click));
        ui.ctx().request_repaint();
    }
    if added {
        crate::theme::transition(ui.ctx(), id.with(("appear", eq.selected)), 0., 0.);
    }
    p.rect_stroke(
        r.union(inspector),
        9. * s,
        Stroke::new(1_f32, pal.line),
        StrokeKind::Inside,
    );
    editor(ui, inspector, eq, s, fine);
    // Apply node and inspector edits before painting this frame.
    if eq.settings != before {
        cache.update(&display(
            &eq.settings,
            ui.ctx(),
            count != eq.settings.bands.len(),
        ));
    }
    let plot = p.with_clip_rect(area);
    grid(&p, area, s, range);
    if let Some(levels) = spectrum {
        self::spectrum(&plot, area, s, levels);
    }
    let bypass = eq.settings.bypass;
    let sum = if bypass {
        pal.muted
    } else if ui.visuals().dark_mode {
        C::WHITE
    } else {
        pal.fg
    };
    let stroke = Stroke::new(1.85 * s, sum);
    let points = cache.path(area, area.width() * ui.ctx().pixels_per_point());
    plot.add(Shape::line(points, stroke));
    for (i, b) in eq.settings.bands.iter().enumerate() {
        let at = pos2(
            x(b.hz),
            y(cache.anchors[i]).clamp(area.top(), area.bottom()),
        );
        let active = eq.selected == i || hovered == Some(i);
        let focus = crate::theme::motion(ui.ctx(), id.with(("point-focus", i)), active, 0.145);
        let c = if !b.enabled || bypass {
            pal.muted
        } else {
            crate::theme::blend(pal.fg, pal.accent, focus)
        };
        let appear = crate::theme::transition(ui.ctx(), id.with(("appear", i)), 1., 0.135);
        let (fill, outline) = if b.enabled && !bypass {
            (c, pal.bg)
        } else {
            (pal.bg, c)
        };
        p.circle(
            at,
            (5. + 2. * focus) * s * appear,
            fill.gamma_multiply(appear),
            Stroke::new(1.6 * s, outline.gamma_multiply(appear)),
        );
    }
    let duration = ui.ctx().style().animation_time;
    cache.departures.retain(|&(at, start)| {
        if duration <= 0. {
            return false;
        }
        let t = ((now - start) as f32 / duration).clamp(0., 1.);
        if t >= 1. {
            return false;
        }
        let fade = (1. - t).powi(2);
        let radius = (6. + 13. * (1. - fade)) * s;
        p.circle(
            at,
            radius,
            pal.accent.gamma_multiply(0.45 * fade),
            Stroke::new(1.8 * s, pal.accent.gamma_multiply(fade)),
        );
        ui.ctx().request_repaint();
        true
    });
    ui.data_mut(|d| *d.get_temp_mut_or_default(id) = cache);
}
fn editor(ui: &mut Ui, r: Rect, eq: &mut Eq, s: f32, fine: bool) {
    let pal = crate::theme::palette(ui.ctx());
    let i = eq.selected;
    let c = pal.accent;
    let p = ui.painter().clone();
    p.hline(r.x_range(), r.top(), Stroke::new(1_f32, pal.line));
    if i >= eq.settings.bands.len() {
        label(
            &p,
            r.center(),
            tr(
                "Click the graph or + to add a band",
                "Чтобы добавить полосу, нажмите на график или «+»",
            ),
            14. * s,
            pal.muted,
        );
        return;
    }
    let s = s.min(r.width() / 1116.);
    let controls = ui.id().with(("band-controls", eq.settings.bands.len(), i));
    let reset = Rect::from_center_size(r.right_center() - vec2(106. * s, 0.), vec2(104., 32.) * s);
    let menu = Rect::from_center_size(r.right_center() - vec2(229. * s, 0.), vec2(124., 32.) * s);
    let bound = eq.fader(i);
    let caption = |slot: Option<usize>| {
        slot.map_or_else(
            || tr("Unassigned", "Не назначен").to_owned(),
            |f| format!("{} {}", tr("Fader", "Фейдер"), f + 1),
        )
    };
    let mut child = ui.new_child(UiBuilder::new().id_salt(controls).max_rect(menu));
    crate::theme::dropdown(&mut child, "hardware-fader", menu, s)
        .selected_text(RichText::new(caption(bound)).size(14. * s).color(pal.fg))
        .show_ui(&mut child, |ui| {
            for slot in std::iter::once(None).chain((0..eq::FADER_SLOTS).map(Some)) {
                if ui.selectable_label(slot == bound, caption(slot)).clicked() {
                    if slot != bound {
                        eq.bind(i, slot);
                    }
                    ui.close();
                }
            }
        });
    if crate::console::reset_action(ui, reset, "Reset band", tr("Reset band", "Сброс"), s) {
        eq.reset_channel(i);
    }
    let number = eq.strip_index(i) + 1;
    let b = &mut eq.settings.bands[i];
    let power = Rect::from_center_size(r.left_center() + vec2(69. * s, 0.), vec2(110., 34.) * s);
    let toggle = ui
        .interact(power, controls.with("power"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if toggle.clicked() {
        b.enabled = !b.enabled;
    }
    if toggle.hovered() {
        p.rect_filled(power, 6. * s, pal.hover);
    }
    let c = if b.enabled { c } else { pal.muted };
    p.circle(
        power.left_center() + vec2(13. * s, 0.),
        4. * s,
        if b.enabled { c } else { pal.bg },
        Stroke::new(s, c),
    );
    p.text(
        power.left_center() + vec2(27. * s, 0.),
        Align2::LEFT_CENTER,
        format!("{} {number:02}", tr("Band", "Полоса")),
        FontId::proportional(15. * s),
        c,
    );
    for (j, title, value, range) in [
        (0, tr("Frequency", "Частота"), &mut b.hz, 20.0..=20000.0),
        (1, tr("Gain", "Усиление"), &mut b.gain, -12.0..=12.0),
        (2, "Q", &mut b.q, 0.2..=10.0),
    ] {
        let edges = [
            r.left() + 125. * s,
            r.center().x - 137. * s,
            r.center().x + 120. * s,
            menu.left() - 5. * s,
        ];
        let left = edges[j];
        let step = edges[j + 1] - left;
        let y = r.center().y;
        p.vline(
            left,
            y - 12. * s..=y + 12. * s,
            Stroke::new(1_f32, pal.line),
        );
        p.text(
            pos2(left + 18. * s, y),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(14. * s),
            pal.muted,
        );
        let size = vec2(if j == 2 { 62. } else { 99. }, 28.) * s;
        let rect = Rect::from_center_size(pos2(left + step - size.x / 2. - 10. * s, y), size);
        let track = Rect::from_min_max(
            pos2(left + [97., 91., 39.][j] * s, y - 15. * s),
            pos2(rect.left() - 12. * s, y + 15. * s),
        );
        let resp = ui
            .interact(track, controls.with(("track", j)), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::ResizeHorizontal);
        let mut t = match j {
            0 => eq::axis(*value),
            1 => (*value + 12.) / 24.,
            _ => (*value / 0.2).ln() / 50f32.ln(),
        };
        let delta = if resp.hovered() {
            ui.input(|v| v.raw_scroll_delta.y) / 1200.
        } else {
            0.
        };
        let click = resp
            .interact_pointer_pos()
            .filter(|_| resp.clicked_by(PointerButton::Primary));
        let dragging = resp.dragged_by(PointerButton::Primary);
        if click.is_some() || dragging || delta != 0. {
            t = if let Some(at) = click {
                (at.x - track.left()) / track.width()
            } else if dragging {
                horizontal(&resp, t, track.width(), fine)
            } else {
                t + delta * ui.input(|v| if v.modifiers.shift != fine { 0.1 } else { 1. })
            };
            t = t.clamp(0., 1.);
            *value = match j {
                0 => eq::freq(t).round(),
                1 => t * 24. - 12.,
                _ => 0.2 * 50f32.powf(t),
            };
            eq.editor = true;
            if j == 1 {
                eq.picked[i] = false;
            }
        }
        let x = lerp(track.x_range(), t);
        let start = if j == 1 {
            track.center().x
        } else {
            track.left()
        };
        p.hline(track.x_range(), y, Stroke::new(2. * s, pal.line));
        p.hline(start.min(x)..=start.max(x), y, Stroke::new(2. * s, pal.fg));
        p.circle_filled(pos2(x, y), 5. * s, if resp.hovered() { c } else { pal.fg });
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt((controls, j))
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.style_mut().override_font_id = Some(FontId::monospace(14. * s));
        child.visuals_mut().override_text_color = Some(pal.fg);
        let speed = if j == 0 {
            (*value * 0.006).max(1.)
        } else if j == 1 {
            0.1
        } else {
            0.02
        };
        if child
            .add_sized(
                size,
                DragValue::new(value)
                    .speed(speed)
                    .range(range)
                    .fixed_decimals(j)
                    .suffix([tr(" Hz", " Гц"), tr(" dB", " дБ"), ""][j])
                    .custom_formatter(move |v, _| match j {
                        0 => format!("{v:.0}"),
                        1 if v.abs() < 0.05 => "0.0".into(),
                        1 => format!("{v:+.1}"),
                        _ => format!("{v:.2}"),
                    }),
            )
            .changed()
        {
            eq.editor = true;
            if j == 1 {
                eq.picked[i] = false;
            }
        }
    }
}

// Use successive pointer coordinates rather than frame deltas: a second egui
// layout pass must not replay motion or round the previous value again.
pub(crate) fn drag_position(
    response: &Response,
    current: f32,
    absolute: f32,
    height: f32,
    s: f32,
    fine: bool,
) -> f32 {
    let (shift, origin) = response
        .ctx
        .input(|i| (i.modifiers.shift, i.pointer.press_origin()));
    let precise = fine != shift;
    let Some(now) = response.interact_pointer_pos() else {
        return current;
    };
    let origin = origin.unwrap_or(now);
    let id = response.id.with("drag");
    response.ctx.data_mut(|d| {
        let state = d.get_temp_mut_or_insert_with(id, || (current, origin));
        if response.drag_started() {
            let press = absolute - (origin.y - now.y) / height;
            *state = (
                if precise || (press - current).abs() * height <= 7. * s {
                    current
                } else {
                    press
                },
                origin,
            );
        }
        state.0 += (state.1.y - now.y) / height * if precise { 0.1 } else { 1. };
        state.1 = now;
        state.0.clamp(0., 1.)
    })
}

pub(crate) fn horizontal(response: &Response, current: f32, width: f32, fine: bool) -> f32 {
    let (shift, origin) = response
        .ctx
        .input(|i| (i.modifiers.shift, i.pointer.press_origin()));
    let Some(now) = response.interact_pointer_pos() else {
        return current;
    };
    let origin = origin.unwrap_or(now);
    response.ctx.data_mut(|d| {
        let state =
            d.get_temp_mut_or_insert_with(response.id.with("horizontal"), || (current, origin));
        if response.drag_started() {
            *state = (current, origin);
        }
        state.0 += (now.x - state.1.x) / width.max(1.) * if shift != fine { 0.1 } else { 1. };
        state.1 = now;
        state.0.clamp(0., 1.)
    })
}

// Only the thumb eases. The DSP, pickup, and readout always use the exact target.
fn thumb_position(ctx: &Context, id: Id, target: f32, direct: bool) -> f32 {
    crate::theme::glide(ctx, id, target, direct)
}

pub fn bank(ui: &mut Ui, r: Rect, app: &mut App, s: f32) {
    let pal = crate::theme::palette(ui.ctx());
    let mic = app.mode == Mode::Mic;
    let eq = if mic { &mut app.mic } else { &mut app.eq };
    let count = eq.settings.bands.len();
    let id = ui.id().with(("eq-bank", mic, count));
    let order = eq.strip_order();
    let selected = order.iter().position(|v| *v == Some(eq.selected));
    let layout = eq.scroll.layout(
        ui,
        ui.id().with(("eq-scroll", mic)),
        r,
        order.len(),
        selected,
        s,
    );
    let width = layout.width;
    let s = s.min(width / 112.).min(r.height() / 155.);
    let direct = ui.input(|v| v.pointer.primary_down());
    for (slot, x, clip) in layout.columns(ui.clip_rect()) {
        ui.set_clip_rect(clip);
        let p = ui.painter().clone();
        let master = slot == order.len();
        if let crate::Source::Device(Some(live)) = &app.source
            && (master || slot < eq::FADER_SLOTS)
            && app
                .transport
                .midi
                .fader_bound(&live.name, &app.profile, (!master).then_some(slot))
        {
            crate::console::midi_zone(
                ui,
                Rect::from_center_size(pos2(x, r.center().y), vec2(width, r.height())),
                s,
            );
        }
        let i = if master {
            count
        } else if let Some(i) = order[slot] {
            i
        } else {
            label(
                &p,
                pos2(x, r.top() + 14. * s),
                format!("{} {}", tr("Fader", "Фейдер"), slot + 1),
                14. * s,
                pal.muted,
            );
            label(
                &p,
                pos2(x, r.top() + 39. * s),
                tr("Free", "Свободен"),
                12. * s,
                pal.muted,
            );
            p.vline(
                x,
                r.top() + 65. * s..=r.bottom() - 50. * s,
                Stroke::new(s, pal.line),
            );
            continue;
        };
        let mut r = r;
        if !master && layout.overflow() {
            r.max.y -= 14. * s;
        }
        let hardware = if master {
            app.profile.extra.master
        } else {
            eq.fader(i)
        };
        let band = eq.settings.bands.get(i).copied();
        let c = if master {
            pal.fg
        } else if band.is_some_and(|b| !b.enabled) {
            pal.muted
        } else {
            if eq.selected == i { pal.accent } else { pal.fg }
        };
        let top = r.top() + 65. * s;
        let bottom = r.bottom() - 36. * s;
        let center = pos2(x, r.top() + 14. * s);
        let head = Rect::from_center_size(center, vec2(width - 6. * s, 24. * s));
        let sel = !master && eq.selected == i;
        let lit = app
            .profile
            .panel
            .as_ref()
            .and_then(|a| hardware.and_then(|slot| a.status.get(slot)))
            .is_some_and(|keys| {
                keys.iter().any(|&k| {
                    app.state.held.contains(&(0, k)) || app.state.flashes.contains_key(&(0, k))
                })
            });
        let strip = Rect::from_min_max(
            pos2(x - width / 2. + 3. * s, r.top()),
            pos2(x + width / 2. - 3. * s, r.bottom()),
        );
        let focus = crate::theme::motion(ui.ctx(), id.with(("band-focus", i)), sel, 0.14);
        if focus > 0. || lit {
            p.rect_filled(
                strip,
                7. * s,
                if lit {
                    pal.line
                } else {
                    crate::theme::blend(pal.bg, pal.surface, focus)
                },
            );
        }
        if master {
            p.vline(
                strip.left(),
                strip.y_range().shrink(8. * s),
                Stroke::new(1_f32, pal.line),
            );
        }
        let name = band.map_or_else(
            || {
                if mic {
                    tr("Mic Out", "Выход").into()
                } else {
                    tr("Master", "Мастер").into()
                }
            },
            |b| {
                if b.hz >= 1000. {
                    format!("{} {}", (b.hz / 10.).round() / 100., tr("kHz", "кГц"))
                } else {
                    format!("{}{}", b.hz.round(), tr(" Hz", " Гц"))
                }
            },
        );
        p.text(
            center,
            Align2::CENTER_CENTER,
            &name,
            FontId::proportional(16. * s),
            if sel { c } else { pal.fg },
        );
        if !master {
            let resp = ui
                .interact(head, id.with(("band", i)), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::Grab);
            crate::console::drag_header(&resp, id, slot, &name);
            if resp.clicked() {
                eq.editor = !sel || !eq.editor;
                eq.selected = i;
            }
            if resp.secondary_clicked() {
                eq.settings.bands[i].enabled = !eq.settings.bands[i].enabled;
            }
        }
        let y = |v: f32| lerp(bottom..=top, v);
        let hit = Rect::from_min_max(
            pos2(x - width * 0.42, top - 12. * s),
            pos2(x + width * 0.42, bottom + 12. * s),
        );
        let response = ui
            .interact(hit, id.with(("eqf", i)), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::ResizeVertical);
        if (response.dragged_by(PointerButton::Primary) || response.clicked())
            && let Some(at) = response.interact_pointer_pos()
        {
            if !master {
                eq.selected = i;
                eq.editor = false;
            }
            let absolute = (bottom - at.y) / (bottom - top);
            let target = if response.dragged() {
                drag_position(
                    &response,
                    eq.target(i),
                    absolute,
                    bottom - top,
                    s,
                    app.session.prefs.fine,
                )
            } else {
                absolute
            };
            eq.set(i, target);
            eq.picked[i] = false;
        }
        let readout = pos2(x, r.top() + 39. * s);
        let reset = crate::console::reset_button(
            ui,
            id.with(("reset-gain", i)),
            readout,
            if master {
                tr("Reset master to 100%", "Вернуть общую громкость к 100%")
            } else {
                tr("Reset gain to 0 dB", "Вернуть усиление к 0 дБ")
            },
            band.map_or(eq.settings.master == 1., |b| b.gain.abs() < 0.05),
            s,
        );
        let mut reset_gain = reset || response.double_clicked();
        response.context_menu(|ui| {
            if !master
                && ui
                    .button(tr("Reset gain to 0 dB", "Вернуть усиление к 0 дБ"))
                    .clicked()
            {
                reset_gain = true;
                ui.close();
            }
            if ui
                .button(if master {
                    tr("Reset master to 100%", "Вернуть общую громкость к 100%")
                } else {
                    tr("Reset entire band", "Сбросить все параметры полосы")
                })
                .clicked()
            {
                eq.reset_channel(i);
                ui.close();
            }
        });
        if reset_gain {
            eq.set(i, if master { 1. } else { 0.5 });
            eq.picked[i] = false;
        }
        let band = eq.settings.bands.get(i).copied();
        let t = eq.target(i);
        label(
            &p,
            readout,
            band.map_or_else(
                || format!("{:.0}%", 100. * t),
                |b| {
                    if !b.enabled {
                        tr("Off", "Выкл.").into()
                    } else if b.gain.abs() < 0.05 {
                        tr("0 dB", "0 дБ").into()
                    } else {
                        format!("{:+.1}{}", b.gain, tr(" dB", " дБ"))
                    }
                },
            ),
            14. * s,
            if sel { c } else { pal.muted },
        );
        let shown = thumb_position(ui.ctx(), response.id, t, direct || reset_gain);
        fader(
            &p,
            Rect::from_min_max(pos2(x - 22. * s, top), pos2(x + 22. * s, bottom)),
            shown,
            if master { 0. } else { 0.5 },
            c,
            crate::theme::motion(
                ui.ctx(),
                response.id.with("thumb"),
                sel || response.hovered(),
                0.115,
            ),
            s,
        );

        if !master {
            if sel {
                for (v, caption) in [(1., "+12"), (0.5, "0"), (0., "−12")] {
                    p.text(
                        pos2(x + 31. * s, y(v)),
                        Align2::LEFT_CENTER,
                        caption,
                        FontId::monospace(10.5 * s),
                        if v == 0.5 {
                            pal.muted
                        } else {
                            pal.muted.gamma_multiply(0.78)
                        },
                    );
                }
            }
            p.hline(x - 28. * s..=x - 21. * s, y(0.5), Stroke::new(s, pal.muted));
        }
        let physical = hardware
            .and_then(|slot| app.state.values.get(slot))
            .copied()
            .filter(|_| !app.session.unfocused)
            .and_then(eq::position);
        let hint = if let Some(v) = physical {
            if !eq.picked[i] {
                p.circle_filled(pos2(x - 35. * s, y(v)), 3. * s, c);
            }
            format!(
                "{} {:.0}%",
                if eq.picked[i] || (v - t).abs() <= 0.015 {
                    "MIDI"
                } else if v < t {
                    tr("Up", "Вверх")
                } else {
                    tr("Down", "Вниз")
                },
                v * 100.
            )
        } else if master {
            String::new()
        } else {
            format!("Q  {:.2}", band.unwrap().q)
        };
        label(
            &p,
            pos2(x, r.bottom() - 13. * s),
            hint,
            12. * s,
            if eq.picked[i] { c } else { pal.muted },
        );
    }
    if let Some((from, to)) = layout.drop_strip(ui, id, &mut eq.scroll, s, |_, _| true)
        && let Some(i) = order[from]
    {
        eq.selected = i;
        if to < eq::FADER_SLOTS {
            eq.bind(i, Some(to));
        } else if let Some(j) = order[to] {
            if from < eq::FADER_SLOTS {
                eq.bind(j, Some(from));
            } else {
                eq.settings.bands.swap(i, j);
                eq.selected = j;
                eq.sync_bands();
            }
        }
        eq.reveal_selected();
    }
}

pub fn fader(p: &Painter, r: Rect, t: f32, base: f32, c: C, focus: f32, s: f32) {
    let pal = crate::theme::palette(p.ctx());
    let (x, top, bottom) = (r.center().x, r.top(), r.bottom());
    let y = |v: f32| lerp(bottom..=top, v);
    p.vline(x, top..=bottom, Stroke::new(1.5 * s, pal.track));
    let start = y(base);
    let end = y(t);
    p.vline(x, start.min(end)..=start.max(end), Stroke::new(2. * s, c));
    if base != 1. && base != crate::scale::UNITY {
        for v in [0., 0.5, 1.] {
            p.hline(
                x + 20. * s..=x + 24. * s,
                y(v),
                Stroke::new(1_f32, pal.track),
            );
        }
    }
    let thumb = Rect::from_center_size(pos2(x, end), vec2(28. + 4. * focus, 7.) * s);
    p.rect_filled(thumb.expand(2. * s), 5. * s, pal.bg);
    p.rect_filled(thumb, 4. * s, c);
}

// Uniform cubic B-spline in log frequency, C2 at every join. Shape the
// display envelope locally so narrow tones retain their prominence. The
// underlying FFT and the two channel meters always use unsmoothed bins.
fn spectrum_points(area: Rect, levels: &[f32], steps: usize) -> Vec<Pos2> {
    if levels.is_empty() {
        return Vec::new();
    }
    let n = levels.len();
    let mut knots = Vec::with_capacity(n + 4);
    let at = |i: usize| {
        // Round the shoulders of sharp peaks on the logarithmic frequency grid.
        let mut v = levels[i];
        for (d, falloff) in [(1, 4.), (2, 14.), (3, 30.), (4, 53.)] {
            let neighbor = levels[i.saturating_sub(d)].max(levels[(i + d).min(n - 1)]);
            v = v.max(neighbor - falloff / 90.);
        }
        v
    };
    knots.extend([at(0); 2]);
    knots.extend((0..n).map(at));
    knots.extend([at(n - 1); 2]);
    let steps = steps.max(2).next_multiple_of(2);
    let count = n * steps;
    (0..=count)
        .map(|j| {
            let index = j + steps / 2;
            let k = index / steps;
            let t = (index % steps) as f32 / steps as f32;
            let u = 1. - t;
            let y = (u * u * u * knots[k]
                + (4. - 6. * t * t + 3. * t * t * t) * knots[k + 1]
                + (4. - 6. * u * u + 3. * u * u * u) * knots[k + 2]
                + t * t * t * knots[k + 3])
                / 6.;
            pos2(
                lerp(area.x_range(), j as f32 / count as f32),
                area.bottom() - area.height() * y.clamp(0., 1.),
            )
        })
        .collect()
}

pub fn spectrum(plot: &Painter, area: Rect, s: f32, levels: &[f32]) {
    if levels.is_empty() || !area.is_positive() || levels.iter().all(|&v| v <= 0.) {
        return;
    }
    let steps = (area.width() * plot.ctx().pixels_per_point() / levels.len() as f32)
        .ceil()
        .clamp(2., 12.) as usize;
    plot.add(Shape::line(
        spectrum_points(area, levels, steps),
        Stroke::new(1.35 * s, C::from_gray(128)),
    ));
}

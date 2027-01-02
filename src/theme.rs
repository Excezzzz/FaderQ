use eframe::egui::{Color32 as C, Context, Stroke, Visuals};
pub fn bank_outline(
    p: &eframe::egui::Painter,
    row: eframe::egui::Rect,
    count: usize,
    width: f32,
    s: f32,
    accent: C,
    bound: impl Fn(usize) -> bool,
) {
    let mut start = None;
    for i in 0..=count {
        if i < count && bound(i) {
            start.get_or_insert(i);
        } else if let Some(first) = start.take() {
            strip_outline(
                p,
                row.with_min_x(row.left() + first as f32 * width)
                    .with_max_x(row.left() + i as f32 * width),
                s,
                accent,
            );
        }
    }
}

pub fn strip_outline(p: &eframe::egui::Painter, rect: eframe::egui::Rect, s: f32, accent: C) {
    use eframe::egui::{StrokeKind, vec2};
    let inset = (3. * s).max(2.);
    p.rect_stroke(
        rect.shrink2(vec2(inset, 1.)),
        (8. * s).max(5.),
        Stroke::new(1.0_f32, accent.gamma_multiply(0.68)),
        StrokeKind::Inside,
    );
}

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub bg: C,
    pub fg: C,
    pub muted: C,
    pub line: C,
    pub surface: C,
    pub accent: C,
    pub track: C,
    pub hover: C,
}
impl Palette {
    fn new(light: bool) -> Self {
        if light {
            Self {
                bg: C::WHITE,
                fg: C::from_gray(18),
                muted: C::from_gray(91),
                line: C::from_gray(219),
                surface: C::from_gray(243),
                accent: C::from_rgb(6, 113, 73),
                track: C::from_gray(194),
                hover: C::from_gray(232),
            }
        } else {
            Self {
                bg: C::BLACK,
                fg: C::from_gray(242),
                muted: C::from_gray(168),
                line: C::from_gray(43),
                surface: C::from_gray(18),
                accent: C::from_rgb(77, 212, 150),
                track: C::from_gray(63),
                hover: C::from_gray(24),
            }
        }
    }
    #[cfg(target_os = "linux")]
    pub fn grid(&self, alpha: u8) -> C {
        if self.bg.r() < 118 {
            C::from_white_alpha(alpha)
        } else {
            C::from_black_alpha(alpha)
        }
    }
}
pub const COLORS: [(&str, [u8; 3]); 9] = [
    ("Silver", [221, 225, 230]),
    ("Ice", [117, 197, 255]),
    ("Iris", [167, 151, 255]),
    ("Orchid", [218, 149, 255]),
    ("Rose", [255, 139, 174]),
    ("Coral", [255, 148, 101]),
    ("Amber", [247, 196, 83]),
    ("Mint", [77, 212, 150]),
    ("Aqua", [77, 220, 217]),
];
pub fn default_accent() -> [u8; 3] {
    COLORS[1].1
}

fn luminance(color: C) -> f32 {
    let c = Rgba::from(color);
    0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
}

pub fn accent(rgb: [u8; 3], light: bool) -> C {
    let [r, g, b] = rgb;
    let color = C::from_rgb(r, g, b);
    // Keep colored text legible even for a custom near-black or near-white choice.
    let fg = if light { C::BLACK } else { C::WHITE };
    let mut result = color;
    for i in 1..=24 {
        let l = luminance(result);
        if (light && l <= 0.12) || (!light && l >= 0.28) {
            break;
        }
        result = blend(color, fg, i as f32 / 24.);
    }
    result
}

pub fn palette(ctx: &Context) -> Palette {
    ctx.data(|d| d.get_temp::<Palette>(Id::new("msd-palette")))
        .unwrap_or_else(|| Palette::new(!ctx.style().visuals.dark_mode))
}

pub fn animate(ctx: &Context, prefs: &crate::session::Preferences) {
    let duration = if prefs.reduced_motion {
        0.
    } else {
        0.14 * 100. / prefs.motion_speed.clamp(50, 200) as f32
    };
    if ctx.style().animation_time != duration {
        ctx.style_mut(|v| v.animation_time = duration);
    }
    let t = motion(ctx, Id::new("msd-light"), prefs.light, 0.23);
    let rgb = std::array::from_fn(|i| {
        transition(
            ctx,
            Id::new(("accent-channel", i)),
            prefs.accent[i] as f32,
            0.16,
        )
        .round() as u8
    });
    install(ctx, t, rgb);
}

fn install(ctx: &Context, t: f32, rgb: [u8; 3]) {
    let light = t >= 0.46;
    let mut c = Palette::new(light);
    let dark = Palette::new(false);
    let white = Palette::new(true);
    c.bg = blend(dark.bg, white.bg, t);
    c.surface = blend(dark.surface, white.surface, t);
    c.hover = blend(dark.hover, white.hover, t);
    c.line = blend(dark.line, white.line, t);
    c.track = blend(dark.track, white.track, t);
    // Keep glyphs visible as the surface crosses mid-grey.
    let contrast = 1. - (2. * t - 1.).abs();
    let ink = if light { C::BLACK } else { C::WHITE };
    c.fg = blend(c.fg, ink, contrast);
    c.muted = blend(c.muted, ink, contrast);
    c.accent = blend(accent(rgb, light), ink, contrast * contrast);
    let changed = ctx.data_mut(|d| {
        let id = Id::new("msd-palette");
        if d.get_temp::<Palette>(id) == Some(c) {
            return false;
        }
        d.insert_temp(id, c);
        true
    });
    if !changed {
        return;
    }
    let mut visuals = if light {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    visuals.panel_fill = c.bg;
    visuals.window_fill = c.bg;
    visuals.extreme_bg_color = c.surface;
    visuals.widgets.inactive.weak_bg_fill = c.surface;
    visuals.widgets.inactive.bg_fill = c.surface;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.hovered.weak_bg_fill = c.hover;
    visuals.widgets.hovered.bg_fill = c.hover;
    visuals.selection.bg_fill = c.line;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1_f32, c.track);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1_f32, c.fg);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1_f32, c.fg);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1_f32, c.muted);
    visuals.widgets.active.bg_fill = c.hover;
    visuals.widgets.active.weak_bg_fill = c.hover;
    visuals.widgets.active.fg_stroke = Stroke::new(1_f32, c.accent);
    visuals.widgets.active.bg_stroke = Stroke::new(1_f32, c.accent);
    visuals.selection.stroke = Stroke::new(1_f32, c.accent);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, c.line);
    visuals.widgets.noninteractive.bg_fill = c.surface;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1_f32, c.fg);
    visuals.widgets.open.bg_fill = c.hover;
    visuals.widgets.open.fg_stroke = Stroke::new(1_f32, c.accent);
    visuals.hyperlink_color = c.accent;
    visuals.faint_bg_color = c.surface;
    ctx.set_visuals(visuals);
}

use eframe::egui::*;
pub fn mute_button(ui: &mut Ui, area: Rect, id: Id, muted: bool, s: f32) -> Response {
    let pal = palette(ui.ctx());
    let hit = ui
        .interact(area, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let focus = hit.hovered() || hit.has_focus();
    let label = if muted { "Muted" } else { "Mute" };
    let hint = if muted {
        crate::i18n::t("Unmute", "Включить звук")
    } else {
        crate::i18n::t("Mute", "Выключить звук")
    };
    hit.widget_info(|| WidgetInfo::selected(WidgetType::Button, ui.is_enabled(), muted, hint));
    let red = C::from_rgb(240, 91, 85);
    let fill = if muted {
        red
    } else if focus {
        pal.hover
    } else {
        C::TRANSPARENT
    };
    let edge = if hit.has_focus() {
        pal.accent
    } else if muted {
        red
    } else if focus {
        pal.muted
    } else {
        pal.line
    };
    let p = ui.painter();
    p.rect(
        area,
        5. * s,
        fill,
        Stroke::new(1_f32, edge),
        StrokeKind::Inside,
    );
    p.text(
        area.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(14. * s),
        if muted { C::BLACK } else { pal.fg },
    );
    hit.on_hover_text(hint)
}

// The normalized origin can be zero, the pan center or a processor's neutral value.
pub fn rail(ui: &Ui, track: Rect, hit: &Response, value: f32, origin: f32, s: f32) {
    let pal = palette(ui.ctx());
    let p = ui.painter();
    let y = track.center().y;
    let x = |t: f32| lerp(track.x_range(), t.clamp(0., 1.));
    let base = x(origin);
    let tip = x(glide(
        ui.ctx(),
        hit.id,
        value,
        hit.dragged() || hit.clicked(),
    ));
    let hot = hit.hovered() || hit.dragged() || hit.has_focus();
    p.hline(track.x_range(), y, Stroke::new(2. * s, pal.track));
    p.hline(
        base.min(tip)..=base.max(tip),
        y,
        Stroke::new(2. * s, pal.accent),
    );
    if origin > 0. && origin < 1. {
        p.vline(base, y - 4. * s..=y + 4. * s, Stroke::new(s, pal.muted));
    }
    p.circle_filled(pos2(tip, y), 4.5 * s, if hot { pal.accent } else { pal.fg });
}

pub fn percent(
    ui: &mut Ui,
    r: Rect,
    s: f32,
    title: &str,
    v: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    reset: f32,
) {
    let pal = palette(ui.ctx());
    let id = ui.id().with(title);
    let label = ui
        .painter()
        .layout_no_wrap(title.into(), FontId::proportional(14. * s), pal.muted);
    let number = Rect::from_center_size(r.right_center() - vec2(33. * s, 0.), vec2(66., 28.) * s);
    let label_width = label.size().x.min((r.width() - 143. * s).max(0.));
    let title_area = r.with_max_x(r.left() + label_width);
    ui.painter().with_clip_rect(title_area).galley(
        r.left_center() - vec2(0., label.size().y / 2.),
        label,
        pal.muted,
    );
    let track = r
        .with_min_x(title_area.right() + 14. * s)
        .with_max_x(number.left() - 14. * s);
    let hit = ui
        .interact(track.expand2(vec2(5. * s, 0.)), id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    if hit.double_clicked() {
        *v = reset;
    } else if (hit.clicked() || hit.dragged())
        && let Some(pt) = hit.interact_pointer_pos()
    {
        *v = remap_clamp(pt.x, track.x_range(), range.clone()).round();
    } else if hit.has_focus() {
        let dir = ui.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::ArrowRight) as i32
                - i.consume_key(Modifiers::NONE, Key::ArrowLeft) as i32
        });
        if dir != 0 {
            *v = (*v + dir as f32).clamp(*range.start(), *range.end());
        }
    }
    let mut numeric = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(number)
            .layout(Layout::left_to_right(Align::Center)),
    );
    numeric.style_mut().override_font_id = Some(FontId::monospace(13. * s));
    numeric.add_sized(
        number.size(),
        DragValue::new(v)
            .speed(1.)
            .range(range.clone())
            .fixed_decimals(0)
            .suffix("%"),
    );
    hit.widget_info(|| WidgetInfo::slider(ui.is_enabled(), *v as f64, title));
    rail(ui, track, &hit, remap_clamp(*v, range, 0.0..=1.), 0., s);
    hit.on_hover_text(format!(
        "{} · {} {reset:.0}%",
        title,
        crate::i18n::t("Double-click to reset to", "Двойной щелчок для сброса до")
    ));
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
    let r = r.shrink2(r.size() * (0.02 * press));
    let edge = if resp.has_focus() {
        pal.accent
    } else {
        blend(blend(pal.line, pal.muted, hover), pal.accent, lit)
    };
    ui.painter().rect(
        r,
        5. * s,
        pal.hover.gamma_multiply(hover),
        Stroke::new(1_f32, edge),
        StrokeKind::Inside,
    );
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(14. * s),
        crate::theme::blend(pal.fg, pal.accent, lit),
    );
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), title));
    resp
}

pub fn action(title: &str, s: f32) -> impl Widget + '_ {
    move |ui: &mut Ui| {
        let w = ui
            .painter()
            .layout_no_wrap(title.into(), FontId::proportional(14. * s), C::WHITE)
            .size()
            .x;
        let (r, _) =
            ui.allocate_exact_size(vec2((w + 24. * s).max(74. * s), 32. * s), Sense::hover());
        button(ui, r, title, false, s)
    }
}
pub struct Dropdown {
    rect: Rect,
    id: Id,
    text: WidgetText,
    s: f32,
}
pub fn dropdown(ui: &mut Ui, id: impl std::hash::Hash, rect: Rect, s: f32) -> Dropdown {
    Dropdown {
        rect,
        id: ui.make_persistent_id(("select", id)),
        text: "".into(),
        s,
    }
}
impl Dropdown {
    pub fn selected_text(mut self, text: impl Into<WidgetText>) -> Self {
        self.text = text.into();
        self
    }
    pub fn show_ui(self, ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
        let Self {
            rect: r,
            id,
            text,
            s,
        } = self;
        let pal = palette(ui.ctx());
        let resp = ui
            .interact(r, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        ui.advance_cursor_after_rect(r);
        let open = Popup::menu(&resp).is_open();
        let p = ui.painter();
        let hot = resp.hovered() || open || resp.has_focus();
        let hover = motion(ui.ctx(), id.with("hover"), hot, 0.11);
        p.rect_filled(r, 5. * s, blend(pal.surface, pal.hover, hover));
        p.rect_stroke(
            r,
            5. * s,
            Stroke::new(
                1_f32,
                if open {
                    pal.accent
                } else if hot {
                    pal.track
                } else {
                    C::TRANSPARENT
                },
            ),
            StrokeKind::Inside,
        );
        let galley = text.into_galley(
            ui,
            Some(TextWrapMode::Truncate),
            (r.width() - 37. * s).max(5.),
            FontId::proportional(14. * s),
        );
        p.galley(
            r.left_center() + vec2(10. * s, -galley.size().y * 0.5),
            galley,
            pal.fg,
        );
        let center = r.right_center() - vec2(15. * s, 0.);
        let rot = emath::Rot2::from_angle(
            motion(ui.ctx(), id.with("chevron"), open, 0.12) * std::f32::consts::PI,
        );
        let mark = [vec2(-4., -2.), vec2(0., 2.), vec2(4., -2.)].map(|v| center + rot * v * s);
        p.add(Shape::line(mark.to_vec(), Stroke::new(1.5 * s, pal.muted)));
        menu(&resp, s, r.width().max(186. * s), contents);
    }
}
pub fn menu(resp: &Response, s: f32, width: f32, contents: impl FnOnce(&mut Ui)) {
    let pal = palette(&resp.ctx);
    let frame = Frame::popup(&resp.ctx.style())
        .fill(if pal.bg == C::BLACK {
            C::from_gray(20)
        } else {
            C::WHITE
        })
        .inner_margin(5. * s)
        .corner_radius(7. * s)
        .stroke(Stroke::new(s, pal.track));
    Popup::menu(resp)
        .gap(4. * s)
        .frame(frame)
        .width(width)
        .show(|ui| {
            ui.set_min_width(width - 10. * s);
            ui.style_mut().override_font_id = Some(FontId::proportional(14. * s));
            ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
            ui.spacing_mut().interact_size.y = 32. * s;
            ui.spacing_mut().button_padding = vec2(10., 6.) * s;
            ui.spacing_mut().item_spacing.y = 2. * s;
            ui.visuals_mut().selection.bg_fill = pal.accent.gamma_multiply(0.16);
            ui.visuals_mut().selection.stroke = Stroke::new(s, pal.accent);
            ui.visuals_mut().override_text_color = None;
            ui.visuals_mut().widgets.inactive.fg_stroke = Stroke::new(s, pal.fg);
            ui.visuals_mut().widgets.hovered.weak_bg_fill = pal.line;
            ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::NONE;
            ScrollArea::vertical().max_height(310. * s).show(ui, |ui| {
                ui.with_layout(Layout::top_down_justified(Align::Min), contents);
            });
        });
}

// Keep motion in display space. Audio controls and meters never depend on it.
#[derive(Clone, Copy)]
struct Transition {
    from: f32,
    to: f32,
    progress: f32,
    last: f64,
}

impl Transition {
    fn settled(value: f32, now: f64) -> Self {
        Self {
            from: value,
            to: value,
            progress: 1.,
            last: now,
        }
    }
    fn sample(&mut self, now: f64, target: f32, duration: f32) -> f32 {
        if duration <= 0. {
            *self = Self::settled(target, now);
            return target;
        }
        let dt = (now - self.last).max(0.) as f32;
        self.last = now;
        self.progress = (self.progress + dt / duration).min(1.);
        // Normalized critically damped step. Finite, monotone and frame-rate independent.
        let shown = if self.progress >= 1. {
            self.to
        } else {
            let u = 7. * self.progress;
            let ease = (1. - (1. + u) * (-u).exp()) / (1. - 8. * (-7_f32).exp());
            lerp(self.from..=self.to, ease.clamp(0., 1.))
        };
        if target != self.to {
            self.from = shown;
            self.to = target;
            self.progress = if shown == target { 1. } else { 0. };
        }
        shown
    }
}
pub fn transition(ctx: &Context, id: Id, target: f32, seconds: f32) -> f32 {
    let duration = seconds * (ctx.style().animation_time / 0.14);
    let now = ctx.input(|i| i.time);
    let value = ctx.data_mut(|d| {
        let anim = d.get_temp_mut_or_insert_with(id.with("transition"), || {
            Transition::settled(target, now)
        });
        anim.sample(now, target, duration)
    });
    if value != target {
        ctx.request_repaint();
    }
    value
}
// Fade the incoming controls in place, keeping all hit targets fixed.
pub fn reveal(ui: &mut Ui, key: Id, page: usize) {
    let previous = ui.data_mut(|d| {
        let current = d.get_temp_mut_or_insert_with(key, || page);
        std::mem::replace(current, page)
    });
    if previous != page {
        transition(ui.ctx(), key, 0., 0.);
    }
    let amount = transition(ui.ctx(), key, 1., 0.145);
    ui.multiply_opacity(0.75 + 0.25 * amount);
}

pub fn glide(ctx: &Context, id: Id, value: f32, direct: bool) -> f32 {
    transition(ctx, id.with("glide"), value, if direct { 0. } else { 0.11 })
}
pub fn motion(ctx: &Context, id: Id, on: bool, seconds: f32) -> f32 {
    transition(ctx, id.with("motion"), f32::from(on), seconds)
}

pub fn blend(a: C, b: C, t: f32) -> C {
    let f = |lo: u8, hi: u8| (lo as f32 + (hi as f32 - lo as f32) * t).round() as u8;
    C::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Keep the same moving outline for every destination, including Settings.
pub fn sidebar_selection(ui: &Ui, row: Rect, s: f32) {
    let pal = palette(ui.ctx());
    let y = transition(ui.ctx(), ui.id().with("selection-y"), row.center().y, 0.175);
    ui.painter().rect_stroke(
        row.translate(vec2(0., y - row.center().y)),
        7. * s,
        Stroke::new(1_f32, blend(pal.bg, pal.accent, 0.68)),
        StrokeKind::Inside,
    );
}

/// Independent on/off setting. The entire row is clickable, including helper text.
pub fn switch(ui: &mut Ui, r: Rect, id: Id, title: &str, value: &mut bool, s: f32) -> Response {
    let pal = palette(ui.ctx());
    let mut hit = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if hit.clicked() {
        *value = !*value;
        hit.mark_changed();
    }
    hit.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *value, title));
    let t = motion(ui.ctx(), id.with("enabled"), *value, 0.14);
    let origin = r.left_top() + vec2(0., (r.height() * 0.5).min(16.5 * s));
    let center = origin + vec2(16. * s, 0.);
    let p = ui.painter();
    p.rect_filled(
        Rect::from_center_size(center, vec2(30., 16.) * s),
        8. * s,
        blend(pal.track, pal.accent, t),
    );
    p.circle_filled(
        center + vec2(lerp(-7.0..=7.0, t), 0.) * s,
        5.8 * s,
        blend(pal.fg, pal.bg, t),
    );
    p.with_clip_rect(r).text(
        origin + vec2(40. * s, 0.),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(14. * s),
        if hit.has_focus() || hit.hovered() {
            pal.accent
        } else {
            pal.fg
        },
    );
    hit
}

/// Mutually exclusive modes. Give the group a stable ID independent of its labels.
pub fn segments(ui: &mut Ui, r: Rect, id: Id, labels: &[&str], selected: usize, s: f32) -> usize {
    let pal = palette(ui.ctx());
    let width = r.width() / labels.len() as f32;
    let cell = |i: f32| {
        Rect::from_min_size(r.min + vec2(i * width, 0.), vec2(width, r.height()))
            .shrink2(vec2(s, 0.))
    };
    let mut next = selected;
    for (i, title) in labels.iter().enumerate() {
        let rect = cell(i as f32);
        let hit = ui
            .interact(rect, id.with(i), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        hit.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::RadioButton,
                ui.is_enabled(),
                i == selected,
                *title,
            )
        });
        if hit.clicked() {
            next = i;
        }
        let color = if i == selected {
            pal.accent
        } else if hit.hovered() || hit.has_focus() {
            pal.fg
        } else {
            pal.muted
        };
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            title,
            FontId::proportional(14. * s),
            color,
        );
    }
    let x = transition(ui.ctx(), id.with("position"), next as f32, 0.16);
    ui.painter().rect_stroke(
        cell(x),
        6. * s,
        Stroke::new(s, pal.accent),
        StrokeKind::Inside,
    );
    next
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

#[cfg(target_os = "linux")]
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
                crate::i18n::t("Clear search", "Очистить поиск"),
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

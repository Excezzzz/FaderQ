use eframe::egui::{Color32 as C, Context, Stroke, Visuals};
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

#[test]
fn accent_contrast_on_selected_controls() {
    for light in [true, false] {
        let p = Palette::new(light);
        let bg = luminance(blend(p.surface, p.fg, 0.095)) + 0.05;
        for rgb in COLORS.iter().map(|x| x.1).chain([
            [0; 3],
            [255; 3],
            [0, 0, 255],
            [255, 0, 0],
            [0, 255, 0],
        ]) {
            let ink = luminance(accent(rgb, light)) + 0.05;
            assert!(ink.max(bg) / ink.min(bg) >= 4.5);
        }
    }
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

#[cfg(test)]
#[cfg(target_os = "linux")]
pub fn apply(ctx: &Context, light: bool) {
    install(ctx, f32::from(light), default_accent());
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
#[cfg(target_os = "linux")]
pub struct Dropdown {
    rect: Rect,
    id: Id,
    text: WidgetText,
    s: f32,
}
#[cfg(target_os = "linux")]
pub fn dropdown(ui: &mut Ui, id: impl std::hash::Hash, rect: Rect, s: f32) -> Dropdown {
    Dropdown {
        rect,
        id: ui.make_persistent_id(("select", id)),
        text: "".into(),
        s,
    }
}
#[cfg(target_os = "linux")]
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
#[cfg(target_os = "linux")]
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

#[test]
fn transition_timing_and_reversal() {
    let mut anim = Transition::settled(0., 0.);
    anim.sample(0., 1., 0.2);
    let mut high = anim;
    for frame in 1..12 {
        high.sample(frame as f64 / 120., 1., 0.2);
    }
    let mid = anim.sample(0.1, 1., 0.2);
    assert!((high.sample(0.1, 1., 0.2) - mid).abs() < 0.00001);
    assert!(mid > 0.75 && mid < 1.);
    assert_eq!(anim.sample(0.1, 0., 0.2), mid);
    assert!(anim.sample(0.11, 0., 0.2) < mid);
    assert_eq!(anim.sample(0.12, 1., 0.), 1.);
    assert_eq!(anim.sample(0.13, 1., 0.2), 1.);
    assert_eq!(high.sample(0.21, 1., 0.2), 1.);
}
pub fn blend(a: C, b: C, t: f32) -> C {
    let f = |lo: u8, hi: u8| (lo as f32 + (hi as f32 - lo as f32) * t).round() as u8;
    C::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

use crate::i18n::t as tr;
use crate::theme;
use eframe::egui::{self, *};
use std::{
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

type Rgb = [u8; 3];
type Sample = Result<Rgb, String>;

fn color([r, g, b]: Rgb) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn hex([r, g, b]: Rgb) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn parse_hex(input: &str) -> Option<Rgb> {
    let input = input.trim();
    let digits = input.strip_prefix('#').unwrap_or(input);
    if digits.len() != 6 || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

// Work in the same display RGB coordinates as the hex field and painted gradients.
fn rgb(h: f32, s: f32, v: f32) -> Rgb {
    ecolor::rgb_from_hsv((h, s, v)).map(|n| (n * 255.).round() as u8)
}

#[derive(Clone, Default)]
struct Draft {
    hue: f32,
    saturation: f32,
    value: f32,
    text: String,
    pending: Option<Arc<Mutex<mpsc::Receiver<Sample>>>>,
    error: Option<String>,
}

impl Draft {
    fn set(&mut self, value: Rgb) {
        let (h, s, v) = ecolor::hsv_from_rgb(value.map(|n| n as f32 / 255.));
        if s > 0. {
            self.hue = h;
        }
        self.saturation = s;
        self.value = v;
        self.text = hex(value);
        self.error = None;
    }

    fn current(&self) -> Rgb {
        rgb(self.hue, self.saturation, self.value)
    }

    fn pick(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.error = None;
        match std::thread::Builder::new()
            .name("Accent eyedropper".into())
            .spawn(move || {
                // Closing the modal drops the receiver, so late results cannot change a new draft.
                let _ = tx.send(crate::eyedropper::pick());
            }) {
            Ok(_) => self.pending = Some(Arc::new(Mutex::new(rx))),
            Err(err) => self.error = Some(err.to_string()),
        }
    }

    fn poll(&mut self, ctx: &Context) {
        let Some(rx) = &self.pending else { return };
        let result = rx.lock().unwrap().try_recv();
        match result {
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(40));
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.error = Some(tr("Eyedropper stopped", "Пипетка перестала отвечать").into())
            }
            Ok(Err(err)) => self.error = Some(err),
            Ok(Ok(value)) => self.set(value),
        }
        self.pending = None;
    }
}

pub fn show(ui: &mut egui::Ui, accent: &mut [u8; 3], s: f32) {
    let ctx = ui.ctx().clone();
    let c = theme::palette(&ctx);
    let id = ui.make_persistent_id("accent-picker");
    let (row, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 44. * s), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let t = theme::motion(
        &ctx,
        id.with("hover"),
        response.hovered() || response.has_focus(),
        0.12,
    );
    let p = ui.painter();
    let at = |x| row.right_center() - vec2(x * s, 0.);
    let ink = theme::blend(c.fg, c.accent, t);
    p.text(
        row.left_center(),
        Align2::LEFT_CENTER,
        tr("Accent", "Цвет акцента"),
        FontId::proportional(15. * s),
        c.fg,
    );
    p.rect_filled(
        Rect::from_center_size(at(68.), vec2(136., 32.) * s),
        6. * s,
        theme::blend(c.surface, c.hover, t),
    );
    swatch(p, at(117.), *accent, 9. * s, c.track);
    p.text(
        at(65.),
        Align2::CENTER_CENTER,
        hex(*accent),
        FontId::monospace(14. * s),
        ink,
    );
    p.add(Shape::line(
        vec![
            at(21.) - vec2(0., 2. * s),
            at(16.) + vec2(0., 3. * s),
            at(11.) - vec2(0., 2. * s),
        ],
        Stroke::new(1.5 * s, ink),
    ));

    let mut draft = ctx.data_mut(|d| d.remove_temp::<Draft>(id));
    if response.clicked() {
        draft.get_or_insert_default().set(*accent);
    }
    let Some(mut draft) = draft else { return };
    let size = ctx.screen_rect().size();
    let s = s.min(size.x / 360.).min(size.y / 590.);
    let frame = Frame::new()
        .fill(c.bg)
        .stroke(Stroke::new(1_f32, c.line))
        .corner_radius(12. * s)
        .inner_margin(20. * s);
    let modal = Modal::new(id)
        .frame(frame)
        .backdrop_color(Color32::from_black_alpha(150))
        .show(&ctx, |ui| dialog(ui, &mut draft, *accent, s));
    if modal.should_close() {
        return;
    }
    if let Some(value) = modal.inner {
        *accent = value;
    } else {
        ctx.data_mut(|d| d.insert_temp(id, draft));
    }
}

fn swatch(p: &Painter, center: Pos2, value: Rgb, radius: f32, edge: Color32) {
    p.circle_filled(center, radius, color(value));
    p.circle_stroke(center, radius, Stroke::new(1_f32, edge));
}

fn dialog(ui: &mut Ui, draft: &mut Draft, original: Rgb, s: f32) -> Option<Rgb> {
    let c = theme::palette(ui.ctx());
    let width = 300. * s;
    ui.set_width(width);
    ui.spacing_mut().item_spacing = vec2(8., 12.) * s;
    ui.style_mut().override_font_id = Some(FontId::proportional(14. * s));
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr("Accent color", "Цвет акцента"))
                .size(18. * s)
                .strong(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (r, response) = ui.allocate_exact_size(vec2(54., 24.) * s, Sense::hover());
            let p = ui.painter();
            swatch(
                p,
                r.left_center() + vec2(12. * s, 0.),
                original,
                11. * s,
                c.track,
            );
            swatch(
                p,
                r.right_center() - vec2(12. * s, 0.),
                draft.current(),
                11. * s,
                c.track,
            );
            response.on_hover_text(format!(
                "{} {}   {} {}",
                tr("Current", "Текущий"),
                hex(original),
                tr("New", "Новый"),
                hex(draft.current())
            ));
        });
    });

    ui.add_enabled_ui(draft.pending.is_none(), |ui| {
        gradients(ui, draft, s);
        ui.horizontal(|ui| {
            ui.label(RichText::new("HEX").size(12. * s).color(c.muted));
            let edit = ui.add_sized(
                vec2(198., 31.) * s,
                TextEdit::singleline(&mut draft.text)
                    .font(FontId::monospace(15. * s))
                    .margin(vec2(9., 6.) * s)
                    .hint_text("#RRGGBB"),
            );
            if edit.changed()
                && let Some(value) = parse_hex(&draft.text)
            {
                let input = std::mem::take(&mut draft.text);
                draft.set(value);
                draft.text = input;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if eyedropper(ui, s) {
                    draft.pick();
                }
            });
        });
        let (band, _) = ui.allocate_exact_size(vec2(width, 28. * s), Sense::hover());
        let step = (width - 26. * s) / (theme::COLORS.len() - 1) as f32;
        for (index, (name, value)) in theme::COLORS.into_iter().enumerate() {
            let center = band.left_center() + vec2(13. * s + index as f32 * step, 0.);
            let hit = ui
                .interact(
                    Rect::from_center_size(center, Vec2::splat(26. * s)),
                    ui.id().with(index),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(name);
            if hit.clicked() {
                draft.set(value);
            }
            swatch(ui.painter(), center, value, 9.5 * s, c.line);
            if hit.hovered() || hit.has_focus() || value == draft.current() {
                ui.painter()
                    .circle_stroke(center, 12.5 * s, Stroke::new(1.3 * s, c.fg));
            }
        }
    });
    draft.poll(ui.ctx());
    let value = parse_hex(&draft.text);
    if let Some(err) = draft.error.take() {
        crate::notices::post(err, true);
    }
    let (message, ink) = if draft.pending.is_some() {
        (
            tr("Pick a color on screen…", "Выберите цвет на экране…"),
            c.muted,
        )
    } else if value.is_none() {
        (
            tr(
                "Enter six hex digits, e.g. #75C5FF",
                "Введите цвет в формате #75C5FF",
            ),
            ui.visuals().error_fg_color,
        )
    } else {
        ("", ui.visuals().error_fg_color)
    };
    if !message.is_empty() {
        ui.add(Label::new(RichText::new(message).size(12. * s).color(ink)).wrap())
            .on_hover_text(message);
    }
    ui.separator();
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let size = vec2(88., 32.) * s;
        let apply = ui.add_enabled(
            value.is_some() && draft.pending.is_none(),
            Button::new(RichText::new(tr("Apply", "Применить")).color(c.bg))
                .fill(c.accent)
                .min_size(size),
        );
        if ui
            .add(Button::new(tr("Cancel", "Отмена")).min_size(size))
            .clicked()
        {
            ui.close();
        }
        if apply.clicked() { value } else { None }
    })
    .inner
}

fn eyedropper(ui: &mut Ui, s: f32) -> bool {
    let c = theme::palette(ui.ctx());
    let (r, hit) = ui.allocate_exact_size(vec2(38., 32.) * s, Sense::click());
    let hit = hit
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tr("Pick a screen color", "Выбрать цвет на экране"));
    let t = theme::motion(ui.ctx(), hit.id, hit.hovered() || hit.has_focus(), 0.1);
    let p = ui.painter();
    p.rect_filled(r, 5. * s, theme::blend(c.surface, c.hover, t));
    let point = |x, y| r.center() + vec2(x, y) * s;
    let ink = theme::blend(c.fg, c.accent, t);
    let pen = Stroke::new(1.5 * s, ink);
    p.add(Shape::line(
        vec![
            point(0., -4.),
            point(-6., 2.),
            point(-7., 7.),
            point(-2., 6.),
            point(4., 0.),
        ],
        pen,
    ));
    p.line_segment([point(-1., -5.), point(5., 1.)], pen);
    p.line_segment([point(3., -3.), point(6., -6.)], Stroke::new(4.5 * s, ink));
    hit.clicked()
}

fn gradient(mesh: &mut Mesh, r: Rect, colors: [Color32; 4]) {
    let i = mesh.vertices.len() as u32;
    for (pos, color) in [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ]
    .into_iter()
    .zip(colors)
    {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(i, i + 1, i + 2);
    mesh.add_triangle(i, i + 2, i + 3);
}

fn gradients(ui: &mut Ui, draft: &mut Draft, s: f32) {
    let width = 300. * s;
    let (square, sv) = ui.allocate_exact_size(Vec2::splat(width), Sense::click_and_drag());
    let (strip, hue) = ui.allocate_exact_size(vec2(width, 16. * s), Sense::click_and_drag());
    let mut changed = false;
    for (response, r, is_hue) in [(sv, square, false), (hue, strip, true)] {
        let response = response.on_hover_cursor(CursorIcon::Crosshair);
        if let Some(pos) = response.interact_pointer_pos() {
            let x = remap_clamp(pos.x, r.x_range(), 0.0..=1.);
            if is_hue {
                draft.hue = x;
            } else {
                draft.saturation = x;
                draft.value = remap_clamp(pos.y, r.y_range(), 1.0..=0.);
            }
            changed = true;
        }
    }
    if changed {
        draft.text = hex(draft.current());
        draft.error = None;
    }

    let mut mesh = Mesh::default();
    let pure = color(rgb(draft.hue, 1., 1.));
    let white = Color32::WHITE;
    let black = Color32::BLACK;
    let clear = Color32::TRANSPARENT;
    // Two layers keep the saturation × value product continuous across both triangles.
    gradient(&mut mesh, square, [white, pure, pure, white]);
    gradient(&mut mesh, square, [clear, clear, black, black]);
    for i in 0..6 {
        let a = i as f32 / 6.;
        let b = (i + 1) as f32 / 6.;
        let left = color(rgb(a, 1., 1.));
        let right = color(rgb(b, 1., 1.));
        let r = Rect::from_min_max(
            strip.lerp_inside(vec2(a, 0.)),
            strip.lerp_inside(vec2(b, 1.)),
        );
        gradient(&mut mesh, r, [left, right, right, left]);
    }
    let p = ui.painter();
    p.add(mesh);
    let cursor = square.lerp_inside(vec2(draft.saturation, 1. - draft.value));
    let hue = strip.lerp_inside(vec2(draft.hue, 0.5));
    for center in [cursor, hue] {
        p.circle_stroke(
            center,
            6. * s,
            Stroke::new(4. * s, Color32::from_black_alpha(170)),
        );
        p.circle_stroke(center, 6. * s, Stroke::new(2. * s, white));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_hsv_round_trip() {
        let mut draft = Draft::default();
        for (_, value) in theme::COLORS {
            draft.set(value);
            assert_eq!(parse_hex(&draft.text), Some(value));
            assert_eq!(draft.current(), value);
        }
        assert_eq!(parse_hex(" 75c5ff "), Some([117, 197, 255]));
        for invalid in ["#fff", "##112233", "00ff00ff", "+01234", "é1234"] {
            assert!(parse_hex(invalid).is_none());
        }
        draft.set([0, 255, 0]);
        let hue = draft.hue;
        draft.set([0; 3]);
        assert_eq!(draft.hue, hue);
    }
}

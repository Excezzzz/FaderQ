use eframe::egui::*;

#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(windows, allow(dead_code))]
pub enum Icon {
    Folder,
    Import,
    Cut,
    Clear,
    Save,
    Reset,
    Join,
    Loop,
    Back,
    Previous,
    Next,
    Stop,
    Speaker,
    Muted,
    Add,
    Copy,
    Edit,
    Sort,
    Apply,
    Library,
    Bell,
    Pads,
    Bindings,
    Close,
    Remove,
    Equalizer,
    Mixer,
    Mic,
    Effects,
    Routing,
    Collapse,
    Expand,
    Sun,
    Moon,
    Settings,
}

/// Shared stroke weight and optical bounds on a 24-point grid.
pub fn draw(p: &Painter, center: Pos2, icon: Icon, s: f32, color: Color32) {
    let u = s * 0.94;
    let at = |x: f32, y: f32| center + vec2(x - 12., y - 12.) * u;
    let pen = Stroke::new(1.45 * u, color);
    let line = |a, b| {
        p.line_segment([a, b], pen);
    };
    let path = |pts: Vec<Pos2>| {
        p.add(Shape::line(pts, pen));
    };
    let arc = |x, y, r: f32, start: f32, end: f32| {
        path(
            (0..=24)
                .map(|i| {
                    let a = lerp(start..=end, i as f32 / 24.).to_radians();
                    at(x + r * a.cos(), y + r * a.sin())
                })
                .collect(),
        )
    };
    let ring = |v, r| {
        p.circle_stroke(v, r * u, pen);
    };
    let point = |x: f32, y: f32| at(x + 12., y + 12.);
    let poly = |pts: &[(f32, f32)]| path(pts.iter().map(|&(x, y)| point(x, y)).collect());
    match icon {
        Icon::Apply => poly(&[(-8., 0.), (-3., 5.), (8., -6.)]),
        Icon::Add => {
            line(at(4., 12.), at(20., 12.));
            line(at(12., 4.), at(12., 20.));
        }
        Icon::Copy => {
            p.rect_stroke(
                Rect::from_min_max(at(8., 8.), at(21., 21.)),
                2. * u,
                pen,
                StrokeKind::Middle,
            );
            path(vec![
                at(5., 16.),
                at(3., 16.),
                at(3., 3.),
                at(16., 3.),
                at(16., 5.),
            ]);
        }
        Icon::Edit => {
            path(vec![
                at(4., 20.),
                at(5., 15.),
                at(17., 3.),
                at(21., 7.),
                at(9., 19.),
                at(4., 20.),
            ]);
            line(at(14., 6.), at(18., 10.));
        }
        Icon::Sort => {
            for j in 0..3 {
                let y = 5. + 6. * j as f32;
                line(at(3., y), at(13. - 3. * j as f32, y));
            }
            path(vec![at(13., 15.), at(17., 19.), at(21., 15.)]);
            line(at(17., 4.), at(17., 19.));
        }
        Icon::Library => {
            for x in [3., 8., 13.] {
                line(at(x, 4.), at(x, 20.));
            }
            line(at(17., 5.), at(21., 20.));
        }
        Icon::Previous | Icon::Next => {
            let k = if icon == Icon::Next { 1. } else { -1. };
            poly(&[(-3. * k, -6.), (3. * k, 0.), (-3. * k, 6.)]);
        }
        Icon::Speaker | Icon::Muted => {
            path(vec![
                at(3., 9.),
                at(7., 9.),
                at(12., 5.),
                at(12., 19.),
                at(7., 15.),
                at(3., 15.),
                at(3., 9.),
            ]);
            if icon == Icon::Muted {
                line(at(16., 9.), at(22., 15.));
                line(at(16., 15.), at(22., 9.));
            } else {
                arc(12., 12., 5., -45., 45.);
                arc(12., 12., 9., -45., 45.);
            }
        }
        Icon::Stop => {
            p.rect_filled(
                Rect::from_center_size(center, Vec2::splat(12. * u)),
                2. * u,
                color,
            );
        }
        Icon::Clear => {
            poly(&[
                (-10., 0.),
                (-4., -7.),
                (9., -7.),
                (9., 7.),
                (-4., 7.),
                (-10., 0.),
            ]);
            poly(&[(-1., -3.), (5., 3.)]);
            poly(&[(-1., 3.), (5., -3.)]);
        }

        Icon::Folder => {
            poly(&[
                (-9., 6.),
                (-9., -7.),
                (-3., -7.),
                (0., -4.),
                (9., -4.),
                (9., 7.),
                (-9., 7.),
                (-9., 6.),
            ]);
        }
        Icon::Import => {
            poly(&[(-8., 3.), (-8., 8.), (8., 8.), (8., 3.)]);
            poly(&[(0., -8.), (0., 3.)]);
            poly(&[(-4., -1.), (0., 3.), (4., -1.)]);
        }
        Icon::Cut => {
            for y in [-1., 1.] {
                p.circle_stroke(point(-6., y * 5.5), 2.8 * u, pen);
                poly(&[(-4., y * 3.5), (8., -y * 7.)]);
            }
        }
        Icon::Save => {
            poly(&[
                (-8., 8.),
                (-8., -8.),
                (4., -8.),
                (8., -4.),
                (8., 8.),
                (-8., 8.),
            ]);
            poly(&[(-4., 8.), (-4., 1.), (4., 1.), (4., 8.)]);
            poly(&[(-4., -8.), (-4., -3.), (3., -3.), (3., -8.)]);
        }
        Icon::Reset => {
            poly(&[(-9., -7.), (-9., -1.), (-3., -1.)]);
            p.add(Shape::line(
                (0..30)
                    .map(|i| {
                        let a = 3.35 + i as f32 * 0.171;
                        point(a.cos() * 8., a.sin() * 8.)
                    })
                    .collect(),
                pen,
            ));
        }
        Icon::Join => {
            poly(&[(-9., -6.), (-4., -6.), (-4., 6.), (-9., 6.)]);
            poly(&[(4., -7.), (4., 7.)]);
            poly(&[(-1., 0.), (9., 0.)]);
        }
        Icon::Loop => {
            for k in [-1., 1.] {
                poly(&[
                    (-8. * k, 1. * k),
                    (-8. * k, -4. * k),
                    (-6. * k, -6. * k),
                    (6. * k, -6. * k),
                ]);
                poly(&[(3. * k, -9. * k), (6. * k, -6. * k), (3. * k, -3. * k)]);
            }
        }
        Icon::Back => {
            poly(&[(-8., 0.), (8., 0.)]);
            poly(&[(-2., -6.), (-8., 0.), (-2., 6.)]);
        }

        Icon::Bindings => {
            p.rect_stroke(
                Rect::from_min_max(at(1.5, 5.), at(22.5, 19.)),
                2.5 * u,
                Stroke::new(1.35 * u, color),
                StrokeKind::Middle,
            );
            for y in [8.8, 12.] {
                for x in [5., 8.5, 12., 15.5, 19.] {
                    p.circle_filled(at(x, y), 0.85 * u, color);
                }
            }
            line(at(8., 15.4), at(16., 15.4));
        }
        Icon::Close => {
            line(at(6., 6.), at(18., 18.));
            line(at(6., 18.), at(18., 6.));
        }
        Icon::Remove => {
            line(at(4., 6.), at(20., 6.));
            line(at(9., 3.), at(15., 3.));
            path(vec![at(6., 6.), at(7., 20.), at(17., 20.), at(18., 6.)]);
            for x in [10., 14.] {
                line(at(x, 10.), at(x, 16.));
            }
        }
        Icon::Pads => {
            for x in [3., 14.] {
                for y in [3., 14.] {
                    p.rect_stroke(
                        Rect::from_min_size(at(x, y), vec2(7., 7.) * u),
                        1.45 * u,
                        pen,
                        StrokeKind::Middle,
                    );
                }
            }
        }
        Icon::Routing => {
            ring(at(4., 12.), 2.3);
            for y in [5., 19.] {
                ring(at(20., y), 2.3);
                path(vec![at(6.3, 12.), at(10., 12.), at(14., y), at(17.7, y)]);
            }
        }
        Icon::Bell => {
            arc(12., 10., 6., 180., 360.);
            path(vec![
                at(6., 10.),
                at(5.5, 14.),
                at(3.8, 17.),
                at(20.2, 17.),
                at(18.5, 14.),
                at(18., 10.),
            ]);
            arc(12., 18.5, 2.4, 25., 155.);
            line(at(12., 2.), at(12., 4.));
        }
        Icon::Equalizer => {
            path(
                (0..=36)
                    .map(|i| {
                        let x = 2. + 20. * i as f32 / 36.;
                        at(x, 17. - 11. * (-((x - 11.5) / 4.3).powi(2)).exp())
                    })
                    .collect(),
            );
            let top = at(11.5, 6.);
            p.circle_filled(top, 2.1 * u, crate::theme::palette(p.ctx()).bg);
            ring(top, 2.5);
        }
        Icon::Mixer => {
            for (x, y) in [(4.5, 9.), (12., 15.), (19.5, 6.)] {
                line(at(x, 2.), at(x, y - 2.5));
                line(at(x, y + 2.5), at(x, 22.));
                ring(at(x, y), 2.35);
            }
        }
        Icon::Mic => {
            p.rect_stroke(
                Rect::from_min_max(at(8.5, 2.), at(15.5, 14.)),
                3.5 * u,
                pen,
                StrokeKind::Middle,
            );
            arc(12., 10.5, 7., 0., 180.);
            line(at(12., 17.5), at(12., 22.));
            line(at(8., 22.), at(16., 22.));
        }
        Icon::Effects => {
            for (i, h) in [2.4, 6., 9., 4., 7., 2.4].into_iter().enumerate() {
                let x = 2. + i as f32 * 4.;
                line(at(x, 12. - h), at(x, 12. + h));
            }
        }
        Icon::Collapse | Icon::Expand => {
            p.rect_stroke(
                Rect::from_min_max(at(2., 4.), at(22., 20.)),
                3. * u,
                pen,
                StrokeKind::Middle,
            );
            line(at(9., 4.), at(9., 20.));
            let d = if matches!(icon, Icon::Collapse) {
                1.6
            } else {
                -1.6
            };
            path(vec![
                at(15.5 + d, 8.5),
                at(15.5 - d, 12.),
                at(15.5 + d, 15.5),
            ]);
        }
        Icon::Sun => {
            ring(center, 5.);
            for i in 0..8 {
                let v = Vec2::angled(std::f32::consts::FRAC_PI_4 * i as f32) * u;
                line(center + 8. * v, center + 11. * v);
            }
        }
        Icon::Moon => {
            arc(12., 12., 9., 15., 255.);
            arc(18., 6., 8.75, 72., 198.);
        }
        Icon::Settings => {
            // Rounded six-lobe gear, optically balanced against the mic and mixer.
            let mut contour = Vec::with_capacity(36);
            for tooth in 0..6 {
                for (offset, radius) in [
                    (-30., 7.6),
                    (-16., 8.),
                    (-10., 10.1),
                    (10., 10.1),
                    (16., 8.),
                ] {
                    let a = (60. * tooth as f32 + 30. + offset).to_radians();
                    contour.push(center + Vec2::angled(a) * (u * radius));
                }
            }
            p.add(Shape::closed_line(contour, pen));
            ring(center, 3.35);
        }
    }
}

/// A closed shackle reserves the strip. An open one allows reassignment.
pub fn channel_lock(p: &Painter, center: Pos2, s: f32, color: Color32, locked: bool) {
    let point = |x, y| center + vec2(x, y) * s;
    let pen = Stroke::new(1.3 * s, color);
    p.rect_stroke(
        Rect::from_min_max(point(-5.4, -1.), point(5.4, 7.)),
        2. * s,
        pen,
        StrokeKind::Middle,
    );
    let x = if locked { 0. } else { 1.6 };
    let mut shackle = vec![point(x - 3.5, -1.)];
    for i in 0..=12 {
        let a = std::f32::consts::PI * i as f32 / 12.;
        shackle.push(point(x - 3.5 * a.cos(), -3.4 - 3.5 * a.sin()));
    }
    if locked {
        shackle.push(point(3.5, -1.));
    }
    p.add(Shape::line(shackle, pen));
    p.line_segment([point(0., 2.2), point(0., 3.8)], pen);
}

pub(crate) fn icon_button(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    icon: Icon,
    label: &str,
    s: f32,
) -> Response {
    toggle_icon(ui, rect, id, icon, label, false, s)
}

pub(crate) fn action(icon: Icon, label: &str, s: f32) -> impl Widget + '_ {
    move |ui: &mut Ui| {
        let (id, r) = ui.allocate_space(Vec2::splat(32. * s));
        icon_button(ui, r, id, icon, label, s)
    }
}

pub(crate) fn toggle_icon(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    icon: Icon,
    label: &str,
    on: bool,
    s: f32,
) -> Response {
    let pal = crate::theme::palette(ui.ctx());
    let hit = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let active = hit.hovered() || hit.has_focus();
    let hover = crate::theme::motion(ui.ctx(), id.with("hover"), active, 0.10);
    if hover > 0. {
        ui.painter()
            .rect_filled(rect, 5. * s, pal.hover.gamma_multiply(hover));
    }
    draw(
        ui.painter(),
        rect.center(),
        icon,
        0.88 * s,
        if icon == Icon::Muted || ((active || on) && icon == Icon::Remove) {
            Color32::from_rgb(234, 87, 88)
        } else if on || active {
            pal.accent
        } else {
            pal.muted
        },
    );
    hit.on_hover_text(label)
}

pub(crate) fn shortcut(
    ui: &mut Ui,
    row: Rect,
    id: Id,
    keys: Option<&str>,
    help: &str,
    s: f32,
) -> (Response, Rect) {
    let pal = crate::theme::palette(ui.ctx());
    let area = row.with_max_x(row.right() - if keys.is_some() { 34. * s } else { 0. });
    let hit = ui
        .interact(area, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let active = hit.hovered() || hit.has_focus();
    hit.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), keys.unwrap_or(help))
    });
    if active {
        ui.painter()
            .rect_filled(area.shrink2(vec2(0., 2. * s)), 4. * s, pal.surface);
    }
    let right = area.right_center() - vec2(4. * s, 0.);
    let Some(keys) = keys else {
        if active {
            draw(
                ui.painter(),
                right - vec2(14. * s, 0.),
                Icon::Add,
                0.82 * s,
                pal.accent,
            );
        }
        return (hit.on_hover_text(help), area.with_max_x(right.x - 34. * s));
    };
    let galley = ui
        .painter()
        .layout_no_wrap(keys.into(), FontId::proportional(14. * s), pal.fg);
    let size = vec2((galley.size().x + 20. * s).min(230. * s), 28. * s);
    let rect = Rect::from_center_size(right - vec2(size.x / 2., 0.), size);
    ui.painter().rect(
        rect,
        5. * s,
        pal.surface,
        Stroke::new(1_f32, if active { pal.accent } else { pal.line }),
        StrokeKind::Inside,
    );
    ui.painter()
        .with_clip_rect(rect)
        .galley(rect.center() - galley.size() / 2., galley, pal.fg);
    (
        hit.on_hover_text(help),
        area.with_max_x(rect.left() - 10. * s),
    )
}

use eframe::egui::*;

#[derive(Clone, Copy)]
#[cfg_attr(windows, allow(dead_code))]
pub enum Icon {
    Bell,
    Pads,
    Bindings,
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
    match icon {
        Icon::Bindings => {
            arc(12., 12., 9., 0., 360.);
            for (x, y) in [(6.5, 12.), (8., 8.), (12., 6.5), (16., 8.), (17.5, 12.)] {
                p.circle_filled(at(x, y), 1.25 * u, color);
            }
            line(at(12., 18.), at(12., 21.));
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

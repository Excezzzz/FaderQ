use eframe::egui::{Color32, Painter, Rect, Shape, Stroke, vec2};

// Four parallel bars. Every left edge lies on x + y/4 = 7 + 7*i.
// Width is 5, gap is 2 in this grid, including the accent.
type Face = &'static [(i32, i32)];
const PULSES: [Face; 3] = [
    &[(1, 24), (5, 8), (10, 8), (6, 24)],
    &[(7, 28), (13, 4), (18, 4), (12, 28)],
    &[(15, 24), (18, 12), (23, 12), (20, 24)],
];
const ACCENT: Face = &[(23, 20), (26, 8), (31, 8), (28, 20)];
pub fn mark(p: &Painter, rect: Rect, fg: Color32, accent: Color32) {
    let scale = rect.width().min(rect.height()) / 32.;
    for (&points, color) in PULSES.iter().map(|f| (f, fg)).chain([(&ACCENT, accent)]) {
        let vertices = points
            .iter()
            .map(|&(x, y)| rect.center() + vec2((x - 16) as f32, (y - 16) as f32) * scale)
            .collect();
        p.add(Shape::convex_polygon(vertices, color, Stroke::NONE));
    }
}

// Keep fractional sample positions by scaling the vertices instead.
fn inside(face: Face, x: i32, y: i32) -> bool {
    let mut previous = face[face.len() - 1];
    for &(bx, by) in face {
        let (ax, ay) = previous;
        if (bx - ax) * (y - 6 * ay) < (by - ay) * (x - 6 * ax) {
            return false;
        }
        previous = (bx, by);
    }
    true
}

// Match the packaged tile. Four samples per axis land on odd coordinates
// of the 256-unit grid, with the 32-unit mark inset by four pixels.
pub(crate) fn tray_argb() -> Vec<u8> {
    let mut data = Vec::with_capacity(32 * 32 * 4);
    for row in 0..32 {
        for col in 0..32 {
            let mut rgb = [0u32; 3];
            let mut count = 0;
            for dy in [1, 3, 5, 7] {
                for dx in [1, 3, 5, 7] {
                    let x = col * 8 + dx;
                    let y = row * 8 + dy;
                    let u = x - x.clamp(56, 200);
                    let v = y - y.clamp(56, 200);
                    if u * u + v * v > 56 * 56 {
                        continue;
                    }
                    let (x, y) = (x - 32, y - 32);
                    let color = if inside(ACCENT, x, y) {
                        [117, 197, 255]
                    } else if PULSES.iter().any(|f| inside(f, x, y)) {
                        [242; 3]
                    } else {
                        [8; 3]
                    };
                    count += 1;
                    for (sum, value) in rgb.iter_mut().zip(color) {
                        *sum += value;
                    }
                }
            }
            data.push(((count * 255 + 8) / 16) as u8);
            data.extend(rgb.map(|sum| ((sum + count / 2) / count.max(1)) as u8));
        }
    }
    data
}

pub(crate) fn window_icon() -> eframe::egui::IconData {
    let mut rgba = tray_argb();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.rotate_left(1);
    }
    eframe::egui::IconData {
        rgba,
        width: 32,
        height: 32,
    }
}

#[test]
fn parallel_edges_have_equal_clearance() {
    for (i, face) in PULSES.into_iter().chain([ACCENT]).enumerate() {
        let left = 28 * (1 + i as i32);
        for (&(x, y), offset) in face.iter().zip([0, 0, 20, 20]) {
            assert_eq!(4 * x + y, left + offset);
        }
    }
}

use crate::{
    App,
    i18n::t,
    matrix::{Matrix, Ports},
    pulse::processor_node,
    theme::palette,
};
use eframe::egui::*;

struct Port {
    key: String,
    name: String,
    offline: bool,
}
fn ports(live: Ports, saved: impl Iterator<Item = String>, matrix: &mut Matrix) -> Vec<Port> {
    let mut list = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for (key, name) in live {
        if key.is_empty() || !seen.insert(key.clone()) {
            continue;
        }
        if !name.is_empty() && matrix.labels.get(&key) != Some(&name) {
            matrix.labels.insert(key.clone(), name.clone());
        }
        list.push(Port {
            key,
            name,
            offline: false,
        });
    }
    for key in saved {
        if seen.insert(key.clone()) {
            list.push(Port {
                name: matrix.labels.get(&key).unwrap_or(&key).clone(),
                key,
                offline: true,
            });
        }
    }
    list
}

fn label(ui: &Ui, rect: Rect, text: &str, ink: Color32, size: f32, left: bool) {
    let mut job = eframe::egui::text::LayoutJob::simple_singleline(
        text.into(),
        FontId::proportional(size),
        ink,
    );
    job.wrap = eframe::egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = ui.painter().layout_job(job);
    let mut pos = rect.center() - galley.size() * 0.5;
    if left {
        pos.x = rect.left();
    }
    ui.painter().galley(pos, galley, ink);
}

fn profile(ui: &mut Ui, rect: Rect, key: &str, names: &[String], matrix: &mut Matrix, s: f32) {
    let current = matrix.profiles.get(key).map(String::as_str);
    let live = t("Live EQ", "Текущий EQ");
    let direct = t("Direct", "Без обработки");
    let selected = match current {
        None => live,
        Some("") => direct,
        Some(name) => name,
    };
    let mut choice = current;
    crate::theme::dropdown(ui, ("profile", key), rect, s)
        .selected_text(selected)
        .show_ui(ui, |ui| {
            for (value, title) in [(None, live), (Some(""), direct)]
                .into_iter()
                .chain(names.iter().map(|n| (Some(n.as_str()), n.as_str())))
            {
                if ui.selectable_label(current == value, title).clicked() {
                    choice = value;
                    ui.close();
                }
            }
        });
    if choice != current {
        if let Some(name) = choice {
            matrix.profiles.insert(key.into(), name.into());
        } else {
            matrix.profiles.remove(key);
        }
    }
}

fn output_fader(ui: &mut Ui, r: Rect, sink: &crate::mixer::Channel, s: f32) -> Option<f32> {
    let pal = palette(ui.ctx());
    let hit = ui
        .interact(
            r,
            ui.id().with(("device-volume", &sink.key)),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    let track = r.shrink2(vec2(7. * s, 0.)).with_max_x(r.right() - 59. * s);
    let drag = hit.dragged() || hit.clicked();
    let value = if hit.double_clicked() {
        Some(1.)
    } else if drag {
        hit.interact_pointer_pos()
            .map(|pos| remap_clamp(pos.x, track.x_range(), 0.0..=1.0))
    } else {
        None
    };
    let v = value.unwrap_or(sink.level);
    let x = lerp(track.x_range(), v.clamp(0., 1.));
    let y = track.center().y;
    let color = if hit.hovered() || drag {
        pal.accent
    } else if sink.muted {
        pal.muted
    } else {
        pal.fg
    };
    let p = ui.painter();
    p.hline(track.x_range(), y, Stroke::new(2. * s, pal.track));
    p.hline(track.left()..=x, y, Stroke::new(2. * s, color));
    p.circle_filled(pos2(x, y), 5. * s, color);
    p.text(
        r.right_center() - vec2(4. * s, 0.),
        Align2::RIGHT_CENTER,
        format!("{:.0}%", 100. * v),
        FontId::monospace(13. * s),
        color,
    );
    hit.on_hover_text(t(
        "Device volume · double-click for 100%",
        "Громкость устройства · двойной щелчок для 100%",
    ));
    value
}
struct Grid<'a> {
    devices: Vec<Port>,
    apps: Vec<Port>,
    profiles: Option<&'a [String]>,
}
impl Grid<'_> {
    fn show(
        self,
        ui: &mut Ui,
        m: &mut Matrix,
        s: f32,
        sinks: &[crate::mixer::Channel],
        change: &mut Option<(String, f32)>,
    ) {
        let input = self.profiles.is_none();
        let pal = palette(ui.ctx());
        let title = if input {
            t("Inputs", "Входы")
        } else {
            t("Outputs", "Выходы")
        };
        let description = if !self.apps.is_empty() && self.apps.iter().all(|a| a.offline) {
            if input {
                t(
                    "No apps using the microphone",
                    "Приложения не используют микрофон",
                )
            } else {
                t("No apps playing audio", "Нет воспроизведения")
            }
        } else if input {
            t("One microphone per app", "Один микрофон на приложение")
        } else {
            t(
                "One or more outputs per app",
                "Один или несколько выходов на приложение",
            )
        };
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42. * s), Sense::hover());
        label(
            ui,
            bar.with_max_x(bar.left() + 128. * s),
            title,
            pal.fg,
            21. * s,
            true,
        );
        label(
            ui,
            bar.with_min_x(bar.left() + 132. * s),
            description,
            pal.muted,
            14. * s,
            true,
        );
        let side = if input { 336. } else { 524. } * s;
        let width = 100. * s;
        let h = 46. * s;
        let rows = self.devices.len() + 1;
        let height = (rows + 1) as f32 * h;
        let (r, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), height + 14. * s), Sense::hover());
        let origin = r.min;
        let y = |j: usize| origin.y + h * j as f32;
        let split = origin.x + side;
        let stroke = Stroke::new(1_f32, pal.line);
        let p = ui.painter().clone();
        for j in 0..=rows + 1 {
            let end = if self.apps.is_empty() && j > 0 && j <= rows {
                split
            } else {
                r.right()
            };
            p.hline(r.left()..=end, y(j), stroke);
        }
        p.vline(split, y(0)..=y(rows + 1), stroke);
        let header = Rect::from_min_size(origin, vec2(side, h)).shrink2(vec2(10. * s, 0.));
        label(
            ui,
            header,
            if input {
                t("Microphone", "Микрофон")
            } else {
                t("Device", "Устройство")
            },
            pal.muted,
            14. * s,
            true,
        );
        if !input {
            label(
                ui,
                header.with_min_x(split - 330. * s),
                t("Volume", "Громкость"),
                pal.muted,
                14. * s,
                true,
            );
            label(
                ui,
                header.with_min_x(split - 145. * s),
                t("Profile", "Профиль"),
                pal.muted,
                14. * s,
                true,
            );
        }
        label(
            ui,
            header.translate(vec2(0., h)),
            t("System", "Система"),
            pal.fg,
            15. * s,
            true,
        );
        for (j, device) in self.devices.iter().enumerate() {
            let row = header.translate(vec2(0., (j + 2) as f32 * h));
            let name = if input {
                row
            } else {
                row.with_max_x(split - 341. * s)
            };
            let ink = if device.offline { pal.muted } else { pal.fg };
            let caption = if device.offline {
                format!("{} · {}", t("Offline", "Отключено"), device.name)
            } else {
                device.name.clone()
            };
            label(ui, name, &caption, ink, 15. * s, true);
            ui.interact(
                name,
                ui.id().with(("device", input, &device.key)),
                Sense::hover(),
            )
            .on_hover_text(format!("{caption}\n{}", device.key));
            if let Some(names) = self.profiles {
                if let Some(sink) = sinks.iter().find(|c| c.key == device.key)
                    && let Some(level) = output_fader(
                        ui,
                        row.with_min_x(split - 334. * s)
                            .with_max_x(split - 162. * s),
                        sink,
                        s,
                    )
                {
                    *change = Some((device.key.clone(), level));
                }
                profile(
                    ui,
                    row.with_min_x(split - 153. * s).shrink2(vec2(0., 7. * s)),
                    &device.key,
                    names,
                    m,
                    s,
                );
            }
        }
        let area = Rect::from_min_max(pos2(split, origin.y), r.max);
        if self.apps.is_empty() {
            let body = area.with_max_y(y(rows + 1)).intersect(ui.clip_rect());
            if body.is_positive() {
                let (icon, message) = if input {
                    (
                        crate::icons::Icon::Mic,
                        t(
                            "No apps using the microphone",
                            "Приложения не используют микрофон",
                        ),
                    )
                } else {
                    (
                        crate::icons::Icon::Mixer,
                        t("No apps playing audio", "Нет воспроизведения"),
                    )
                };
                let painter = p.with_clip_rect(body);
                let text = painter.layout(
                    message.into(),
                    FontId::proportional(14. * s),
                    pal.muted,
                    (body.width() - 54. * s).max(1.),
                );
                let at = body.center() - vec2((text.size().x + 30. * s) * 0.5, 0.);
                crate::icons::draw(&painter, at + vec2(10. * s, 0.), icon, 0.88 * s, pal.muted);
                painter.galley(at + vec2(30. * s, -0.5 * text.size().y), text, pal.muted);
            }
            return;
        }
        let mut child = ui.new_child(UiBuilder::new().max_rect(area));
        child.set_clip_rect(ui.clip_rect().intersect(area));
        ScrollArea::horizontal()
            .id_salt(("ports", input))
            .show(&mut child, |ui| {
                let x0 = ui.cursor().min.x;
                ui.set_min_size(vec2(width * self.apps.len() as f32, height));
                for (i, app) in self.apps.iter().enumerate() {
                    let x = x0 + i as f32 * width;
                    let col = Rect::from_min_size(pos2(x, origin.y), vec2(width, height));
                    if !ui.is_rect_visible(col) {
                        continue;
                    }
                    let name = col.with_max_y(y(1)).shrink(4. * s);
                    let ink = if app.offline { pal.muted } else { pal.fg };
                    label(ui, name, &app.name, ink, 14. * s, false);
                    ui.interact(name, ui.id().with(("app", input, &app.key)), Sense::hover())
                        .on_hover_text(&app.name);
                    ui.painter().vline(col.right(), col.y_range(), stroke);
                    for j in 0..rows {
                        let dev = j.checked_sub(1).map(|k| &self.devices[k]);
                        let key = &app.key;
                        let active = if input {
                            m.inputs.get(key) == dev.map(|d| &d.key)
                        } else {
                            match dev {
                                Some(d) => m.sends.get(key).is_some_and(|v| v.contains(&d.key)),
                                None => !m.sends.contains_key(key),
                            }
                        };
                        let cell =
                            Rect::from_min_size(pos2(x, y(j + 1)), vec2(width, h)).shrink(1.);
                        let resp = ui
                            .interact(
                                cell,
                                ui.id().with((input, key, dev.map(|d| &d.key))),
                                Sense::click(),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand);
                        if resp.hovered() {
                            ui.painter().rect_filled(cell, 0., pal.hover);
                        }
                        let point = Rect::from_center_size(cell.center(), Vec2::splat(21. * s));
                        let offline = app.offline || dev.is_some_and(|d| d.offline);
                        let color = if active {
                            if offline {
                                pal.muted
                            } else if j == 0 {
                                pal.fg
                            } else {
                                pal.accent
                            }
                        } else if resp.hovered() {
                            pal.muted
                        } else {
                            pal.track
                        };
                        ui.painter().rect(
                            point,
                            3. * s,
                            if active { color } else { pal.surface },
                            Stroke::new(1_f32, color),
                            StrokeKind::Inside,
                        );
                        if active {
                            ui.painter().circle_filled(point.center(), 3. * s, pal.bg);
                        }
                        if resp.clicked() {
                            if input {
                                if let Some(d) = dev.filter(|_| !active) {
                                    m.inputs.insert(key.clone(), d.key.clone());
                                } else {
                                    m.inputs.remove(key);
                                }
                            } else if let Some(d) = dev {
                                let set = m.sends.entry(key.clone()).or_default();
                                if !set.remove(&d.key) {
                                    set.insert(d.key.clone());
                                }
                                if set.is_empty() {
                                    m.sends.remove(key);
                                }
                            } else {
                                m.sends.remove(key);
                            }
                        }
                    }
                }
            });
    }
}
pub fn show(ui: &mut Ui, app: &mut App, s: f32) {
    let m = &mut app.mix.state.matrix;
    let live = app
        .mix
        .sinks
        .iter()
        .filter(|c| !processor_node(&c.key) && c.key != "auto_null" && !c.key.ends_with(".monitor"))
        .map(|c| (c.key.clone(), c.display_label().into()))
        .collect();
    let saved: Vec<_> = m
        .sends
        .values()
        .flatten()
        .chain(m.profiles.keys())
        .cloned()
        .collect();
    let devices = ports(live, saved.into_iter(), m);
    let mut keys = std::collections::BTreeSet::new();
    let mut apps: Vec<_> = app.mix.strips[..app.mix.strips.len() - 1]
        .iter()
        .chain(&app.mix.apps)
        .filter(|c| !c.key.is_empty() && keys.insert(&c.key))
        .map(|c| Port {
            key: c.key.clone(),
            name: c.display_label().into(),
            offline: c.ids.is_empty(),
        })
        .collect();
    for key in m.sends.keys().filter(|k| !keys.contains(*k)) {
        apps.push(Port {
            key: key.clone(),
            name: key.clone(),
            offline: true,
        });
    }
    let playback = Grid {
        devices,
        apps,
        profiles: Some(&app.session.profiles),
    };
    let (sources, clients) = {
        let (mut sources, clients) = app.session.matrix.capture.lock().unwrap().clone();
        for (key, name) in &app.mix.inputs {
            if !sources.iter().any(|(k, _)| k == key) {
                sources.push((key.clone(), name.clone()));
            }
        }
        if app.mic_output.is_some() && !sources.iter().any(|(k, _)| k == "faderq.mic") {
            sources.push(("faderq.mic".into(), "FaderQ Mic".into()));
        }
        (sources, clients)
    };
    let devices = ports(
        sources,
        m.inputs.values().cloned().collect::<Vec<_>>().into_iter(),
        m,
    );
    let apps = ports(
        clients,
        m.inputs.keys().cloned().collect::<Vec<_>>().into_iter(),
        m,
    );
    let recording = Grid {
        devices,
        apps,
        profiles: None,
    };
    let mut change = None;
    let half = (ui.available_height() - 12. * s) * 0.5;
    let desired = |g: &Grid<'_>| (148. + 46. * g.devices.len() as f32) * s + 8.;
    let out_height = desired(&playback).min(half + (half - desired(&recording)).max(0.));
    ScrollArea::vertical()
        .id_salt("routing-out")
        .max_height(out_height)
        .show(ui, |ui| {
            playback.show(ui, m, s, &app.mix.sinks, &mut change);
        });
    ui.add_space(12. * s);
    ScrollArea::vertical().id_salt("routing-in").show(ui, |ui| {
        recording.show(ui, m, s, &[], &mut change);
    });
    if let Some((key, value)) = change {
        app.mix.output_level(&key, value);
    }
}

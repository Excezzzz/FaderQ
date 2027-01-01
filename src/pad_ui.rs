use super::{Action, Board, Effect, PAGES, SLOTS, Sample, TOTAL, t};
use crate::{
    App, Source,
    theme::{self, blend, button},
};
use eframe::egui::*;

fn play(ui: &mut Ui, r: Rect, playing: bool, s: f32) -> bool {
    let pal = theme::palette(ui.ctx());
    let response = ui
        .interact(
            r,
            ui.id()
                .with(("play", r.left().to_bits(), r.top().to_bits())),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if playing {
            t("Pause", "Пауза")
        } else {
            t("Preview · monitor only", "Прослушать · только в наушниках")
        });
    let c = r.center();
    let ink = if response.hovered() || playing {
        pal.accent
    } else {
        pal.fg
    };
    let p = ui.painter();
    p.circle_filled(
        c,
        r.height() * 0.48,
        if response.hovered() {
            pal.hover
        } else {
            pal.surface
        },
    );
    if playing {
        for x in [-3., 3.] {
            p.rect_filled(
                Rect::from_center_size(c + vec2(x, 0.) * s, vec2(3., 12.) * s),
                1.,
                ink,
            );
        }
    } else {
        p.add(Shape::convex_polygon(
            vec![
                c + vec2(-4., -6.) * s,
                c + vec2(6., 0.) * s,
                c + vec2(-4., 6.) * s,
            ],
            ink,
            Stroke::NONE,
        ));
    }
    response.clicked()
}
fn label(p: &Painter, r: Rect, name: &str, size: f32, color: Color32) {
    let mut job =
        text::LayoutJob::simple_singleline(name.to_owned(), FontId::proportional(size), color);
    job.wrap.max_width = r.width().max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = p.layout_job(job);
    p.galley(pos2(r.left(), r.center().y - g.size().y * 0.5), g, color);
}
fn wave(p: &Painter, r: Rect, peaks: &[f32], pos: f32, color: Color32, accent: Color32) {
    let bins = ((r.width() / 2.) as usize).clamp(1, 640).min(peaks.len());
    let step = r.width() / bins as f32;
    for j in 0..bins {
        let peak = peaks[j * peaks.len() / bins..(j + 1) * peaks.len() / bins]
            .iter()
            .copied()
            .fold(0., f32::max);
        let x = r.left() + step * (j as f32 + 0.5);
        let amp = (peak.sqrt().min(1.) * r.height() * 0.48).max(0.65);
        p.vline(
            x,
            r.center().y - amp..=r.center().y + amp,
            Stroke::new(
                step.min(1.4),
                if x < r.left() + pos * r.width() {
                    accent
                } else {
                    color
                },
            ),
        );
    }
    if pos > 0. {
        p.vline(
            r.left() + pos * r.width(),
            r.y_range(),
            Stroke::new(1_f32, accent),
        );
    }
}
fn level(ui: &mut Ui, r: Rect, s: f32, title: &str, v: &mut f32, default: f32, depth: bool) {
    let pal = theme::palette(ui.ctx());
    let line = r.bottom() - 14. * s;
    let x = r.x_range().shrink(6. * s);
    let resp = ui
        .interact(r, ui.id().with(title), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    let range = if depth { 0.0..=100. } else { -60.0..=0. };
    if resp.double_clicked() {
        *v = default
    } else if (resp.dragged() || resp.clicked())
        && let Some(pt) = resp.interact_pointer_pos()
    {
        *v = remap_clamp(pt.x, x, range.clone()).round();
    }
    let a = remap_clamp(*v, range, x);
    let p = ui.painter();
    label(
        p,
        Rect::from_min_size(r.min, vec2(r.width() - 68. * s, 20. * s)),
        title,
        14. * s,
        pal.muted,
    );
    let txt = if depth {
        format!("{v:.0}%")
    } else if *v <= -60. {
        "−∞ dB".into()
    } else {
        format!("{v:.0} dB")
    };
    p.text(
        r.right_top() + vec2(0., 10. * s),
        Align2::RIGHT_CENTER,
        txt,
        FontId::monospace(13. * s),
        pal.fg,
    );
    p.hline(x, line, Stroke::new(2. * s, pal.track));
    p.hline(x.min..=a, line, Stroke::new(2. * s, pal.fg));
    p.circle_filled(
        pos2(a, line),
        5. * s,
        if resp.hovered() { pal.accent } else { pal.fg },
    );
}
impl Board {
    pub fn edit(&mut self, i: usize) {
        if i >= TOTAL || self.busy || self.editor.is_some() || self.confirm.is_some() {
            return;
        }
        self.set_page(i / SLOTS);
        self.stop_preview();
        self.selected = i;
        self.chooser = true;
        self.learn = false;
        self.confirm = None;
        self.query.clear();
        self.effects = matches!(self.pads[i].action, Some(Action::Fx(_)));
    }
    fn progress(&self, i: usize, sample: &Sample) -> f32 {
        self.voices[i]
            .as_ref()
            .map_or(0., |v| v.pos as f32 * 2. / sample.pcm.len() as f32)
    }
    fn shortcuts(&mut self, events: &[Event]) {
        const KEYS: [Key; SLOTS] = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        for event in events {
            let Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = event
            else {
                continue;
            };
            if !modifiers.is_none() {
                continue;
            }
            match key {
                Key::PageUp => self.set_page(self.page().saturating_sub(1)),
                Key::PageDown => self.set_page(self.page() + 1),
                _ => {
                    if let Some(slot) = KEYS.iter().position(|k| k == key) {
                        self.learn = false;
                        self.fire(self.page() * SLOTS + slot);
                        if self.chooser {
                            break;
                        }
                    }
                }
            }
        }
    }
    fn pages(&mut self, ui: &mut Ui, header: Rect, s: f32) {
        let rect = |x, w| Rect::from_min_size(header.min + vec2(x, 3.) * s, vec2(w, 32.) * s);
        let page = self.page();
        let prev = button(ui, rect(138., 32.), "‹", false, s)
            .on_hover_text(t("Previous page · PgUp", "Предыдущая страница · PgUp"));
        let next = button(ui, rect(273., 32.), "›", false, s)
            .on_hover_text(t("Next page · PgDn", "Следующая страница · PgDn"));
        if prev.clicked() {
            self.set_page(page.saturating_sub(1));
        } else if next.clicked() {
            self.set_page(page + 1);
        }
        label(
            ui.painter(),
            rect(180., 90.),
            &format!("{} {}/{}", t("Page", "Стр."), self.page() + 1, PAGES),
            14. * s,
            theme::palette(ui.ctx()).fg,
        );
    }
    fn grid(&mut self, ui: &mut Ui, r: Rect, s: f32, connected: &[Vec<crate::midi::Key>; SLOTS]) {
        let pal = theme::palette(ui.ctx());
        let gap = 10. * s;

        let p = ui.painter().clone();
        for (slot, keys) in connected.iter().enumerate() {
            let cols = if slot < 5 { 5. } else { 4. };
            let size = (r.size() - vec2((cols - 1.) * gap, gap)) / vec2(cols, 2.);
            let i = self.page() * SLOTS + slot;
            let rect = Rect::from_min_size(
                r.min
                    + vec2(
                        (slot % 5) as f32 * (size.x + gap),
                        (slot / 5) as f32 * (size.y + gap),
                    ),
                size,
            );
            let id = Id::new(("soundpad", i));
            let selected = i == self.selected;
            let edit =
                Rect::from_min_size(rect.right_top() + vec2(-40., 2.) * s, vec2(38., 32.) * s);
            let resp = ui
                .interact(rect, id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let resp = if keys.is_empty() {
                resp
            } else {
                resp.on_hover_text(
                    keys.iter()
                        .copied()
                        .map(crate::learn::key_name)
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            };
            let more = ui
                .interact(edit, id.with("edit"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(t("Assign sound or effect", "Назначить звук или эффект"));
            let lit = theme::motion(ui.ctx(), id.with("live"), self.active(i), 0.12);
            let hover = theme::motion(
                ui.ctx(),
                id.with("hover"),
                resp.hovered() || more.hovered(),
                0.11,
            );
            let fill = blend(
                if self.pads[i].action.is_some() {
                    pal.surface
                } else {
                    pal.bg
                },
                pal.hover,
                hover,
            );
            p.rect_filled(rect, 8. * s, blend(fill, pal.accent, lit * 0.09));
            p.rect_stroke(
                rect,
                8. * s,
                Stroke::new(
                    1_f32,
                    if selected || self.active(i) {
                        pal.accent
                    } else {
                        pal.line
                    },
                ),
                StrokeKind::Inside,
            );
            let inner = rect.shrink2(vec2(15., 10.) * s);
            let ink = if selected || self.active(i) {
                pal.accent
            } else {
                pal.muted
            };
            let pos = inner.min + vec2(0., 8. * s);
            p.text(
                pos,
                Align2::LEFT_CENTER,
                format!("{:02}", slot + 1),
                FontId::monospace(13. * s),
                ink,
            );
            if !keys.is_empty() {
                p.circle_filled(pos + vec2(23. * s, 0.), 2.5 * s, pal.accent);
            }
            let info = match self.pads[i].action {
                Some(Action::Clip(id)) => self
                    .clips
                    .iter()
                    .find(|c| c.id == id)
                    .map_or(String::new(), |c| format!("{:.2} s", c.seconds)),
                Some(Action::Fx(_)) => "FX  /  MIC".into(),
                None => String::new(),
            };
            p.text(
                pos + vec2(35. * s, 0.),
                Align2::LEFT_CENTER,
                info,
                FontId::monospace(11.5 * s),
                pal.muted,
            );
            for j in -1..=1 {
                p.circle_filled(
                    edit.center() + vec2(j as f32 * 5. * s, 0.),
                    1.3 * s,
                    if more.hovered() {
                        pal.accent
                    } else {
                        pal.muted
                    },
                );
            }
            let mid =
                Rect::from_min_size(inner.min + vec2(0., 19. * s), vec2(inner.width(), 30. * s));
            if self.pads[i].action.is_some() {
                label(
                    &p,
                    mid,
                    self.name(i),
                    17. * s,
                    if self.pads[i].action.is_some() {
                        pal.fg
                    } else {
                        pal.muted
                    },
                );
            }
            let lower = Rect::from_min_max(inner.min + vec2(0., 52. * s), inner.max);
            match self.pads[i].action {
                Some(Action::Clip(id)) => {
                    if let Some(sample) = self.samples.get(&id) {
                        wave(
                            &p,
                            lower,
                            &sample.peaks,
                            self.progress(i, sample),
                            blend(pal.bg, ink, 0.68),
                            pal.accent,
                        )
                    } else {
                        label(
                            &p,
                            lower,
                            if self.loading.contains(&id) {
                                "…"
                            } else {
                                t("Unavailable", "Недоступно")
                            },
                            13. * s,
                            pal.muted,
                        )
                    }
                }
                Some(Action::Fx(f)) => {
                    let active = self.fx[i];
                    p.circle_filled(
                        lower.left_center() + vec2(4. * s, 0.),
                        3.5 * s,
                        if active { pal.accent } else { pal.track },
                    );
                    p.text(
                        lower.left_center() + vec2(16. * s, 0.),
                        Align2::LEFT_CENTER,
                        if active {
                            t("On", "Вкл")
                        } else {
                            t("Off", "Выкл")
                        },
                        FontId::proportional(13. * s),
                        ink,
                    );
                    p.text(
                        lower.right_center(),
                        Align2::RIGHT_CENTER,
                        {
                            let pad = &self.pads[i];
                            let [a, b, _] = pad.params.unwrap_or_else(|| f.defaults(pad.depth));
                            match f.stage() {
                                0 => format!("{a:.0} Hz"),
                                3 => format!("{a:.0}%"),
                                _ => format!("{b:.1}:1"),
                            }
                        },
                        FontId::monospace(13. * s),
                        ink,
                    );
                }
                None => {
                    p.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        "+",
                        FontId::proportional(24. * s),
                        ink,
                    );
                    p.text(
                        rect.center() + vec2(0., 24. * s),
                        Align2::CENTER_CENTER,
                        self.name(i),
                        FontId::proportional(13. * s),
                        pal.muted,
                    );
                }
            }
            let dropped = ui.input(|v| {
                v.pointer.hover_pos().is_some_and(|pt| rect.contains(pt))
                    && !v.raw.dropped_files.is_empty()
            });
            if self.confirm.is_none() && !self.busy {
                if dropped {
                    self.edit(i);
                    self.import(Some(ui.input(|v| {
                        v.raw
                            .dropped_files
                            .iter()
                            .filter_map(|f| f.path.clone())
                            .collect()
                    })))
                } else if more.clicked()
                    || resp.secondary_clicked()
                    || resp.clicked() && self.pads[i].action.is_none()
                {
                    self.edit(i)
                } else if resp.clicked() {
                    self.learn = false;
                    if ui.input(|v| v.modifiers.shift) {
                        self.selected = i
                    } else {
                        self.chooser = false;
                        self.fire(i)
                    }
                }
            }
        }
    }
    fn chooser(&mut self, ui: &mut Ui, r: Rect, s: f32) {
        let pal = theme::palette(ui.ctx());
        let i = self.selected;
        let rect =
            |x: f32, y: f32, w: f32| Rect::from_min_size(r.min + vec2(x, y) * s, vec2(w, 32.) * s);
        let w = r.width() / s;
        if let Some(id) = self.confirm {
            let name = self
                .clips
                .iter()
                .find(|x| x.id == id)
                .map_or("", |x| x.name.as_str());
            label(
                ui.painter(),
                rect(0., 6., w),
                &format!("{} «{}»?", t("Delete", "Удалить"), name),
                19. * s,
                pal.fg,
            );
            label(
                ui.painter(),
                rect(0., 46., w),
                &format!(
                    "{} {}. {}",
                    t("Pads:", "Пэды:"),
                    if self.uses(id) == 0 {
                        "—".into()
                    } else {
                        self.pads
                            .iter()
                            .enumerate()
                            .filter(|(_, p)| p.action == Some(Action::Clip(id)))
                            .map(|(i, _)| format!("{}.{}", i / SLOTS + 1, i % SLOTS + 1))
                            .collect::<Vec<_>>()
                            .join(", ")
                    },
                    t(
                        "Only the library copy will be removed.",
                        "Удалится только копия из библиотеки."
                    )
                ),
                14. * s,
                pal.muted,
            );
            if !self.busy {
                if button(ui, rect(0., 94., 120.), t("Cancel", "Отмена"), false, s).clicked()
                {
                    self.confirm = None;
                }
                if button(ui, rect(128., 94., 128.), t("Delete", "Удалить"), true, s).clicked()
                {
                    self.delete(id);
                }
            }
            return;
        }
        label(
            ui.painter(),
            rect(0., 0., 92.),
            &format!("{} {:02}", t("Pad", "Пэд"), i % SLOTS + 1),
            16. * s,
            pal.accent,
        );
        let old = if self.effects { 3 } else { self.category };
        let filter = theme::segments(
            ui,
            rect(90., 0., 300.),
            ui.id().with("clip-filter"),
            &[
                t("All", "Все"),
                t("Drums", "Ударные"),
                t("Memes", "Мемы"),
                "FX",
            ],
            old,
            s,
        );
        if filter != old {
            self.stop_preview();
            self.effects = filter == 3;
            self.category = if self.effects { 0 } else { filter };
            self.query.clear();
        }
        if !self.effects {
            ui.put(
                rect(402., 0., (w - 824.).clamp(40., 280.)),
                TextEdit::singleline(&mut self.query)
                    .hint_text(t("Search sounds", "Поиск звуков"))
                    .font(FontId::proportional(14. * s)),
            );
            if button(ui, rect(w - 410., 0., 112.), t("Folder", "Папка"), false, s).clicked() {
                match super::lib::folder().and_then(|path| {
                    std::process::Command::new("xdg-open")
                        .arg(path)
                        .spawn()
                        .map_err(|e| e.to_string())
                }) {
                    Ok(mut child) => {
                        std::thread::spawn(move || {
                            let _ = child.wait();
                        });
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            if button(
                ui,
                rect(w - 289., 0., 152.),
                if self.busy {
                    "…"
                } else {
                    t("+ Import", "+ Импорт")
                },
                false,
                s,
            )
            .clicked()
            {
                self.import(None)
            }
        }
        if button(ui, rect(w - 125., 0., 125.), t("Done", "Готово"), false, s).clicked()
            && !self.busy
        {
            self.stop_preview();
            self.chooser = false;
        }
        let query = self.query.to_lowercase();
        let mut rows = Vec::new();
        if self.effects {
            for fx in Effect::ALL {
                rows.push((
                    Action::Fx(fx),
                    fx.name().to_owned(),
                    t("Microphone", "Микрофон").into(),
                ))
            }
        } else {
            for c in &self.clips {
                if (self.category == 0
                    || c.name.starts_with(if self.category == 1 {
                        "Drums · "
                    } else {
                        "Meme · "
                    }))
                    && c.name.to_lowercase().contains(&query)
                {
                    rows.push((
                        Action::Clip(c.id),
                        super::clip_title(&c.name).to_owned(),
                        format!("{:.2} s", c.seconds),
                    ))
                }
            }
        }
        let list = Rect::from_min_max(r.min + vec2(0., 46. * s), r.max);
        if rows.is_empty() {
            label(
                ui.painter(),
                list,
                t(
                    "Drop audio on a pad or import a file · 120 s / 32 MiB",
                    "Перетащи аудио на пэд или импортируй файл · до 120 с / 32 МиБ",
                ),
                15. * s,
                pal.muted,
            );
            return;
        }
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ScrollArea::vertical()
                .id_salt(("library", self.effects, self.category))
                .auto_shrink([false, false])
                .show_rows(ui, 40. * s, rows.len(), |ui, range| {
                    for n in range {
                        let (action, name, detail) = &rows[n];
                        let (line, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 40. * s),
                            Sense::hover(),
                        );
                        let x = line.right();
                        let y = line.center().y;
                        let area = |right: f32, width: f32| {
                            Rect::from_center_size(
                                pos2(x - (right + width * 0.5) * s, y),
                                vec2(width, 28.) * s,
                            )
                        };
                        ui.painter().hline(
                            line.x_range(),
                            line.top(),
                            Stroke::new(1_f32, pal.line),
                        );
                        let bound = self.pads[i].action == Some(*action);
                        let mut left = line.min;
                        if let Action::Clip(id) = *action {
                            let playing = self.pending == Some((id, i))
                                || self
                                    .audition
                                    .as_ref()
                                    .is_some_and(|(n, e)| *n == id && e.pad == i && e.playing);
                            let icon = Rect::from_center_size(
                                line.left_center() + vec2(17. * s, 0.),
                                vec2(32., 32.) * s,
                            );
                            left.x += 46. * s;
                            let title = Rect::from_min_max(left, pos2(x - 480. * s, line.bottom()));
                            if play(ui, icon, playing, s) {
                                self.audition(id);
                            } else if ui
                                .interact(title, ui.id().with(("listen", id)), Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.replay(id);
                            }
                        }
                        label(
                            ui.painter(),
                            Rect::from_min_max(left, pos2(x - 480. * s, line.bottom())),
                            name,
                            15. * s,
                            if bound { pal.accent } else { pal.fg },
                        );
                        label(ui.painter(), area(348., 120.), detail, 13. * s, pal.muted);
                        if let Action::Clip(id) = action
                            && button(ui, area(248., 92.), t("Edit", "Правка"), false, s).clicked()
                            && !self.busy
                        {
                            self.open_editor(*id);
                        }
                        if button(
                            ui,
                            area(121., 119.),
                            if bound {
                                t("Unassign", "Снять")
                            } else {
                                t("Assign", "Назначить")
                            },
                            bound,
                            s,
                        )
                        .clicked()
                            && !self.busy
                        {
                            self.assign(if bound { None } else { Some(*action) })
                        }
                        if let Action::Clip(id) = action
                            && button(ui, area(6., 105.), t("Delete", "Удалить"), false, s)
                                .clicked()
                            && !self.busy
                        {
                            self.confirm = Some(*id)
                        }
                    }
                });
        });
    }
    fn detail(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        s: f32,
        controller: Option<(&str, bool, &mut crate::transport::Bindings)>,
    ) {
        let pal = theme::palette(ui.ctx());
        let i = self.selected;
        let w = r.width() / s;
        let rect =
            |x: f32, y: f32, w: f32| Rect::from_min_size(r.min + vec2(x, y) * s, vec2(w, 32.) * s);
        let action = self.pads[i].action;
        label(
            ui.painter(),
            rect(0., 0., w - 568.),
            &format!("{:02}   {}", i % SLOTS + 1, self.name(i)),
            18. * s,
            pal.fg,
        );
        if let Some((port, custom, bindings)) = controller {
            let maps = &mut bindings.pads;
            let direct = self.pads[i]
                .binding
                .as_ref()
                .filter(|(p, _)| p == crate::input::stable(port))
                .map(|(_, key)| *key);
            let mapped = direct.or_else(|| maps.slot_button(port, custom, i)).filter(|key|{
                !custom || !matches!(key,super::Key::Note(9,n) if *n==44 || crate::zoom::pad(*n).is_some()) || bindings.banks.pads==crate::banks::Layout::Custom
            });
            let bind = match mapped {
                Some(crate::zoom::REPEAT) if custom => "REPEAT / STOP".into(),
                Some(crate::zoom::MASTER) if custom => "MASTER".into(),
                Some(super::Key::Note(9, n)) if custom && crate::zoom::pad(n).is_some() => {
                    let idx = crate::zoom::pad(n).unwrap();
                    format!(
                        "{} {} · {} {}",
                        t("Bank", "Банк"),
                        idx / 8 + 1,
                        t("Pad", "Пэд"),
                        idx % 8 + 1
                    )
                }
                Some(key) => crate::learn::key_name(key),
                None if custom && bindings.banks.pads == crate::banks::Layout::Sounds => {
                    if i % SLOTS == 8 {
                        "REPEAT / STOP".into()
                    } else {
                        format!("{} {}", t("Pad", "Пэд"), i % SLOTS + 1)
                    }
                }
                None => t("Bind button", "Привязать").into(),
            };
            if button(
                ui,
                rect(w - 550., 0., 140.),
                if self.learn {
                    if custom {
                        t("MIXER · Press…", "MIXER · Нажмите…")
                    } else {
                        t("Press MIDI…", "Нажмите MIDI…")
                    }
                } else {
                    &bind
                },
                self.learn,
                s,
            )
            .on_hover_text(t(
                "MIDI Learn · press a note or button",
                "MIDI Learn · нажми ноту или кнопку",
            ))
            .clicked()
            {
                self.learn = !self.learn
            }
            if let Some(key) = mapped
                && button(ui, rect(w - 405., 0., 82.), t("Reset", "Сброс"), false, s).clicked()
            {
                if direct.is_some() {
                    self.pads[i].binding = None;
                } else {
                    maps.restore_default(port, custom, key);
                }
                self.held[i] = false;
                self.learn = false
            }
        }
        if let Some(Action::Clip(id)) = action {
            let playing = self
                .audition
                .as_ref()
                .is_some_and(|(n, e)| *n == id && e.pad == i && e.playing);
            if play(ui, rect(w - 214., 0., 40.), playing, s) {
                self.audition(id);
            }
        }
        if button(
            ui,
            rect(w - 160., 0., 160.),
            t("Assignment", "Назначение"),
            false,
            s,
        )
        .clicked()
        {
            self.edit(i)
        }
        let graph = Rect::from_min_max(r.min + vec2(0., 52. * s), r.max - vec2(0., 85. * s));
        match action {
            Some(Action::Clip(id)) => {
                if let Some(sample) = self.samples.get(&id) {
                    if button(
                        ui,
                        rect(w - 288., r.height() / s - 76., 164.),
                        t("Edit audio", "Редактор"),
                        false,
                        s,
                    )
                    .clicked()
                    {
                        self.open_editor(id);
                        return;
                    }
                    let seek = ui
                        .interact(graph, ui.id().with(("preview-wave", id)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if seek.clicked()
                        && let Some(at) = seek.interact_pointer_pos()
                    {
                        let offset = ((at.x - graph.left()) / graph.width()).clamp(0., 1.);
                        self.start_preview(id, sample.clone(), i);
                        if let Some((_, ed)) = &mut self.audition {
                            ed.cursor =
                                ((offset * ed.frames() as f32) as usize).min(ed.frames() - 1);
                        }
                        return;
                    }
                    let pos = self
                        .audition
                        .as_ref()
                        .filter(|(current, ed)| *current == id && ed.pad == i)
                        .map_or_else(
                            || self.progress(i, sample),
                            |(_, ed)| ed.cursor as f32 / ed.frames() as f32,
                        );
                    let p = ui.painter();
                    for j in 0..=12 {
                        p.vline(
                            graph.left() + graph.width() * j as f32 / 12.,
                            graph.y_range(),
                            Stroke::new(1_f32, pal.line),
                        );
                    }
                    wave(p, graph, &sample.peaks, pos, pal.muted, pal.accent);
                    let secs = sample.pcm.len() as f32 / 96000.;
                    p.text(
                        graph.left_bottom() + vec2(0., 12. * s),
                        Align2::LEFT_CENTER,
                        format!("{:.2} / {:.2} s", pos * secs, secs),
                        FontId::monospace(12. * s),
                        pal.muted,
                    );
                }
                if button(
                    ui,
                    rect(w - 114., r.height() / s - 76., 114.),
                    t("Loop", "Цикл"),
                    self.pads[i].repeat,
                    s,
                )
                .clicked()
                {
                    self.pads[i].repeat ^= true;
                }
                let step = (r.width() - 124. * s) / 3.;
                for (j, title) in [t("Clip", "Клип"), t("Monitor", "Наушники"), "FaderQ Mic"]
                    .iter()
                    .enumerate()
                {
                    level(
                        ui,
                        Rect::from_min_size(
                            r.left_bottom() + vec2(step * j as f32, -48. * s),
                            vec2(step - 25. * s, 48. * s),
                        ),
                        s,
                        title,
                        &mut self.pads[i].levels[j],
                        super::Pad::default().levels[j],
                        false,
                    );
                }
            }
            Some(Action::Fx(f)) => {
                let pad = &mut self.pads[i];
                let defaults = f.defaults(pad.depth);
                let mut values = pad.params.unwrap_or(defaults);
                let fields: &[(&str, f32, f32, &str)] = match f {
                    Effect::Hall | Effect::Room | Effect::Cavern => &[
                        (t("Mix", "Доля эффекта"), 0., 100., "%"),
                        (t("Decay", "Затухание"), 0.2, 6., "s"),
                        (t("Pre-delay", "Задержка"), 0., 120., "ms"),
                    ],
                    Effect::BassCut => &[(t("Low cut", "Срез низких"), 20., 500., "Hz")],
                    Effect::Hype => &[
                        (t("Gain", "Усиление"), 0., 12., "dB"),
                        (t("Ratio", "Степень"), 1., 10., ":1"),
                        (t("Threshold", "Порог"), -60., 0., "dB"),
                    ],
                    Effect::Underwater => &[(t("High cut", "Срез высоких"), 1000., 5000., "Hz")],
                    Effect::Radio | Effect::Megaphone => &[
                        (t("Low cut", "Срез низких"), 60., 800., "Hz"),
                        (t("High cut", "Срез высоких"), 1200., 9000., "Hz"),
                    ],
                    _ => &[
                        (t("Threshold", "Порог"), -70., 0., "dB"),
                        (t("Ratio", "Степень"), 1., 10., ":1"),
                        (t("Release", "Восстановление"), 20., 1000., "ms"),
                    ],
                };
                let step = r.width() / fields.len() as f32;
                for (n, &(title, min, max, unit)) in fields.iter().enumerate() {
                    let lane = Rect::from_min_size(
                        r.left_bottom() + vec2(step * n as f32, -52. * s),
                        vec2(step - 20. * s, 48. * s),
                    );
                    let resp = ui
                        .interact(
                            lane,
                            ui.id().with(("pad-param", i, n)),
                            Sense::click_and_drag(),
                        )
                        .on_hover_cursor(CursorIcon::ResizeHorizontal);
                    let axis = lane.x_range().shrink(6. * s);
                    if resp.double_clicked() {
                        values[n] = defaults[n]
                    } else if (resp.clicked() || resp.dragged())
                        && let Some(pt) = resp.interact_pointer_pos()
                    {
                        values[n] = remap_clamp(pt.x, axis, min..=max)
                    }
                    let x = remap_clamp(values[n], min..=max, axis);
                    let p = ui.painter();
                    let y = lane.bottom() - 10. * s;
                    let precision = if max <= 10. { 2 } else { 0 };
                    p.text(
                        lane.left_top(),
                        Align2::LEFT_TOP,
                        title,
                        FontId::proportional(14. * s),
                        pal.muted,
                    );
                    p.text(
                        lane.right_top(),
                        Align2::RIGHT_TOP,
                        format!("{:.*} {}", precision, values[n], unit),
                        FontId::monospace(14. * s),
                        pal.fg,
                    );
                    p.hline(axis, y, Stroke::new(2. * s, pal.track));
                    p.hline(axis.min..=x, y, Stroke::new(2. * s, pal.accent));
                    p.circle_filled(pos2(x, y), 5. * s, pal.fg);
                }
                if values != defaults || pad.params.is_some() {
                    pad.params = Some(values)
                }
                let mut fx = crate::eq::Fx::default();
                f.apply(&mut fx, values);
                let plot = Rect::from_min_max(
                    graph.min + vec2(54., 12.) * s,
                    graph.max - vec2(32., 6.) * s,
                );
                if plot.height() > 60. * s {
                    crate::effects::pad_curve(ui.painter(), plot, s, f.stage(), fx)
                }
            }
            None => {
                label(
                    ui.painter(),
                    graph,
                    t(
                        "Choose a pad to assign a sound or a microphone effect",
                        "Выбери пэд, чтобы назначить звук или эффект микрофона",
                    ),
                    16. * s,
                    pal.muted,
                );
            }
        }
    }
}
pub fn show(ui: &mut Ui, app: &mut App, s: f32) {
    let pal = theme::palette(ui.ctx());
    let r = ui.available_rect_before_wrap();
    let connected = app.soundpad_keys();
    let board = &mut app.session.soundpad;
    if board.editor.is_some() {
        board.editor_ui(ui, r, s);
        return;
    }
    if !board.chooser && !board.busy && !ui.ctx().wants_keyboard_input() {
        ui.input(|input| board.shortcuts(&input.events));
    }
    let real = matches!(app.source, Source::Device(_));
    let header = Rect::from_min_size(r.min, vec2(r.width(), 38. * s));
    label(ui.painter(), header, "Soundpad", 23. * s, pal.fg);
    board.pages(ui, header, s);
    let status = if !app.session.prefs.monitor_sink.is_empty()
        && !app
            .mix
            .sinks
            .iter()
            .any(|c| c.key == app.session.prefs.monitor_sink)
    {
        t("Monitor offline", "Выход недоступен")
    } else if !real {
        t("Demo", "Демо")
    } else if app.mic_output.is_none() {
        t(
            "Monitor only · enable FaderQ Mic",
            "Только наушники · включи FaderQ Mic",
        )
    } else if app.mic.settings.muted {
        t("FaderQ Mic muted", "FaderQ Mic заглушён")
    } else if app.mic.settings.bypass {
        t("Mic effects bypassed", "Эффекты микрофона отключены")
    } else {
        t("Monitor + FaderQ Mic", "Наушники + FaderQ Mic")
    };
    let pref = &mut app.session.prefs.monitor_sink;
    let available = app
        .mix
        .sinks
        .iter()
        .filter(|ch| crate::routing::external(&ch.key));
    let name = available.clone().find(|ch| ch.key == *pref);
    let monitor = if pref.is_empty() {
        t("Follow Master", "Как у мастера")
    } else {
        name.map_or(t("Offline", "Не подключено"), |c| {
            c.display_label()
        })
    };
    let width = (header.width() - 536. * s).clamp(140. * s, 305. * s);
    let menu = Rect::from_center_size(
        header.right_center() - vec2(156. * s + width / 2., 0.),
        vec2(width, 32. * s),
    );
    label(
        ui.painter(),
        Rect::from_min_max(
            header.min + vec2(364. * s, 0.),
            pos2(menu.left() - 10. * s, header.bottom()),
        ),
        status,
        13. * s,
        pal.muted,
    );
    theme::dropdown(ui, "soundpad-output", menu, s)
        .selected_text(format!("{} · {monitor}", t("Monitor", "Наушники")))
        .show_ui(ui, |ui| {
            ui.selectable_value(pref, String::new(), t("Follow Master", "Как у мастера"));
            for ch in available {
                ui.selectable_value(pref, ch.key.clone(), ch.display_label());
            }
        });
    if button(
        ui,
        Rect::from_center_size(
            header.right_center() - vec2(70. * s, 0.),
            vec2(140., 32.) * s,
        ),
        t("Library", "Библиотека"),
        board.chooser,
        s,
    )
    .clicked()
        && board.confirm.is_none()
        && !board.busy
    {
        board.edit(board.selected);
        board.effects = false
    }
    if ui.input(|v| v.key_pressed(Key::Escape)) && !board.busy {
        if board.confirm.is_some() {
            board.confirm = None
        } else {
            board.stop_preview();
            board.chooser = false;
            board.learn = false
        }
    }
    let h = ((r.height() - 285. * s) * 0.72).clamp(211. * s, 326. * s);
    let grid = Rect::from_min_size(r.min + vec2(0., 50. * s), vec2(r.width(), h));
    let stop = Rect::from_center_size(
        pos2(header.left() + 335. * s, header.center().y),
        vec2(34., 34.) * s,
    );
    let response = button(ui, stop, "", false, s).on_hover_text(t("Stop all", "Остановить всё"));
    ui.painter().rect_filled(
        Rect::from_center_size(stop.center(), Vec2::splat(11. * s)),
        2.,
        theme::palette(ui.ctx()).fg,
    );
    if response.clicked() {
        board.stop_all();
    }
    board.grid(ui, grid, s, &connected);
    let lower = Rect::from_min_max(
        pos2(r.left(), grid.bottom() + 22. * s),
        r.max - vec2(0., 5. * s),
    );
    ui.painter().hline(
        r.x_range(),
        grid.bottom() + 10. * s,
        Stroke::new(1_f32, pal.line),
    );
    if board.chooser {
        board.chooser(ui, lower, s)
    } else {
        let controller = match &app.source {
            Source::Device(Some(live)) => Some((
                live.name.as_str(),
                live.feedback
                    .as_ref()
                    .is_some_and(crate::zoom::Feedback::custom),
                &mut app.session.prefs.bindings,
            )),
            _ => None,
        };
        board.detail(ui, lower, s, controller)
    }
}

impl Board {
    fn editor_ui(&mut self, ui: &mut Ui, r: Rect, s: f32) {
        let pal = theme::palette(ui.ctx());
        let w = r.width() / s;
        let h = r.height() / s;
        let rect = |x: f32, y: f32, width: f32| {
            Rect::from_min_size(r.min + vec2(x, y) * s, vec2(width, 34.) * s)
        };
        let ed = self.editor.as_mut().unwrap();
        let esc = ui.input(|v| v.key_pressed(Key::Escape));
        label(
            ui.painter(),
            rect(0., 0., 200.),
            t("Trim audio", "Обрезка"),
            21. * s,
            pal.fg,
        );
        if self.busy {
            label(
                ui.painter(),
                rect(0., 65., w),
                t("Processing…", "Обработка…"),
                16. * s,
                pal.muted,
            );
            return;
        }
        if ed.discard {
            label(
                ui.painter(),
                rect(0., 68., w),
                t("Discard unsaved edits?", "Отменить несохранённые правки?"),
                18. * s,
                pal.fg,
            );
            if button(
                ui,
                rect(0., 120., 185.),
                t("Keep editing", "Продолжить"),
                false,
                s,
            )
            .clicked()
                || esc
            {
                ed.discard = false
            }
            if button(
                ui,
                rect(195., 120., 180.),
                t("Discard", "Сбросить"),
                true,
                s,
            )
            .clicked()
            {
                self.editor = None;
            }
            return;
        }
        if ed.join {
            ui.put(
                rect(208., 0., w - 380.),
                TextEdit::singleline(&mut ed.query).hint_text(t("Search sounds", "Поиск звуков")),
            );
            if button(ui, rect(w - 155., 0., 155.), t("Back", "Назад"), false, s).clicked() || esc
            {
                ed.join = false;
            }
            if button(
                ui,
                rect(0., 55., 208.),
                t("Crossfade · 5 ms", "Склейка · 5 мс"),
                ed.crossfade,
                s,
            )
            .clicked()
            {
                ed.crossfade ^= true
            }
            label(
                ui.painter(),
                rect(222., 55., w - 230.),
                t(
                    "Append to the end of the clip",
                    "Добавить в конец текущего звука",
                ),
                15. * s,
                pal.muted,
            );
            let query = ed.query.to_lowercase();
            let list = Rect::from_min_max(r.min + vec2(0., 104.) * s, r.max);
            let mut selected = None;
            ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
                ScrollArea::vertical().id_salt("splice").show(ui, |ui| {
                    for c in self
                        .clips
                        .iter()
                        .filter(|c| c.name.to_lowercase().contains(&query))
                    {
                        let (line, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), 42. * s),
                            Sense::hover(),
                        );
                        let end = line.right();
                        label(
                            ui.painter(),
                            Rect::from_min_max(line.min, line.max - vec2(290. * s, 0.)),
                            &c.name,
                            16. * s,
                            pal.fg,
                        );
                        ui.painter().text(
                            line.right_center() - vec2(166. * s, 0.),
                            Align2::RIGHT_CENTER,
                            format!("{:.3} s", c.seconds),
                            FontId::monospace(13. * s),
                            pal.muted,
                        );
                        if button(
                            ui,
                            Rect::from_min_size(
                                pos2(end - 148. * s, line.top() + 5. * s),
                                vec2(140., 32.) * s,
                            ),
                            t("Append", "Добавить"),
                            false,
                            s,
                        )
                        .clicked()
                        {
                            selected = Some(c.id)
                        }
                    }
                });
            });
            if let Some(id) = selected {
                self.join(id)
            }
            return;
        }
        ui.put(
            rect(208., 0., w - 520.),
            TextEdit::singleline(&mut ed.name)
                .char_limit(90)
                .font(FontId::proportional(16. * s)),
        );
        if button(
            ui,
            rect(w - 292., 0., 105.),
            t("Cancel", "Отмена"),
            false,
            s,
        )
        .clicked()
            || esc
        {
            ed.playing = false;
            if ed.changed() {
                ed.discard = true
            } else {
                self.editor = None
            }
            return;
        }
        if button(
            ui,
            rect(w - 178., 0., 178.),
            t("Save copy", "Сохранить копию"),
            true,
            s,
        )
        .clicked()
        {
            ed.playing = false;
            self.save_edit();
            return;
        }
        let frames = ed.frames();
        let area = Rect::from_min_max(r.min + vec2(16., 148.) * s, r.max - vec2(16., 112.) * s);
        let x = |n: usize| area.left() + area.width() * n as f32 / frames as f32;
        let to_frame = |at: f32| {
            (((at - area.left()) / area.width()).clamp(0., 1.) * frames as f32).round() as usize
        };
        let bar = Rect::from_min_size(area.min - vec2(0., 94. * s), vec2(area.width(), 32. * s));
        let rail = ui
            .interact(
                bar.expand2(vec2(12., 4.) * s),
                Id::new("trim.range"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::ResizeHorizontal);
        if (rail.drag_started() || rail.clicked())
            && let Some(p) = ui
                .input(|v| v.pointer.press_origin())
                .or_else(|| rail.interact_pointer_pos())
        {
            ed.drag = Some(p.x <= (x(ed.range.start) + x(ed.range.end)) * 0.5);
        }
        if (rail.dragged() || rail.clicked())
            && let Some(p) = rail.interact_pointer_pos()
            && let Some(left) = ed.drag
        {
            ed.select(left, to_frame(p.x));
        }
        if rail.drag_stopped() || rail.clicked() {
            ed.drag = None;
        }
        let seek = ui
            .interact(area, Id::new("trim.audio"), Sense::click_and_drag())
            .on_hover_cursor(CursorIcon::Crosshair);
        if (seek.clicked() || seek.dragged())
            && let Some(p) = seek.interact_pointer_pos()
        {
            ed.cursor = to_frame(p.x).clamp(ed.range.start, ed.range.end - 1);
            if seek.clicked() {
                ed.playing = true;
            }
        }
        let pal = theme::palette(ui.ctx());
        let p = ui.painter();
        let trim = Rect::from_x_y_ranges(x(ed.range.start)..=x(ed.range.end), area.y_range());
        p.rect_filled(trim, 3., pal.accent.gamma_multiply(0.06));
        for n in 0..=8 {
            let at = x(n * frames / 8);
            p.vline(at, area.y_range(), Stroke::new(1_f32, pal.line));
            p.text(
                pos2(at, area.top() - 25. * s),
                if n == 0 {
                    Align2::LEFT_CENTER
                } else if n == 8 {
                    Align2::RIGHT_CENTER
                } else {
                    Align2::CENTER_CENTER
                },
                format!("{:.3}", n as f32 * frames as f32 / 384000.),
                FontId::monospace(12. * s),
                pal.muted,
            );
        }
        wave(p, area, &ed.sample.peaks, 0., pal.track, pal.track);
        wave(
            &p.with_clip_rect(trim),
            area,
            &ed.sample.peaks,
            0.,
            pal.accent,
            pal.accent,
        );
        let track = Rect::from_x_y_ranges(
            bar.x_range(),
            bar.center().y - 4. * s..=bar.center().y + 4. * s,
        );
        p.rect_filled(track, 3., pal.track);
        p.rect_filled(
            Rect::from_x_y_ranges(trim.x_range(), track.y_range()),
            3.,
            pal.accent,
        );
        for (i, at) in [trim.left(), trim.right()].into_iter().enumerate() {
            let c = pos2(at, bar.center().y);
            p.vline(at, area.y_range(), Stroke::new(1_f32, pal.accent));
            p.rect_filled(
                Rect::from_center_size(c, vec2(12., 30.) * s),
                3.,
                if ed.drag == Some(i == 0) {
                    pal.fg
                } else {
                    pal.accent
                },
            );
            p.vline(
                at,
                c.y - 7. * s..=c.y + 7. * s,
                Stroke::new(1.3 * s, pal.bg),
            );
        }
        p.vline(x(ed.cursor), area.y_range(), Stroke::new(1_f32, pal.fg));
        let time = |n: usize| format!("{:.3}", n as f32 / 48000.);
        label(
            p,
            rect(16., h - 109., w - 32.),
            &format!(
                "{}  —  {}     ·     {} s",
                time(ed.range.start),
                time(ed.range.end),
                time(ed.range.len())
            ),
            14. * s,
            pal.muted,
        );
        if play(ui, rect(6., h - 60., 48.), ed.playing, 1.25 * s)
            || (!ui.ctx().wants_keyboard_input() && ui.input(|i| i.key_pressed(Key::Space)))
        {
            ed.listen()
        }
        label(
            ui.painter(),
            rect(68., h - 60., w - 430.),
            &format!(
                "{} s    ·    {}",
                time(ed.cursor),
                t(
                    "Drag the markers above the timeline",
                    "Тяни метки над таймлайном"
                )
            ),
            15. * s,
            pal.fg,
        );
        if ed.changed()
            && button(
                ui,
                rect(w - 302., h - 60., 137.),
                t("Reset", "Сбросить"),
                false,
                s,
            )
            .clicked()
        {
            ed.reset()
        }
        if button(
            ui,
            rect(w - 155., h - 60., 155.),
            t("+ Append", "+ Склеить"),
            false,
            s,
        )
        .clicked()
        {
            ed.playing = false;
            ed.join = true;
        }
    }
}

use crate::{i18n::t, theme, updater};
use eframe::egui::*;
use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
    thread::JoinHandle,
    time::{Duration, Instant},
};
const LIMIT: usize = 48;
static POSTED: Mutex<VecDeque<(String, bool)>> = Mutex::new(VecDeque::new());
pub fn post(message: impl Into<String>, error: bool) {
    let mut q = POSTED.lock().unwrap();
    if q.len() == LIMIT {
        q.pop_front();
    }
    q.push_back((message.into(), error));
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Info,
    Warning,
    Error,
    Update,
}
const LIFETIME: f32 = 5.;
const STACK: usize = 3;
fn same_notice(previous: &str, next: &str, kind: Kind) -> bool {
    previous == next || (kind == Kind::Error && previous.strip_prefix("EQ · ") == Some(next))
}
#[derive(Clone, Copy)]
struct Ink {
    fill: Color32,
    edge: Color32,
    text: Color32,
    icon: Color32,
}

impl Kind {
    fn ink(self, light: bool) -> Ink {
        let [fill, edge, text, icon] = match (light, self) {
            (false, Self::Warning) => [0x190f04, 0x58340f, 0xffe6ca, 0xffaa52],
            (false, Self::Error) => [0x1a0709, 0x5c1f26, 0xffdfe1, 0xff747f],
            (false, _) => [0x060606, 0x303030, 0xf2f2f2, 0xa8a8a8],
            (true, Self::Warning) => [0xffefdc, 0xf2c890, 0x723504, 0xa54a00],
            (true, Self::Error) => [0xffe6e8, 0xf1b7bd, 0x871924, 0xb52231],
            (true, _) => [0xeeeeef, 0xd7d7da, 0x222225, 0x595961],
        }
        .map(|v: u32| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
        Ink {
            fill,
            edge,
            text,
            icon,
        }
    }
    fn symbol(self, p: &Painter, c: Pos2, color: Color32) {
        let pen = Stroke::new(1.35_f32, color);
        let line = |a: Vec2, b: Vec2| {
            p.line_segment([c + a, c + b], pen);
        };
        if self == Self::Warning {
            p.add(Shape::closed_line(
                vec![c + vec2(0., -7.), c + vec2(7.5, 6.), c + vec2(-7.5, 6.)],
                pen,
            ));
            line(vec2(0., -2.5), vec2(0., 1.5));
            p.circle_filled(c + vec2(0., 3.5), 0.8, color);
        } else if self == Self::Update {
            line(vec2(0., -6.), vec2(0., 3.));
            line(vec2(-4., -1.), vec2(0., 3.));
            line(vec2(4., -1.), vec2(0., 3.));
            line(vec2(-6., 6.), vec2(6., 6.));
        } else {
            p.circle_stroke(c, 6.6, pen);
            let dir = if self == Self::Error { -1. } else { 1. };
            line(vec2(0., -dir), vec2(0., 3.7 * dir));
            p.circle_filled(c - vec2(0., 3.1 * dir), 0.9, color);
        }
    }
}
fn card(kind: Kind, light: bool) -> (Frame, Ink) {
    let ink = kind.ink(light);
    let frame = Frame::new()
        .fill(ink.fill)
        .shadow(epaint::Shadow {
            offset: [0, 3],
            blur: 14,
            spread: 0,
            color: Color32::from_black_alpha(if light { 26 } else { 105 }),
        })
        .stroke(Stroke::new(1_f32, ink.edge))
        .corner_radius(7)
        .inner_margin(Margin::symmetric(13, 11));
    (frame, ink)
}
fn visibility(age: f32, duration: f32) -> f32 {
    if age >= LIFETIME {
        return 0.;
    }
    if duration <= 0. {
        return 1.;
    }
    let x = (age.min(LIFETIME - age) / duration).clamp(0., 1.);
    x * x * (3. - 2. * x)
}
fn action(ui: &mut Ui, label: &str, s: f32, primary: bool) -> bool {
    let pal = theme::palette(ui.ctx());
    let font = FontId::proportional(13. * s);
    let text = ui.painter().layout_no_wrap(label.to_owned(), font, pal.fg);
    let size = vec2(text.size().x + 24. * s, 30. * s);
    let (r, hit) = ui.allocate_exact_size(size, Sense::click());
    let hit = hit.on_hover_cursor(CursorIcon::PointingHand);
    hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let hover = theme::motion(
        ui.ctx(),
        hit.id.with("hover"),
        hit.hovered() || hit.has_focus(),
        0.1,
    );
    let base = if primary { pal.accent } else { pal.fg };
    let amount = if hit.is_pointer_button_down_on() {
        0.16
    } else {
        0.08 * hover
    };
    let edge = if primary || hit.has_focus() {
        base.gamma_multiply(0.7 + hover * 0.3)
    } else {
        theme::blend(pal.line, pal.muted, 0.45 * hover)
    };
    ui.painter().rect(
        r,
        5.,
        theme::blend(pal.bg, base, amount),
        Stroke::new(1_f32, edge),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley_with_override_text_color(r.center() - text.size() * 0.5, text, base);
    hit.clicked()
}

fn update_card(ui: &mut Ui, version: &str, ink: Ink, busy: bool, remove: &mut bool) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.;
        let (r, _) = ui.allocate_exact_size(vec2(16., 34.), Sense::hover());
        Kind::Update.symbol(ui.painter(), r.center(), theme::palette(ui.ctx()).accent);
        ui.allocate_ui_with_layout(
            vec2((ui.available_width() - 118.).max(70.), 34.),
            Layout::top_down(Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                ui.label(
                    RichText::new(format!("FaderQ {version}"))
                        .size(14.)
                        .color(ink.text),
                );
                ui.label(
                    RichText::new(t("New version available", "Доступна новая версия"))
                        .size(12.)
                        .color(ink.icon),
                );
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16., 28.), Sense::hover());
            *remove = dismiss(ui, r.center(), ink);
            if busy {
                ui.spinner();
            } else {
                clicked = action(ui, t("Update", "Обновить"), 0.86, true);
            }
        });
    });
    clicked
}

fn message(ui: &mut Ui, entry: &Entry, ink: Ink, compact: bool) -> bool {
    let width = ui.available_width();
    let indent = if compact { 34. } else { 26. };
    let mut job = text::LayoutJob::simple(
        entry.text.clone(),
        FontId::proportional(13.),
        ink.text,
        (width - indent - 24.).max(1.),
    );
    if compact {
        job.wrap.max_rows = 4;
    }
    let galley = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(vec2(width, galley.size().y.max(20.)), Sense::hover());
    let c = r.left_center() + vec2(if compact { 11. } else { 8. }, 0.);
    let color = if entry.kind == Kind::Update {
        theme::palette(ui.ctx()).accent
    } else {
        ink.icon
    };
    if compact {
        ui.painter()
            .circle_filled(c, 12., theme::blend(ink.fill, color, 0.11));
    }
    entry.kind.symbol(ui.painter(), c, color);
    ui.painter().galley(
        r.left_center() + vec2(indent, -galley.size().y * 0.5),
        galley,
        ink.text,
    );
    let mut close_ink = ink;
    if !compact {
        close_ink.icon = theme::palette(ui.ctx()).muted;
    }
    dismiss(ui, r.right_center() - vec2(7., 0.), close_ink)
}

fn dismiss(ui: &mut Ui, c: Pos2, ink: Ink) -> bool {
    let resp = ui
        .interact(
            Rect::from_center_size(c, Vec2::splat(22.)),
            ui.id().with("close"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), t("Dismiss", "Убрать"))
    });
    if resp.hovered() || resp.has_focus() {
        ui.painter()
            .rect_filled(resp.rect, 4., ink.icon.gamma_multiply(0.13));
    }
    let pen = Stroke::new(
        1.1_f32,
        if resp.hovered() {
            ink.text
        } else {
            ink.icon.gamma_multiply(0.75)
        },
    );
    for v in [vec2(3.5, 3.5), vec2(3.5, -3.5)] {
        ui.painter().line_segment([c - v, c + v], pen);
    }
    resp.clicked()
}

struct Entry {
    text: String,
    kind: Kind,
    at: Instant,
}
enum Work {
    Check(JoinHandle<Result<Option<updater::Release>, String>>, bool),
    Install(JoinHandle<Result<updater::Installation, String>>),
}
#[derive(Clone)]
pub enum Action {
    #[cfg(target_os = "linux")]
    Delete(String),
    #[cfg(target_os = "linux")]
    Purge,
    Install,
}
#[derive(Default)]
pub struct Center {
    history: VecDeque<Entry>,
    tracked: HashMap<&'static str, String>,
    open: bool,
    unread: bool,
    active: VecDeque<Instant>,
    pending_update: bool,
    next_check: Option<Instant>,
    bell_rect: Option<Rect>,
    sidebar_edge: f32,
    work: Option<Work>,
    pub restart: Option<updater::Installation>,
    release: Option<updater::Release>,
    prompt: Option<(String, Action)>,
    #[cfg(target_os = "linux")]
    pub accepted: Option<Action>,
}
impl Center {
    #[cfg(target_os = "linux")]
    pub fn is_open(&self) -> bool {
        self.open
    }
    #[cfg(target_os = "linux")]
    pub fn version(&self) -> Option<&str> {
        self.release.as_ref().map(|r| r.version.as_str())
    }
    pub fn start(&mut self) {
        self.check(false);
    }
    fn check(&mut self, manual: bool) {
        if self.work.is_none() {
            self.next_check = Some(Instant::now() + Duration::from_secs(6 * 3600));
            self.work = Some(Work::Check(std::thread::spawn(updater::check), manual));
        }
    }
    fn push(&mut self, text: String, kind: Kind) {
        let now = Instant::now();
        if text.trim().is_empty()
            || self.history.iter().take(6).any(|e| {
                e.kind == kind
                    && same_notice(&e.text, &text, kind)
                    && e.at.elapsed().as_secs_f32() < LIFETIME
            })
        {
            return;
        }
        self.active
            .retain(|at| now.duration_since(*at).as_secs_f32() < LIFETIME);
        self.history.push_front(Entry {
            text,
            kind,
            at: now,
        });
        self.history.truncate(LIMIT);
        self.unread = !self.open;
        if !self.open && self.prompt.is_none() {
            if self.active.len() >= STACK {
                let priority = |k| match k {
                    Kind::Info => 0,
                    Kind::Warning => 1,
                    Kind::Error => 2,
                    Kind::Update => 3,
                };
                let (idx, lowest) = self
                    .active
                    .iter()
                    .enumerate()
                    .map(|(i, at)| {
                        (
                            i,
                            self.history
                                .iter()
                                .find(|e| e.at == *at)
                                .map_or(0, |e| priority(e.kind)),
                        )
                    })
                    .min_by_key(|(_, rank)| *rank)
                    .unwrap();
                if priority(kind) < lowest {
                    return;
                }
                self.active.remove(idx);
            }
            self.active.push_back(now);
        }
    }
    pub fn warning(&mut self, text: impl Into<String>) {
        self.push(text.into(), Kind::Warning);
    }
    pub fn error(&mut self, text: impl Into<String>) {
        self.push(crate::i18n::diagnostic(text.into()), Kind::Error);
    }
    pub fn info(&mut self, text: impl Into<String>) {
        self.push(text.into(), Kind::Info);
    }
    pub fn track_warning(&mut self, key: &'static str, text: &str) {
        if self.changed(key, text) {
            self.warning(text);
        }
    }
    fn changed(&mut self, key: &'static str, text: &str) -> bool {
        if text.is_empty() {
            self.tracked.remove(key);
            return false;
        }
        if self.tracked.get(key).is_some_and(|s| s == text) {
            return false;
        }
        self.tracked.insert(key, text.into());
        true
    }
    pub fn track(&mut self, key: &'static str, text: &str, error: bool) {
        if !self.changed(key, text) {
            return;
        }
        if error {
            self.error(text);
        } else {
            self.info(text);
        }
    }
    pub fn confirm(&mut self, text: String, act: Action) {
        self.open = false;
        self.active.clear();
        self.prompt = Some((text, act));
    }
    fn install_prompt(&mut self) {
        if let Some(r) = &self.release {
            self.confirm(
                format!(
                    "{} {}?",
                    t(
                        "Install and restart FaderQ",
                        "Установить и перезапустить FaderQ"
                    ),
                    r.version
                ),
                Action::Install,
            );
        }
    }
    pub fn poll(&mut self, ctx: &Context) {
        for (msg, err) in POSTED.lock().unwrap().drain(..) {
            if err { self.error(msg) } else { self.info(msg) }
        }
        if self.restart.is_none()
            && self.prompt.is_none()
            && self.next_check.is_some_and(|at| Instant::now() >= at)
        {
            self.check(false);
        }
        let done = match &self.work {
            None => return,
            Some(Work::Check(j, _)) => j.is_finished(),
            Some(Work::Install(j)) => j.is_finished(),
        };
        if !done {
            ctx.request_repaint_after(Duration::from_millis(150));
            return;
        }
        let failed = |_| t("Update worker stopped", "Служба обновлений остановлена").to_owned();
        match self.work.take().unwrap() {
            Work::Check(j, manual) => match j.join().map_err(failed).and_then(|v| v) {
                Ok(r) => {
                    self.pending_update = r.as_ref().is_some_and(|new| {
                        manual
                            || self.pending_update
                            || self
                                .release
                                .as_ref()
                                .is_none_or(|old| old.version != new.version)
                    });
                    self.release = r;
                    if manual && self.release.is_none() {
                        self.info(t(
                            "FaderQ is up to date",
                            "Установлена последняя версия FaderQ",
                        ))
                    }
                }
                Err(e) if e == "GitHub request failed or exceeded its size limit." => {
                    self.warning(t(
                        "Couldn’t check GitHub for updates.",
                        "Не удалось проверить обновления на GitHub.",
                    ))
                }
                Err(e) => self.warning(crate::i18n::diagnostic(format!(
                    "{} · {e}",
                    t(
                        "Cannot check for updates",
                        "Не удалось проверить обновления"
                    )
                ))),
            },
            Work::Install(j) => match j.join().map_err(failed).and_then(|v| v) {
                Ok(result) => {
                    self.release = None;
                    self.restart = Some(result);
                }
                Err(e) => self.error(format!("{} · {e}", t("Update failed", "Ошибка обновления"))),
            },
        }
    }
    fn clear_history(&mut self) {
        self.history.clear();
        self.active.clear();
        self.unread = false;
    }
    pub fn handle_bell(&mut self, response: &Response, edge: f32) {
        self.sidebar_edge = edge;
        self.bell_rect = Some(response.interact_rect);
        if response.clicked() {
            self.toggle();
        }
        response
            .clone()
            .on_hover_text(t("Notifications", "Уведомления"));
    }
    fn toggle(&mut self) {
        self.open = !self.open;
        self.unread = false;
        self.active.clear();
        self.prompt = None;
    }
    pub fn badge(&self, p: &Painter, at: Pos2, s: f32) {
        let pal = theme::palette(p.ctx());
        if self.release.is_some() || self.unread {
            p.circle_filled(at, 6. * s, pal.bg);
            p.circle_filled(at, 4. * s, pal.accent);
        }
    }
    #[cfg(windows)]
    pub fn bell(&mut self, ui: &mut Ui) {
        let (r, resp) = ui.allocate_exact_size(vec2(32., 32.), Sense::click());
        crate::icons::draw(
            ui.painter(),
            r.center(),
            crate::icons::Icon::Bell,
            0.9,
            theme::palette(ui.ctx()).fg,
        );
        self.badge(ui.painter(), r.center() + vec2(7., -7.), 1.);
        self.handle_bell(&resp, ui.ctx().screen_rect().left());
    }
    #[cfg(windows)]
    pub fn settings(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(t("Language", "Язык"));
            let mut russian = crate::i18n::ru();
            ui.selectable_value(&mut russian, false, "English");
            ui.selectable_value(&mut russian, true, "Русский");
            if russian != crate::i18n::ru() {
                crate::i18n::set_ru(russian);
            }
        });
        self.updates(ui, 1.);
    }
    pub fn updates(&mut self, ui: &mut Ui, s: f32) {
        let pal = theme::palette(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            ui.set_row_height(34. * s);
            ui.label(
                RichText::new(concat!("FaderQ ", env!("CARGO_PKG_VERSION")))
                    .size(14. * s)
                    .color(pal.fg),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let status = match &self.work {
                    Some(Work::Check(..)) => t("Checking…", "Проверка…"),
                    Some(Work::Install(..)) => t("Installing…", "Установка…"),
                    None => {
                        if let Some(r) = &self.release {
                            let text = format!("{} {}", t("Update to", "Обновить до"), r.version);
                            if action(ui, &text, s, true) {
                                self.install_prompt();
                            }
                        } else if action(
                            ui,
                            t("Check for updates", "Проверить обновления"),
                            s,
                            false,
                        ) {
                            self.check(true);
                        }
                        return;
                    }
                };
                ui.label(RichText::new(status).size(13. * s).color(pal.muted));
                ui.add(Spinner::new().size(13. * s));
            });
        });
    }
    fn toasts(&mut self, ctx: &Context, light: bool) {
        let duration = (ctx.style().animation_time * 1.35).min(0.35);
        let now = Instant::now();
        self.active
            .retain(|at| now.duration_since(*at).as_secs_f32() < LIFETIME);
        if !self.active.is_empty() && self.release.is_none() {
            self.active.retain(|at| {
                self.history
                    .iter()
                    .any(|e| e.at == *at && e.kind != Kind::Update)
            });
        }
        if self.active.is_empty() {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.active.clear();
            return;
        }
        let mut bottom = 14.;
        let mut closed = None;
        for at in &self.active {
            let Some(entry) = self.history.iter().find(|e| e.at == *at) else {
                continue;
            };
            let age = now.duration_since(*at).as_secs_f32();
            let fade = visibility(age, duration);
            if fade < 1. {
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(Duration::from_secs_f32(
                    (LIFETIME - duration - age).max(0.),
                ));
            }
            let (frame, ink) = card(entry.kind, light);
            let limit = (ctx.screen_rect().width() - 62.).clamp(170., 308.);
            let width = (ctx
                .fonts(|fonts| {
                    fonts.layout_no_wrap(entry.text.clone(), FontId::proportional(13.), ink.text)
                })
                .size()
                .x
                .ceil()
                + 60.)
                .clamp(212_f32.min(limit), limit);
            let id = Id::new(("notice", at));
            let y = theme::transition(ctx, id.with("y"), bottom, 0.16);
            let response = Area::new(id)
                .order(Order::Foreground)
                .movable(false)
                .default_size(vec2(width + 28., 44.))
                .anchor(Align2::RIGHT_BOTTOM, vec2(-14. + (1. - fade) * 18., -y))
                .fade_in(false)
                .show(ctx, |ui| {
                    ui.set_opacity(fade);
                    frame.show(ui, |ui| {
                        ui.set_width(width);
                        if message(ui, entry, ink, true) {
                            closed = Some(*at);
                        }
                    });
                });
            bottom += response.response.rect.height() + 8.;
        }
        if let Some(at) = closed {
            self.active.retain(|a| *a != at);
        }
    }
    pub fn show(&mut self, ctx: &Context) -> bool {
        let bell = self.bell_rect.take();
        self.poll(ctx);
        if self.restart.is_some() {
            return true;
        }
        // Background polling must not spend the five-second toast lifetime in the tray.
        if self.pending_update && self.prompt.is_none() && ctx.input(|i| i.focused) {
            self.pending_update = false;
            if let Some(r) = &self.release {
                let text = format!(
                    "{} FaderQ {}",
                    t("New version available:", "Доступна новая версия"),
                    r.version
                );
                self.history.retain(|e| e.kind != Kind::Update);
                self.push(text, Kind::Update);
            }
        }
        let light = !ctx.style().visuals.dark_mode;
        let history = self.prompt.is_none();
        let reveal = theme::motion(ctx, Id::new("notification-history"), self.open, 0.18);
        if history && !self.open && reveal <= 0. {
            self.toasts(ctx, light);
            return false;
        }
        let pal = theme::palette(ctx);
        let mut close = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut yes = false;
        let mut install = false;
        let mut clear = false;
        let mut removed = None;
        let update = self
            .history
            .iter()
            .find(|e| e.kind == Kind::Update)
            .zip(self.release.as_ref());
        let screen = ctx.screen_rect();
        let edge = self
            .sidebar_edge
            .clamp(screen.left(), screen.right().max(screen.left()));
        let width = (screen.width() * 0.30)
            .clamp(314., 382.)
            .min(screen.right() - edge);
        let visible = Rect::from_min_size(
            pos2(edge, screen.top()),
            vec2(width * reveal, screen.height()),
        );
        let body = Rect::from_min_size(
            visible.right_top() - vec2(width, 0.),
            vec2(width, screen.height()),
        );
        let area = Area::new(Id::new(("notice-center", history)))
            .order(Order::Foreground)
            .movable(false)
            .interactable(!history || self.open);
        let area = if history {
            area.fixed_pos(visible.min)
                .constrain(false)
                .fade_in(false)
                .default_size(visible.size())
        } else {
            area.anchor(Align2::RIGHT_BOTTOM, vec2(-14., -14.))
        };
        area.show(ctx, |ui| {
            if let Some((msg, act)) = &self.prompt {
                let (frame, ink) = card(
                    if matches!(act, Action::Install) {
                        Kind::Update
                    } else {
                        Kind::Warning
                    },
                    light,
                );
                frame.show(ui, |ui| {
                    ui.set_width((screen.width() - 64.).clamp(180., 284.));
                    ui.add(Label::new(RichText::new(msg).size(13.).color(ink.text)).wrap());
                    ui.add_space(6.);
                    ui.horizontal_wrapped(|ui| {
                        let label = match act {
                            Action::Install => t("Install", "Установить"),
                            #[cfg(target_os = "linux")]
                            Action::Delete(_) => t("Delete", "Удалить"),
                            #[cfg(target_os = "linux")]
                            Action::Purge => t("Delete and quit", "Удалить и выйти"),
                        };
                        yes = action(ui, label, 0.88, true);
                        close |= action(ui, t("Cancel", "Отмена"), 0.88, false);
                    });
                });
                return;
            }
            ui.set_min_size(visible.size());
            ui.set_clip_rect(visible);
            if !self.open {
                ui.disable();
            }
            let p = ui.painter().clone();
            p.rect_filled(body, 0., pal.bg);
            let rule = Stroke::new(1_f32, pal.line);
            p.vline(body.right() - 0.5, body.y_range(), rule);
            let inset = 16.;
            let head = body.with_max_y(body.top() + 50.).shrink2(vec2(inset, 0.));
            p.text(
                head.left_center(),
                Align2::LEFT_CENTER,
                t("Notifications", "Уведомления"),
                FontId::proportional(16.),
                pal.fg,
            );
            p.hline(body.x_range(), head.bottom(), rule);
            let cross = head.right_center() - vec2(8., 0.);
            let hit = ui
                .interact(
                    Rect::from_center_size(cross, Vec2::splat(30.)),
                    ui.id().with("close-history"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            let name = t("Close notifications", "Закрыть уведомления");
            hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
            let pen = Stroke::new(
                1.3_f32,
                if hit.hovered() || hit.has_focus() {
                    pal.fg
                } else {
                    pal.muted
                },
            );
            for v in [vec2(4.5, 4.5), vec2(4.5, -4.5)] {
                p.line_segment([cross - v, cross + v], pen);
            }
            close |= hit.clicked();
            if !self.history.is_empty() {
                let name = t("Clear all", "Очистить все");
                let text = p.layout_no_wrap(name.into(), FontId::proportional(12.), pal.muted);
                let center = cross - vec2(30. + text.size().x / 2., 0.);
                let hit = ui
                    .interact(
                        Rect::from_center_size(center, vec2(text.size().x + 12., 30.)),
                        ui.id().with("clear-history"),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                hit.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
                p.galley_with_override_text_color(
                    center - text.size() * 0.5,
                    text,
                    if hit.hovered() || hit.has_focus() {
                        pal.accent
                    } else {
                        pal.muted
                    },
                );
                clear = hit.clicked();
            }
            let list = body.with_min_y(head.bottom() + 1.).shrink2(vec2(inset, 0.));
            if self.history.is_empty() {
                let c = list.center() - vec2(0., 18.);
                crate::icons::draw(&p, c, crate::icons::Icon::Bell, 1., pal.muted);
                p.text(
                    c + vec2(0., 28.),
                    Align2::CENTER_CENTER,
                    t("No notifications", "Нет уведомлений"),
                    FontId::proportional(13.),
                    pal.muted,
                );
                return;
            }
            let mut child = ui.new_child(UiBuilder::new().max_rect(list));
            child.set_clip_rect(visible.intersect(body.with_min_y(head.bottom() + 1.)));
            child.spacing_mut().item_spacing.y = 0.;
            ScrollArea::vertical()
                .id_salt("notice-list")
                .auto_shrink([false, false])
                .show(&mut child, |ui| {
                    if let Some((entry, r)) = update {
                        let ink = Kind::Update.ink(light);
                        let mut remove = false;
                        ui.add_space(12.);
                        install =
                            update_card(ui, &r.version, ink, self.work.is_some(), &mut remove);
                        if remove {
                            removed = Some(entry.at);
                        }
                        ui.add_space(12.);
                        ui.painter()
                            .hline(ui.max_rect().x_range(), ui.cursor().top(), rule);
                    }
                    for entry in self.history.iter().filter(|e| e.kind != Kind::Update) {
                        ui.push_id(entry.at, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add_space(13.);
                            let mut ink = entry.kind.ink(light);
                            ink.text = pal.fg;
                            if message(ui, entry, ink, false) {
                                removed = Some(entry.at);
                            }
                            ui.add_space(13.);
                            ui.painter()
                                .hline(ui.max_rect().x_range(), ui.cursor().top(), rule);
                        });
                    }
                });
        });
        if self.open
            && ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(e,
                        Event::PointerButton{pressed:true,pos,..} if !visible.contains(*pos)
                            && !bell.is_some_and(|r|r.contains(*pos))
                    )
                })
            })
        {
            close = true;
        }
        if clear {
            self.clear_history();
        } else if let Some(at) = removed {
            self.history.retain(|e| e.at != at);
        }
        if close {
            self.open = false;
            self.prompt = None;
            self.active.clear();
            ctx.request_repaint();
        }
        if install {
            self.install_prompt();
        }
        if yes && let Some((_, act)) = self.prompt.take() {
            match act {
                Action::Install => {
                    if let Some(r) = self.release.clone()
                        && self.work.is_none()
                    {
                        self.work = Some(Work::Install(std::thread::spawn(move || {
                            updater::install(&r)
                        })));
                        self.info(t(
                            "Downloading and verifying the update…",
                            "Загрузка и проверка обновления…",
                        ));
                    }
                }
                #[cfg(target_os = "linux")]
                other => self.accepted = Some(other),
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    #[test]
    fn only_a_completed_install_requests_a_restart() {
        let mut c = Center::default();
        let ctx = Context::default();
        for success in [false, true] {
            let job = std::thread::spawn(move || {
                if success {
                    Ok(updater::Installation::Restart("/usr/bin/faderq".into()))
                } else {
                    Err("test download failed".to_owned())
                }
            });
            while !job.is_finished() {
                std::thread::yield_now();
            }
            c.work = Some(Work::Install(job));
            c.poll(&ctx);
            assert!(c.work.is_none());
            assert_eq!(c.restart.is_some(), success);
        }
    }
    #[test]
    fn history_dismisses_on_outside_press_even_without_a_click_target() {
        let mut c = Center {
            sidebar_edge: 130.,
            ..Default::default()
        };
        c.toggle();
        let ctx = Context::default();
        let mut frame = |at: Option<Pos2>| {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(880., 600.))),
                ..Default::default()
            };
            if let Some(pos) = at {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                });
            }
            let _ = ctx.run(input, |ctx| {
                c.bell_rect = Some(Rect::from_min_size(pos2(0., 450.), vec2(130., 32.)));
                c.show(ctx);
            });
            c.open
        };
        assert!(frame(None));
        assert!(frame(Some(pos2(20., 462.))));
        assert!(frame(Some(pos2(220., 570.))));
        assert!(!frame(Some(pos2(610., 230.))));
    }
    #[test]
    fn history_escape_preserves_entries_and_reopens_at_new_sidebar_width() {
        let ctx = Context::default();
        let mut center = Center::default();
        let messages = ["A long device label ".repeat(20), "Disconnected".to_owned()];
        center.warning(messages[0].clone());
        center.error(messages[1].clone());
        center.toggle();
        for edge in [134., 36.] {
            center.sidebar_edge = edge;
            let _ = ctx.run(RawInput::default(), |ctx| {
                center.show(ctx);
            });
            let input = RawInput {
                events: vec![Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                center.show(ctx);
            });
            assert!(!center.open);
            for message in &messages {
                assert_eq!(
                    center.history.iter().filter(|e| &e.text == message).count(),
                    1
                );
            }
            center.toggle();
        }
    }
    #[test]
    fn history_is_bounded_and_status_changes_do_not_hide_errors() {
        let mut c = Center::default();
        for n in 0..100 {
            c.info(n.to_string());
        }
        assert_eq!(c.history.len(), LIMIT);
        c.track("route", "failed", true);
        c.track("route", "failed", true);
        c.track("mic", "connected", false);
        assert_eq!(c.history[0].text, "connected");
        assert_eq!(c.history[1].text, "failed");
        assert!(c.active.contains(&c.history[1].at));
        assert_eq!(c.history.iter().filter(|e| e.text == "failed").count(), 1);
        assert!(c.unread);
        c.toggle();
        assert!(c.open && !c.unread && c.active.is_empty());
        c.confirm("continue?".into(), Action::Install);
        c.error("new");
        assert!(c.prompt.is_some() && !c.open && c.active.is_empty());
        c.toggle();
        assert!(c.prompt.is_none());
    }
    #[test]
    fn clearing_history_dismisses_toasts_and_preserves_pending_actions() {
        let mut c = Center::default();
        c.track("eq", "failed", true);
        c.pending_update = true;
        c.clear_history();
        assert!(c.history.is_empty() && c.active.is_empty() && !c.unread);
        assert!(c.pending_update);
        c.track("eq", "failed", true);
        assert!(c.history.is_empty());
        c.confirm("continue?".into(), Action::Install);
        c.clear_history();
        assert!(c.prompt.is_some());
    }
    #[test]
    fn update_survives_a_burst_of_status_messages() {
        let mut c = Center::default();
        c.push("FaderQ 9.0".into(), Kind::Update);
        c.error("first");
        c.warning("second");
        c.error("third");
        c.info("connected");
        assert_eq!(c.active.len(), STACK);
        assert!(c.active.contains(&c.history[4].at));
        assert!(c.active.contains(&c.history[3].at));
        assert!(c.active.contains(&c.history[1].at));
    }
    #[test]
    fn one_card_per_audio_failure() {
        let mut c = Center::default();
        c.error("EQ · Access denied");
        c.error("Access denied");
        c.warning("Disconnected");
        c.info("Saved");
        assert_eq!(c.history.len(), 3);
        assert_eq!(c.active.len(), 3);
        c.active[0] = Instant::now() - Duration::from_secs(6);
        let _ = Context::default().run(RawInput::default(), |ctx| c.toasts(ctx, false));
        assert_eq!(c.active.len(), 2);
    }
    #[test]
    fn five_seconds_including_fades() {
        for d in [0.1, 0.2, 0.35] {
            assert_eq!(visibility(0., d), 0.);
            assert!((visibility(d / 2., d) - 0.5).abs() < 0.001);
            assert_eq!(visibility(2., d), 1.);
            assert!((visibility(5. - d / 2., d) - 0.5).abs() < 0.001);
            assert_eq!(visibility(5., d), 0.);
        }
        assert_eq!(visibility(4.99, 0.), 1.);
        assert_eq!(visibility(5., 0.), 0.);
    }
    #[test]
    fn escape_cancels_confirmation() {
        let mut c = Center::default();
        c.confirm("continue?".into(), Action::Install);
        let ctx = Context::default();
        let event = Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let _ = ctx.run(
            RawInput {
                events: vec![event],
                ..Default::default()
            },
            |ctx| {
                assert!(!c.show(ctx));
            },
        );
        assert!(c.prompt.is_none());
    }
}

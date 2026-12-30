//! Global bindings for fresh, live Note On events. The caller handles releases and repeats.
use crate::{
    i18n::{ru, t},
    notices::post,
    theme,
};
use eframe::egui::{self, Button, FontId, RichText, TextEdit, Ui, vec2};
use serde::{Deserialize, Serialize};
use std::{
    process::{Child, Command, Stdio},
    sync::{LazyLock, mpsc},
    thread,
    time::{Duration, Instant},
};

type Key = (u8, u8); // zero-based MIDI channel, note

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Action {
    Off,
    Previous,
    Next,
    Stop,
    PlayPause,
    Command(String),
}

impl Action {
    fn label(&self) -> &'static str {
        match self {
            Self::Off => t("Unassigned", "Не назначено"),
            Self::Previous => t("Previous track", "Предыдущий трек"),
            Self::Next => t("Next track", "Следующий трек"),
            Self::Stop => t("Stop", "Стоп"),
            Self::PlayPause => t("Play / Pause", "Пуск / пауза"),
            Self::Command(_) => t("System command", "Системная команда"),
        }
    }

    fn job(&self, player: &str) -> Option<Job> {
        match self {
            Self::Off => None,
            Self::Command(text) if text.trim().is_empty() => None,
            // Only explicitly saved text goes to the shell. No MIDI interpolation.
            Self::Command(text) => Some(Job::Shell(text.clone())),
            _ => Some(Job::Media(self.clone(), target(player).to_owned())),
        }
    }

    fn method(&self) -> (&'static str, &'static str) {
        match self {
            Self::Previous => ("Previous", "previous"),
            Self::Next => ("Next", "next"),
            Self::Stop => ("Stop", "stop"),
            Self::PlayPause => ("PlayPause", "play-pause"),
            _ => unreachable!("only media jobs use MPRIS"),
        }
    }
}

const PREFIX: &str = "org.mpris.MediaPlayer2.";

fn target(saved: &str) -> &str {
    let name = saved.trim();
    if name.eq_ignore_ascii_case("auto") {
        return "";
    }
    name.strip_prefix(PREFIX).unwrap_or(name)
}

// Keep dotted application IDs intact. Only discard an ephemeral instance suffix.
fn application(name: &str) -> &str {
    if let Some((base, suffix)) = name.rsplit_once('.')
        && !base.is_empty()
        && (suffix.starts_with("instance")
            || suffix
                .strip_prefix("pid")
                .unwrap_or(suffix)
                .parse::<u64>()
                .is_ok())
    {
        return base;
    }
    name
}

#[derive(Debug)]
struct Player {
    name: String,
    status: String,
    caps: Option<Capabilities>,
}

#[derive(Debug)]
struct Capabilities {
    control: bool,
    play: bool,
    pause: bool,
    previous: bool,
    next: bool,
}

impl Player {
    fn label(&self) -> String {
        let status = match self.status.as_str() {
            "Playing" => t("Playing", "Воспроизведение"),
            "Paused" => t("Paused", "Пауза"),
            "Stopped" => t("Stopped", "Остановлено"),
            other => other,
        };
        format!("{} · {status}", self.name)
    }

    fn supports(&self, action: &Action) -> bool {
        let Some(caps) = &self.caps else { return true };
        caps.control
            && match action {
                Action::Previous => caps.previous,
                Action::Next => caps.next,
                Action::PlayPause if self.status == "Playing" => caps.pause,
                Action::PlayPause => caps.play,
                Action::Stop => true,
                _ => false,
            }
    }

    fn priority(&self) -> u8 {
        match self.status.as_str() {
            "Playing" => 0,
            "Paused" => 1,
            _ => 2,
        }
    }
}

// Match the exact bus name before probing. If a listed instance is slow,
// its sibling must not inherit the press. A missing instance may be replaced
// by a new instance of the same application.
fn matching<'a>(
    target: &'a str,
    mut names: impl Iterator<Item = &'a str>,
) -> impl Fn(&str) -> bool + 'a {
    let exact = names.any(|name| name == target);
    let base = application(target);
    move |name| target.is_empty() || name == target || (!exact && application(name) == base)
}

fn selected<'a>(players: &'a [Player], name: &str) -> Option<&'a Player> {
    let accepts = matching(name, players.iter().map(|p| p.name.as_str()));
    players.iter().find(|p| accepts(&p.name))
}

// Bound the whole subprocess group, including an unresponsive D-Bus client.
// LC_ALL keeps playerctl diagnostics stable across desktop locales.
fn invoke(program: &str, args: &[&str], limit: Duration) -> Result<std::process::Output, String> {
    if limit.is_zero() {
        return Err(t(
            "Media control timed out. Check the player and refresh.",
            "Время ожидания истекло. Проверьте плеер и обновите список.",
        )
        .into());
    }
    let out = Command::new("timeout")
        .arg("--kill-after=0.1s")
        .arg(format!("{:.3}s", limit.as_secs_f64().max(0.001)))
        .arg(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            if ru() {
                format!("Не удалось запустить timeout ({e}). Проверьте coreutils и PATH.")
            } else {
                format!("Could not run timeout ({e}). Check coreutils and PATH.")
            }
        })?;
    match out.status.code() {
        Some(124 | 137) => Err(if ru() {
            format!("Время ожидания {program} истекло. Проверьте плеер и сеанс рабочего стола.")
        } else {
            format!("{program} timed out. Check the player and desktop session.")
        }),
        Some(126 | 127) => Err(if ru() {
            format!(
                "Не удалось запустить {program}. Проверьте установку программы и переменную PATH."
            )
        } else {
            format!("Could not start {program}. Check that it is installed and on PATH.")
        }),
        _ => Ok(out),
    }
}

const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
const INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
const PROBE: Duration = Duration::from_millis(500);

fn inspect(name: &str, until: Instant) -> Result<Player, String> {
    // busctl can read just the required fields, including capabilities that
    // playerctl does not expose in its status format. Keep playerctl-only hosts working.
    let props = invoke(
        "busctl",
        &[
            "--user",
            "--auto-start=no",
            "get-property",
            &format!("{PREFIX}{name}"),
            OBJECT_PATH,
            INTERFACE,
            "PlaybackStatus",
            "CanControl",
            "CanPlay",
            "CanPause",
            "CanGoPrevious",
            "CanGoNext",
        ],
        PROBE.min(until.saturating_duration_since(Instant::now())),
    );
    if let Ok(out) = props
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        let mut lines = text.lines();
        if let Some(status) = lines
            .next()
            .and_then(|s| s.strip_prefix("s \""))
            .and_then(|s| s.strip_suffix('"'))
            && let [control, play, pause, previous, next] = lines.collect::<Vec<_>>().as_slice()
        {
            return Ok(Player {
                name: name.into(),
                status: status.into(),
                caps: Some(Capabilities {
                    control: *control == "b true",
                    play: *play == "b true",
                    pause: *pause == "b true",
                    previous: *previous == "b true",
                    next: *next == "b true",
                }),
            });
        }
    }
    let remaining = until.saturating_duration_since(Instant::now());
    let out = invoke(
        "playerctl",
        &[&format!("--player={name}"), "status"],
        PROBE.min(remaining),
    )?;
    if !out.status.success() {
        return Err(if ru() {
            format!("Не удалось получить данные {name}. Откройте плеер и обновите список.")
        } else {
            format!("Could not read {name}. Open the player and refresh.")
        });
    }
    Ok(Player {
        name: name.into(),
        status: String::from_utf8_lossy(&out.stdout).trim().into(),
        caps: None,
    })
}

fn discover(target: &str, deadline: Instant) -> Result<Vec<Player>, String> {
    let until = deadline.min(Instant::now() + Duration::from_secs(2));
    let list = invoke(
        "playerctl",
        &["-l"],
        PROBE.min(until.saturating_duration_since(Instant::now())),
    )?;
    if !list.status.success()
        || String::from_utf8_lossy(&list.stderr).contains("unable to list player names")
    {
        return Err(t(
            "Could not list players. Check the desktop D-Bus session.",
            "Не удалось получить список плееров. Проверьте сеанс D-Bus рабочего стола.",
        )
        .into());
    }
    let mut players = Vec::new();
    let mut failure = None;
    let names = String::from_utf8_lossy(&list.stdout);
    let names = names
        .lines()
        .map(str::trim)
        .filter(|n| !n.is_empty() && *n != "No players found");
    let accepts = matching(target, names.clone());
    for name in names.filter(|name| accepts(name)) {
        if Instant::now() >= until {
            failure = Some(
                t(
                    "Player discovery timed out. Refresh or choose a specific player.",
                    "Время поиска истекло. Обновите список или выберите плеер вручную.",
                )
                .into(),
            );
            break;
        }
        match inspect(name, until) {
            Ok(player) => players.push(player),
            Err(e) => failure = Some(e),
        }
    }
    if players.is_empty()
        && let Some(message) = failure
    {
        return Err(message);
    }
    players.sort_by_key(Player::priority);
    Ok(players)
}

fn unavailable(name: &str) -> String {
    if name.is_empty() {
        t(
            "No MPRIS players found. Start playback in a media app and refresh.",
            "Плееры MPRIS не найдены. Запустите воспроизведение и обновите список.",
        )
        .into()
    } else if ru() {
        format!(
            "Плеер {name} недоступен. Откройте его или выберите «Авто» в настройках назначений."
        )
    } else {
        format!("{name} is unavailable. Open it or choose Auto in Bindings.")
    }
}

fn unsupported(name: &str, action: &Action) -> String {
    if ru() {
        format!(
            "Плеер {name} сейчас не поддерживает действие «{}». Попробуйте другой трек или плеер.",
            action.label()
        )
    } else {
        format!(
            "{name} does not support {} right now. Try another track or player.",
            action.label()
        )
    }
}

fn send_media(action: &Action, name: &str) -> Result<(), String> {
    let (method, verb) = action.method();
    let deadline = Instant::now() + Duration::from_secs(3);
    // Resolve again on each press. Retry only a definitive disappearance,
    // never a timeout or ambiguous failure (PlayPause could toggle twice).
    'resolve: for _ in 0..2 {
        let players = discover(name, deadline)?;
        let Some(first) = players.first() else {
            return Err(unavailable(name));
        };
        for player in &players {
            let id = &player.name;
            // Do not start a stopped player just because an active one cannot skip.
            if !player.supports(action) || (first.priority() < 2 && player.priority() == 2) {
                continue;
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return Err(t(
                    "Media control timed out. Refresh and check the player.",
                    "Время ожидания истекло. Обновите список и проверьте плеер.",
                )
                .into());
            };
            let limit = remaining.min(Duration::from_secs(1));
            // Address the exact bus name, even if an app has several instances.
            let result = if player.caps.is_some() {
                invoke(
                    "busctl",
                    &[
                        "--user",
                        "--auto-start=no",
                        "call",
                        &format!("{PREFIX}{id}"),
                        OBJECT_PATH,
                        INTERFACE,
                        method,
                    ],
                    limit,
                )
            } else {
                invoke("playerctl", &[&format!("--player={id}"), verb], limit)
            };
            let out = result.map_err(|e| {
                if ru() {
                    format!(
                        "Плеер {id} не подтвердил действие «{}». {e}",
                        action.label()
                    )
                } else {
                    format!("{} on {id} was not confirmed. {e}", action.label())
                }
            })?;
            if out.status.success() {
                return Ok(());
            }
            let err = String::from_utf8_lossy(&out.stderr);
            if err.trim() == "No players found"
                || (err.contains(&format!("{PREFIX}{id}"))
                    && (err.contains("does not exist")
                        || err.contains("has no owner")
                        || err.contains("not provided by any .service files")))
            {
                continue 'resolve;
            }
            if err.trim() == "No player could handle this command" {
                continue;
            }
            if err.contains("Not supported") || err.contains("Unknown method") {
                return Err(unsupported(id, action));
            }
            return Err(if ru() {
                format!(
                    "Не удалось выполнить действие «{}» в {id}. Проверьте воспроизведение и обновите список.",
                    action.label()
                )
            } else {
                format!(
                    "{} failed on {id}. Check the playback session and refresh.",
                    action.label()
                )
            });
        }
        return Err(unsupported(&first.name, action));
    }
    Err(unavailable(name))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Binding {
    key: Key,
    action: Action,
}

// Keep the factory layout separate from learned notes and editable actions.
static ZOOM_BUTTONS: LazyLock<Vec<(&str, Binding)>> = LazyLock::new(|| {
    let mut buttons = Vec::new();
    if let Some(panel) = crate::zoom::profile().panel {
        for (first, labels) in panel.rows {
            for (note, &label) in (first..).zip(labels) {
                let action = match label {
                    "REW" => Action::Previous,
                    "FF" => Action::Next,
                    "STOP" => Action::Stop,
                    "PLAY" => Action::PlayPause,
                    "REC" => Action::Off,
                    _ => continue,
                };
                buttons.push((
                    label,
                    Binding {
                        key: (0, note),
                        action,
                    },
                ));
            }
        }
    }
    buttons
});

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bindings {
    player: String,
    buttons: Vec<Binding>,
}

impl Default for Bindings {
    fn default() -> Self {
        Self {
            player: String::new(),
            buttons: ZOOM_BUTTONS.iter().map(|(_, b)| b.clone()).collect(),
        }
    }
}

#[derive(Debug, PartialEq)]
enum Job {
    Refresh,
    Media(Action, String),
    Shell(String),
}

#[derive(Debug)]
enum Event {
    Players(Result<Vec<Player>, String>),
    Done(Result<(), String>),
}

struct Worker {
    jobs: mpsc::SyncSender<Job>,
    events: mpsc::Receiver<Event>,
}

impl Worker {
    fn start() -> std::io::Result<Self> {
        let (jobs, input) = mpsc::sync_channel(16);
        let (report, events) = mpsc::channel();
        thread::Builder::new()
            .name("msd-transport".into())
            .spawn(move || run(input, report))?;
        Ok(Self { jobs, events })
    }
}

// Serialize media jobs for ordered transport presses. A command may launch a GUI
// and run for hours, so reap those children independently of media playback.
fn run(input: mpsc::Receiver<Job>, report: mpsc::Sender<Event>) {
    let mut children = Vec::<Child>::new();
    // Transport commands also run while the settings UI is closed.
    let error = |message: String| {
        post(message.as_str(), true);
        let _ = report.send(Event::Done(Err(message)));
    };
    loop {
        children.retain_mut(|child| match child.try_wait() {
            Ok(None) => true,
            Ok(Some(status)) => {
                if !status.success() {
                    error(if ru() {
                        format!("Системная команда завершилась с ошибкой ({status}).")
                    } else {
                        format!("System command failed ({status}).")
                    });
                }
                false
            }
            Err(e) => {
                error(if ru() {
                    format!("Не удалось проверить состояние системной команды ({e}).")
                } else {
                    format!("Could not check system command ({e}).")
                });
                false
            }
        });
        let job = if children.is_empty() {
            let Ok(cmd) = input.recv() else { break };
            cmd
        } else {
            match input.recv_timeout(Duration::from_millis(200)) {
                Ok(cmd) => cmd,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        };
        match job {
            Job::Refresh => {
                let _ = report.send(Event::Players(discover(
                    "",
                    Instant::now() + Duration::from_secs(2),
                )));
            }
            Job::Media(action, player) => match send_media(&action, &player) {
                Err(message) => error(message),
                Ok(()) => {
                    let _ = report.send(Event::Done(Ok(())));
                }
            },
            Job::Shell(_) if children.len() >= 8 => {
                error(
                    t(
                        "Eight system commands are still running. Press ignored.",
                        "Уже выполняются восемь системных команд. Нажатие пропущено.",
                    )
                    .into(),
                );
            }
            Job::Shell(text) => {
                match Command::new("/bin/sh")
                    .arg("-c")
                    .arg(text)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    Ok(child) => children.push(child),
                    Err(e) => error(if ru() {
                        format!("Не удалось запустить системную команду ({e}).")
                    } else {
                        format!("Could not start system command ({e}).")
                    }),
                }
            }
        }
    }
    for mut child in children {
        let _ = child.wait();
    }
}

#[derive(Default)]
pub struct Controller {
    pub midi: crate::learn::Learn,
    pub purge_on_exit: bool,
    worker: Option<Worker>,
    error: Option<String>,
    players: Option<Result<Vec<Player>, String>>,
    refreshing: bool,
    last_ui: Option<Instant>,
    learn_until: Option<Instant>,
    learned: Option<Key>,
    scroll_to_learned: bool,
    draft: Option<(Key, String)>,
}

impl Controller {
    pub fn cancel_learn(&mut self) {
        self.learn_until = None;
    }
    pub fn media(&mut self, bindings: &Bindings, label: &str) {
        let action = match label {
            "PLAY" => Action::PlayPause,
            "STOP" => Action::Stop,
            "REW" => Action::Previous,
            "FF" => Action::Next,
            _ => return,
        };
        self.poll(&bindings.player);
        if let Some(job) = action.job(&bindings.player) {
            self.enqueue(job);
        }
    }

    fn learning(&mut self) -> bool {
        if self.learn_until.is_some_and(|end| Instant::now() >= end) {
            self.cancel_learn();
            post(t("Learn timed out", "Время обучения истекло"), true);
        }
        self.learn_until.is_some()
    }

    /// Returns true if the press should bypass mode and mixer shortcuts.
    pub fn press(&mut self, bindings: &mut Bindings, channel: u8, note: u8) -> bool {
        let key = (channel, note);
        let button = bindings.buttons.iter().find(|b| b.key == key);
        if self.learning() {
            self.cancel_learn();
            if button.is_none() {
                bindings.buttons.push(Binding {
                    key,
                    action: Action::Off,
                });
            }
            self.learned = Some(key);
            self.scroll_to_learned = true;
            return true;
        }
        let Some(job) = button.and_then(|b| b.action.job(&bindings.player)) else {
            return false;
        };
        self.poll(&bindings.player);
        self.error = None;
        self.enqueue(job);
        true
    }

    fn poll(&mut self, saved: &str) {
        if let Some(worker) = &self.worker {
            for event in worker.events.try_iter() {
                match event {
                    Event::Players(result) => {
                        let name = target(saved);
                        // A failed command triggers a refresh. Don't repeat its notice.
                        let notice = match &result {
                            Err(message) => Some((message.clone(), true)),
                            Ok(players) if selected(players, name).is_none() => {
                                Some((unavailable(name), false))
                            }
                            _ => None,
                        };
                        if let Some((message, error)) = notice
                            && self.error.take().as_ref() != Some(&message)
                        {
                            post(message, error);
                        }
                        self.players = Some(result);
                        self.refreshing = false;
                    }
                    Event::Done(result) => {
                        self.error = result.err();
                        self.last_ui = None;
                    }
                }
            }
        }
    }

    fn report_error(&mut self, message: String) {
        post(message.as_str(), true);
        self.error = Some(message);
    }

    fn enqueue(&mut self, job: Job) -> bool {
        let worker = match &self.worker {
            Some(worker) => worker,
            None => match Worker::start() {
                Ok(worker) => self.worker.insert(worker),
                Err(e) => {
                    self.report_error(if ru() {
                        format!("Не удалось запустить управление плеером ({e}).")
                    } else {
                        format!("Could not start media controls ({e}).")
                    });
                    return false;
                }
            },
        };
        if let Err(e) = worker.jobs.try_send(job) {
            match e {
                mpsc::TrySendError::Full(_) => self.report_error(
                    t(
                        "Command queue full. Try again shortly.",
                        "Очередь команд заполнена. Повторите попытку чуть позже.",
                    )
                    .into(),
                ),
                mpsc::TrySendError::Disconnected(_) => {
                    self.worker = None;
                    self.refreshing = false;
                    self.report_error(
                        t(
                            "Command worker stopped. Press again to retry.",
                            "Обработчик команд остановлен. Нажмите ещё раз.",
                        )
                        .into(),
                    );
                }
            }
            return false;
        }
        true
    }

    fn player_picker(&mut self, ui: &mut Ui, saved: &mut String, s: f32) {
        ui.label(RichText::new(t("Media player", "Плеер")).strong());
        let players = self
            .players
            .as_ref()
            .and_then(|r| r.as_deref().ok())
            .unwrap_or_default();
        let name = target(saved);
        let current = selected(players, name).filter(|_| !name.is_empty());
        let label = match current {
            Some(p) => p.label(),
            None if name.is_empty() => t("Auto", "Авто").to_owned(),
            None => name.to_owned(),
        };
        let mut choice = None;
        ui.scope(|ui| {
            let width = (ui.available_width() - 230. * s).clamp(120. * s, 320. * s);
            let rect = egui::Rect::from_min_size(ui.cursor().min, vec2(width, 32. * s));
            theme::dropdown(ui, "media_player", rect, s)
                .selected_text(label)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(name.is_empty(), t("Auto", "Авто")).clicked() {
                        choice = Some(String::new());
                    }
                    for p in players {
                        let label = p.label();
                        let active = current.is_some_and(|c| c.name == p.name);
                        if ui
                            .selectable_label(active, &label)
                            .on_hover_text(label)
                            .clicked()
                        {
                            choice = Some(p.name.clone());
                        }
                    }
                });
        })
        .response
        .on_hover_text(t("Auto prefers playing, then paused players that support the action.", "В режиме «Авто» среди плееров с поддержкой действия сначала выбирается активный плеер, затем плеер на паузе."));
        if let Some(choice) = choice {
            *saved = choice;
            self.error = None;
        }
        let title = if self.refreshing {
            t("Checking…", "Проверка…")
        } else {
            t("Refresh", "Обновить")
        };
        if ui
            .add_enabled(!self.refreshing, Button::new(title))
            .clicked()
        {
            self.error = None;
            self.refreshing = self.enqueue(Job::Refresh);
            ui.ctx().request_repaint();
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, bindings: &mut Bindings, s: f32) {
        let pal = theme::palette(ui.ctx());
        self.poll(&bindings.player);
        let reopening = self
            .last_ui
            .replace(Instant::now())
            .is_none_or(|t| t.elapsed() > Duration::from_secs(2));
        if reopening && !self.refreshing {
            self.refreshing = self.enqueue(Job::Refresh);
        }
        if self.refreshing {
            ui.ctx().request_repaint_after(Duration::from_millis(75));
        }
        let learning = self.learning();
        ui.spacing_mut().item_spacing = vec2(10., 8.) * s;
        ui.spacing_mut().interact_size.y = 30. * s;
        ui.style_mut().override_font_id = Some(FontId::proportional(14. * s));
        ui.visuals_mut().override_text_color = Some(pal.fg);
        ui.horizontal(|ui| {
            self.player_picker(ui, &mut bindings.player, s);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let title = if learning {
                    t("Cancel learn", "Отменить")
                } else {
                    t("Learn button", "Обучить кнопку")
                };
                if ui
                    .add(Button::new(title).min_size(vec2(120., 32.) * s))
                    .clicked()
                {
                    self.learn_until =
                        (!learning).then(|| Instant::now() + Duration::from_secs(15));
                    self.learned = None;
                }
            });
        });
        if learning {
            if let Some(end) = self.learn_until {
                ui.ctx()
                    .request_repaint_after(end.saturating_duration_since(Instant::now()));
            }
            ui.colored_label(
                pal.accent,
                t("Press a MIDI button within 15 seconds to select it without running its action.", "Нажмите MIDI-кнопку в течение 15 секунд, чтобы выбрать её без выполнения действия."),
            );
        } else {
            ui.colored_label(
                pal.muted,
                t("Bindings override mode shortcuts and work in the background. Channels start at 0.", "Назначения имеют приоритет над сочетаниями клавиш режима и работают в фоне. Нумерация каналов с 0."),
            );
        }
        let mut remove = None;
        for binding in &mut bindings.buttons {
            ui.separator();
            let key = binding.key;
            let selected = self.learned == Some(key);
            let row = ui.push_id(key, |ui| {
                if self.row(ui, binding, selected, s) {
                    remove = Some(key);
                }
            });
            if selected && self.scroll_to_learned {
                row.response.scroll_to_me(Some(egui::Align::Center));
                self.scroll_to_learned = false;
            }
        }
        if let Some(key) = remove {
            bindings.buttons.retain(|b| b.key != key);
            if self.learned == Some(key) {
                self.learned = None;
            }
        }
    }

    fn row(&mut self, ui: &mut Ui, binding: &mut Binding, selected: bool, s: f32) -> bool {
        let pal = theme::palette(ui.ctx());
        let key = binding.key;
        let factory = ZOOM_BUTTONS.iter().find(|(_, b)| b.key == key);
        let mut remove = false;
        let mut focus_command = false;
        ui.horizontal(|ui| {
            let color = if selected { pal.accent } else { pal.fg };
            ui.add_sized(
                vec2(64., 30.) * s,
                egui::Label::new(
                    RichText::new(factory.map_or("MIDI", |(name, _)| *name))
                        .color(color)
                        .strong(),
                ),
            );
            ui.add_sized(
                vec2(142., 30.) * s,
                egui::Label::new(
                    RichText::new(format!(
                        "{} {}   ·   {} {}",
                        t("Ch", "Кан."),
                        key.0,
                        t("Note", "Нота"),
                        key.1
                    ))
                    .color(pal.muted),
                ),
            );
            ui.scope(|ui| {
                let rect = egui::Rect::from_min_size(ui.cursor().min, vec2(180., 32.) * s);
                theme::dropdown(ui, "action", rect, s)
                    .selected_text(binding.action.label())
                    .show_ui(ui, |ui| {
                        for action in [
                            Action::Off,
                            Action::PlayPause,
                            Action::Stop,
                            Action::Previous,
                            Action::Next,
                        ] {
                            if ui
                                .selectable_label(binding.action == action, action.label())
                                .clicked()
                            {
                                binding.action = action;
                                self.draft = None;
                            }
                        }
                        let command = matches!(binding.action, Action::Command(_));
                        if ui
                            .selectable_label(command, t("System command", "Системная команда"))
                            .clicked()
                        {
                            let text = match &binding.action {
                                Action::Command(text) => text.clone(),
                                _ => String::new(),
                            };
                            self.draft = Some((key, text));
                            focus_command = true;
                        }
                    });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some((_, default)) = factory {
                    if ui
                        .add_enabled(
                            binding.action != default.action,
                            Button::new(t("Reset", "Сбросить")),
                        )
                        .clicked()
                    {
                        binding.action = default.action.clone();
                        self.draft = None;
                    }
                } else if ui.button(t("Remove", "Удалить")).clicked() {
                    remove = true;
                    self.draft = None;
                }
                if let Action::Command(text) = &binding.action {
                    if ui.button(t("Edit", "Изменить")).clicked() {
                        self.draft = Some((key, text.clone()));
                        focus_command = true;
                    }
                    ui.add(egui::Label::new(RichText::new(text).color(pal.muted)).truncate());
                }
            });
        });
        if let Some((editing, text)) = &mut self.draft
            && *editing == key
        {
            ui.colored_label(
                pal.muted,
                t("Save to run this command with /bin/sh on each press. Use only commands you trust.", "После сохранения каждое нажатие запускает команду через /bin/sh. Используйте только команды, которым доверяете."),
            );
            let mut close = false;
            ui.horizontal(|ui| {
                let width = ui.available_width() - 150. * s - 2. * ui.spacing().item_spacing.x;
                let response = crate::panel::text_field(
                    ui,
                    width,
                    egui::Id::new(("shell-command", key)),
                    TextEdit::singleline(text),
                    t("Shell command", "Команда оболочки"),
                    s,
                );
                if focus_command {
                    response.request_focus();
                }
                if ui
                    .add_enabled(
                        !text.trim().is_empty(),
                        Button::new(t("Save", "Сохранить")).min_size(vec2(70., 34.) * s),
                    )
                    .clicked()
                {
                    binding.action = Action::Command(std::mem::take(text));
                    close = true;
                }
                if ui
                    .add(Button::new(t("Cancel", "Отмена")).min_size(vec2(80., 34.) * s))
                    .clicked()
                {
                    close = true;
                }
            });
            if close {
                self.draft = None;
            }
        }
        remove
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Intercept the exact jobs before process creation. No shell, bus or device.
    fn capture() -> (Controller, mpsc::Receiver<Job>) {
        let (jobs, input) = mpsc::sync_channel(1);
        let (_, events) = mpsc::sync_channel(1);
        let controller = Controller {
            worker: Some(Worker { jobs, events }),
            ..Default::default()
        };
        (controller, input)
    }

    #[test]
    fn picker_switches_from_stale_selection_to_player_and_back_to_auto() {
        let (mut controller, jobs) = capture();
        controller.players = Some(Ok(vec![Player {
            name: "music".into(),
            status: "Paused".into(),
            caps: None,
        }]));
        let ctx = egui::Context::default();
        let mut saved = String::from("missing");
        let mut click = |label: &str| {
            let mut frame = |events| {
                ctx.run(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            ui.horizontal(|ui| controller.player_picker(ui, &mut saved, 1.));
                        });
                    },
                )
            };
            // Popups need a layout pass before their labels are painted.
            frame(vec![]);
            let pos = frame(vec![])
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing label {label}"));
            for pressed in [true, false] {
                frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]);
            }
            saved.clone()
        };
        assert_eq!(click("missing"), "missing");
        assert_eq!(click("music · Paused"), "music");
        assert_eq!(click("music · Paused"), "music");
        assert_eq!(click("Auto"), "");
        assert_eq!(click("Refresh"), "");
        assert_eq!(jobs.try_recv().unwrap(), Job::Refresh);
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn defaults_use_auto_and_leave_rec_unassigned() {
        let (mut controller, jobs) = capture();
        let mut bindings: Bindings = serde_json::from_str("{}").unwrap();
        assert_eq!(bindings, Bindings::default());
        for (note, action) in [
            (91, Action::Previous),
            (92, Action::Next),
            (93, Action::Stop),
            (94, Action::PlayPause),
        ] {
            assert!(controller.press(&mut bindings, 0, note));
            assert_eq!(jobs.try_recv().unwrap(), Job::Media(action, String::new()));
        }
        assert!(!controller.press(&mut bindings, 0, 95));
        assert!(!controller.press(&mut bindings, 1, 94));
        assert!(!controller.press(&mut bindings, 0, 54));
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn learn_intercepts_existing_actions_and_keeps_channels_distinct() {
        let (mut controller, jobs) = capture();
        let mut bindings = Bindings::default();
        let count = bindings.buttons.len();
        for key in [(0, 94), (0, 95), (3, 94), (3, 94)] {
            controller.learn_until = Some(Instant::now() + Duration::from_secs(15));
            assert!(controller.press(&mut bindings, key.0, key.1));
            assert_eq!(controller.learned, Some(key));
            assert!(jobs.try_recv().is_err());
        }
        assert_eq!(bindings.buttons.len(), count + 1);
        assert!(!controller.press(&mut bindings, 3, 94));
        bindings.buttons.last_mut().unwrap().action = Action::Stop;
        bindings.player = "  browser; sample  ".into();
        controller.learn_until = Some(Instant::now());
        assert!(controller.press(&mut bindings, 3, 94));
        assert_eq!(
            jobs.try_recv().unwrap(),
            Job::Media(Action::Stop, "browser; sample".into())
        );
        assert!(controller.press(&mut bindings, 0, 94));
        assert_eq!(
            jobs.try_recv().unwrap(),
            Job::Media(Action::PlayPause, "browser; sample".into())
        );
    }

    #[test]
    fn only_a_saved_command_runs_on_rec() {
        let (mut controller, jobs) = capture();
        let mut bindings = Bindings::default();
        let text = "printf '%s' 'a b' | cat";
        controller.draft = Some(((0, 95), text.into()));
        assert!(!controller.press(&mut bindings, 0, 95));
        assert!(Action::Command("  ".into()).job("").is_none());
        let rec = bindings
            .buttons
            .iter_mut()
            .find(|b| b.key == (0, 95))
            .unwrap();
        rec.action = Action::Command(text.into());
        let mut restored =
            serde_json::from_str(&serde_json::to_string(&bindings).unwrap()).unwrap();
        assert_eq!(bindings, restored);
        assert!(controller.press(&mut restored, 0, 95));
        assert_eq!(jobs.try_recv().unwrap(), Job::Shell(text.into()));
    }

    #[test]
    fn full_queue_consumes_press_without_overwriting_earlier_job() {
        let (mut controller, jobs) = capture();
        let mut bindings = Bindings::default();
        assert!(controller.press(&mut bindings, 0, 94));
        assert!(controller.press(&mut bindings, 0, 93));
        assert!(controller.error.is_some());
        assert_eq!(
            jobs.try_recv().unwrap(),
            Job::Media(Action::PlayPause, String::new())
        );
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn worker_reports_launch_errors_and_keeps_serving_the_queue() {
        let worker = Worker::start().unwrap();
        for _ in 0..2 {
            // Interior NUL makes the argument invalid before any process starts.
            worker.jobs.try_send(Job::Shell("\0".into())).unwrap();
            let Event::Done(Err(error)) =
                worker.events.recv_timeout(Duration::from_secs(2)).unwrap()
            else {
                panic!()
            };
            assert!(error.contains("Could not start"));
        }
    }

    #[test]
    fn target_selection_respects_exact_instances_and_dotted_app_ids() {
        let players = [
            "org.foo.Player.instance23",
            "org.foo.Player.instance_4_2",
            "org.foo.Other",
        ]
        .map(|name| Player {
            name: name.into(),
            status: "Paused".into(),
            caps: None,
        });
        let matches = |name| {
            let names = players.iter().map(|p| p.name.as_str());
            let accepts = matching(target(name), names.clone());
            names.filter(|name| accepts(name)).collect::<Vec<_>>()
        };
        assert_eq!(matches(" Auto ").len(), 3);
        assert_eq!(
            matches("org.mpris.MediaPlayer2.org.foo.Player.instance_4_2"),
            ["org.foo.Player.instance_4_2"]
        );
        assert_eq!(
            matches("org.foo.Player.instance_1_10"),
            matches("org.foo.Player")
        );
        assert_eq!(matches("org.foo.Player").len(), 2);
        assert!(matches("org.foo").is_empty());
        assert!(matches("missing").is_empty());
    }

    #[test]
    #[ignore = "requires the private MPRIS bus from scripts/test-transport.sh"]
    fn isolated_mpris() {
        let bus = std::env::var("MSD_TRANSPORT_TEST_BUS").expect("Use scripts/test-transport.sh");
        assert!(bus.starts_with("unix:"));
        assert_eq!(std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap(), bus);
        let dir = std::env::var("XDG_RUNTIME_DIR").unwrap();
        assert_eq!(std::env::current_dir().unwrap(), std::path::Path::new(&dir));
        assert_eq!(
            std::env::var("DBUS_SYSTEM_BUS_ADDRESS").unwrap(),
            format!("unix:path={dir}/no-system-bus")
        );

        let mut controller = Controller::default();
        let mut bindings = Bindings::default();
        let rec = bindings
            .buttons
            .iter_mut()
            .find(|b| b.key == (0, 95))
            .unwrap();
        rec.action = Action::Command("printf 'REC\\n' >> command.log".into());
        for note in [94, 95] {
            controller.learn_until = Some(Instant::now() + Duration::from_secs(1));
            assert!(controller.press(&mut bindings, 0, note));
            assert_eq!(controller.learned, Some((0, note)));
            assert!(controller.worker.is_none());
        }
        let receive = |worker: &Worker| worker.events.recv_timeout(Duration::from_secs(4)).unwrap();
        assert!(controller.enqueue(Job::Refresh));
        let Event::Players(result) = receive(controller.worker.as_ref().unwrap()) else {
            panic!("refresh failed")
        };
        let case = std::env::var("MSD_TEST_CASE").unwrap();
        if case == "missing" || case == "disconnected" {
            let message = result.unwrap_err();
            let detail = if case == "missing" {
                "playerctl"
            } else {
                "D-Bus"
            };
            assert!(message.contains(detail), "{message}");
            return;
        }
        let players = result.unwrap();
        let mut press = |player: &str, note| {
            bindings.player = player.to_owned();
            assert!(controller.press(&mut bindings, 0, note));
            let Event::Done(result) = receive(controller.worker.as_ref().unwrap()) else {
                panic!()
            };
            result
        };
        match case.as_str() {
            "empty" => {
                assert!(players.is_empty());
                assert!(press("", 94).unwrap_err().contains("No MPRIS players"));
                return;
            }
            "fallback" => {
                assert!(players.iter().all(|p| p.caps.is_none()));
                press("", 94).unwrap();
                press("", 92).unwrap();
                return;
            }
            "multiple" => {
                assert_eq!(players[0].status, "Playing");
                assert!(players.iter().all(|p| p.caps.is_some()));
                press("race.instance1", 94).unwrap();
                press("", 94).unwrap();
                press("Auto", 92).unwrap();
                assert!(
                    press("browser", 92)
                        .unwrap_err()
                        .contains("does not support Next track")
                );
                assert!(press("missing", 94).unwrap_err().contains("choose Auto"));
                press("music", 91).unwrap();
                press("browser.instance_1_62", 93).unwrap();
                // Stop replaced the mock's bus name. The old selection must still work.
                press("browser.instance_1_62", 94).unwrap();
                assert!(press("slow", 94).unwrap_err().contains("timed out"));
                press("music", 94).unwrap();
            }
            _ => panic!("unknown test"),
        }
        assert!(controller.press(&mut bindings, 0, 95));
        let Worker { jobs, events } = controller.worker.take().unwrap();
        drop(jobs);
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(4)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        assert_eq!(std::fs::read_to_string("command.log").unwrap(), "REC\n");
    }
}

//! Global bindings for fresh, live Note On events. The caller handles releases and repeats.
use crate::{
    i18n::{ru, t},
    notices::post,
    theme,
};
use eframe::egui::{self, FontId, TextEdit, Ui, vec2};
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
    pub pads: crate::pads::Mappings,
    pub banks: crate::banks::Banks,
}

impl Default for Bindings {
    fn default() -> Self {
        Self {
            player: String::new(),
            pads: Default::default(),
            banks: crate::banks::Banks::factory(),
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
    pub keyboard: crate::keyboard::Editor,
    pub controls: bool,
    pub midi: crate::learn::Learn,
    pub pads: crate::pads::Editor,
    pub purge_on_exit: bool,
    worker: Option<Worker>,
    error: Option<String>,
    players: Option<Result<Vec<Player>, String>>,
    refreshing: bool,
    last_ui: Option<Instant>,
    draft: Option<(Key, String)>,
}

impl Controller {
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

    /// Returns true if the press should bypass mode and mixer shortcuts.
    pub fn press(&mut self, bindings: &mut Bindings, channel: u8, note: u8) -> bool {
        let key = (channel, note);
        let button = bindings.buttons.iter().find(|b| b.key == key);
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
                            Ok(players)
                                if !name.is_empty() && selected(players, name).is_none() =>
                            {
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

    fn player_picker(&mut self, ui: &mut Ui, saved: &mut String, s: f32) -> egui::Response {
        ui.label(t("Media player", "Плеер"));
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
        let refresh = ui.add_enabled(
            !self.refreshing,
            crate::icons::action(crate::icons::Icon::Reset, title, s),
        );
        if refresh.clicked() {
            self.error = None;
            self.refreshing = self.enqueue(Job::Refresh);
            ui.ctx().request_repaint();
        }
        refresh
    }

    pub fn ui(
        &mut self,
        ui: &mut Ui,
        bindings: &mut Bindings,
        board: &mut crate::soundpad::Board,
        s: f32,
        device: crate::pads::Device<'_>,
    ) {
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
        ui.spacing_mut().item_spacing = vec2(9., 4.) * s;
        ui.spacing_mut().interact_size.y = 30. * s;
        ui.style_mut().override_font_id = Some(FontId::proportional(14. * s));
        ui.visuals_mut().override_text_color = Some(theme::palette(ui.ctx()).fg);
        let mut inspector = Inspector {
            draft: &mut self.draft,
            midi: &self.midi,
            port: device.port,
        };
        if let Some((key, true)) = self.pads.ui(ui, bindings, board, s, device, &mut inspector) {
            self.midi.unbind(device.port, key);
            board.unbind(device.port, key);
        }
        ui.add_space(12. * s);
        ui.separator();
        ui.add_space(8. * s);
        ui.horizontal_wrapped(|ui| self.player_picker(ui, &mut bindings.player, s));
    }
}
pub struct Inspector<'a> {
    draft: &'a mut Option<(Key, String)>,
    pub midi: &'a crate::learn::Learn,
    port: &'a str,
}
impl Inspector<'_> {
    pub fn command(
        &mut self,
        ui: &mut Ui,
        bindings: &mut Bindings,
        key: crate::midi::Key,
        changed: bool,
        s: f32,
    ) -> bool {
        let mut replace = changed;
        if let crate::midi::Key::Note(ch, n) = key {
            let k = (ch, n);
            let old = bindings.buttons.iter().find(|b| b.key == k);
            let command = old.and_then(|b| match &b.action {
                Action::Command(c) => Some(c.as_str()),
                _ => None,
            });
            if changed {
                *self.draft = None;
                bindings.buttons.retain(|b| b.key != k);
                if let Some((_, default)) = ZOOM_BUTTONS.iter().find(|(_, b)| b.key == k) {
                    bindings.buttons.push(default.clone());
                }
            } else if let Some(text) = self.edit_command(ui, k, command, s) {
                bindings.buttons.retain(|b| b.key != k);
                bindings.buttons.push(Binding {
                    key: k,
                    action: Action::Command(text),
                });
                bindings.pads.restore_default(self.port, false, key);
                replace = true;
            }
        }
        replace
    }
    fn edit_command(&mut self, ui: &mut Ui, key: Key, old: Option<&str>, s: f32) -> Option<String> {
        if self.draft.as_ref().is_some_and(|(k, _)| *k != key) {
            *self.draft = None;
        }
        if self.draft.is_none() {
            ui.horizontal(|ui| {
                if ui
                    .add(theme::action(t("System command", "Системная команда"), s))
                    .clicked()
                {
                    *self.draft = Some((key, old.unwrap_or_default().into()));
                }
                if let Some(text) = old {
                    ui.add(egui::Label::new(text).truncate());
                }
            });
        }
        let (_, text) = self.draft.as_mut()?;
        ui.weak(t("Only save commands you trust. Each press runs the command as your user.","Сохраняйте только проверенные команды. Каждое нажатие запускает команду от вашего имени."));
        let mut save = false;
        let mut cancel = false;
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 90. * s).max(64. * s);
            crate::panel::text_field(
                ui,
                width,
                egui::Id::new(("shell-command", key)),
                TextEdit::singleline(text),
                t("Shell command", "Команда оболочки"),
                s,
            );
            save = ui
                .add_enabled(
                    !text.trim().is_empty(),
                    crate::icons::action(crate::icons::Icon::Apply, t("Save", "Сохранить"), s),
                )
                .clicked();
            cancel = ui
                .add(crate::icons::action(
                    crate::icons::Icon::Close,
                    t("Cancel", "Отмена"),
                    s,
                ))
                .clicked();
        });
        if cancel {
            *self.draft = None;
        }
        if save {
            return self.draft.take().map(|(_, text)| text);
        }
        None
    }
}

impl Bindings {
    pub fn factory_buttons(&self) -> bool {
        self.pads == Default::default() && self.buttons == Self::default().buttons
    }
    pub fn notes(&self) -> impl Iterator<Item = (crate::midi::Key, &'static str)> + '_ {
        self.buttons
            .iter()
            .map(|b| (crate::midi::Key::Note(b.key.0, b.key.1), b.action.label()))
    }
}

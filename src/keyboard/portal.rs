use std::{
    collections::BTreeMap,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    time::Duration,
};

use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut, Shortcut};
use eframe::egui::Key;
use futures_util::StreamExt;
use tokio::{runtime::Runtime, time};

type Events = Sender<Result<String, String>>;

fn trigger(chord: &str) -> Option<String> {
    let mut parts = chord.split('+');
    let key = Key::from_name(parts.next_back()?)?;
    let mut result = String::new();
    for modifier in parts {
        let prefix = match modifier {
            "Ctrl" => "CTRL+",
            "Alt" => "ALT+",
            "Shift" => "SHIFT+",
            _ => return None,
        };
        if result.contains(prefix) {
            return None;
        }
        result.push_str(prefix);
    }
    if result.is_empty() {
        return None;
    }
    let symbol = match key {
        Key::Enter => "Return",
        Key::Backspace => "BackSpace",
        Key::PageUp => "Page_Up",
        Key::PageDown => "Page_Down",
        Key::Equals => "equal",
        Key::Pipe => "bar",
        Key::Questionmark => "question",
        Key::Exclamationmark => "exclam",
        Key::OpenBracket => "bracketleft",
        Key::CloseBracket => "bracketright",
        Key::OpenCurlyBracket => "braceleft",
        Key::CloseCurlyBracket => "braceright",
        Key::Backtick => "grave",
        Key::Quote => "apostrophe",
        Key::Copy => "XF86Copy",
        Key::Cut => "XF86Cut",
        Key::Paste => "XF86Paste",
        Key::BrowserBack => "XF86Back",
        Key::Space
        | Key::Colon
        | Key::Comma
        | Key::Minus
        | Key::Period
        | Key::Plus
        | Key::Semicolon
        | Key::Backslash
        | Key::Slash => &key.name().to_ascii_lowercase(),
        _ if key.name().len() == 1 => &key.name().to_ascii_lowercase(),
        _ => key.name(),
    };
    result.push_str(symbol);
    Some(result)
}

struct Bindings {
    actions: BTreeMap<String, String>,
    shortcuts: Vec<NewShortcut>,
}

impl Bindings {
    fn new(map: BTreeMap<String, String>) -> Result<Self, String> {
        let mut actions = BTreeMap::new();
        let mut shortcuts = Vec::with_capacity(map.len());
        for (id, chord) in map {
            if id.is_empty() {
                return Err("Missing shortcut action ID".into());
            }
            let trigger = trigger(&chord).ok_or_else(|| format!("Invalid shortcut {chord}"))?;
            // trigger_description is localized and may reflect a desktop override.
            // A new preference needs a fresh ID even when the action is unchanged.
            let portal_id = format!("{id}:{}", trigger.replace('+', "_"));
            shortcuts.push(
                NewShortcut::new(&portal_id, id.replace(['.', '-', '_'], " "))
                    .preferred_trigger(trigger.as_str()),
            );
            actions.insert(portal_id, id);
        }
        Ok(Self { actions, shortcuts })
    }

    fn matches(&self, shortcuts: &[Shortcut]) -> bool {
        shortcuts.len() == self.actions.len()
            && shortcuts.iter().all(|s| self.actions.contains_key(s.id()))
    }
}

pub(super) fn run(
    map: BTreeMap<String, String>,
    tx: Events,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    if map.is_empty() {
        let _ = tx.send(Ok(String::new()));
        return Ok(());
    }
    // ashpd caches its D-Bus connection process-wide. Keep its I/O driver
    // running between shortcut workers and while other portals are in use.
    static RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();
    let result = Bindings::new(map).and_then(|bindings| {
        let runtime = RUNTIME
            .get_or_init(|| {
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(1)
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())
            })
            .as_ref()
            .map_err(Clone::clone)?;
        runtime.block_on(listen(bindings, &tx, &stop))
    });
    if let Err(error) = &result {
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        // The worker forwards returned errors too. Report each failure once.
        return tx.send(Err(error.clone())).map_err(|_| error.clone());
    }
    result
}

fn portal_error(error: impl std::fmt::Display) -> String {
    format!("GlobalShortcuts: {error}")
}

async fn listen(bindings: Bindings, tx: &Events, stop: &AtomicBool) -> Result<(), String> {
    let cancelled = async {
        while !stop.load(Ordering::Acquire) {
            time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::pin!(cancelled);
    let (portal, session) = tokio::select! {
        biased;
        _ = &mut cancelled => return Ok(()),
        result = async {
            let portal = GlobalShortcuts::new().await?;
            let session = portal.create_session().await?;
            Ok::<_, ashpd::Error>((portal, session))
        } => result.map_err(portal_error)?,
    };

    let watch = async {
        // ashpd 0.11 serializes Session as its object path but keeps path() private.
        let path = serde_json::to_value(&session).map_err(|e| e.to_string())?;

        // ashpd 0.11 expects () for Closed, but portals send a details dictionary.
        let proxy = ashpd::zbus::Proxy::new(
            portal.connection(),
            portal.destination(),
            path.as_str().ok_or("Invalid portal session path")?,
            "org.freedesktop.portal.Session",
        )
        .await
        .map_err(portal_error)?;
        let mut closed = proxy.receive_signal("Closed").await.map_err(portal_error)?;
        let serve = async {
            let mut activated = portal.receive_activated().await.map_err(portal_error)?;
            let existing = portal
                .list_shortcuts(&session)
                .await
                .map_err(portal_error)?
                .response()
                .map_err(portal_error)?;
            if !bindings.matches(existing.shortcuts()) {
                let bound = portal
                    .bind_shortcuts(&session, &bindings.shortcuts, None)
                    .await
                    .map_err(portal_error)?
                    .response()
                    .map_err(portal_error)?;
                if !bindings.matches(bound.shortcuts()) {
                    return Err("GlobalShortcuts did not register all shortcuts".into());
                }
            }
            if stop.load(Ordering::Acquire) || tx.send(Ok(String::new())).is_err() {
                return Ok(());
            }
            loop {
                let event = activated
                    .next()
                    .await
                    .ok_or("GlobalShortcuts disconnected")?;
                if stop.load(Ordering::Acquire) {
                    return Ok(());
                }
                if proxy.path() == &event.session_handle()
                    && let Some(id) = bindings.actions.get(event.shortcut_id())
                    && tx.send(Ok(id.clone())).is_err()
                {
                    return Ok(());
                }
            }
        };

        tokio::select! {
            biased;
            _ = closed.next() => Err("GlobalShortcuts session closed".into()),
            result = serve => result,
        }
    };
    let result = tokio::select! {
        biased;
        _ = cancelled => Ok(()),
        result = watch => result,
    };
    // Also dismiss a pending permission dialog when the worker is stopped.
    let _ = time::timeout(Duration::from_millis(500), session.close()).await;
    result
}

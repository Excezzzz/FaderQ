// Protocol source: https://github.com/niri-wm/niri/blob/v26.12/resources/xx-hotkey-v1.xml
// Capability detection, independent of compositor name and configuration.
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry::WlRegistry,
};
mod protocol {
    use wayland_client::{self, protocol::*};
    pub mod __interfaces {
        use wayland_client::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("src/keyboard/xx-hotkey-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("src/keyboard/xx-hotkey-v1.xml");
}
use protocol::{
    xx_hotkey_manager_v1::{Modifiers, XxHotkeyManagerV1},
    xx_hotkey_v1::{Event, XxHotkeyV1},
};

struct State {
    tx: Sender<Result<String, String>>,
    bound: usize,
}
impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
wayland_client::delegate_noop!(State: ignore XxHotkeyManagerV1);
impl Dispatch<XxHotkeyV1, (String, String)> for State {
    fn event(
        s: &mut Self,
        _: &XxHotkeyV1,
        event: Event,
        (id, chord): &(String, String),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let msg = match event {
            Event::Triggered { .. } => Ok(id.clone()),
            Event::Bound => {
                s.bound += 1;
                return;
            }
            Event::Denied { message, .. } | Event::Revoked { message } => {
                Err(format!("{chord} · {message}"))
            }
            _ => return,
        };
        let _ = s.tx.send(msg);
    }
}
fn trigger(chord: &str) -> Option<(u32, Modifiers)> {
    let mut keys = chord.split('+');
    let key = keys.next_back()?;
    let mut mods = Modifiers::empty();
    for m in keys {
        mods |= match m {
            "Alt" => Modifiers::Alt,
            "Ctrl" => Modifiers::Ctrl,
            "Shift" => Modifiers::Shift,
            _ => return None,
        };
    }
    if mods.is_empty() {
        return None;
    }
    let code = match key {
        k if k.len() == 1 && k.is_ascii() => k.as_bytes()[0].to_ascii_lowercase() as u32,
        k if k.starts_with('F') => {
            0xffbd
                + k[1..]
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=35).contains(n))?
        }
        "Left" => 0xff51,
        "Up" => 0xff52,
        "Right" => 0xff53,
        "Down" => 0xff54,
        "PageUp" => 0xff55,
        "PageDown" => 0xff56,
        "Backspace" => 0xff08,
        "Tab" => 0xff09,
        "Enter" => 0xff0d,
        "Insert" => 0xff63,
        "Delete" => 0xffff,
        "Home" => 0xff50,
        "End" => 0xff57,
        "Space" => 32,
        "Comma" => 44,
        "Minus" => 45,
        "Period" => 46,
        "Slash" => 47,
        "Semicolon" => 59,
        "Equals" => 61,
        "OpenBracket" => 91,
        "Backslash" => 92,
        "CloseBracket" => 93,
        "Backtick" => 96,
        "Quote" => 39,
        _ => return None,
    };
    Some((code, mods))
}
pub(super) fn run(
    map: &BTreeMap<String, String>,
    tx: Sender<Result<String, String>>,
    stop: &Arc<AtomicBool>,
) -> Result<bool, String> {
    let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let Ok(manager) = globals.bind::<XxHotkeyManagerV1, _, _>(&qh, 1..=1, ()) else {
        return Ok(false);
    };
    manager.set_app_id("FaderQ".into());
    let mut state = State { tx, bound: 0 };
    for (id, chord) in map {
        let Some((sym, mods)) = trigger(chord) else {
            let _ = state.tx.send(Err(format!(
                "{chord} · {}",
                crate::i18n::t("Unsupported shortcut", "Сочетание не поддерживается")
            )));
            continue;
        };
        let hotkey = manager.create_hotkey(&qh, (id.clone(), chord.clone()));
        hotkey.set_description(format!("FaderQ · {id}"));
        hotkey.set_key_trigger(sym, mods);
        hotkey.commit();
    }
    queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
    if state.bound == map.len() {
        let _ = state.tx.send(Ok(String::new()));
    }
    let timeout = Timespec {
        tv_sec: 0,
        tv_nsec: 100_000_000,
    };
    while !stop.load(Ordering::Relaxed) {
        queue
            .dispatch_pending(&mut state)
            .map_err(|e| e.to_string())?;
        let Some(read) = queue.prepare_read() else {
            continue;
        };
        let mut fds = [PollFd::new(&conn, PollFlags::IN)];
        match poll(&mut fds, Some(&timeout)) {
            Ok(0) | Err(rustix::io::Errno::INTR) => continue,
            Ok(_) => {
                read.read().map_err(|e| e.to_string())?;
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(true)
}

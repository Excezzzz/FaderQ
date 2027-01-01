use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
};
use x11rb::{
    connection::Connection,
    errors::ReplyError,
    protocol::{
        ErrorKind, Event,
        xproto::{ConnectionExt, GrabMode, ModMask},
    },
};

fn trigger(chord: &str) -> Option<(u32, u16)> {
    let mut parts = chord.split('+');
    let key = parts.next_back()?;
    let mut mask = 0;
    for part in parts {
        let bit = u16::from(match part {
            "Ctrl" => ModMask::CONTROL,
            "Alt" => ModMask::M1,
            "Shift" => ModMask::SHIFT,
            _ => return None,
        });
        if mask & bit != 0 {
            return None;
        }
        mask |= bit;
    }
    if mask == 0 {
        return None;
    }
    let sym = match key {
        k if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => {
            u32::from(k.as_bytes()[0].to_ascii_lowercase())
        }
        k if k.starts_with('F') => {
            0xffbd
                + k[1..]
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=35).contains(n))?
        }
        "Backspace" => 0xff08,
        "Tab" => 0xff09,
        "Enter" => 0xff0d,
        "Escape" => 0xff1b,
        "Home" => 0xff50,
        "Left" => 0xff51,
        "Up" => 0xff52,
        "Right" => 0xff53,
        "Down" => 0xff54,
        "PageUp" => 0xff55,
        "PageDown" => 0xff56,
        "End" => 0xff57,
        "Insert" => 0xff63,
        "Delete" => 0xffff,
        "Space" => 32,
        "Exclamationmark" => 33,
        "Quote" => 39,
        "Plus" => 43,
        "Comma" => 44,
        "Minus" => 45,
        "Period" => 46,
        "Slash" => 47,
        "Colon" => 58,
        "Semicolon" => 59,
        "Equals" => 61,
        "Questionmark" => 63,
        "OpenBracket" => 91,
        "Backslash" => 92,
        "CloseBracket" => 93,
        "Backtick" => 96,
        "OpenCurlyBracket" => 123,
        "Pipe" => 124,
        "CloseCurlyBracket" => 125,
        _ => return None,
    };
    Some((sym, mask))
}

pub(super) fn run(
    map: BTreeMap<String, String>,
    tx: Sender<Result<String, String>>,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    // The caller forwards returned errors, so report each failure only once.
    if let Err(e) = listen(map, &tx, &stop) {
        let message = format!("X11 · {e}");
        tx.send(Err(message.clone())).map_err(|_| message)?;
    }
    Ok(())
}

fn listen(
    map: BTreeMap<String, String>,
    tx: &Sender<Result<String, String>>,
    stop: &AtomicBool,
) -> Result<(), Box<dyn std::error::Error>> {
    // Closing this private connection releases every grab, including on partial failure.
    let (conn, screen) = x11rb::connect(None)?;
    let setup = conn.setup();
    let root = setup.roots[screen].root;
    let first = setup.min_keycode;
    let keyboard = conn
        .get_keyboard_mapping(first, setup.max_keycode - first + 1)?
        .reply()?;
    let symbols = |code: u8| {
        let width = usize::from(keyboard.keysyms_per_keycode);
        let start = usize::from(code - first) * width;
        &keyboard.keysyms[start..start + width]
    };

    // Num Lock and Scroll Lock can occupy different modifier slots.
    let modifiers = conn.get_modifier_mapping()?.reply()?;
    let mut locks = u16::from(ModMask::LOCK);
    let stride = usize::from(modifiers.keycodes_per_modifier());
    for (index, &code) in modifiers.keycodes.iter().enumerate() {
        if code != 0 && symbols(code).iter().any(|s| matches!(*s, 0xff7f | 0xff14)) {
            locks |= 1 << (index / stride);
        }
    }

    let mut actions = BTreeMap::new();
    'binding: for (id, chord) in map {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let Some((sym, mask)) = trigger(&chord) else {
            let _ = tx.send(Err(format!("{chord} · unsupported shortcut")));
            continue;
        };
        let mut codes = first..=setup.max_keycode;
        let Some(code) = codes.clone().find(|&c| symbols(c)[0] == sym).or_else(|| {
            codes
                .find(|&c| symbols(c).get(1) == Some(&sym) && mask & u16::from(ModMask::SHIFT) != 0)
        }) else {
            let _ = tx.send(Err(format!("{chord} · key unavailable")));
            continue;
        };
        if id.is_empty() || actions.contains_key(&(code, mask)) {
            let _ = tx.send(Err(format!("{chord} · invalid or duplicate shortcut")));
            continue;
        }
        let mut grabbed = Vec::new();
        for extra in (0..=255u16).filter(|bits| bits & !locks == 0) {
            let mods = (mask | extra).into();
            if let Err(e) = conn
                .grab_key(false, root, mods, code, GrabMode::ASYNC, GrabMode::ASYNC)?
                .check()
            {
                // Keep unrelated bindings active even if another app owns this key.
                for part in grabbed {
                    conn.ungrab_key(code, root, part)?.check()?;
                }
                let msg = match e {
                    ReplyError::X11Error(err) if err.error_kind == ErrorKind::Access => {
                        format!("{chord} · shortcut already in use")
                    }
                    _ => format!("{chord} · {e}"),
                };
                let _ = tx.send(Err(msg));
                continue 'binding;
            }
            grabbed.push(mods);
        }
        actions.insert((code, mask), id);
    }
    if stop.load(Ordering::Relaxed) || tx.send(Ok(String::new())).is_err() {
        return Ok(());
    }

    let timeout = Timespec {
        tv_sec: 0,
        tv_nsec: 100_000_000,
    };
    let mut release = None;
    while !stop.load(Ordering::Relaxed) {
        match conn.poll_for_event()? {
            Some(Event::KeyRelease(e)) => release = Some((e.detail, e.time)),
            Some(Event::KeyPress(e)) => {
                // Core X11 auto-repeat sends release and press at the same timestamp.
                if release.take() == Some((e.detail, e.time)) {
                    continue;
                }
                let mask = u16::from(e.state) & 0xff & !locks;
                if let Some(id) = actions.get(&(e.detail, mask))
                    && tx.send(Ok(id.clone())).is_err()
                {
                    break;
                }
            }
            Some(Event::Error(e)) => return Err(format!("{e:?}").into()),
            Some(_) => (),
            None => {
                let mut fds = [PollFd::new(conn.stream(), PollFlags::IN)];
                match poll(&mut fds, Some(&timeout)) {
                    Ok(_) | Err(rustix::io::Errno::INTR) => (),
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
    Ok(())
}

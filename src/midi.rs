#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Key {
    Bend(u8),
    Cc(u8, u8),
    Note(u8, u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Absolute(u16, u16),
    Press,
    Release,
}

pub fn decode(bytes: &[u8]) -> Option<(Key, Event)> {
    let &[status, a, b] = bytes else { return None };
    if a > 127 || b > 127 {
        return None;
    }
    let ch = status & 15;
    Some(match status >> 4 {
        14 => (
            Key::Bend(ch),
            Event::Absolute(a as u16 + 128 * b as u16, 16383),
        ),
        11 => (Key::Cc(ch, a), Event::Absolute(b as u16, 127)),
        9 if b != 0 => (Key::Note(ch, a), Event::Press),
        8 | 9 => (Key::Note(ch, a), Event::Release),
        _ => return None,
    })
}

pub struct Profile {
    pub extra: crate::devices::Layout,
    pub panel: Option<crate::zoom::Panel>,
    pub name: &'static str,
    pub port: &'static str,
    pub controls: Vec<(Key, String)>,
}

// The fixture records signed ALSA pitch bend values, without subsecond timestamps.
#[cfg(any(test, target_os = "linux"))]
pub fn recording() -> Vec<[u8; 3]> {
    include_str!("../fixtures/zoom-r8-faders.aseqdump")
        .lines()
        .skip(2)
        .map(|line| {
            let (_, data) = line.split_once("Pitch bend").expect("Pitch bend");
            let (ch, value) = data.trim().split_once(", value ").unwrap();
            let ch: u8 = ch.parse().unwrap();
            let signed: i32 = value.parse().unwrap();
            assert!(ch < 16 && (-8192..8192).contains(&signed));
            let raw = signed + 8192;
            [0xe0 | ch, (raw & 127) as u8, (raw >> 7) as u8]
        })
        .collect()
}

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

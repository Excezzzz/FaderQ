use crate::midi::{Key, Profile};

#[derive(Default)]
pub struct Layout {
    pub master: Option<usize>,
    /// Pan CCs carry signed steps instead of an absolute position.
    pub relative: bool,
    pub pans: Vec<Key>,
    pub mutes: Vec<Key>,
    pub transport: Vec<(Key, &'static str)>,
}

#[cfg(target_os = "linux")]
impl Profile {
    pub fn soundpad_buttons(
        &self,
        custom: bool,
        bank: usize,
    ) -> impl Iterator<Item = (usize, Key)> + '_ {
        let panel = self.panel.as_ref();
        let pads = custom && panel.is_some();
        let tracks = panel.filter(|_| !pads).into_iter().flat_map(|panel| {
            panel
                .status
                .iter()
                .enumerate()
                .flat_map(|(i, row)| row.iter().map(move |&note| (i, Key::Note(0, note))))
        });
        let mutes = self
            .extra
            .mutes
            .iter()
            .copied()
            .enumerate()
            .filter(move |(_, key)| panel.is_none() && !matches!(key, Key::Bend(_)));
        crate::zoom::soundpad_buttons(bank)
            .filter(move |_| pads)
            .chain(tracks)
            .chain(mutes)
            .filter(|(i, _)| *i < crate::soundpad::SLOTS)
    }
}

fn controls(keys: impl Iterator<Item = Key>, master: Option<Key>) -> Vec<(Key, String)> {
    let mut controls: Vec<_> = keys
        .enumerate()
        .map(|(i, key)| (key, format!("CH {}", i + 1)))
        .collect();
    if let Some(key) = master {
        controls.push((key, "Master".into()));
    }
    controls
}

fn cc(number: u8) -> Key {
    Key::Cc(0, number)
}

fn transport() -> Vec<(Key, &'static str)> {
    (91..=95)
        .map(|note| Key::Note(0, note))
        .zip(crate::zoom::TRANSPORT)
        .collect()
}

fn mackie(name: &'static str, port: &'static str, master: bool) -> Profile {
    Profile {
        name,
        port,
        panel: None,
        controls: controls((0..8).map(Key::Bend), master.then_some(Key::Bend(8))),
        extra: Layout {
            master: master.then_some(8),
            relative: true,
            pans: (16..=23).map(cc).collect(),
            mutes: (16..=23).map(|n| Key::Note(0, n)).collect(),
            transport: transport(),
        },
    }
}

pub fn profiles() -> Vec<Profile> {
    vec![
        crate::zoom::profile(),
        // Experimental shared layout. Do not infer the R8 panel or wheel.
        Profile {
            name: "Zoom R16/R24 (experimental)",
            port: "ZOOM R16_R24",
            panel: None,
            controls: controls((0..8).map(Key::Bend), Some(Key::Bend(8))),
            extra: Layout {
                master: Some(8),
                transport: transport(),
                ..Layout::default()
            },
        },
        Profile {
            name: "Korg nanoKONTROL2 (CC)",
            port: "nanoKONTROL2",
            panel: None,
            controls: controls((0..8).map(cc), None),
            extra: Layout {
                relative: false,
                master: None,
                pans: (16..=23).map(cc).collect(),
                mutes: (48..=55).map(cc).collect(),
                transport: vec![
                    (cc(43), "REW"),
                    (cc(44), "FF"),
                    (cc(42), "STOP"),
                    (cc(41), "PLAY"),
                ],
            },
        },
        Profile {
            name: "AKAI MIDImix",
            port: "MIDI Mix",
            panel: None,
            controls: controls(
                [19, 23, 27, 31, 49, 53, 57, 61].into_iter().map(cc),
                Some(cc(62)),
            ),
            extra: Layout {
                master: Some(8),
                pans: [18, 22, 26, 30, 48, 52, 56, 60]
                    .into_iter()
                    .map(cc)
                    .collect(),
                mutes: (1..=22).step_by(3).map(|note| Key::Note(0, note)).collect(),
                ..Layout::default()
            },
        },
        mackie("Behringer X-Touch (MC, experimental)", "X-TOUCH", true),
        // Factory layer A: eight absolute encoders for volume, physical fader for Master.
        Profile {
            name: "Behringer X-Touch Mini (A, experimental)",
            port: "X-TOUCH MINI",
            panel: None,
            controls: controls((1..=8).map(|n| Key::Cc(10, n)), Some(Key::Cc(10, 9))),
            extra: Layout {
                master: Some(8),
                mutes: (8..=15).map(|n| Key::Note(10, n)).collect(),
                ..Layout::default()
            },
        },
        mackie("Behringer BCF2000 (MC C, experimental)", "BCF2000", false),
        Profile {
            name: "Novation Launch Control XL (Factory 1, experimental)",
            port: "Launch Control XL",
            panel: None,
            controls: controls((77..=84).map(|n| Key::Cc(8, n)), None),
            extra: Layout {
                pans: (49..=56).map(|n| Key::Cc(8, n)).collect(),
                mutes: (73..=76).chain(89..=92).map(|n| Key::Note(8, n)).collect(),
                ..Layout::default()
            },
        },
        Profile {
            name: "PreSonus FaderPort v2 (Studio One, experimental)",
            port: "PreSonus FP2",
            panel: None,
            controls: controls(std::iter::once(Key::Bend(0)), None),
            extra: Layout {
                relative: true,
                pans: vec![cc(60)],
                mutes: vec![Key::Note(0, 16)],
                transport: transport(),
                ..Layout::default()
            },
        },
        mackie(
            "Mackie Control Universal (experimental)",
            "Mackie Control Universal",
            true,
        ),
    ]
}

fn alsa_address(address: &str) -> bool {
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    address
        .split_once(':')
        .is_some_and(|(client, port)| numeric(client) && numeric(port))
}

// Compare the port label, never a substring of the client name or address.
fn label(name: &str) -> &str {
    let name = name.trim();
    let name = name
        .rsplit_once(' ')
        .filter(|(_, address)| alsa_address(address))
        .map_or(name, |(label, _)| label);
    let name = name.split_once(':').map_or(name, |(_, port)| port).trim();
    let base = name.strip_suffix(" midi 1").unwrap_or(name);
    match base {
        "zoom r16" | "zoom r24" | "zoom r16/r24" | "zoom r16_r24" | "zoom r16 r24" => {
            "zoom r16_r24"
        }
        "korg nanokontrol2" | "nanokontrol2 slider/knob" | "korg nanokontrol2 slider/knob" => {
            "nanokontrol2"
        }
        "midimix"
        | "akai midimix"
        | "akai midi mix"
        | "akai professional midimix"
        | "akai professional midi mix" => "midi mix",
        "behringer x-touch" | "x-touch int" => "x-touch",
        "behringer x-touch mini" | "x-touch mini" | "x-touch-mini" => "x-touch mini",
        "behringer bcf2000" | "bcf2000 port 1" => "bcf2000",
        "novation launch control xl" | "launch control xl mk2" | "launch control xl 1" => {
            "launch control xl"
        }
        "faderport fp2" | "faderport (2018)" | "faderport v2" | "presonus faderport v2" => {
            "presonus fp2"
        }
        "mackie control universal pro" | "mackie control" | "mcu pro" | "mackie control usb" => {
            "mackie control universal"
        }
        _ => base,
    }
}

pub fn matches(name: &str, target: &str) -> bool {
    let target = target.to_ascii_lowercase();
    let target = label(&target);
    !target.is_empty() && label(&name.to_ascii_lowercase()) == target
}

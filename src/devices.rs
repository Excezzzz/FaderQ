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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi::{Event, decode};

    #[test]
    fn exact_port_aliases() {
        let profiles = profiles();
        for (index, name) in [
            (0, "ZOOM R8:ZOOM R8 MIDI 1 36:0"),
            (0, "Zoom R8"),
            (1, "ZOOM R16_R24:ZOOM R16_R24 MIDI 1 24:0"),
            (1, "Zoom R16"),
            (1, "Zoom R24 MIDI 1"),
            (2, "nanoKONTROL2:nanoKONTROL2 SLIDER/KNOB 28:0"),
            (2, "KORG nanoKONTROL2"),
            (3, "MIDI Mix:MIDI Mix MIDI 1 40:0"),
            (3, "AKAI MIDImix"),
            (4, "X-TOUCH:X-TOUCH INT 32:0"),
            (5, "X-TOUCH MINI:X-TOUCH MINI MIDI 1 36:0"),
            (6, "BCF2000:BCF2000 MIDI 1 24:0"),
            (7, "Launch Control XL:Launch Control XL MIDI 1 42:0"),
            (8, "PreSonus FP2"),
            (9, "Mackie Control Universal Pro"),
        ] {
            for (i, profile) in profiles.iter().enumerate() {
                assert_eq!(
                    matches(name, profile.port),
                    i == index,
                    "{name} / {}",
                    profile.port
                );
            }
        }
        for name in [
            "ZOOM R8:ZOOM R8 MIDI 10 24:0",
            "ZOOM R8:Other 24:0",
            "ZOOM R8 MIDI 1 36:x",
            "Zoom R80",
            "Fake Zoom R8",
            "nanoKONTROL2 CTRL",
            "MIDImix 2",
            "X-TOUCH EXTENDER",
            "X-TOUCH MIDI 2",
            "X-TOUCH COMPACT",
            "Launch Control XL 3",
            "FaderPort Classic",
            "FaderPort 8",
            "BCF2000 port 2",
            "Mackie Control XT",
            "",
        ] {
            assert!(!profiles.iter().any(|p| matches(name, p.port)), "{name}");
        }
    }

    // Synthetic messages in physical order: faders, pans, mute and transport pairs.
    fn check(
        profile: &Profile,
        channels: usize,
        fixture: &str,
        master: Option<usize>,
        transport: &[&str],
    ) {
        assert!(profile.panel.is_none());
        let layout = &profile.extra;
        assert_eq!(layout.master, master);
        assert_eq!(
            profile.controls.len(),
            channels + usize::from(master.is_some())
        );
        assert_eq!(
            layout
                .transport
                .iter()
                .map(|(_, name)| *name)
                .collect::<Vec<_>>(),
            transport
        );
        let mut events = fixture.lines().map(|line| {
            let bytes: Vec<_> = line
                .split_whitespace()
                .map(|b| u8::from_str_radix(b, 16).unwrap())
                .collect();
            decode(&bytes).unwrap()
        });
        for (key, _) in &profile.controls {
            let (actual, event) = events.next().unwrap();
            assert_eq!(actual, *key);
            assert!(matches!(event, Event::Absolute(_, _)));
        }
        for key in &layout.pans {
            if layout.relative {
                for step in [1, 65] {
                    assert_eq!(events.next(), Some((*key, Event::Absolute(step, 127))));
                }
            } else {
                assert!(
                    matches!(events.next(),Some((actual,Event::Absolute(_,127))) if actual == *key)
                );
            }
        }
        for key in layout
            .mutes
            .iter()
            .chain(layout.transport.iter().map(|(key, _)| key))
        {
            let pair = match key {
                Key::Cc(..) => [Event::Absolute(127, 127), Event::Absolute(0, 127)],
                Key::Note(..) => [Event::Press, Event::Release],
                _ => panic!("unexpected button"),
            };
            for event in pair {
                assert_eq!(events.next(), Some((*key, event)));
            }
        }
        assert_eq!(events.next(), None);
    }

    #[test]
    fn synthetic_profiles() {
        let p = profiles();
        assert_eq!(p[0].name, "Zoom R8");
        check(
            &p[1],
            8,
            include_str!("../fixtures/zoom-r16-r24.hex"),
            Some(8),
            &["REW", "FF", "STOP", "PLAY", "REC"],
        );
        check(
            &p[2],
            8,
            include_str!("../fixtures/korg-nanokontrol2.hex"),
            None,
            &["REW", "FF", "STOP", "PLAY"],
        );
        check(
            &p[3],
            8,
            include_str!("../fixtures/akai-midimix.hex"),
            Some(8),
            &[],
        );
    }

    #[test]
    fn experimental_profiles() {
        let p = profiles();
        let transport = &["REW", "FF", "STOP", "PLAY", "REC"];
        check(
            &p[4],
            8,
            include_str!("../fixtures/behringer-x-touch.hex"),
            Some(8),
            transport,
        );
        check(
            &p[5],
            8,
            include_str!("../fixtures/behringer-x-touch-mini.hex"),
            Some(8),
            &[],
        );
        check(
            &p[6],
            8,
            include_str!("../fixtures/behringer-bcf2000.hex"),
            None,
            transport,
        );
        check(
            &p[7],
            8,
            include_str!("../fixtures/novation-launch-control-xl.hex"),
            None,
            &[],
        );
        check(
            &p[8],
            1,
            include_str!("../fixtures/presonus-faderport-v2.hex"),
            None,
            transport,
        );
        check(
            &p[9],
            8,
            include_str!("../fixtures/mackie-control-universal.hex"),
            Some(8),
            transport,
        );
    }
}

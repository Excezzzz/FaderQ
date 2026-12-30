use crate::midi::{Key, Profile};

pub const TRANSPORT: [&str; 5] = ["REW", "FF", "STOP", "PLAY", "REC"];
pub const FUNCTIONS: [&str; 5] = ["F1", "F2", "F3", "F4", "F5"];

pub fn profile() -> Profile {
    let mut controls: Vec<_> = (0..8)
        .map(|i| (Key::Bend(i), format!("CH {}", i + 1)))
        .collect();
    controls.push((Key::Bend(8), "Master".into()));
    Profile {
        name: "Zoom R8",
        extra: crate::devices::Layout {
            master: Some(8),
            ..Default::default()
        },
        #[cfg(not(windows))]
        port: "ZOOM R8 MIDI 1",
        #[cfg(windows)]
        port: "ZOOM R8",
        controls,
        panel: Some(Panel {
            wheel: Key::Cc(0, 60),
            status: (0..8).map(|i| [i, i + 8, i + 16]).collect(),
            rows: [(54, &FUNCTIONS), (91, &TRANSPORT)],
            arrows: 96,
            screen: [46, 47],
        }),
    }
}
pub struct Panel {
    pub wheel: Key,
    pub status: Vec<[u8; 3]>,
    pub rows: [(u8, &'static [&'static str; 5]); 2],
    #[cfg_attr(windows, allow(dead_code))]
    pub arrows: u8,
    #[cfg_attr(windows, allow(dead_code))]
    pub screen: [u8; 2],
}

impl Panel {
    pub fn step(&self, key: Key, event: crate::midi::Event) -> Option<i8> {
        if key != self.wheel {
            return None;
        }
        match event {
            crate::midi::Event::Absolute(1, _) => Some(1),
            crate::midi::Event::Absolute(65, _) => Some(-1),
            _ => None,
        }
    }
}

#[test]
fn recorded_buttons_and_wheel() {
    use crate::Monitor;
    let profile = profile();
    let mut monitor = Monitor::new(&profile);
    let mut counts = [0; 5];
    for line in include_str!("../fixtures/zoom-r8-controls.aseqdump")
        .lines()
        .skip(2)
    {
        let fields: Vec<_> = line.split_whitespace().collect();
        let byte = |i: usize| fields[i].trim_end_matches(',').parse::<u8>().unwrap();
        let channel = byte(4);
        match (fields[2], fields[3]) {
            ("Note", "on") => {
                counts[0] += 1;
                monitor.receive(&profile, &[0x90 | channel, byte(6), byte(8)]);
                assert!(monitor.held.contains(&(channel, byte(6))));
            }
            ("Note", "off") => {
                counts[1] += 1;
                assert!(monitor.held.contains(&(channel, byte(6))));
                monitor.receive(&profile, &[0x80 | channel, byte(6), 0]);
                assert!(!monitor.held.contains(&(channel, byte(6))));
            }
            ("Control", "change") => {
                let v = byte(8);
                counts[match v {
                    1 => 2,
                    65 => 3,
                    0 => 4,
                    _ => panic!("{line}"),
                }] += 1;
                monitor.receive(&profile, &[0xb0 | channel, byte(6), v]);
            }
            ("Pitch", "bend") => continue,
            _ => panic!("{line}"),
        }
    }
    assert_eq!(counts, [33, 33, 41, 32, 1]);
    assert!(monitor.held.is_empty());
    assert_eq!(monitor.wheel, Some(9));
}
#[cfg(target_os = "linux")]
pub const FREQ: [f32; 8] = [32., 64., 125., 250., 500., 1000., 4000., 12000.];

#[cfg(target_os = "linux")]
pub const PRESETS: [(&str, &[f32], f32); 5] = [
    ("Reset", &[], 78.),
    ("Deep bass", &[4., 5., 3., 1., 0., 0., 0., 0.], 126.),
    ("Vocals", &[-6., -4., -2., -1., 1., 2., 3., 0.], 77.),
    ("Clarity", &[0., 0., -1., -1., 0., 1., 2., 3.], 84.),
    ("Soft", &[1., 2., 2., 1., 0., -1., -2., -3.], 90.),
];
#[cfg(target_os = "linux")]
pub const MIC_FREQ: [f32; 8] = [80., 150., 300., 600., 1200., 2500., 5000., 10000.];
#[cfg(target_os = "linux")]
pub const MIC_PRESETS: [(&str, &[f32], f32); 4] = [
    ("Reset", &[], 76.),
    ("Speech", &[-8., -3., -2., 0., 1., 3., 1., 0.], 72.),
    ("Warmth", &[-5., 2., 1., 0., 0., 1., -1., -2.], 76.),
    ("De-ess", &[-5., -1., 0., 0., 1., 1., -4., -2.], 94.),
];

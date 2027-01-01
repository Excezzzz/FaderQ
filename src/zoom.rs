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

#[cfg(target_os = "linux")]
mod feedback {
    use midir::{MidiOutput, MidiOutputConnection};
    use std::time::{Duration, Instant};

    fn pad(note: u8) -> Option<usize> {
        match note {
            36..=43 => Some(usize::from(note - 36)),
            45..=100 => Some(usize::from(note - 37)),
            _ => None,
        }
    }

    pub fn mute_target(channel: u8, note: u8, master: usize) -> Option<usize> {
        match (channel, note) {
            (9, _) => pad(note).filter(|&i| i < master),
            (15, 60) => Some(master),
            _ => None,
        }
    }

    fn message(i: usize, muted: bool) -> [u8; 3] {
        let v = if muted { 127 } else { 0 };
        if i == 8 {
            [0xbf, 80, v]
        } else {
            [0x90, 16 + i as u8, v]
        }
    }

    fn led_packet(mix: &crate::mixer::Mixer, i: usize) -> [u8; 3] {
        let master = mix.channel_count();
        if i == 8 {
            message(i, mix.strips[master].muted)
        } else if i >= master
            || (mix.strips[i].ids.is_empty() && !mix.is_auto(i) && !mix.strips[i].muted)
            || mix.strips[i].key.is_empty()
        {
            [0x80, 16 + i as u8, 64]
        } else {
            message(i, mix.strips[i].muted)
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Protocol {
        R8,
        Mackie,
        Korg,
        Akai,
        Mini,
        Novation,
        Fp2,
    }

    impl Protocol {
        fn for_port(port: &str) -> Option<Self> {
            Some(match port {
                "ZOOM R8 MIDI 1" => Self::R8,
                "ZOOM R16_R24" | "X-TOUCH" | "BCF2000" | "Mackie Control Universal" => Self::Mackie,
                "nanoKONTROL2" => Self::Korg,
                "MIDI Mix" => Self::Akai,
                "X-TOUCH MINI" => Self::Mini,
                "Launch Control XL" => Self::Novation,
                "PreSonus FP2" => Self::Fp2,
                _ => return None,
            })
        }

        fn mute(self, i: u8, on: bool) -> [u8; 3] {
            let value = if on { 127 } else { 0 };
            match self {
                Self::R8 | Self::Mackie | Self::Fp2 => [0x90, 16 + i, value],
                Self::Korg => [0xb0, 48 + i, value],
                Self::Akai => [0x90, 1 + 3 * i, value],
                // Global channel 1, upper row. Velocity 2 means flash.
                Self::Mini => [0x90, i, u8::from(on)],
                Self::Novation => [0x98, 73 + i + 12 * (i / 4), if on { 15 } else { 12 }],
            }
        }
    }

    fn display_name(text: &str) -> [u8; 10] {
        let mut bytes = [0; 10];
        for (dst, c) in bytes.iter_mut().zip(text.chars()) {
            *dst = if c.is_ascii_graphic() || c == ' ' {
                c as u8
            } else {
                b'?'
            };
        }
        bytes
    }

    #[derive(Default)]
    struct Surface {
        leds: [Option<[u8; 3]>; 9],
        names: [Option<[u8; 10]>; 9],
        pads: [Option<bool>; 8],
        focus: Option<u8>,
        bank: Option<usize>,
    }
    impl Surface {
        fn update(
            &mut self,
            protocol: Protocol,
            mix: &crate::mixer::Mixer,
            bank: usize,
            focus: u8,
            mut send: impl FnMut([u8; 3]) -> Result<(), ()>,
        ) -> Result<(), ()> {
            let custom = protocol == Protocol::R8;
            if custom && self.bank != Some(bank) {
                send([0xbf, 81, bank as u8])?;
                self.bank = Some(bank);
                self.pads.fill(None);
                self.names.fill(None);
            }
            let count = match protocol {
                Protocol::R8 => 9,
                Protocol::Fp2 => 1,
                _ => 8,
            };
            let mut addressed = false;
            for i in 0..count {
                let channel = |idx: usize| {
                    mix.strips
                        .get(idx)
                        .filter(|c| idx < mix.channel_count() && !c.key.is_empty())
                };
                let packet = if custom {
                    led_packet(mix, i)
                } else {
                    protocol.mute(i as u8, channel(i).is_some_and(|c| c.muted))
                };
                if self.leds[i] != Some(packet) {
                    send(packet)?;
                    self.leds[i] = Some(packet);
                }
                if !custom {
                    continue;
                }
                let ch = channel(bank * 8 + i);
                if i < 8 {
                    let on = ch.is_some_and(|c| c.muted);
                    if self.pads[i] != Some(on) {
                        send([0xbf, 83 + i as u8, if on { 127 } else { 0 }])?;
                        self.pads[i] = Some(on);
                    }
                }
                let text = if i == 8 {
                    "Master"
                } else {
                    ch.map_or("", |c| c.display_label())
                };
                let bytes = display_name(text);
                if self.names[i] != Some(bytes) {
                    send([0xbf, 82, i as u8])?;
                    for (pos, b) in bytes.into_iter().enumerate() {
                        send([0xbf, 91 + pos as u8, b])?;
                        if b == 0 {
                            break;
                        }
                    }
                    self.names[i] = Some(bytes);
                    addressed = true;
                }
            }
            if custom && (addressed || self.focus != Some(focus)) {
                send([0xbf, 82, focus])?;
                self.focus = Some(focus);
            }
            Ok(())
        }
    }

    pub struct Feedback {
        protocol: Protocol,
        output: Option<MidiOutputConnection>,
        retry: Option<Instant>,
        sent: Surface,
        focus: u8,
        bank: usize,
        pan: Option<String>,
    }
    impl Feedback {
        pub fn enabled(port: &str) -> Option<Self> {
            let protocol = Protocol::for_port(port)?;
            if protocol == Protocol::R8
                && !crate::runtime::root()
                    .ok()?
                    .join("FaderQ/r8-custom")
                    .is_file()
            {
                return None;
            }
            Some(Self {
                protocol,
                output: None,
                retry: None,
                sent: Surface::default(),
                focus: 0,
                bank: 0,
                pan: None,
            })
        }
        pub fn custom(&self) -> bool {
            self.protocol == Protocol::R8
        }
        pub fn observe(&mut self, data: &[u8]) {
            if !self.custom() {
                return;
            }
            match data {
                [status @ 0xe0..=0xe8, _, _] => self.focus = *status - 0xe0,
                [0x99, note, 1..=127] if pad(*note).is_some() => {
                    let n = pad(*note).unwrap();
                    if self.bank != n / 8 {
                        self.bank = n / 8;
                    }
                    self.focus = (n % 8) as u8;
                }
                [0x9f, 60, 1..=127] => self.focus = 8,
                _ => {}
            }
        }
        fn connect(name: &str) -> Option<MidiOutputConnection> {
            let output = MidiOutput::new("FaderQ feedback").ok()?;
            let mut ports = output
                .ports()
                .into_iter()
                .filter(|p| output.port_name(p).is_ok_and(|n| n == name));
            let port = ports.next()?;
            if ports.next().is_some() {
                return None;
            }
            output.connect(&port, "FaderQ feedback").ok()
        }
        pub fn sync(&mut self, name: &str, mix: &crate::mixer::Mixer) {
            if self.output.is_none() {
                if self.retry.is_some_and(|t| Instant::now() < t) {
                    return;
                }
                self.retry = Some(Instant::now() + Duration::from_secs(2));
                self.output = Self::connect(name);
                self.sent = Surface::default();
            }
            let Some(out) = &mut self.output else { return };
            if self.pan != mix.pan_target {
                self.pan.clone_from(&mix.pan_target);
                self.focus = self
                    .pan
                    .as_ref()
                    .and_then(|key| mix.strips.iter().take(8).position(|c| &c.key == key))
                    .unwrap_or(8) as u8;
            }
            if self
                .sent
                .update(self.protocol, mix, self.bank, self.focus, |p| {
                    out.send(&p).map_err(|_| ())
                })
                .is_err()
            {
                self.output = None;
            }
        }
    }
}
#[cfg(target_os = "linux")]
pub use feedback::{Feedback, mute_target};

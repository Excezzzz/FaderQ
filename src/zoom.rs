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

    pub fn pad(note: u8) -> Option<usize> {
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

    fn page_led(mix: &crate::mixer::Mixer, i: usize, offset: usize) -> [u8; 3] {
        let idx = offset + i;
        let master = mix.channel_count();
        if i == 8 {
            message(i, mix.strips[master].muted)
        } else if idx >= master
            || (mix.strips[idx].ids.is_empty() && !mix.is_auto(idx) && !mix.strips[idx].muted)
            || mix.strips[idx].key.is_empty()
        {
            [0x80, 16 + i as u8, 64]
        } else {
            message(i, mix.strips[idx].muted)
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
        sound_keys: [bool; crate::soundpad::SLOTS],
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
            bank: Option<usize>,
            focus: u8,
            bindings: Option<(&crate::soundpad::Board, &crate::transport::Bindings, usize)>,
            mut send: impl FnMut([u8; 3]) -> Result<(), ()>,
        ) -> Result<(), ()> {
            let custom = protocol == Protocol::R8;
            let offset = bindings.map_or(0, |(_, _, o)| o);
            // The R8 restores its bank from SD. Never override it on connection.
            if custom && self.bank != bank {
                self.bank = bank;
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
                let sound = bindings
                    .filter(|_| self.sound_keys[i])
                    .map(|(board, _, _)| {
                        let slot = board.page() * crate::soundpad::SLOTS + i;
                        if board.assigned(slot) {
                            (board.name(slot), board.active(slot))
                        } else {
                            ("", false)
                        }
                    });
                let packet = if custom {
                    page_led(mix, i, offset)
                } else {
                    protocol.mute(
                        i as u8,
                        sound.map_or_else(
                            || channel(i + offset).is_some_and(|c| c.muted),
                            |(_, on)| on,
                        ),
                    )
                };
                if self.leds[i] != Some(packet) {
                    send(packet)?;
                    self.leds[i] = Some(packet);
                }
                if !custom {
                    continue;
                }
                let Some(bank) = bank else { continue };
                let index = bank * 8 + i;
                let strip =
                    |idx| channel(idx).map_or(("", false), |c| (c.display_label(), c.muted));
                let (text, on) = if i == 8 {
                    ("Master", false)
                } else if let Some(value) = sound {
                    value
                } else if let Some((board, bindings, _)) = bindings {
                    use crate::pads::Action;
                    let action = if bindings.banks.pads == crate::banks::Layout::Custom {
                        bindings.pads.r8(index)
                    } else {
                        None
                    };
                    if action.is_none()
                        && bindings.banks.pads == crate::banks::Layout::Custom
                        && let Some(value) = board.feedback(index)
                    {
                        value
                    } else {
                        match action.unwrap_or_else(|| bindings.banks.pad(i, board.page())) {
                            Action::Mute(target) => strip(target),
                            Action::Master => ("Master", mix.strips[mix.channel_count()].muted),
                            Action::Soundpad(target) if board.assigned(target) => {
                                (board.name(target), board.active(target))
                            }
                            Action::Soundpad(_) => ("", false),
                            media => (media.media(), false),
                        }
                    }
                } else {
                    strip(index)
                };
                if i < 8 && self.pads[i] != Some(on) {
                    send([0xbf, 83 + i as u8, if on { 127 } else { 0 }])?;
                    self.pads[i] = Some(on);
                }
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
        bank: Option<usize>,
        linked_page: Option<usize>,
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
                bank: None,
                linked_page: None,
                pan: None,
            })
        }
        pub fn connected(&self) -> bool {
            self.output.is_some()
        }
        pub fn custom(&self) -> bool {
            self.protocol == Protocol::R8
        }
        pub fn bank(&self) -> Option<usize> {
            self.bank
        }

        pub fn page_report(&mut self, data: &[u8]) -> Option<usize> {
            if self.custom()
                && let [0xbf, 81, page @ 0..=7] = data
            {
                let page = usize::from(*page);
                self.linked_page = Some(page);
                self.bank = Some(page);
                self.sent.pads.fill(None);
                self.sent.leds.fill(None);
                self.sent.names.fill(None);
                return Some(page);
            }
            None
        }
        pub fn observe(&mut self, data: &[u8]) {
            if !self.custom() {
                return;
            }
            match data {
                [status @ 0xe0..=0xe8, _, _] => self.focus = *status - 0xe0,
                [0x99, note, 1..=127] if pad(*note).is_some() => {
                    let n = pad(*note).unwrap();
                    self.bank = Some(n / 8);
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
        pub fn sync(
            &mut self,
            name: &str,
            mix: &crate::mixer::Mixer,
            board: &crate::soundpad::Board,
            bindings: &crate::transport::Bindings,
            (offset, controller_page): (usize, usize),
            sound_keys: [bool; crate::soundpad::SLOTS],
        ) {
            if self.output.is_none() {
                if self.retry.is_some_and(|t| Instant::now() < t) {
                    return;
                }
                self.retry = Some(Instant::now() + Duration::from_secs(2));
                self.output = Self::connect(name);
                self.sent = Surface::default();
                if self.custom()
                    && let Some(out) = &mut self.output
                {
                    self.linked_page = None;
                    if out.send(&[0xbf, 81, 127]).is_err() {
                        self.output = None;
                        return;
                    }
                }
            }
            let Some(out) = &mut self.output else { return };
            let page = if sound_keys.contains(&true)
                || bindings.banks.pads == crate::banks::Layout::Sounds
            {
                board.page()
            } else if bindings.banks.pads == crate::banks::Layout::Custom {
                self.bank.unwrap_or(offset / 8)
            } else {
                controller_page
            };
            if self.linked_page.is_some_and(|old| old != page) {
                if out.send(&[0xbf, 81, page as u8]).is_err() {
                    self.output = None;
                    return;
                }
                self.linked_page = Some(page);
                self.bank = Some(page);
            }
            if self.pan != mix.pan_target {
                self.pan.clone_from(&mix.pan_target);
                self.focus = self
                    .pan
                    .as_ref()
                    .and_then(|key| {
                        mix.strips
                            .iter()
                            .skip(offset)
                            .take(8)
                            .position(|c| &c.key == key)
                    })
                    .unwrap_or(8) as u8;
            }
            self.sent.sound_keys = sound_keys;
            if self
                .sent
                .update(
                    self.protocol,
                    mix,
                    self.bank.or_else(|| {
                        (bindings.banks.pads != crate::banks::Layout::Custom).then_some(0)
                    }),
                    self.focus,
                    Some((board, bindings, offset)),
                    |p| out.send(&p).map_err(|_| ()),
                )
                .is_err()
            {
                self.output = None;
                self.bank = None;
            }
        }
    }
}
#[cfg(target_os = "linux")]
pub use feedback::{Feedback, mute_target, pad};

#[cfg(target_os = "linux")]
pub const REPEAT: Key = Key::Note(9, 44);
#[cfg(target_os = "linux")]
pub const MASTER: Key = Key::Note(15, 60);
#[cfg(target_os = "linux")]
pub fn pad_key(i: usize) -> Key {
    Key::Note(9, i as u8 + if i < 8 { 36 } else { 37 })
}

#[cfg(target_os = "linux")]
pub fn soundpad_buttons(bank: usize) -> impl Iterator<Item = (usize, Key)> {
    (0..8)
        .map(move |i| (i, pad_key(bank * 8 + i)))
        .chain([(8, REPEAT)])
}

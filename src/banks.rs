use crate::{App, i18n::t, midi::Key, pads::Action, zoom};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub enum Layout {
    #[default]
    Custom,
    Normal,
    Sounds,
    Pages,
}

#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Banks {
    pub pads: Layout,
    pub functions: Layout,
    pub navigation: Layout,
    pub tracks: Layout,
    pub transport: Layout,
    pub faders: usize,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Group {
    Pads,
    Functions,
    Navigation,
    Tracks,
    Transport,
}
impl Group {
    pub fn from_key(key: Key, profile: &crate::midi::Profile, custom: bool) -> Option<Self> {
        if custom && matches!(key,Key::Note(9,n) if n==44 || zoom::pad(n).is_some()) {
            return Some(Self::Pads);
        }
        if let Some(panel) = &profile.panel
            && let Key::Note(0, n) = key
        {
            if panel.status.iter().any(|r| r.contains(&n)) {
                return Some(Self::Tracks);
            }
            if (panel.arrows..panel.arrows + 4).contains(&n) {
                return Some(Self::Navigation);
            }
            for (i, (start, names)) in panel.rows.iter().enumerate() {
                if n.checked_sub(*start)
                    .is_some_and(|j| usize::from(j) < names.len())
                {
                    return Some(if i == 0 {
                        Self::Functions
                    } else {
                        Self::Transport
                    });
                }
            }
        }
        None
    }
    pub fn normal(self) -> &'static str {
        match self {
            Self::Pads | Self::Tracks => t("Mute", "Мьют"),
            Self::Functions => t("Views", "Экраны"),
            Self::Navigation => t("Pan", "Панорама"),
            Self::Transport => t("Player", "Плеер"),
        }
    }
    pub fn layout(self, b: &mut Banks) -> &mut Layout {
        match self {
            Self::Pads => &mut b.pads,
            Self::Functions => &mut b.functions,
            Self::Navigation => &mut b.navigation,
            Self::Tracks => &mut b.tracks,
            Self::Transport => &mut b.transport,
        }
    }
}
impl Banks {
    pub fn factory() -> Self {
        Self {
            pads: Layout::Normal,
            functions: Layout::Normal,
            tracks: Layout::Normal,
            navigation: Layout::Normal,
            transport: Layout::Normal,
            faders: 0,
        }
    }

    pub fn pad(self, i: usize, sound: usize) -> Action {
        if self.pads == Layout::Sounds {
            Action::Soundpad(sound * crate::soundpad::SLOTS + i)
        } else if i == 8 {
            Action::Master
        } else {
            Action::Mute(self.faders.min(7) * 8 + i)
        }
    }
    pub fn preset(
        self,
        key: Key,
        profile: &crate::midi::Profile,
        custom: bool,
        sound: usize,
    ) -> Option<Action> {
        let group = Group::from_key(key, profile, custom)?;
        let panel = profile.panel.as_ref()?;
        let Key::Note(_, n) = key else { return None };
        let pages = [
            Action::PrevFaders,
            Action::NextFaders,
            Action::PrevSounds,
            Action::NextSounds,
            Action::TogglePads,
        ];
        match group {
            Group::Pads => Some(self.pad(zoom::pad(n).map_or(8, |i| i % 8), sound)),
            Group::Functions if self.functions == Layout::Pages => {
                pages.get((n - panel.rows[0].0) as usize).copied()
            }
            Group::Navigation if self.navigation == Layout::Pages => {
                pages.get((n - panel.arrows) as usize).copied()
            }
            Group::Tracks if self.tracks == Layout::Sounds => panel
                .status
                .iter()
                .position(|row| row.contains(&n))
                .map(|i| Action::Soundpad(sound * crate::soundpad::SLOTS + i)),
            Group::Transport if self.transport == Layout::Pages => {
                pages.get((n - panel.rows[1].0) as usize).copied()
            }
            _ => None,
        }
    }
}
pub fn width(profile: &crate::midi::Profile) -> usize {
    profile
        .controls
        .len()
        .saturating_sub(usize::from(profile.extra.master.is_some()))
        .max(1)
}
impl App {
    pub fn bank_width(&self) -> usize {
        width(&self.profile)
    }
    pub fn active_eq(&self) -> Option<&crate::eq::Eq> {
        if self.session.unfocused || self.session.settings_open {
            return None;
        }
        match self.mode {
            crate::Mode::Eq => Some(&self.eq),
            crate::Mode::Mic => Some(&self.mic),
            _ => None,
        }
    }
    pub fn current_bank(&self) -> usize {
        self.active_eq().map_or_else(
            || self.fader_page(),
            |e| e.page.min(e.last_page(self.bank_width())),
        )
    }
    pub fn select_bank(&mut self, page: usize) {
        if self.active_eq().is_none() {
            self.set_fader_page(page);
            return;
        }
        let width = self.bank_width();
        let eq = if self.mode == crate::Mode::Mic {
            &mut self.mic
        } else {
            &mut self.eq
        };
        let old = eq.page;
        eq.set_page(page, width);
        if eq.page != old
            && let crate::Source::Device(Some(l)) = &mut self.source
        {
            l.aux.rearm();
        }
    }
    pub fn last_fader_page(&self) -> usize {
        self.mix.channel_count().saturating_sub(1) / self.bank_width()
    }
    pub fn fader_page(&self) -> usize {
        self.session
            .prefs
            .bindings
            .banks
            .faders
            .min(self.last_fader_page())
    }
    pub fn set_fader_page(&mut self, page: usize) {
        let page = page.min(self.last_fader_page());
        if self.session.prefs.bindings.banks.faders != page {
            self.session.prefs.bindings.banks.faders = page;
            self.mix.rearm();
            if let crate::Source::Device(Some(l)) = &mut self.source {
                l.aux.rearm();
            }
        }
    }
    pub fn controller_page(&mut self, page: usize) {
        if self.soundpad_active() || self.session.prefs.bindings.banks.pads == Layout::Sounds {
            self.session.soundpad.set_page(page);
        } else if let Some(eq) = self.active_eq() {
            if page <= eq.last_page(self.bank_width()) {
                self.select_bank(page);
            }
        } else if page <= self.last_fader_page() {
            self.set_fader_page(page);
        } else {
            // A controller may restore a bank from SD that has no mixer strips.
            self.set_fader_page(self.fader_page());
        }
    }
    pub fn button_action(&mut self, action: Action) {
        let page = self.current_bank();
        let sounds = self.session.soundpad.page();
        match action {
            Action::Mute(i) => {
                if i < self.mix.channel_count() {
                    self.mix.mute(i)
                }
            }
            Action::Master => self.mix.mute(self.mix.channel_count()),
            Action::Soundpad(i) => {
                if i < crate::soundpad::TOTAL && self.session.soundpad.assigned(i) {
                    self.session.soundpad.fire(i)
                }
            }
            Action::PrevFaders => self.select_bank(page.saturating_sub(1)),
            Action::NextFaders => self.select_bank(page + 1),
            Action::PrevSounds => self.session.soundpad.set_page(sounds.saturating_sub(1)),
            Action::NextSounds => self
                .session
                .soundpad
                .set_page((sounds + 1).min(crate::soundpad::TOTAL / crate::soundpad::SLOTS - 1)),
            Action::TogglePads => {
                let layout = &mut self.session.prefs.bindings.banks.pads;
                *layout = if *layout == Layout::Sounds {
                    Layout::Normal
                } else {
                    Layout::Sounds
                };
            }
            media => self
                .transport
                .media(&self.session.prefs.bindings, media.media()),
        }
    }
}

#[derive(Default)]
pub struct SoundpadHolds {
    // Remember the owner of the initial press until the physical release.
    down: Vec<(Key, bool)>,
}

impl SoundpadHolds {
    pub fn consume(&mut self, key: Key, event: crate::Event, capture: bool) -> bool {
        let pressed = matches!(event, crate::Event::Press | crate::Event::Absolute(1.., _));
        if let Some(i) = self.down.iter().position(|(k, _)| *k == key) {
            if pressed {
                return self.down[i].1 || capture;
            }
            return self.down.swap_remove(i).1;
        }
        if pressed {
            self.down.push((key, capture));
        }
        !pressed && capture
    }
}

impl App {
    pub fn soundpad_available(&self, port: &str, custom: bool, key: Key) -> bool {
        let bindings = &self.session.prefs.bindings;
        let mut banks = bindings.banks;
        if Group::from_key(key, &self.profile, custom)
            .is_some_and(|group| *group.layout(&mut banks) != Layout::Custom)
        {
            return true;
        }
        // Probe a temporary editor so the live editor's learn and held state stay intact.
        !self.transport.midi.has_mapping(port, key)
            && !self.session.soundpad.buttons(port).any(|(k, _)| k == key)
            && matches!(
                crate::pads::Editor::default().route(
                    &bindings.pads,
                    port,
                    custom,
                    key,
                    crate::Event::Release
                ),
                crate::pads::Route::Default
            )
    }

    pub fn soundpad_keys(&self) -> [Vec<Key>; crate::soundpad::SLOTS] {
        let mut keys = std::array::from_fn(|_| Vec::new());
        if let crate::Source::Device(Some(live)) = &self.source {
            let custom = live.feedback.as_ref().is_some_and(zoom::Feedback::custom);
            let bank = live
                .feedback
                .as_ref()
                .and_then(zoom::Feedback::bank)
                .unwrap_or(0);
            for (slot, key) in self.profile.soundpad_buttons(custom, bank) {
                if self.soundpad_available(&live.name, custom, key) {
                    keys[slot].push(key);
                }
            }
        }
        keys
    }
}

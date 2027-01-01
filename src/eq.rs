use crate::{Event, Profile};

pub(super) fn preset_label(name: &str) -> &str {
    use crate::i18n::t;
    match name {
        "Deep bass" => t("Deep bass", "Глубокий бас"),
        "Vocals" => t("Vocals", "Вокал"),
        "Clarity" => t("Clarity", "Чёткость"),
        "Soft" => t("Soft", "Мягкий звук"),
        "Speech" => t("Speech", "Речь"),
        "Warmth" => t("Warmth", "Тёплый звук"),
        "De-ess" => t("De-ess", "Деэссер"),
        _ => name,
    }
}

pub const MAX_BANDS: usize = 16;
pub const FADER_SLOTS: usize = crate::mixer::DEFAULT_CHANNELS;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Band {
    pub hz: f32,
    pub gain: f32,
    pub q: f32,
    pub enabled: bool,
}
impl Band {
    // Peaking biquad, evaluated at the preview sample rate (48 kHz).
    pub fn db(&self, hz: f32) -> f32 {
        if !self.enabled || self.gain == 0. {
            return 0.;
        }
        let k = std::f64::consts::TAU / 48000.;
        let w = k * hz as f64;
        let w0 = k * self.hz as f64;
        let a = 10f64.powf(self.gain as f64 / 40.);
        let x = (w.cos() - w0.cos()).powi(2);
        let y = w0.sin() * w.sin() / (2. * self.q as f64);
        (10. * ((x + (a * y).powi(2)) / (x + (y / a).powi(2))).log10()) as f32
    }
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Fx {
    pub denoise: f32,
    pub auto_level: bool,
    pub declick: f32,
    pub mic_gain: f32,
    pub highpass: f32,
    pub lowpass: f32,
    pub reverb: f32,
    pub decay: f32,
    pub predelay: f32,
    pub damping: f32,
    pub width: f32,
    pub stereo_width: f32,
    pub mono_bass: f32,
    pub exp_threshold: f32,
    pub exp_ratio: f32,
    pub exp_release: f32,
    pub threshold: f32,
    pub ratio: f32,
    pub attack: f32,
    pub release: f32,
    pub limit_release: f32,
    pub makeup: f32,
    pub ceiling: f32,
    pub limiter: bool,
    pub bypassed: [bool; 6],
}

impl Default for Fx {
    fn default() -> Self {
        Self {
            denoise: 0.,
            auto_level: false,
            declick: 0.,
            mic_gain: 100.,
            highpass: 0.,
            lowpass: 20000.,
            reverb: 0.,
            decay: 1.4,
            predelay: 18.,
            damping: 6500.,
            width: 100.,
            stereo_width: 100.,
            mono_bass: 0.,
            exp_threshold: -50.,
            exp_ratio: 1.,
            exp_release: 180.,
            threshold: -18.,
            ratio: 1.,
            attack: 10.,
            release: 120.,
            limit_release: 120.,
            makeup: 0.,
            ceiling: -1.,
            limiter: false,
            bypassed: [false; 6],
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub faders: Option<Vec<Option<usize>>>,
    pub bands: Vec<Band>,
    #[serde(default)]
    pub fx: Fx,
    pub master: f32,
    pub bypass: bool,
    pub muted: bool,
}
impl Settings {
    fn wet_db(&self, hz: f32) -> f32 {
        self.bands.iter().map(|b| b.db(hz)).sum()
    }
    pub fn headroom(&self) -> f32 {
        if self.bypass { 0. } else { self.wet_headroom() }
    }
    /// Keep compensation stable for the wet side of a bypass crossfade.
    pub(crate) fn wet_headroom(&self) -> f32 {
        (0..=384)
            .map(|i| self.wet_db(freq(i as f32 / 384.)))
            .chain(self.bands.iter().map(|b| self.wet_db(b.hz)))
            .fold(0., f32::max)
    }
}
pub fn freq(t: f32) -> f32 {
    20. * 1000f32.powf(t)
}
pub fn axis(hz: f32) -> f32 {
    (hz / 20.).log10() / 3.
}

// Kept outside Settings so recalling a preset never replaces the other processing stages.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Custom {
    #[serde(default)]
    pub faders: Option<Vec<Option<usize>>>,
    pub bands: Option<Vec<Band>>,
    pub fx: Option<Fx>,
}

pub struct Eq {
    pub page: usize,
    pub editor: bool,
    pub scroll: crate::console::StripScroll,
    pub settings: Settings,
    pub custom: Custom,
    pub selected: usize,
    pub picked: Vec<bool>,
    defaults: Vec<Band>,
}
impl Eq {
    pub fn new(frequencies: &[f32]) -> Self {
        let defaults: Vec<_> = frequencies
            .iter()
            .map(|&hz| Band {
                hz,
                q: 1.,
                gain: 0.,
                enabled: true,
            })
            .collect();
        Self {
            page: 0,
            editor: true,
            scroll: Default::default(),
            custom: Custom::default(),
            settings: Settings {
                bands: defaults.clone(),
                faders: None,
                fx: Fx::default(),
                master: 1.,
                bypass: false,
                muted: false,
            },
            selected: 0,
            picked: vec![false; defaults.len() + 1],
            defaults,
        }
    }
    pub fn flat(&self) -> Settings {
        Settings {
            bands: self.defaults.clone(),
            faders: None,
            fx: Fx::default(),
            master: 1.,
            bypass: false,
            muted: false,
        }
    }
    fn matches(&self, values: &[f32]) -> bool {
        self.settings.bands.len() == self.defaults.len()
            && self.settings.faders.is_none()
            && self
                .settings
                .bands
                .iter()
                .zip(&self.defaults)
                .enumerate()
                .all(|(i, (band, default))| {
                    *band
                        == Band {
                            gain: values.get(i).copied().unwrap_or_default(),
                            ..*default
                        }
                })
    }
    pub fn preset_index(&self, presets: &[(&str, &[f32], f32)]) -> Option<usize> {
        presets.iter().position(|(_, gains, _)| self.matches(gains))
    }
    pub fn select_preset(&mut self, presets: &[(&str, &[f32], f32)], index: Option<usize>) {
        let current = self.preset_index(presets);
        if let Some(i) = index {
            if current.is_none() {
                self.custom.bands = Some(self.settings.bands.clone());
                self.custom.faders = self.settings.faders.clone();
            }
            self.preset(presets[i].1);
        } else if current.is_some()
            && let Some(bands) = &self.custom.bands
        {
            self.settings.bands.clone_from(bands);
            self.settings.faders = self.custom.faders.clone();
            self.sync_bands();
        }
    }
    pub fn sync_bands(&mut self) {
        let n = self.settings.bands.len();
        let master = self.picked.last().copied().unwrap_or(false);
        self.picked = vec![false; n + 1];
        self.picked[n] = master;
        self.selected = self.selected.min(n.saturating_sub(1));
        if n == 0 {
            self.editor = false;
        }
        if let Some(map) = &mut self.settings.faders {
            map.resize(n, None);
            let mut used = [false; FADER_SLOTS];
            for v in map {
                if let Some(slot) = *v {
                    if slot >= used.len() || used[slot] {
                        *v = None;
                    } else {
                        used[slot] = true;
                    }
                }
            }
        }
    }
    // Keep hardware positions stable even when the frequency-sorted graph changes.
    // Unmapped bands follow the fixed bank. Master is drawn separately.
    pub fn strip_order(&self) -> Vec<Option<usize>> {
        let mut order = vec![None; FADER_SLOTS];
        for i in 0..self.settings.bands.len() {
            if let Some(slot) = self.fader(i) {
                order[slot] = Some(i);
            } else {
                order.push(Some(i));
            }
        }
        order
    }
    pub fn strip_index(&self, i: usize) -> usize {
        self.fader(i)
            .unwrap_or_else(|| FADER_SLOTS + (0..i).filter(|&j| self.fader(j).is_none()).count())
    }
    pub fn reveal_selected(&mut self) {
        self.scroll.reveal(self.strip_index(self.selected));
    }
    pub fn fader(&self, i: usize) -> Option<usize> {
        if i >= self.settings.bands.len() {
            return None;
        }
        match &self.settings.faders {
            None => (i < FADER_SLOTS).then_some(i),
            Some(map) => map.get(i).copied().flatten(),
        }
    }
    fn map(&self) -> Vec<Option<usize>> {
        (0..self.settings.bands.len())
            .map(|i| self.fader(i))
            .collect()
    }
    pub fn bind(&mut self, i: usize, fader: Option<usize>) {
        if i >= self.settings.bands.len() || fader.is_some_and(|f| f >= FADER_SLOTS) {
            return;
        }
        let mut map = self.map();
        if fader.is_some()
            && let Some(other) = map.iter().position(|v| *v == fader)
        {
            map[other] = map[i];
        }
        map[i] = fader;
        self.settings.faders = Some(map);
        self.sync_bands();
    }
    pub fn add_band(&mut self, hz: f32, gain: f32) -> bool {
        self.insert_band(hz, gain, false)
    }
    fn insert_band(&mut self, hz: f32, gain: f32, append: bool) -> bool {
        if self.settings.bands.len() >= MAX_BANDS || !hz.is_finite() || !gain.is_finite() {
            return false;
        }
        let band = Band {
            hz: hz.round().clamp(20., 20000.),
            gain: (gain * 10.).round().clamp(-120., 120.) / 10.,
            q: 1.,
            enabled: true,
        };
        // A drag may have crossed existing bands. Reorder only on graph insertion,
        // keeping each hardware assignment attached to its original filter.
        let mut rows: Vec<_> = self
            .settings
            .bands
            .iter()
            .copied()
            .enumerate()
            .map(|(i, band)| (band, self.fader(i)))
            .collect();
        let index = if append {
            rows.len()
        } else {
            rows.sort_by(|a, b| a.0.hz.total_cmp(&b.0.hz));
            rows.partition_point(|(other, _)| other.hz <= band.hz)
        };
        let free = (0usize..FADER_SLOTS)
            .filter(|slot| !rows.iter().any(|(_, f)| *f == Some(*slot)))
            .min_by_key(|slot| slot.abs_diff(index));
        rows.insert(index, (band, free));
        let (bands, map) = rows.into_iter().unzip();
        self.settings.bands = bands;
        self.settings.faders = Some(map);
        self.selected = index;
        self.reveal_selected();
        self.editor = true;
        self.sync_bands();
        true
    }
    pub fn append_band(&mut self) -> bool {
        let mut hz = self.settings.bands.iter().map(|b| b.hz).fold(0., f32::max);
        hz = if hz == 0. {
            1000.
        } else if hz < 19999. {
            (hz * 20000.).sqrt().ceil()
        } else {
            let mut freqs: Vec<_> = self
                .settings
                .bands
                .iter()
                .map(|b| b.hz)
                .chain([20., 20000.])
                .collect();
            freqs.sort_by(f32::total_cmp);
            let gap = freqs
                .windows(2)
                .max_by(|a, b| (a[1] / a[0]).total_cmp(&(b[1] / b[0])))
                .unwrap();
            (gap[0] * gap[1]).sqrt()
        };
        self.insert_band(hz, 0., true)
    }
    pub fn remove_band(&mut self, i: usize) -> bool {
        if i >= self.settings.bands.len() {
            return false;
        }
        let mut map = self.map();
        map.remove(i);
        self.settings.faders = Some(map);
        self.settings.bands.remove(i);
        if self.selected > i {
            self.selected -= 1;
        }
        self.sync_bands();
        true
    }
    pub fn reset_channel(&mut self, i: usize) {
        let default = self
            .fader(i)
            .and_then(|slot| self.defaults.get(slot))
            .copied();
        if let Some(band) = self.settings.bands.get_mut(i) {
            *band = default.unwrap_or(Band {
                hz: band.hz,
                q: 1.,
                gain: 0.,
                enabled: true,
            });
        } else if i == self.settings.bands.len() {
            self.settings.master = 1.;
        } else {
            return;
        }
        self.picked[i] = false;
    }
    pub fn strip_count(&self) -> usize {
        let mut end = 0;
        for i in 0..self.settings.bands.len() {
            end = match self.fader(i) {
                Some(slot) => end.max(slot + 1),
                None => end.max(FADER_SLOTS) + 1,
            };
        }
        end
    }
    pub fn last_page(&self, width: usize) -> usize {
        self.strip_count().saturating_sub(1) / width
    }
    pub fn set_page(&mut self, page: usize, width: usize) {
        let page = page.min(self.last_page(width));
        if self.page != page {
            self.page = page;
            self.picked[..self.settings.bands.len()].fill(false);
        }
    }
    pub fn physical_slot(&self, slot: Option<usize>, width: usize) -> Option<usize> {
        match slot {
            Some(i) if i < width => {
                self.slot(Some(self.page.min(self.last_page(width)) * width + i))
            }
            Some(_) => None,
            None => self.slot(None),
        }
    }
    pub fn slot(&self, slot: Option<usize>) -> Option<usize> {
        match slot {
            None => Some(self.settings.bands.len()),
            Some(k) if k < FADER_SLOTS => {
                (0..self.settings.bands.len()).find(|&i| self.fader(i) == Some(k))
            }
            Some(k) => (0..self.settings.bands.len())
                .filter(|&i| self.fader(i).is_none())
                .nth(k - FADER_SLOTS),
        }
    }
    pub fn preset(&mut self, values: &[f32]) {
        self.settings.bands.clone_from(&self.defaults);
        self.settings.faders = None;
        for (band, &gain) in self.settings.bands.iter_mut().zip(values) {
            band.gain = gain;
        }
        self.sync_bands();
    }
    pub fn target(&self, i: usize) -> f32 {
        self.settings
            .bands
            .get(i)
            .map_or(self.settings.master, |b| b.gain / 24. + 0.5)
    }
    pub fn set(&mut self, i: usize, t: f32) {
        let t = t.clamp(0., 1.);
        if let Some(b) = self.settings.bands.get_mut(i) {
            b.gain = ((t - 0.5) * 240.).round() / 10.;
        } else {
            self.settings.master = t;
        }
    }
    pub fn input(&mut self, i: usize, prev: Option<f32>, value: f32) {
        let target = self.target(i);
        if self.picked[i] || crossed(target, prev, value) {
            self.picked[i] = true;
            self.set(i, value);
        }
    }
}
pub fn position(event: Option<Event>) -> Option<f32> {
    if let Some(Event::Absolute(v, max)) = event {
        Some(v as f32 / max as f32)
    } else {
        None
    }
}

pub fn receive(state: &mut crate::Monitor, eq: &mut Eq, p: &Profile, bytes: &[u8]) {
    let before = state.values.clone();
    let old_wheel = state.wheel;
    state.receive(p, bytes);
    for (i, &value) in state.values.iter().enumerate() {
        if value != before[i]
            && let Some(t) = position(value)
            && let Some(index) = eq.physical_slot(
                (p.extra.master != Some(i)).then_some(i),
                crate::banks::width(p),
            )
        {
            eq.input(index, position(before[i]), t);
        }
    }
    if state.wheel != old_wheel
        && let Some(b) = eq.settings.bands.get_mut(eq.selected)
    {
        b.gain = (b.gain + 0.1 * state.last_step as f32).clamp(-12., 12.);
        eq.picked[eq.selected] = false;
    }
}

pub fn crossed(target: f32, prev: Option<f32>, value: f32) -> bool {
    (target - value).abs() <= 0.015 || prev.is_some_and(|p| (target - p) * (target - value) <= 0.)
}

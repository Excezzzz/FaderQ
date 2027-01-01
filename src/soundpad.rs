use crate::{
    clip_library::{self as lib, Clip},
    eq::Settings,
    i18n::t,
    midi::{Event, Key},
    output::Output,
    pad_monitor::Monitor,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
#[path = "pad_editor.rs"]
mod editor;
#[path = "pad_starters.rs"]
mod starters;
#[path = "pad_ui.rs"]
mod ui;
pub use ui::show;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Effect {
    Hall,
    Room,
    Radio,
    BassCut,
    Compressor,
    Gate,
    Cavern,
    Megaphone,
    Hype,
    Underwater,
}
impl Effect {
    const ALL: [Self; 10] = [
        Self::Cavern,
        Self::Megaphone,
        Self::Hype,
        Self::Underwater,
        Self::Hall,
        Self::Room,
        Self::Radio,
        Self::BassCut,
        Self::Compressor,
        Self::Gate,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Cavern => t("Infinite hall", "Гулкий зал"),
            Self::Megaphone => t("Megaphone", "Мегафон"),
            Self::Hype => t("Hype · gain", "Хайп · усиление"),
            Self::Underwater => t("Underwater", "Под водой"),
            Self::Hall => t("Reverb · Hall", "Реверберация · зал"),
            Self::Room => t("Reverb · Room", "Реверберация · комната"),
            Self::Radio => t("Radio", "Радио"),
            Self::BassCut => t("Low cut", "Срез низких"),
            Self::Compressor => t("Compressor", "Компрессор"),
            Self::Gate => t("Expander", "Экспандер"),
        }
    }
    fn stage(self) -> usize {
        match self {
            Self::Hall | Self::Room | Self::Cavern => 3,
            Self::Radio | Self::BassCut | Self::Megaphone | Self::Underwater => 0,
            Self::Compressor | Self::Hype => 2,
            Self::Gate => 1,
        }
    }
    fn defaults(self, d: f32) -> [f32; 3] {
        match self {
            Self::Cavern => [45. + d * 0.55, 5.8, 80.],
            Self::Megaphone => [620., 2400., 0.],
            Self::Underwater => [1100., 0., 0.],
            Self::Hype => [6. + d * 0.06, 5., -18.],
            Self::Hall => [d, 3.4, 32.],
            Self::Room => [d, 0.65, 7.],
            Self::Radio => [100. + 4. * d, 6200. - 35. * d, 0.],
            Self::BassCut => [45. + 2. * d, 0., 0.],
            Self::Compressor => [-20., 1. + d * 0.08, 140.],
            Self::Gate => [-52. + d * 0.18, 1. + d * 0.06, 160.],
        }
    }
    fn apply(self, f: &mut crate::eq::Fx, [a, b, c]: [f32; 3]) {
        f.bypassed[self.stage()] = false;
        match self {
            Self::Hall | Self::Room | Self::Cavern => {
                f.reverb = a;
                f.decay = b;
                f.predelay = c;
            }
            Self::Underwater => f.lowpass = a,
            Self::Hype => {
                f.makeup = a;
                f.ratio = b;
                f.threshold = c;
                f.attack = 3.;
                f.release = 110.;
                f.limiter = true;
                f.bypassed[5] = false;
            }
            Self::Radio | Self::Megaphone => {
                f.highpass = a;
                f.lowpass = b;
            }
            Self::BassCut => f.highpass = a,
            Self::Compressor => {
                f.threshold = a;
                f.ratio = b;
                f.attack = 6.;
                f.release = c;
            }
            Self::Gate => {
                f.exp_threshold = a;
                f.exp_ratio = b;
                f.exp_release = c;
            }
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
enum Action {
    Clip(i64),
    Fx(Effect),
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Pad {
    action: Option<Action>,
    binding: Option<(String, Key)>,
    levels: [f32; 3],
    depth: f32,
    #[serde(default)]
    params: Option<[f32; 3]>,
    repeat: bool,
}
impl Default for Pad {
    fn default() -> Self {
        Self {
            action: None,
            binding: None,
            levels: [0., -18., -9.],
            depth: 32.,
            params: None,
            repeat: false,
        }
    }
}
#[derive(Default)]
struct Voice {
    pos: usize,

    gains: [f32; 2],
    stopping: bool,
}
#[derive(Clone)]
struct Sample {
    pcm: Arc<[f32]>,
    peaks: Vec<f32>,
}
impl Sample {
    fn load(id: i64) -> Result<Self, String> {
        Self::from_pcm(lib::decode(id)?)
    }
    fn from_pcm(pcm: Arc<[f32]>) -> Result<Self, String> {
        if pcm.len() < 2 {
            return Err(t("Empty clip", "Пустой клип").into());
        }
        let peaks = Self::peaks(&pcm);
        Ok(Self { pcm, peaks })
    }
    fn peaks(pcm: &[f32]) -> Vec<f32> {
        pcm.chunks(pcm.len().div_ceil(1024))
            .map(|chunk| chunk.iter().fold(0f32, |m, v| m.max(v.abs())))
            .collect()
    }
}
enum Reply {
    OpenEditor(usize, String, Result<Sample, String>),
    Join(Result<Arc<[f32]>, String>),
    Edited(Result<Clip, String>),
    Loaded(i64, Result<Sample, String>),
    Imported(usize, Result<Vec<Clip>, String>),
    Deleted(i64, Result<(), String>),
}
pub struct Board {
    editor: Option<editor::Editor>,
    audition: Option<(i64, editor::Editor)>,
    pending: Option<(i64, usize)>,
    queued: [bool; TOTAL],
    pads: Vec<Pad>,
    saved: Option<Layout>,
    clips: Vec<Clip>,
    samples: HashMap<i64, Sample>,
    loading: HashSet<i64>,
    voices: [Option<Voice>; TOTAL],
    fx: [bool; TOTAL],
    held: [bool; TOTAL],
    selected: usize,
    chooser: bool,
    category: usize,
    effects: bool,
    confirm: Option<i64>,
    learn: bool,
    busy: bool,
    channel: Option<(mpsc::Sender<Reply>, mpsc::Receiver<Reply>)>,
    monitor: Monitor,
    last: Option<Instant>,
    save_at: Option<Instant>,
    error: Option<String>,
    query: String,
}
fn db() -> Result<rusqlite::Connection, String> {
    let db = rusqlite::Connection::open(
        crate::runtime::root()
            .map_err(|e| e.to_string())?
            .join("FaderQ/sound.db"),
    )
    .map_err(|e| e.to_string())?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS soundpad(id INTEGER PRIMARY KEY CHECK(id=1),state TEXT NOT NULL)").map_err(|e|e.to_string())?;
    Ok(db)
}
pub const SLOTS: usize = 9;
pub(crate) const PAGES: usize = 8;
pub const TOTAL: usize = PAGES * SLOTS;

#[derive(Serialize, Deserialize)]
struct Layout {
    page: usize,
    pads: Vec<Pad>,
}

impl Default for Board {
    fn default() -> Self {
        let pads = vec![Pad::default(); TOTAL];
        Self {
            editor: None,
            audition: None,
            pending: None,
            queued: [false; TOTAL],
            saved: Some(Layout {
                page: 0,
                pads: pads.clone(),
            }),
            pads,
            clips: Vec::new(),
            samples: HashMap::new(),
            loading: HashSet::new(),
            voices: std::array::from_fn(|_| None),
            fx: [false; TOTAL],
            held: [false; TOTAL],
            selected: 0,
            chooser: false,
            category: 0,
            effects: false,
            confirm: None,
            learn: false,
            busy: false,
            channel: None,
            monitor: Monitor::default(),
            last: None,
            save_at: None,
            error: None,
            query: String::new(),
        }
    }
}

fn gain(db: f32) -> f32 {
    if db <= -60. {
        0.
    } else {
        10f32.powf(db.min(0.) / 20.)
    }
}
fn pick() -> Result<Vec<PathBuf>, String> {
    use ashpd::desktop::file_chooser::SelectedFiles;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    rt.block_on(async {
        let request = SelectedFiles::open_file()
            .title(t("Import sounds", "Импорт звуков"))
            .multiple(true)
            .modal(true)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        Ok(request
            .response()
            .map(|f| {
                f.uris()
                    .iter()
                    .filter_map(|u| u.to_file_path().ok())
                    .collect()
            })
            .unwrap_or_default())
    })
}
// Retain the original renderer for profiles that shipped with the six starters.
mod legacy {
    use std::f32::consts::TAU;

    const RATE: usize = 48_000;
    type Effect = fn(f32, f32, f32) -> f32;

    /// Lazily render each starter as interleaved left/right samples at 48 kHz.
    pub fn sounds() -> impl Iterator<Item = (&'static str, Vec<f32>)> {
        let effects: [(&str, usize, f32, Effect); 6] = [
            ("Air Sweep", 610, 0.68, sweep),
            ("Pop", 145, 0.66, pop),
            ("Dry Rimshot", 165, 0.78, rim),
            ("Shutter", 265, 0.74, shutter),
            ("Buzzer", 360, 0.40, buzzer),
            ("Impact", 550, 0.76, impact),
        ];
        effects
            .into_iter()
            .map(|(name, ms, peak, effect)| (name, render(ms * RATE / 1000, peak, effect)))
    }

    // A difference of low-pass filters gives the noise a soft, airy band.
    struct Noise {
        seed: u32,
        fast: f32,
        slow: f32,
    }

    impl Noise {
        fn new(seed: u32) -> Self {
            Self {
                seed,
                fast: 0.0,
                slow: 0.0,
            }
        }

        fn next(&mut self, cutoff: f32) -> f32 {
            self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let white = self.seed as f32 / 2147483648.0 - 1.0;
            self.fast += cutoff * (white - self.fast);
            self.slow += 0.14 * cutoff * (self.fast - self.slow);
            self.fast - self.slow
        }
    }

    fn render(frames: usize, peak: f32, effect: Effect) -> Vec<f32> {
        let mut mid = Noise::new(73);
        let mut side = Noise::new(971);
        let mut samples = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let t = i as f32 / RATE as f32;
            let remaining = (frames - 1 - i) as f32 / RATE as f32;
            let fade = rise(t / 0.0007) * rise(remaining / 0.018);
            let cutoff = 0.10 + 0.52 * (-35.0 * (t - 0.31).powi(2)).exp();
            let center = mid.next(cutoff);
            let width = 0.32 * side.next(cutoff);
            for noise in [center + width, center - width] {
                samples.push(fade * effect(t, noise, remaining));
            }
        }

        // One gain for both channels preserves the stereo image.
        let max = samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        let gain = peak / max.max(f32::EPSILON);
        for sample in &mut samples {
            *sample *= gain;
        }
        samples
    }

    fn rise(x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }

    fn hit(t: f32, decay: f32) -> f32 {
        rise(t / 0.0008) * (-t / decay).exp()
    }

    fn wave(cycles: f32) -> f32 {
        (TAU * cycles).sin()
    }

    fn sweep(t: f32, noise: f32, remaining: f32) -> f32 {
        noise * rise(t / 0.34) * rise(remaining / 0.27)
    }

    fn pop(t: f32, noise: f32, _: f32) -> f32 {
        let phase = 185.0 * t + 6.8 * (1.0 - (-86.0 * t).exp());
        hit(t, 0.022) * wave(phase) + 0.55 * hit(t, 0.004) * noise
    }

    fn rim(t: f32, noise: f32, _: f32) -> f32 {
        hit(t, 0.023) * wave(476.0 * t)
            + hit(t, 0.012) * (0.72 * wave(1613.0 * t) + 0.46 * wave(2387.0 * t))
            + 3.2 * hit(t, 0.006) * noise
    }

    fn shutter(t: f32, noise: f32, _: f32) -> f32 {
        let latch = |delay: f32, hz: f32| {
            let x = (t - delay).max(0.0);
            hit(x, 0.006) * (noise * 3.0 + wave(hz * x)) + 0.4 * hit(x, 0.016) * wave(hz * 0.29 * x)
        };
        latch(0.0, 1480.0)
            + 0.55 * latch(0.018, 2140.0)
            + 0.85 * latch(0.098, 845.0)
            + 0.32 * latch(0.113, 1270.0)
            + 0.6 * noise * rise(t / 0.045) * rise((0.108 - t) / 0.02)
    }

    fn buzzer(t: f32, noise: f32, remaining: f32) -> f32 {
        let phase = 112.0 * t + 0.045 * wave(36.0 * t);
        let buzz = (2.8 * wave(phase) + 0.6 * wave(phase * 2.0)).tanh();
        rise(t / 0.008)
            * rise(remaining / 0.045)
            * (buzz * (0.8 + 0.2 * wave(29.0 * t)) + 0.22 * noise)
    }

    fn impact(t: f32, noise: f32, _: f32) -> f32 {
        let phase = 49.0 * t + 4.1 * (1.0 - (-42.0 * t).exp());
        hit(t, 0.089) * (wave(phase) + 0.32 * wave(phase * 2.03))
            + noise * (2.8 * hit(t, 0.009) + 0.66 * hit(t, 0.068))
    }
}

// Persistent slot IDs follow the original export order, independent of pad assignments.
// Append new sounds without renumbering existing ones.
const LEGACY: usize = 101;
fn factory_sound(slot: usize) -> (String, Vec<f32>) {
    let (prefix, sound) = match slot {
        1..=9 => ("Drums · ", starters::drums().nth(slot - 1)),
        10..=18 => ("Meme · ", starters::memes().nth(slot - 10)),
        19..=27 => ("Meme · ", starters::reactions().nth(slot - 19)),
        LEGACY..=106 => ("", legacy::sounds().nth(slot - LEGACY)),
        _ => unreachable!(),
    };
    let (name, pcm) = sound.expect("missing factory sound");
    (format!("{prefix}{name}"), pcm)
}

impl crate::clip_library::Clip {
    fn title(&self) -> &str {
        if self.factory == 0 {
            &self.name
        } else {
            clip_title(&self.name)
        }
    }
}
fn clip_title(name: &str) -> &str {
    name.strip_prefix("Drums · ")
        .or_else(|| name.strip_prefix("Meme · "))
        .unwrap_or(name)
}
impl Board {
    pub fn init(&mut self) {
        self.channel = Some(mpsc::channel());
        if let Err(e) = self.load() {
            // Never overwrite unreadable state when the user changes pages.
            self.saved = None;
            self.error = Some(e);
        }
    }
    fn load(&mut self) -> Result<(), String> {
        use rusqlite::OptionalExtension;
        self.clips = lib::list()?;
        let mut conn = db()?;
        if let Some(json) = conn
            .query_row("SELECT state FROM soundpad WHERE id=1", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()
            .map_err(|e| e.to_string())?
        {
            self.restore(&json)?;
        }
        self.install_kit(&mut conn).map_err(|e| e.to_string())?;
        for i in 0..TOTAL {
            if let Some(Action::Clip(id)) = self.pads[i].action {
                if self.clips.iter().any(|c| c.id == id) {
                    self.fetch(id)
                } else {
                    self.pads[i].action = None;
                }
            }
        }
        Ok(())
    }

    fn install_kit(
        &mut self,
        conn: &mut rusqlite::Connection,
    ) -> Result<(), Box<dyn std::error::Error>> {
        conn.execute_batch("CREATE TABLE IF NOT EXISTS soundpad_meta(key TEXT PRIMARY KEY)")?;
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let installed = |key: &str| {
            tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM soundpad_meta WHERE key=?1)",
                [key],
                |r| r.get::<_, bool>(0),
            )
        };
        let v3 = installed("kit-v3")?;
        let v2 = installed("kit-v2")?;
        let legacy =
            installed("starters")? || self.clips.iter().any(|c| c.factory >= LEGACY as u32);
        let mut files = lib::FactoryFiles::open(&tx)?;
        let mut layout = Layout {
            page: self.page(),
            pads: self.pads.clone(),
        };
        for slot in (1..=27).chain((LEGACY..=106).filter(|_| legacy)) {
            let id = files.ensure(&tx, slot as u32, || factory_sound(slot))?;
            if !v3 && slot <= 3 * SLOTS && (!v2 || slot > 2 * SLOTS) {
                let pad = &mut layout.pads[slot - 1];
                if pad.action.is_none() {
                    pad.action = Some(Action::Clip(id));
                }
            }
        }
        if !v3 {
            tx.execute(
                "INSERT OR REPLACE INTO soundpad VALUES(1,?1)",
                [serde_json::to_string(&layout)?],
            )?;
            if !v2 {
                tx.execute("INSERT INTO soundpad_meta VALUES('kit-v2')", [])?;
            }
            tx.execute("INSERT INTO soundpad_meta VALUES('kit-v3')", [])?;
        }
        tx.commit()?;
        if files.changed() {
            files.keep();
            self.clips = lib::list()?;
        }
        if !v3 {
            self.pads.clone_from(&layout.pads);
            self.saved = Some(layout);
        }
        Ok(())
    }

    fn restore(&mut self, json: &str) -> Result<(), String> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Paged(Layout),
            Legacy(Vec<Pad>),
        }
        match serde_json::from_str(json).map_err(|e| e.to_string())? {
            Stored::Paged(layout) if layout.pads.len() == TOTAL => {
                self.selected = layout.page.min(PAGES - 1) * SLOTS;
                self.pads.clone_from(&layout.pads);
                self.saved = Some(layout);
            }
            Stored::Legacy(pads) if matches!(pads.len(), 8 | SLOTS) => {
                self.selected = 0;
                self.pads.clone_from(&pads);
                self.pads.resize_with(TOTAL, Pad::default);
                self.saved = Some(Layout { page: 0, pads });
            }
            _ => return Err("Invalid Soundpad layout".into()),
        }
        Ok(())
    }
    fn changed(&self) -> bool {
        self.saved
            .as_ref()
            .is_some_and(|saved| saved.page != self.page() || saved.pads != self.pads)
    }
    pub fn page(&self) -> usize {
        self.selected / SLOTS
    }
    pub fn set_page(&mut self, page: usize) {
        let page = page.min(PAGES - 1);
        if page == self.page() || self.busy || self.editor.is_some() || self.confirm.is_some() {
            return;
        }
        self.stop_preview();
        self.chooser = false;
        self.learn = false;
        self.selected = page * SLOTS + self.selected % SLOTS;
        for (i, pad) in self.pads.iter().enumerate() {
            if pad.binding.is_none() {
                self.held[i] = false;
            }
        }
    }
    pub fn save(&mut self) -> Result<(), String> {
        if self.channel.is_none() || !self.changed() {
            return Ok(());
        }
        let layout = Layout {
            page: self.page(),
            pads: self.pads.clone(),
        };
        let data = serde_json::to_string(&layout).map_err(|e| e.to_string())?;
        db()?
            .execute("INSERT OR REPLACE INTO soundpad VALUES(1,?1)", [data])
            .map_err(|e| e.to_string())?;
        self.saved = Some(layout);
        Ok(())
    }
    fn fetch(&mut self, id: i64) {
        if self.samples.contains_key(&id) || !self.loading.insert(id) {
            return;
        }
        let Some((tx, _)) = &self.channel else { return };
        let tx = tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Reply::Loaded(id, Sample::load(id)));
        });
    }
    fn import(&mut self, files: Option<Vec<PathBuf>>) {
        if self.busy {
            return;
        }
        let Some((tx, _)) = &self.channel else { return };
        let tx = tx.clone();
        self.busy = true;
        let destination = self.selected;
        std::thread::spawn(move || {
            let result = (|| {
                let paths = match files {
                    Some(v) => v,
                    None => pick()?,
                };
                paths.iter().map(|p| lib::import(p)).collect()
            })();
            let _ = tx.send(Reply::Imported(destination, result));
        });
    }
    /// 0 user, 1 drums, 2 reactions, 3 original six starters.
    pub fn factory_kind(&self, id: i64) -> usize {
        match self.clips.iter().find(|c| c.id == id).map(|c| c.factory) {
            Some(1..=9) => 1,
            Some(10..=27) => 2,
            Some(101..=106) => 3,
            _ => 0,
        }
    }

    fn delete(&mut self, id: i64) {
        if self.factory_kind(id) != 0 {
            return;
        }
        self.stop_preview();
        if self.busy {
            return;
        }
        let Some((tx, _)) = &self.channel else { return };
        let tx = tx.clone();
        self.busy = true;
        std::thread::spawn(move || {
            let _ = tx.send(Reply::Deleted(id, lib::delete(id)));
        });
    }
    fn open_editor(&mut self, id: i64) {
        self.stop_preview();
        let Some(name) = self.clips.iter().find(|c| c.id == id).map(|c| c.title()) else {
            return;
        };
        self.learn = false;
        self.voices[self.selected] = None;
        let title = format!("{} · {}", name, t("Edit", "Монтаж"));
        if let Some(sample) = self.samples.get(&id) {
            self.editor = Some(editor::Editor::new(self.selected, title, sample.clone()));
        } else if let Some((tx, _)) = &self.channel {
            self.busy = true;
            let tx = tx.clone();
            let pad = self.selected;
            std::thread::spawn(move || {
                let _ = tx.send(Reply::OpenEditor(pad, title, Sample::load(id)));
            });
        }
    }
    fn save_edit(&mut self) {
        let Some(ed) = &self.editor else { return };
        let Some((tx, _)) = &self.channel else { return };
        let tx = tx.clone();
        let name = ed.name.trim().to_owned();
        if name.is_empty() {
            self.error = Some(t("Enter a name", "Укажи название").into());
            return;
        }
        let pcm = ed.sample.pcm.clone();
        let range = ed.range.start * 2..ed.range.end * 2;
        self.busy = true;
        std::thread::spawn(move || {
            let _ = tx.send(Reply::Edited(lib::save_edit(&name, &pcm[range])));
        });
    }
    fn join(&mut self, id: i64) {
        let Some((tx, _)) = &self.channel else { return };
        let tx = tx.clone();
        self.busy = true;
        std::thread::spawn(move || {
            let _ = tx.send(Reply::Join(lib::decode(id)));
        });
    }
    fn poll(&mut self) {
        while let Some(reply) = self.channel.as_ref().and_then(|(_, rx)| rx.try_recv().ok()) {
            match reply {
                Reply::OpenEditor(pad, title, result) => {
                    self.busy = false;
                    match result {
                        Ok(sample) => self.editor = Some(editor::Editor::new(pad, title, sample)),
                        Err(e) => self.error = Some(e),
                    }
                }
                Reply::Edited(result) => {
                    self.busy = false;
                    match result {
                        Ok(clip) => {
                            let id = clip.id;
                            self.clips.push(clip);
                            if let Some(ed) = self.editor.take() {
                                self.selected = ed.pad;

                                self.assign(Some(Action::Clip(id)));
                            }
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
                Reply::Join(result) => {
                    self.busy = false;
                    if let Some(ed) = &mut self.editor {
                        if let Err(e) = result.and_then(|pcm| ed.append(pcm)) {
                            self.error = Some(e)
                        } else {
                            ed.join = false;
                        }
                    }
                }
                Reply::Loaded(id, result) => {
                    self.loading.remove(&id);
                    if result.is_err() && self.pending.is_some_and(|(clip, _)| clip == id) {
                        self.pending = None;
                        self.error = result.as_ref().err().cloned();
                    }
                    if self.uses(id) > 0 || self.pending.is_some_and(|(clip, _)| clip == id) {
                        match result {
                            Ok(s) => {
                                if let Some((_, pad)) = self.pending.filter(|(clip, _)| *clip == id)
                                {
                                    self.pending = None;
                                    self.start_preview(id, s.clone(), pad);
                                }
                                if self.uses(id) > 0 {
                                    self.samples.insert(id, s);
                                    for i in 0..TOTAL {
                                        if self.queued[i]
                                            && self.pads[i].action == Some(Action::Clip(id))
                                        {
                                            self.fire(i);
                                        }
                                    }
                                }
                            }
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
                Reply::Imported(destination, result) => {
                    self.busy = false;
                    match result {
                        Ok(v) => {
                            let id = v.first().map(|c| c.id);
                            self.clips.extend(v);
                            if let Some(id) = id {
                                self.query.clear();
                                self.effects = false;
                                self.selected = destination;
                                self.assign(Some(Action::Clip(id)));
                            }
                        }
                        Err(e) => {
                            self.error = Some(e);
                            if let Ok(v) = lib::list() {
                                self.clips = v;
                            }
                        }
                    }
                }
                Reply::Deleted(id, result) => {
                    self.busy = false;
                    self.confirm = None;
                    match result {
                        Ok(()) => {
                            self.clips.retain(|c| c.id != id);
                            self.samples.remove(&id);
                            for i in 0..TOTAL {
                                if self.pads[i].action == Some(Action::Clip(id)) {
                                    self.pads[i].action = None;
                                    self.queued[i] = false;
                                    self.voices[i] = None;
                                }
                            }
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
            }
        }
        if self.changed()
            && Instant::now()
                >= *self
                    .save_at
                    .get_or_insert_with(|| Instant::now() + Duration::from_millis(300))
        {
            self.save_at = None;
            if let Err(e) = self.save() {
                self.error = Some(e);
                self.save_at = Some(Instant::now() + Duration::from_secs(5));
            }
        }
    }
    fn uses(&self, id: i64) -> usize {
        self.pads
            .iter()
            .filter(|p| p.action == Some(Action::Clip(id)))
            .count()
    }
    fn assign(&mut self, action: Option<Action>) {
        self.stop_preview();
        self.queued[self.selected] = false;
        let i = self.selected;
        self.voices[i] = None;
        self.fx[i] = false;
        self.pads[i].params = None;
        self.pads[i].action = action;
        self.samples.retain(|id, _| {
            self.pads
                .iter()
                .any(|p| p.action == Some(Action::Clip(*id)))
        });
        if let Some(Action::Clip(id)) = action {
            self.fetch(id)
        }
        self.chooser = false;
        self.learn = false;
    }
    pub fn assigned(&self, i: usize) -> bool {
        self.pads.get(i).is_some_and(|p| p.action.is_some())
    }
    pub fn name(&self, i: usize) -> &str {
        match self.pads.get(i).and_then(|p| p.action) {
            Some(Action::Clip(id)) => self
                .clips
                .iter()
                .find(|c| c.id == id)
                .map_or("…", |c| c.title()),
            Some(Action::Fx(f)) => f.name(),
            None => t("Assign", "Назначить"),
        }
    }
    pub fn active(&self, i: usize) -> bool {
        i < TOTAL && (self.voices[i].is_some() || self.fx[i])
    }
    pub fn feedback(&self, n: usize) -> Option<(&str, bool)> {
        let i = self.page() * SLOTS + n.checked_sub(8).filter(|i| *i < 8)?;
        let p = self.pads.get(i)?;
        if p.binding.is_some() || p.action.is_none() {
            return None;
        }
        Some((self.name(i), self.active(i)))
    }
    pub fn preview_slot(&mut self, i: usize) {
        if let Some(Action::Clip(id)) = self.pads.get(i).and_then(|p| p.action) {
            self.stop_preview();
            self.audition_at(id, i);
        }
    }
    fn replay(&mut self, id: i64) {
        if let Some((current, ed)) = &mut self.audition
            && *current == id
            && ed.pad == self.selected
        {
            ed.cursor = 0;
            ed.playing = true;
            return;
        }
        if self.pending != Some((id, self.selected)) {
            self.audition(id);
        }
    }
    fn audition(&mut self, id: i64) {
        self.audition_at(id, self.selected);
    }
    fn audition_at(&mut self, id: i64, pad: usize) {
        if self.pending == Some((id, pad)) {
            self.pending = None;
            return;
        }
        self.pending = None;
        if let Some((current, ed)) = &mut self.audition
            && *current == id
            && ed.pad == pad
        {
            ed.listen();
            return;
        }
        self.audition = None;
        if let Some(sample) = self.samples.get(&id) {
            self.start_preview(id, sample.clone(), pad);
        } else {
            self.pending = Some((id, pad));
            self.fetch(id);
        }
    }
    fn start_preview(&mut self, id: i64, sample: Sample, pad: usize) {
        let mut ed = editor::Editor::new(pad, String::new(), sample);
        ed.listen();
        self.audition = Some((id, ed));
    }
    fn stop_preview(&mut self) {
        self.pending = None;
        self.audition = None;
    }
    pub fn stop_all(&mut self) {
        self.voices
            .iter_mut()
            .flatten()
            .for_each(|v| v.stopping = true);
        self.stop_preview();
        self.queued.fill(false);
        self.fx.fill(false)
    }
    pub fn fire(&mut self, i: usize) {
        if i >= TOTAL {
            return;
        }
        self.stop_preview();
        let select = i / SLOTS == self.page()
            && !self.chooser
            && self.editor.is_none()
            && !self.busy
            && !self.learn;
        if select {
            self.selected = i;
        }
        match self.pads[i].action {
            None if select => self.edit(i),
            None => {}
            Some(Action::Fx(f)) => {
                let enable = !self.fx[i];
                for j in 0..TOTAL {
                    if matches!(self.pads[j].action,Some(Action::Fx(other)) if other.stage()==f.stage())
                    {
                        self.fx[j] = false
                    }
                }
                self.fx[i] = enable;
            }
            Some(Action::Clip(id)) => {
                if !self.samples.contains_key(&id) {
                    self.queued[i] = true;
                    self.fetch(id);
                    return;
                }
                self.queued[i] = false;
                self.voices[i] = Some(Voice::default());
            }
        }
    }
    pub fn disconnect(&mut self) {
        self.held.fill(false);
        self.learn = false;
    }
    pub fn midi(&mut self, port: &str, custom: bool, key: Key, ev: Event) -> bool {
        let port = crate::input::stable(port);
        let pressed = matches!(ev, Event::Press | Event::Absolute(1.., _));
        if matches!(key, Key::Bend(_)) {
            return false;
        }
        if self.learn {
            if pressed {
                self.unbind(port, key);
                self.pads[self.selected].binding = Some((port.into(), key));
                self.held[self.selected] = true;
                self.learn = false;
            }
            return true;
        }
        let i = self
            .pads
            .iter()
            .position(|p| {
                p.action.is_some()
                    && p.binding
                        .as_ref()
                        .is_some_and(|(dev, k)| dev == port && *k == key)
            })
            .or_else(|| {
                if custom && let Key::Note(9, n @ 45..=52) = key {
                    let i = self.page() * SLOTS + (n - 45) as usize;
                    if self.pads[i].binding.is_none() && self.pads[i].action.is_some() {
                        return Some(i);
                    }
                }
                None
            });
        let Some(i) = i else { return false };
        if pressed
            && (!self.held[i]
                || matches!(
                    (key, self.pads[i].action),
                    (Key::Note(..), Some(Action::Clip(_)))
                ))
        {
            self.fire(i)
        }
        self.held[i] = pressed;
        true
    }
    pub fn voice(&self, base: &Settings) -> Option<Settings> {
        if !self.fx.contains(&true) {
            return None;
        }
        let mut s = base.clone();
        for (i, p) in self.pads.iter().enumerate() {
            if self.fx[i]
                && let Some(Action::Fx(f)) = p.action
            {
                f.apply(&mut s.fx, p.params.unwrap_or_else(|| f.defaults(p.depth)))
            }
        }
        Some(s)
    }
    pub fn running(&self) -> bool {
        self.voices.iter().any(Option::is_some)
            || self.editor.as_ref().is_some_and(|e| e.playing)
            || self.audition.as_ref().is_some_and(|(_, e)| e.playing)
    }
    pub fn tick(
        &mut self,
        output: Option<&mut Output>,
        muted: bool,
        sink: Option<&str>,
        ctx: &eframe::egui::Context,
    ) -> Option<String> {
        self.poll();
        if self.running() {
            ctx.request_repaint_after(Duration::from_millis(10));
            let now = Instant::now();
            if self
                .last
                .is_some_and(|last| now - last < Duration::from_millis(8))
            {
                return self.error.take().or_else(|| self.monitor.error());
            }
            let frames = self
                .last
                .replace(now)
                .map_or(1440, |t| {
                    ((now - t).as_secs_f64() * 48000.).round() as usize
                })
                .min(3840);
            let mut monitor = vec![0.; frames * 2];
            let mut mic = vec![0.; frames * 2];
            self.render(&mut monitor, &mut mic);
            if !self.running() {
                self.last = None;
            }
            if let Some(sink) = sink
                && (self.running() || monitor.iter().any(|v| *v != 0.))
            {
                self.monitor.push(&monitor, sink)
            }
            if !muted && let Some(out) = output {
                out.soundpad(&mic);
            }
        } else {
            self.last = None
        }
        self.error.take().or_else(|| self.monitor.error())
    }
    fn render(&mut self, monitor: &mut [f32], mic: &mut [f32]) {
        for (i, p) in self.pads.iter().enumerate() {
            let Some(Action::Clip(id)) = p.action else {
                continue;
            };
            let Some(v) = &mut self.voices[i] else {
                continue;
            };
            let Some(sample) = self.samples.get(&id) else {
                continue;
            };
            let data = &sample.pcm;
            let [trim, a, b] = p.levels;
            let target = if v.stopping {
                [0.; 2]
            } else {
                [gain(trim) * gain(a), gain(trim) * gain(b)]
            };
            let ramp = 240.min(mic.len() / 2).max(1);
            let step = [
                (target[0] - v.gains[0]) / ramp as f32,
                (target[1] - v.gains[1]) / ramp as f32,
            ];
            for frame in 0..mic.len() / 2 {
                if v.pos >= data.len() / 2 {
                    if p.repeat { v.pos = 0 } else { break }
                }
                if frame < ramp {
                    v.gains[0] += step[0];
                    v.gains[1] += step[1];
                }
                let tail = if p.repeat {
                    1.
                } else {
                    ((data.len() / 2 - v.pos) as f32 / 144.).min(1.)
                };
                for k in 0..2 {
                    let x = data[v.pos * 2 + k] * tail;
                    monitor[frame * 2 + k] += x * v.gains[0];
                    mic[frame * 2 + k] += x * v.gains[1];
                }
                v.pos += 1;
            }
            if v.stopping || (!p.repeat && v.pos >= data.len() / 2) {
                self.voices[i] = None;
            }
        }
        if let Some(ed) = &mut self.editor {
            let levels = self.pads[ed.pad].levels;
            ed.render(monitor, gain(levels[0]) * gain(levels[1]));
        }
        if let Some((_, ed)) = &mut self.audition {
            ed.render(monitor, gain(self.pads[ed.pad].levels[1]));
        }
        for x in monitor {
            *x = x.clamp(-1., 1.)
        }
    }
}
impl Board {
    pub fn buttons<'a>(&'a self, port: &'a str) -> impl Iterator<Item = (Key, usize)> + 'a {
        let port = crate::input::stable(port);
        self.pads.iter().enumerate().filter_map(move |(i, p)| {
            let (dev, key) = p.binding.as_ref()?;
            (dev == port && p.action.is_some()).then_some((*key, i))
        })
    }
    pub fn unbind(&mut self, port: &str, key: Key) {
        for (i, p) in self.pads.iter_mut().enumerate() {
            if p.binding
                .as_ref()
                .is_some_and(|(d, k)| d == crate::input::stable(port) && *k == key)
            {
                p.binding = None;
                self.held[i] = false;
            }
        }
    }
    pub fn learning(&self) -> bool {
        self.learn
    }
    pub fn cancel_learn(&mut self) {
        self.learn = false;
    }
}

use crate::i18n::t as tr;
// Acoustic setup uses only short-window statistics from the existing input
// meter. No raw samples are retained or sent to the playback device.
use crate::{eq::Fx, output::MicChannel};
use eframe::egui::*;
use std::time::{Duration, Instant};
const FRAMES: usize = 2400;
const BLOCKS_PER_SEC: usize = 48000 / FRAMES;
const QUIET: usize = 2 * BLOCKS_PER_SEC;
const SPEECH_START: usize = QUIET + 3 * BLOCKS_PER_SEC;
const TOTAL: usize = SPEECH_START + 5 * BLOCKS_PER_SEC;
const TIMEOUT: Duration = Duration::from_secs((TOTAL / BLOCKS_PER_SEC + 5) as u64);

fn prompt(n: usize) -> (&'static str, usize) {
    if n < QUIET {
        (tr("1/3  Stay quiet", "1/3  Соблюдайте тишину"), QUIET)
    } else if n < SPEECH_START {
        (
            tr(
                "2/3  Type and click without speaking",
                "2/3  Печатайте и щёлкайте мышью, не говорите",
            ),
            SPEECH_START,
        )
    } else {
        (
            tr(
                "3/3  Stop typing and speak normally",
                "3/3  Перестаньте печатать и говорите как обычно",
            ),
            TOTAL,
        )
    }
}

struct Block {
    db: f32,
    peak: f32,
    rumble: bool,
}

impl Block {
    fn impulsive(&self) -> bool {
        // A peak more than 18 dB above the 50 ms RMS.
        self.peak > 8. * 10_f32.powf(self.db / 20.)
    }
}

#[derive(Default)]
struct Stats {
    power: f64,
    peak: f32,
    sum: f64,
    short_sum: f64,
    slow_power: f64,
}

impl Stats {
    fn add(&mut self, x: f32, count: usize) {
        self.peak = self.peak.max(x.abs());
        let x = f64::from(x);
        self.power += x * x;
        self.sum += x;
        self.short_sum += x;
        // Energy of 5 ms averages approximates low-frequency wind noise.
        const SHORT: usize = FRAMES / 10;
        if count.is_multiple_of(SHORT) {
            self.slow_power += self.short_sum.powi(2) / SHORT as f64;
            self.short_sum = 0.;
        }
    }

    fn finish(&self) -> Block {
        let dc = self.sum.powi(2) / FRAMES as f64;
        Block {
            db: (10. * (self.power / FRAMES as f64).max(1e-10).log10()) as f32,
            peak: self.peak,
            rumble: self.slow_power - dc > self.power * 0.5,
        }
    }
}

#[derive(Default)]
pub struct Calibration {
    state: Stage,
    channel: MicChannel,
    blocks: Vec<Block>,
    count: usize,
    stats: [Stats; 2],
    peak: f32,
}
#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Measuring(Instant),
    Problem((&'static str, &'static str)),
    Review {
        noise: f32,
        typing: f32,
        voice: f32,
        settings: Fx,
    },
    Applied {
        before: Fx,
        after: Fx,
    },
}

impl Calibration {
    fn start(&mut self, channel: MicChannel) {
        *self = Self {
            channel,
            state: Stage::Measuring(Instant::now()),
            blocks: Vec::with_capacity(TOTAL),
            ..Self::default()
        };
    }

    pub fn push(&mut self, bytes: &[u8]) {
        if !matches!(self.state, Stage::Measuring(_)) {
            return;
        }
        for frame in bytes.as_chunks::<8>().0 {
            for (ch, sample) in frame.as_chunks::<4>().0.iter().enumerate() {
                if matches!(
                    (self.channel, ch),
                    (MicChannel::Left, 1) | (MicChannel::Right, 0)
                ) {
                    continue;
                }
                let x = f32::from_le_bytes(*sample);
                if !x.is_finite() {
                    self.state = Stage::Problem((
                        "Invalid input sample. Check the source.",
                        "Ошибка входного сигнала. Проверьте источник.",
                    ));
                    return;
                }
                self.peak = self.peak.max(x.abs());
                self.stats[ch].add(x, self.count + 1);
            }
            self.count += 1;
            if self.count == FRAMES {
                let [left, right] = &self.stats;
                let louder = if right.power > left.power {
                    right
                } else {
                    left
                };
                self.blocks.push(louder.finish());
                self.stats = Default::default();
                self.count = 0;
                if self.blocks.len() == TOTAL {
                    self.state = self.result();
                    break;
                }
            }
        }
    }

    fn result(&self) -> Stage {
        if self.peak >= 0.99 {
            return Stage::Problem((
                "Input clipping. Lower the microphone gain and try again.",
                "Перегрузка на входе. Уменьшите усиление микрофона и повторите тест.",
            ));
        }
        let quiet = &self.blocks[..QUIET];
        let mut silence: Vec<_> = quiet.iter().map(|b| b.db).collect();
        silence.sort_unstable_by(f32::total_cmp);
        let noise = silence[QUIET * 3 / 4];
        let mut keys: Vec<_> = self.blocks[QUIET..SPEECH_START]
            .iter()
            .map(|b| b.db)
            .collect();
        keys.sort_unstable_by(f32::total_cmp);
        let typing = keys[keys.len() * 9 / 10];
        let mut active: Vec<_> = self.blocks[SPEECH_START..]
            .iter()
            .filter(|b| !b.impulsive() && b.db > (noise + 9.).max(-58.))
            .map(|b| b.db)
            .collect();
        if active.len() < 20 {
            return Stage::Problem((
                "Not enough speech above the room noise. Move closer and repeat.",
                "Голос плохо слышен на фоне шума. Подойдите ближе к микрофону и повторите тест.",
            ));
        }
        active.sort_unstable_by(f32::total_cmp);
        let rank = |pct| active[(active.len() - 1) * pct / 100];
        let voice = rank(80usize);
        let spread = voice - rank(20);
        let windy = quiet.iter().filter(|b| b.rumble && b.db > -60.).count() >= 4;
        let min_peak = 10_f32.powf((noise + 18.).max(-42.) / 20.);
        let clicks = self.blocks[..SPEECH_START]
            .iter()
            .filter(|b| b.impulsive() && b.peak > min_peak)
            .count();
        let keyboard = if typing > noise + 6. && typing > -60. {
            (2. * (35. + typing - voice)).round().clamp(0., 75.)
        } else {
            0.
        };
        let room = if noise < -65. || voice - noise > 38. {
            0.
        } else {
            ((38. - (voice - noise)) * 3.).round().clamp(10., 85.)
        };
        let settings = Fx {
            denoise: keyboard.max(room),
            declick: (clicks as f32 * 12.).min(80.),
            highpass: if windy { 120. } else { 75. },
            threshold: (voice + 2.).round().clamp(-46., -8.),
            ratio: ((1.5 + spread / 12.) * 10.).round().clamp(15., 35.) / 10.,
            release: (100. + spread * 5.).round().min(250.),
            limiter: true,
            ..Fx::default()
        };
        Stage::Review {
            noise,
            typing,
            voice,
            settings,
        }
    }
    fn proposal(&self, f: &Fx) -> Option<Fx> {
        if let Stage::Review { settings, .. } = self.state {
            let mut calibrated = *f;
            calibrated.enable_calibrated_stages();
            Some(Fx {
                denoise: settings.denoise,
                declick: settings.declick,
                highpass: settings.highpass,
                ratio: settings.ratio,
                threshold: settings.threshold,
                release: settings.release,
                limiter: true,
                ceiling: f.ceiling.min(-1.),
                ..calibrated
            })
        } else {
            None
        }
    }

    pub fn show(&mut self, ui: &mut Ui, fx: &mut Fx, s: f32, channel: MicChannel) {
        let pal = crate::theme::palette(ui.ctx());
        let r = ui.available_rect_before_wrap();
        let button = |ui: &mut Ui, x: f32, w: f32, title: &str| {
            crate::console::button(
                ui,
                Rect::from_center_size(
                    r.right_center() - vec2((x + w / 2.) * s, 0.),
                    vec2(w, 30.) * s,
                ),
                title,
                false,
                s,
            )
            .clicked()
        };
        let mut width = 124.;
        let text = match self.state {
            Stage::Idle => {
                if button(ui, 0., 114., tr("Auto setup", "Автонастройка")) {
                    self.start(channel);
                }
                tr(
                    "Auto setup: 2 s quiet, 3 s typing and clicks, 5 s speech.",
                    "Автонастройка: 2 с тишины, 3 с печати и щелчков, 5 с речи.",
                )
                .to_string()
            }
            Stage::Measuring(start) => {
                let n = self.blocks.len();
                let (msg, bound) = prompt(n);
                if button(ui, 0., 100., tr("Cancel", "Отмена")) {
                    *self = Self::default();
                } else if start.elapsed() > TIMEOUT {
                    self.state = Stage::Problem((
                        "Input timed out. Check the microphone.",
                        "Нет входного сигнала. Проверьте микрофон.",
                    ));
                }
                let seconds = (bound - n) as f32 / BLOCKS_PER_SEC as f32;
                if crate::i18n::ru() {
                    format!("{msg}    /    Осталось {seconds:.1} с")
                } else {
                    format!("{msg}    /    {seconds:.1} s remaining")
                }
            }
            Stage::Problem((en, ru)) => {
                crate::notices::post(tr(en, ru), true);
                *self = Self::default();
                String::new()
            }
            Stage::Review {
                noise,
                typing,
                voice,
                settings,
            } => {
                width = 212.;
                if button(ui, 0., 98., tr("Apply", "Применить"))
                    && let Some(after) = self.proposal(fx)
                {
                    self.state = Stage::Applied { before: *fx, after };
                    *fx = after;
                    crate::notices::post(
                        tr(
                            "Microphone settings applied",
                            "Настройки микрофона применены",
                        ),
                        false,
                    );
                } else if button(ui, 108., 90., tr("Cancel", "Отмена")) {
                    *self = Self::default();
                }
                if crate::i18n::ru() {
                    format!(
                        "Фон {noise:.0} / Печать {typing:.0} / Речь {voice:.0} dBFS   ·   RNNoise {:.0}%   ·   Щелчки {:.0}%   ·   Срез {:.0} Гц   ·   {:.0} дБ  {:.1}:1  {:.0} мс   ·   Лимитер вкл.",
                        settings.denoise,
                        settings.declick,
                        settings.highpass,
                        settings.threshold,
                        settings.ratio,
                        settings.release
                    )
                } else {
                    format!(
                        "Room {noise:.0} / Typing {typing:.0} / Voice {voice:.0} dBFS   ·   RNNoise {:.0}%   ·   De-click {:.0}%   ·   Low cut {:.0} Hz   ·   {:.0} dB  {:.1}:1  {:.0} ms   ·   Limiter on",
                        settings.denoise,
                        settings.declick,
                        settings.highpass,
                        settings.threshold,
                        settings.ratio,
                        settings.release
                    )
                }
            }
            Stage::Applied { before, after } => {
                width = 212.;
                if after != *fx {
                    *self = Self::default();
                } else if button(ui, 0., 98., tr("Undo", "Отменить")) {
                    *fx = before;
                    crate::notices::post(
                        tr(
                            "Microphone settings restored",
                            "Настройки микрофона восстановлены",
                        ),
                        false,
                    );
                    *self = Self::default();
                } else if button(ui, 108., 90., tr("Done", "Готово")) {
                    *self = Self::default();
                }
                String::new()
            }
        };
        let galley = ui.painter().layout(
            text,
            FontId::proportional(13. * s),
            pal.fg,
            (r.width() - width * s).max(1.),
        );
        ui.painter()
            .with_clip_rect(Rect::from_min_max(r.min, r.max - vec2(width * s, 0.)))
            .galley(
                r.left_center() - vec2(0., galley.size().y * 0.5),
                galley,
                pal.fg,
            );
    }
}

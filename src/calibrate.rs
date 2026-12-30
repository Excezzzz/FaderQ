use crate::i18n::t as tr;
// Acoustic setup uses only short-window statistics from the existing input
// meter. No raw samples are retained or sent to the playback device.
use crate::{eq::Fx, output::MicChannel};
use eframe::egui::*;
use std::time::{Duration, Instant};
const FRAMES: usize = 2400;
const QUIET: usize = 40;
const TOTAL: usize = 140;

#[derive(Default)]
pub struct Calibration {
    state: Stage,
    channel: MicChannel,
    blocks: Vec<f32>,
    count: usize,
    power: [f64; 2],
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
                self.power[ch] += f64::from(x).powi(2);
            }
            self.count += 1;
            if self.count == FRAMES {
                let ms = self.power[0].max(self.power[1]) / FRAMES as f64;
                self.blocks.push((10. * ms.max(1e-10).log10()) as f32);
                self.power = [0.; 2];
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
        let mut silence = self.blocks[..QUIET].to_vec();
        silence.sort_unstable_by(f32::total_cmp);
        let noise = silence[QUIET * 3 / 4];
        let mut active: Vec<_> = self.blocks[QUIET..]
            .iter()
            .copied()
            .filter(|v| *v > (noise + 9.).max(-58.))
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
        let settings = Fx {
            denoise: if noise < -65. || voice - noise > 38. {
                0.
            } else {
                ((38. - (voice - noise)) * 3.).round().clamp(10., 85.)
            },
            highpass: 75.,
            threshold: (voice + 2.).round().clamp(-46., -8.),
            ratio: ((1.5 + spread / 12.) * 10.).round().clamp(15., 35.) / 10.,
            release: (100. + spread * 5.).round().min(250.),
            limiter: true,
            ..Fx::default()
        };
        Stage::Review {
            noise,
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
                tr("Input active    /    Auto setup measures 2 s of room noise, then 5 s of speech.", "Вход включён    /    Автонастройка займёт 7 с. Сначала 2 с тишины, затем 5 с речи.")
                    .to_string()
            }
            Stage::Measuring(start) => {
                let n = self.blocks.len();
                let (msg, bound) = if n < QUIET {
                    (tr("Stay quiet", "Соблюдайте тишину"), QUIET)
                } else {
                    (
                        tr("Speak at your normal level", "Говорите как обычно"),
                        TOTAL,
                    )
                };
                if button(ui, 0., 100., tr("Cancel", "Отмена")) {
                    *self = Self::default();
                } else if start.elapsed() > Duration::from_secs(12) {
                    self.state = Stage::Problem((
                        "Input timed out. Check the microphone.",
                        "Нет входного сигнала. Проверьте микрофон.",
                    ));
                }
                let seconds = (bound - n) as f32 / 20.;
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
                        "Шум {noise:.0} / Голос {voice:.0} dBFS   ·   RNNoise {:.0}%   ·   Срез НЧ 75 Гц   ·   {:.0} дБ  {:.1}:1  {:.0} мс   ·   Лимитер вкл.",
                        settings.denoise, settings.threshold, settings.ratio, settings.release
                    )
                } else {
                    format!(
                        "Room {noise:.0} / Voice {voice:.0} dBFS   ·   RNNoise {:.0}%   ·   Low cut 75 Hz   ·   {:.0} dB  {:.1}:1  {:.0} ms   ·   Limiter on",
                        settings.denoise, settings.threshold, settings.ratio, settings.release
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

#[cfg(test)]
mod tests {
    use super::*;
    fn measure(quiet: f32, voice: f32) -> Calibration {
        let mut c = Calibration::default();
        c.start(MicChannel::Stereo);
        for (amplitude, n) in [(quiet, QUIET), (voice, TOTAL - QUIET)] {
            let block = amplitude.to_le_bytes().repeat(FRAMES * 2);
            for _ in 0..n {
                c.push(&block);
            }
        }
        c
    }
    #[test]
    fn rejects_clipping_silence_and_insufficient_contrast() {
        for c in [measure(0., 0.), measure(0.1, 0.2), measure(0., 1.)] {
            assert!(matches!(c.state, Stage::Problem(_)));
        }
    }
    #[test]
    fn measured_noise_controls_suppression_without_resetting_room() {
        let before = Fx {
            reverb: 12.,
            makeup: -2.,
            ..Fx::default()
        };
        let clean = measure(0.0001, 0.1).proposal(&before).unwrap();
        let noisy = measure(0.01, 0.1).proposal(&before).unwrap();
        assert_eq!(clean.denoise, 0.);
        assert!(noisy.denoise > clean.denoise && noisy.limiter);
        assert_eq!(noisy.reverb, 12.);
        assert_eq!(noisy.makeup, -2.);
        assert_eq!(noisy.threshold, -18.);
    }
}

#[test]
fn unused_input_does_not_affect_calibration() {
    let mut c = Calibration::default();
    c.start(MicChannel::Right);
    c.push(
        &[1f32.to_le_bytes(), 0.25f32.to_le_bytes()]
            .concat()
            .repeat(FRAMES),
    );
    assert_eq!(c.peak, 0.25);
    assert!((c.blocks[0] + 12.0412).abs() < 0.001);
}

use super::{Sample, t};
use std::{ops::Range, sync::Arc};

pub(super) struct Editor {
    pub pad: usize,
    pub name: String,
    pub sample: Sample,
    pub range: Range<usize>,
    pub cursor: usize,
    pub playing: bool,
    pub join: bool,
    pub crossfade: bool,
    pub discard: bool,
    pub query: String,
    pub previous: Option<Sample>,
    pub drag: Option<bool>,
}
impl Editor {
    pub fn new(pad: usize, name: String, sample: Sample) -> Self {
        let end = sample.pcm.len() / 2;
        Self {
            pad,
            name,
            sample,
            range: 0..end,
            cursor: 0,
            playing: false,
            join: false,
            crossfade: true,
            discard: false,
            query: String::new(),
            previous: None,
            drag: None,
        }
    }
    pub fn frames(&self) -> usize {
        self.sample.pcm.len() / 2
    }
    pub fn changed(&self) -> bool {
        self.range != (0..self.frames()) || self.previous.is_some()
    }
    pub fn select(&mut self, left: bool, frame: usize) {
        if left {
            self.range.start = frame.min(self.range.end - 1)
        } else {
            self.range.end = frame.clamp(self.range.start + 1, self.frames())
        }
        self.playing = false;
        self.cursor = self.range.start;
    }
    pub fn reset(&mut self) {
        if let Some(sample) = self.previous.take() {
            self.sample = sample
        }
        self.range = 0..self.frames();
        self.cursor = 0;
        self.playing = false;
    }
    pub fn append(&mut self, other: Arc<[f32]>) -> Result<(), String> {
        let overlap = if self.crossfade {
            240.min(self.range.len() / 2).min(other.len() / 4)
        } else {
            0
        };
        let start = self.range.len() - overlap;
        if start + other.len() / 2 > 120 * 48000 {
            return Err(t("Clip exceeds 2 minutes", "Звук длиннее 2 минут").into());
        }
        let mut pcm = self.sample.pcm[self.range.start * 2..self.range.end * 2].to_vec();
        for n in 0..overlap {
            let wet = (n + 1) as f32 / (overlap + 1) as f32;
            for k in 0..2 {
                let v = &mut pcm[(start + n) * 2 + k];
                *v = *v * (1. - wet) + other[n * 2 + k] * wet;
            }
        }
        pcm.extend_from_slice(&other[2 * overlap..]);
        let sample = Sample::from_pcm(pcm.into())?;
        self.previous.get_or_insert_with(|| self.sample.clone());
        self.sample = sample;
        self.range = 0..self.frames();
        self.cursor = 0;
        self.playing = false;
        Ok(())
    }
    pub fn listen(&mut self) {
        if !self.range.contains(&self.cursor) {
            self.cursor = self.range.start;
        }
        self.playing ^= true;
    }
    pub fn render(&mut self, out: &mut [f32], gain: f32) {
        if !self.playing {
            return;
        }
        let n = (self.range.end - self.cursor).min(out.len() / 2);
        for i in 0..n {
            let at = self.cursor + i;
            let fade = (self.range.end - at).min(at - self.range.start + 1).min(96) as f32 / 96.;
            for k in 0..2 {
                out[2 * i + k] += self.sample.pcm[2 * at + k] * gain * fade;
            }
        }
        self.cursor += n;
        if self.cursor == self.range.end {
            self.playing = false;
            self.cursor = self.range.start;
        }
    }
}

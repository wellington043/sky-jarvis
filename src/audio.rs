//! Microphone capture, speech boundaries and local acoustic templates.
use anyhow::{Context, Result, bail};
use cpal::{FromSample, Sample, SizedSample, traits::*};
use rustfft::{FftPlanner, num_complex::Complex32};
use std::{collections::VecDeque, sync::mpsc::SyncSender};

pub const RATE: u32 = 16_000;
const FRAME: usize = 480;
const BANDS: usize = 20;
pub type Signature = Vec<[f32; BANDS]>;

pub fn devices() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .into_iter()
        .flatten()
        .filter_map(|d| d.name().ok())
        .collect()
}

pub fn open(name: &str, tx: SyncSender<Vec<f32>>) -> Result<cpal::Stream> {
    let host = cpal::default_host();
    let dev = if name.is_empty() {
        host.default_input_device()
    } else {
        host.input_devices()?
            .find(|d| d.name().is_ok_and(|n| n == name))
    }
    .context("Microfone indisponível. Confira o dispositivo em Ajustes.")?;
    let config = dev.default_input_config()?;
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => input::<f32>(&dev, &config.into(), tx)?,
        cpal::SampleFormat::I16 => input::<i16>(&dev, &config.into(), tx)?,
        cpal::SampleFormat::I32 => input::<i32>(&dev, &config.into(), tx)?,
        cpal::SampleFormat::U16 => input::<u16>(&dev, &config.into(), tx)?,
        _ => bail!("Formato de entrada incompatível. Tente outro microfone."),
    };
    stream.play()?;
    Ok(stream)
}

fn input<T: SizedSample>(
    dev: &cpal::Device,
    cfg: &cpal::StreamConfig,
    tx: SyncSender<Vec<f32>>,
) -> Result<cpal::Stream>
where
    f32: FromSample<T>,
{
    let err = tx.clone();
    let (channels, rate) = (cfg.channels as usize, cfg.sample_rate.0);
    let mut chunk = Vec::with_capacity(FRAME);
    let (mut phase, mut sum, mut count) = (0, 0., 0);
    Ok(dev.build_input_stream(
        cfg,
        move |samples: &[T], _| {
            for s in samples.chunks_exact(channels) {
                let v = s.iter().map(|x| f32::from_sample(*x)).sum::<f32>() / channels as f32;
                sum += v;
                count += 1;
                phase += RATE;
                while phase >= rate {
                    phase -= rate;
                    chunk.push(if count > 0 { sum / count as f32 } else { v });
                    (sum, count) = (0., 0);
                    if chunk.len() == FRAME {
                        let _ =
                            tx.try_send(std::mem::replace(&mut chunk, Vec::with_capacity(FRAME)));
                    }
                }
            }
        },
        move |_| {
            let _ = err.try_send(vec![]);
        },
        None,
    )?)
}

pub fn rms(frame: &[f32]) -> f32 {
    (frame.iter().map(|v| v * v).sum::<f32>() / frame.len().max(1) as f32).sqrt()
}

pub struct Segmenter {
    threshold: f32,
    lead: VecDeque<f32>,
    clip: Vec<f32>,
    voiced: usize,
    quiet: usize,
    pause_frames: usize,
    limit: usize,
    skipping: bool,
}
impl Segmenter {
    pub fn new(threshold: f32) -> Self {
        Self {
            threshold,
            lead: VecDeque::new(),
            clip: vec![],
            voiced: 0,
            quiet: 0,
            skipping: false,
            pause_frames: 12,
            limit: 5,
        }
    }
    // A short pause between the name and the question belongs to one command.
    // Keep the same trailing silence as training so saved profiles stay usable.
    pub fn commands(threshold: f32) -> Self {
        Self {
            pause_frames: 25,
            ..Self::new(threshold)
        }
    }
    pub fn dictation(threshold: f32) -> Self {
        Self {
            limit: 15,
            pause_frames: 32,
            ..Self::new(threshold)
        }
    }
    pub fn push(&mut self, frame: &[f32]) -> Option<Vec<f32>> {
        let loud = rms(frame) >= self.threshold;
        if self.skipping {
            self.quiet = if loud { 0 } else { self.quiet + 1 };
            if self.quiet >= 12 {
                *self = Self {
                    pause_frames: self.pause_frames,
                    limit: self.limit,
                    ..Self::new(self.threshold)
                };
            }
            return None;
        }
        if self.clip.is_empty() {
            if !loud {
                self.lead.extend(frame);
                let extra = self.lead.len().saturating_sub(6 * FRAME);
                self.lead.drain(..extra);
                return None;
            }
            self.clip.extend(self.lead.drain(..));
        }
        self.clip.extend_from_slice(frame);
        if loud {
            self.quiet = 0;
            self.voiced += 1;
        } else {
            self.quiet += 1;
        }
        if self.clip.len() > RATE as usize * self.limit {
            self.clip.clear();
            self.skipping = true;
        } else if self.quiet >= self.pause_frames {
            let mut clip = std::mem::take(&mut self.clip);
            clip.truncate(clip.len().saturating_sub((self.pause_frames - 12) * FRAME));
            let accept = self.voiced >= 4;
            self.voiced = 0;
            self.quiet = 0;
            if accept {
                return Some(clip);
            }
        }
        None
    }
}

/// Log-spaced spectral bands. Only these normalized features are persisted.
pub fn signature(clip: &[f32]) -> Option<Signature> {
    let levels: Vec<f32> = clip.windows(400).step_by(320).map(rms).collect();
    let gate = (levels.iter().copied().fold(0., f32::max) * 0.10).max(0.002);
    let start = levels.iter().position(|l| *l >= gate)?;
    let end = levels.iter().rposition(|l| *l >= gate)?;
    if !(8..=149).contains(&(end - start)) {
        return None;
    }
    let fft = FftPlanner::new().plan_fft_forward(512);
    let mut features = vec![];
    let mut buf = [Complex32::default(); 512];
    for t in start..=end {
        buf.fill(Complex32::default());
        for (j, x) in clip[t * 320..][..400].iter().enumerate() {
            buf[j].re = x * (0.5 - 0.5 * (std::f32::consts::TAU * j as f32 / 399.).cos());
        }
        fft.process(&mut buf);
        let mut row = [0.; BANDS];
        for (i, v) in buf.iter().enumerate().take(225).skip(3) {
            let b = (((i as f32) / 3.).ln() / 75f32.ln() * BANDS as f32) as usize;
            row[b.min(BANDS - 1)] += v.norm_sqr();
        }
        let power = row.iter().sum::<f32>().max(0.0001);
        for x in &mut row {
            *x = (*x / power * 100.).ln_1p();
        }
        let norm = row.iter().map(|x| x * x).sum::<f32>().sqrt().max(0.0001);
        for x in &mut row {
            *x /= norm;
        }
        features.push(row);
    }
    Some(features)
}

// Dynamic time warping tolerates a different speaking pace.
fn distance(a: &Signature, b: &Signature) -> f32 {
    if a.is_empty() || b.is_empty() || a.len().max(b.len()) > a.len().min(b.len()) * 2 {
        return 1.;
    }
    let mut prev = vec![f32::INFINITY; b.len() + 1];
    prev[0] = 0.;
    let mut next = vec![f32::INFINITY; b.len() + 1];
    for x in a {
        for (j, y) in b.iter().enumerate() {
            let cost = 1. - x.iter().zip(y).map(|(m, n)| m * n).sum::<f32>();
            next[j + 1] = cost + prev[j].min(prev[j + 1] + 0.025).min(next[j] + 0.025);
        }
        std::mem::swap(&mut prev, &mut next);
    }
    prev[b.len()] / a.len().max(b.len()) as f32
}
pub fn similar(a: &Signature, examples: &[Signature]) -> bool {
    examples
        .iter()
        .filter(|b| distance(a, b) < 0.145)
        .take(2)
        .count()
        == 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictation_accepts_longer_phrases_and_discards_overflow() {
        fn phrase(segmenter: &mut Segmenter, frames: usize) -> bool {
            for _ in 0..frames {
                assert!(segmenter.push(&[0.15; FRAME]).is_none());
            }
            (0..36).any(|_| segmenter.push(&[0.; FRAME]).is_some())
        }
        let mut dialog = Segmenter::dictation(0.025);
        assert!(!phrase(&mut Segmenter::commands(0.025), 210));
        assert!(phrase(&mut dialog, 210));
        assert!(!phrase(&mut dialog, 530));
        assert!(phrase(&mut dialog, 210));
    }
}

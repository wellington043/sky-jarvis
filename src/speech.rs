//! Windows, Jarvis Offline and Fish Audio synthesis. Never switch providers on failure.
use crate::settings::Settings;
use anyhow::{Context, Result, bail, ensure};
use cpal::{FromSample, SizedSample, traits::*};
use std::{
    collections::VecDeque,
    sync::mpsc::RecvTimeoutError,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Media::SpeechSynthesis::{SpeechSynthesizer, VoiceInformation},
    Storage::Streams::DataReader,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::HSTRING,
};

pub fn in_apartment<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe { RoUninitialize() }
        }
    }
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let _guard = Guard;
    work()
}

fn installed() -> Result<Vec<(String, VoiceInformation)>> {
    let list = SpeechSynthesizer::AllVoices()?;
    let mut result = vec![];
    for i in 0..list.Size()? {
        let v = list.GetAt(i)?;
        let label = format!("{} · {}", v.DisplayName()?, v.Language()?);
        result.push((label, v));
    }
    result.sort_by_key(|(label, _)| !label.ends_with("pt-BR"));
    Ok(result)
}
pub fn voices() -> Result<Vec<String>> {
    Ok(installed()?.into_iter().map(|(n, _)| n).collect())
}

pub fn local_pcm(text: &str, prefs: &Settings) -> Result<(Vec<f32>, u32)> {
    let synth = SpeechSynthesizer::new()?;
    let (_, v) = installed()?
        .into_iter()
        .find(|(n, _)| prefs.voice.is_empty() || *n == prefs.voice)
        .context("A voz selecionada está indisponível. Escolha uma voz instalada.")?;
    synth.SetVoice(&v)?;
    synth.Options()?.SetSpeakingRate(prefs.rate)?;
    let wav = synth
        .SynthesizeTextToStreamAsync(&HSTRING::from(text))?
        .get()?;
    let size = u32::try_from(wav.Size()?)?;
    ensure!(size < 24_000_000, "Áudio muito longo.");
    let reader = DataReader::CreateDataReader(&wav.GetInputStreamAt(0)?)?;
    let count = reader.LoadAsync(size)?.get()?;
    let mut bytes = vec![0; count as usize];
    reader.ReadBytes(&mut bytes)?;
    parse_wav(&bytes)
}
fn parse_wav(wav: &[u8]) -> Result<(Vec<f32>, u32)> {
    ensure!(
        wav.get(..4) == Some(b"RIFF") && wav.get(8..12) == Some(b"WAVE"),
        "Formato de voz inválido."
    );
    let (mut i, mut rate, mut channels) = (12, 0, 0);
    while i + 8 <= wav.len() {
        let id = &wav[i..i + 4];
        let len = u32::from_le_bytes(wav[i + 4..i + 8].try_into()?) as usize;
        let block = wav.get(i + 8..i + 8 + len).context("Áudio incompleto.")?;
        if id == b"fmt " && len >= 16 {
            ensure!(
                block[0..2] == [1, 0] && block[14..16] == [16, 0],
                "Esperado PCM de 16 bits."
            );
            channels = u16::from_le_bytes(block[2..4].try_into()?) as usize;
            rate = u32::from_le_bytes(block[4..8].try_into()?);
        } else if id == b"data" && channels > 0 && rate > 0 {
            return Ok((
                block
                    .chunks_exact(2 * channels)
                    .map(|x| i16::from_le_bytes([x[0], x[1]]) as f32 / 32768.)
                    .collect(),
                rate,
            ));
        }
        i += 8 + len + len % 2;
    }
    bail!("Não há dados de áudio.")
}

pub(crate) type Queue = Arc<Mutex<VecDeque<f32>>>;
// Measure only the mono speech actually submitted to the device. Audio
// waiting in the queue (including network buffering) is not yet audible.
fn render_speech<T: SizedSample + FromSample<f32>>(
    dst: &mut [T],
    data: &mut VecDeque<f32>,
    channels: usize,
    ratio: f64,
    phase: &mut f64,
    gain: f32,
) -> f32 {
    let mut peak = 0.0_f32;
    for frame in dst.chunks_exact_mut(channels) {
        let a = data.front().copied().unwrap_or_default();
        let b = data.get(1).copied().unwrap_or(a);
        let sample = (a + (b - a) * *phase as f32) * gain;
        frame.fill(T::from_sample(sample));
        peak = peak.max(sample.abs());
        *phase += ratio;
        while *phase >= 1. {
            data.pop_front();
            *phase -= 1.;
        }
    }
    peak
}
fn output<T: SizedSample + FromSample<f32>>(
    dev: &cpal::Device,
    cfg: &cpal::StreamConfig,
    queue: Queue,
    rate: u32,
    gain: f32,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream> {
    let ratio = rate as f64 / cfg.sample_rate.0 as f64;
    let channels = cfg.channels as usize;
    let mut phase = 0.;
    Ok(dev.build_output_stream(
        cfg,
        move |dst: &mut [T], _| {
            let peak = render_speech(
                dst,
                &mut queue.lock().unwrap(),
                channels,
                ratio,
                &mut phase,
                gain,
            );
            sky_orb::speech_output(peak);
        },
        move |_| failed.store(true, Ordering::Release),
        None,
    )?)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Contacting,
    Local,
    Retrying,
    Playing,
    Complete,
}
fn streamed(p: &Settings) -> bool {
    p.online || p.qwen
}
fn check_route(p: &Settings) -> Result<()> {
    ensure!(!(p.qwen && p.online), "Escolha apenas um provedor de voz.");
    Ok(())
}
pub(crate) fn play(
    text: &str,
    prefs: &Settings,
    cancel: &AtomicU64,
    ticket: u64,
    routine: Option<crate::fish::RoutineAudio>,
    status: impl Fn(Stage),
) -> Result<()> {
    let current = || cancel.load(Ordering::Acquire) == ticket;
    if !current() {
        return Ok(());
    }
    ensure!(
        prefs.volume > 0,
        "O volume do Sky Jarvis está em zero. Aumente em Voz e leitura."
    );
    check_route(prefs)?;
    let (samples, rate) = if streamed(prefs) {
        (vec![], 24000)
    } else {
        local_pcm(text, prefs)?
    };
    if !current() {
        return Ok(());
    }
    let dev = cpal::default_host()
        .default_output_device()
        .context("Sem dispositivo de saída.")?;
    let config = dev.default_output_config()?;
    let queue: Queue = Arc::new(Mutex::new(samples.into()));
    let gain = prefs.volume as f32 / 100.;
    let failed = Arc::new(AtomicBool::new(false));
    let healthy = || !failed.load(Ordering::Acquire);
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => output::<f32>(
            &dev,
            &config.into(),
            queue.clone(),
            rate,
            gain,
            failed.clone(),
        )?,
        cpal::SampleFormat::I16 => output::<i16>(
            &dev,
            &config.into(),
            queue.clone(),
            rate,
            gain,
            failed.clone(),
        )?,
        cpal::SampleFormat::U16 => output::<u16>(
            &dev,
            &config.into(),
            queue.clone(),
            rate,
            gain,
            failed.clone(),
        )?,
        _ => bail!("A saída de som não aceita esse formato."),
    };
    stream.play()?;
    let mut transmission = Ok(());
    if prefs.qwen {
        status(Stage::Local);
        let mut started = false;
        transmission = crate::qwen::synthesize(text, prefs, current, |pcm| {
            while queue.lock().unwrap().len() > 24000 * 4 && current() {
                ensure!(healthy(), "O Windows interrompeu o áudio.");
                std::thread::sleep(Duration::from_millis(12));
            }
            if current() {
                ensure!(healthy(), "O Windows interrompeu o áudio.");
                queue.lock().unwrap().extend(pcm);
                if !started {
                    status(Stage::Playing);
                    started = true;
                }
            }
            Ok(())
        });
    } else if prefs.online {
        if !current() {
            return Ok(());
        }
        if let Some(playback) = routine {
            playback.run(text, &queue, current, healthy, &status)?;
            if current() {
                std::thread::sleep(Duration::from_millis(120));
            }
            return Ok(());
        }
        status(Stage::Contacting);
        let network = crate::fish::stream(text, false)?;
        transmission = pump(&network.packets, &queue, current, healthy, &status);
        if transmission.is_err() && queue.lock().unwrap().is_empty() {
            return transmission;
        }
    } else {
        status(Stage::Playing);
    }
    let timeout = Instant::now() + Duration::from_secs(130);
    while current() && !queue.lock().unwrap().is_empty() {
        ensure!(healthy(), "O Windows interrompeu a saída de áudio.");
        ensure!(Instant::now() < timeout, "A saída de áudio não respondeu.");
        std::thread::sleep(Duration::from_millis(20));
    }
    if current() {
        std::thread::sleep(Duration::from_millis(140));
    }
    transmission
}

fn pump(
    packets: &std::sync::mpsc::Receiver<crate::fish::Packet>,
    queue: &Queue,
    current: impl Fn() -> bool,
    healthy: impl Fn() -> bool,
    status: impl Fn(Stage),
) -> Result<()> {
    use crate::fish::Packet;
    // Network reads can split a syllable into tiny packets. Hold just
    // 120 ms at 24 kHz before exposing samples to the device callback.
    const START_SAMPLES: usize = 2880;
    let mut priming = Some(Vec::new());
    let start = Instant::now();
    while current() {
        ensure!(healthy(), "O Windows interrompeu a saída de áudio.");
        ensure!(
            start.elapsed() < Duration::from_secs(130),
            "A transmissão de voz excedeu o tempo máximo."
        );
        match packets.recv_timeout(Duration::from_millis(40)) {
            Ok(Packet::Retry) => status(Stage::Retrying),
            Ok(Packet::Pcm(chunk)) => {
                if let Some(buffer) = &mut priming {
                    buffer.extend(chunk);
                    if buffer.len() >= START_SAMPLES {
                        queue.lock().unwrap().extend(std::mem::take(buffer));
                        priming = None;
                        status(Stage::Playing);
                    }
                } else {
                    queue.lock().unwrap().extend(chunk);
                }
            }
            Ok(Packet::End(result)) => {
                result?;
                if let Some(buffer) = priming
                    && !buffer.is_empty()
                    && current()
                {
                    queue.lock().unwrap().extend(buffer);
                    status(Stage::Playing);
                }
                break;
            }
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => bail!("A conexão de voz foi encerrada."),
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orb_follows_only_played_frames_after_resampling_and_volume() {
        let mut stereo = [0f32; 4];
        let mut queue = VecDeque::from([0., 0., -0.8, 0.]);
        let mut phase = 0.;
        let mut play = |gain| render_speech(&mut stereo, &mut queue, 2, 0.5, &mut phase, gain);
        assert_eq!(play(0.5), 0.); // A loud sample is still queued.
        assert_eq!(play(0.5), 0.2);
        assert_eq!(play(0.5), 0.4);
        assert_eq!(play(0.5), 0.);
        assert_eq!(play(0.5), 0.); // Empty stream.
        assert_eq!(stereo, [0.; 4]);
        queue.push_back(1.);
        assert_eq!(
            render_speech(&mut stereo, &mut queue, 2, 1., &mut phase, 0.),
            0.
        );
        assert_eq!(stereo, [0.; 4]);
    }
    use crate::fish::Packet;
    use std::{cell::RefCell, sync::mpsc};

    #[test]
    fn tiny_network_packets_do_not_start_an_empty_playback_buffer() {
        let (tx, rx) = mpsc::channel();
        for n in [120, 2800, 800, 4800] {
            tx.send(Packet::Pcm(vec![0.5; n])).unwrap();
        }
        tx.send(Packet::End(Ok(()))).unwrap();
        let queue = Queue::default();
        let started = RefCell::new(Vec::new());
        pump(
            &rx,
            &queue,
            || true,
            || true,
            |s| {
                if s == Stage::Playing {
                    started.borrow_mut().push(queue.lock().unwrap().len())
                }
            },
        )
        .unwrap();
        let loaded = started.into_inner();
        assert_eq!(loaded.len(), 1);
        assert!((2400..8520).contains(&loaded[0]));
        assert_eq!(queue.lock().unwrap().len(), 8520);
    }

    #[test]
    fn short_clip_flushes_once_but_cancelled_clip_stays_silent() {
        for active in [false, true] {
            let (tx, rx) = mpsc::channel();
            tx.send(Packet::Pcm(vec![0.25; 900])).unwrap();
            tx.send(Packet::End(Ok(()))).unwrap();
            let queue = Queue::default();
            pump(&rx, &queue, || active, || true, |_| {}).unwrap();
            assert_eq!(queue.lock().unwrap().len(), if active { 900 } else { 0 });
        }
    }
}

#[cfg(test)]
mod offline_routing {
    use super::*;
    #[test]
    fn qwen_must_stream_even_when_no_windows_voice_is_selected() {
        let s = Settings {
            qwen: true,
            ..Default::default()
        };
        assert!(streamed(&s));
        assert!(!streamed(&Settings::default()));
        assert!(streamed(&Settings {
            online: true,
            ..Default::default()
        }));
    }
    #[test]
    fn offline_selection_has_no_implicit_cloud_fallback() {
        let settings = Settings {
            qwen: true,
            online: true,
            ..Default::default()
        };
        assert!(check_route(&settings).is_err());
    }
}

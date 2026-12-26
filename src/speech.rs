//! Windows and optional Fish Audio synthesis. Never switch providers on failure.
use crate::settings::Settings;
use anyhow::{Context, Result, bail, ensure};
use cpal::{FromSample, SizedSample, traits::*};
use std::{
    collections::VecDeque,
    io::Read,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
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

type Queue = Arc<Mutex<VecDeque<f32>>>;
fn output<T: SizedSample + FromSample<f32>>(
    dev: &cpal::Device,
    cfg: &cpal::StreamConfig,
    queue: Queue,
    rate: u32,
    gain: f32,
) -> Result<cpal::Stream> {
    let ratio = rate as f64 / cfg.sample_rate.0 as f64;
    let channels = cfg.channels as usize;
    let mut phase = 0.;
    Ok(dev.build_output_stream(
        cfg,
        move |dst: &mut [T], _| {
            let mut data = queue.lock().unwrap();
            for frame in dst.chunks_exact_mut(channels) {
                let a = data.front().copied().unwrap_or_default();
                let b = data.get(1).copied().unwrap_or(a);
                frame.fill(T::from_sample((a + (b - a) * phase as f32) * gain));
                phase += ratio;
                while phase >= 1. {
                    data.pop_front();
                    phase -= 1.;
                }
            }
        },
        |_| {},
        None,
    )?)
}
pub fn online_configured() -> bool {
    ["FISH_AUDIO_API_KEY", "FISH_AUDIO_VOICE_ID"]
        .iter()
        .all(|n| std::env::var(n).is_ok_and(|s| !s.trim().is_empty()))
}
fn fish(text: &str) -> Result<Box<dyn Read + Send + Sync>> {
    ensure!(
        online_configured(),
        "Configure FISH_AUDIO_API_KEY e FISH_AUDIO_VOICE_ID."
    );
    let req = serde_json::json!({"text":text,"reference_id":std::env::var("FISH_AUDIO_VOICE_ID")?,
        "format":"pcm","sample_rate":24000,"latency":"balanced","chunk_length":110});
    let rsp = crate::model::https()?
        .redirects(0)
        .timeout_read(Duration::from_secs(10))
        .build()
        .post("https://api.fish.audio/v1/tts")
        .set("model", "s3-pro-free")
        .set(
            "Authorization",
            &format!("Bearer {}", std::env::var("FISH_AUDIO_API_KEY")?),
        )
        .set("Content-Type", "application/json")
        .set("Accept", "audio/pcm")
        .send_string(&req.to_string())
        .map_err(|_| {
            anyhow::anyhow!("A Fish Audio não respondeu. Confira a conexão, o modelo e a chave.")
        })?;
    ensure!(
        matches!(
            rsp.content_type(),
            "audio/pcm" | "audio/x-pcm" | "audio/raw" | "application/octet-stream"
        ),
        "A Fish Audio não retornou PCM."
    );
    Ok(rsp.into_reader())
}
pub fn play(text: &str, prefs: &Settings, cancel: &AtomicU64, ticket: u64) -> Result<()> {
    let current = || cancel.load(Ordering::Acquire) == ticket;
    if !current() {
        return Ok(());
    }
    let (samples, rate, source) = if prefs.online {
        (vec![], 24000, Some(fish(text)?))
    } else {
        let (audio, hz) = local_pcm(text, prefs)?;
        (audio, hz, None)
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
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => output::<f32>(&dev, &config.into(), queue.clone(), rate, gain)?,
        cpal::SampleFormat::I16 => output::<i16>(&dev, &config.into(), queue.clone(), rate, gain)?,
        cpal::SampleFormat::U16 => output::<u16>(&dev, &config.into(), queue.clone(), rate, gain)?,
        _ => bail!("A saída de som não aceita esse formato."),
    };
    stream.play()?;
    if let Some(mut input) = source {
        let mut buf = [0; 8192];
        let mut offset = 0;
        let mut total = 0;
        while current() {
            let n = input.read(&mut buf[offset..])?;
            if n == 0 {
                break;
            }
            total += n;
            ensure!(total <= 6_000_000, "Resposta de áudio excedeu o limite.");
            let end = offset + n;
            queue.lock().unwrap().extend(
                buf[..end]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.),
            );
            offset = end % 2;
            buf[0] = buf[end - 1];
        }
    }
    let timeout = Instant::now() + Duration::from_secs(130);
    while current() && !queue.lock().unwrap().is_empty() {
        ensure!(Instant::now() < timeout, "A saída de áudio não respondeu.");
        std::thread::sleep(Duration::from_millis(20));
    }
    if current() {
        std::thread::sleep(Duration::from_millis(140));
    }
    Ok(())
}

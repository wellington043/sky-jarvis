//! One stream for all online cards. The playback cursor counts actual PCM, never silence.
use super::*;
use crate::{
    commands::clean,
    routines::{Block, Item},
    settings::Settings,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    collections::BTreeMap,
    io::BufRead,
    sync::{Mutex, Weak, atomic::AtomicUsize},
    time::Instant,
};
const RATE: usize = 24000;
const MAX: usize = RATE * 600;
type Anchor = Vec<String>;
#[derive(Default)]
struct Marks {
    chunks: BTreeMap<u32, Vec<(String, usize)>>,
    carry: Option<u8>,
}
#[derive(Clone)]
pub(crate) struct Report {
    cards: Arc<Vec<usize>>,
    reusable: bool,
    anchors: Arc<Vec<Anchor>>,
    weights: Arc<Vec<usize>>,
    inner: Arc<Mutex<Data>>,
}
#[derive(Default)]
struct Data {
    launched: bool,
    audio: Zeroizing<Vec<f32>>,
    cuts: Vec<Option<usize>>,
    done: Option<Result<(), String>>,
    estimated: bool,
}

fn anchor(text: &str) -> Anchor {
    clean(text)
        .split_whitespace()
        .take(6)
        .map(str::to_owned)
        .collect()
}
impl Report {
    pub(crate) fn compose(items: &[Item], prefs: &Settings) -> (String, Self) {
        let mut text = String::new();
        let mut cards = vec![];
        let mut anchors = vec![];
        let mut weights = vec![];
        let mut reusable = true;
        let mut news = 0;
        for (index, item) in items.iter().enumerate() {
            if !prefs.online || item.failed || item.speech.trim().is_empty() {
                continue;
            }
            if item.block == Block::Agenda {
                if !prefs.calendar_speak || !prefs.calendar_online {
                    continue;
                }
                reusable = false;
            }
            let speech = item.speech.trim();
            let line = match item.block {
                Block::Greeting if items.len() > 1 => {
                    format!("{speech} Aqui está o seu resumo do dia.")
                }
                Block::Today => format!("Vamos ao clima. {speech}"),
                Block::Dollar => format!("Agora, o câmbio. {speech}"),
                Block::Euro => format!(
                    "O euro está {}",
                    speech.strip_prefix("Euro ").unwrap_or(speech)
                ),
                Block::Bitcoin => format!("Em criptomoedas, {speech}"),
                Block::News => {
                    news += 1;
                    let intro = match news {
                        1 => "Agora, as notícias de tecnologia.",
                        2 => "Em outra notícia,",
                        _ => "E para fechar as notícias,",
                    };
                    format!(
                        "{intro} {}",
                        speech.strip_prefix("Em tecnologia, ").unwrap_or(speech)
                    )
                }
                Block::Agenda
                    if !speech.starts_with("Na sua agenda.") && !speech.starts_with("Você não") =>
                {
                    format!("Outro compromisso. {speech}")
                }
                _ => speech.into(),
            };
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&line);
            cards.push(index);
            anchors.push(anchor(&line));
            weights.push(line.split_whitespace().count().max(1));
        }
        if cards.len() > 1 && cards.last() == items.len().checked_sub(1).as_ref() {
            text.push_str(" Resumo concluído.");
        }
        let mut cuts = vec![None; cards.len()];
        if let Some(first) = cuts.first_mut() {
            *first = Some(0);
        }
        (
            text,
            Self {
                cards: Arc::new(cards),
                reusable,
                anchors: Arc::new(anchors),
                weights: Arc::new(weights),
                inner: Arc::new(Mutex::new(Data {
                    cuts,
                    ..Default::default()
                })),
            },
        )
    }
    pub(crate) fn contains(&self, card: usize) -> bool {
        self.cards.contains(&card)
    }
    pub(crate) fn run_end(&self, card: usize) -> usize {
        let mut end = card;
        while self.contains(end) {
            end += 1;
        }
        end
    }
    pub(crate) fn playback(&self, card: usize) -> Playback {
        Playback {
            report: self.clone(),
            card,
            position: Arc::new(AtomicUsize::new(card)),
        }
    }
    pub(crate) fn estimated(&self) -> bool {
        self.inner.lock().unwrap().estimated
    }
}

#[derive(serde::Deserialize)]
struct Event {
    audio_base64: Option<String>,
    #[serde(default)]
    chunk_seq: u32,
    #[serde(default)]
    chunk_audio_offset_sec: f64,
    alignment: Option<Alignment>,
    error: Option<serde_json::Value>,
}
#[derive(serde::Deserialize)]
struct Alignment {
    segments: Vec<Word>,
}
#[derive(serde::Deserialize)]
struct Word {
    text: String,
    start: f64,
}
impl Marks {
    fn event(&mut self, line: &str) -> Result<Vec<f32>> {
        use base64::engine::general_purpose::STANDARD_NO_PAD;
        let e: Event =
            serde_json::from_str(line).map_err(|_| anyhow::anyhow!("Evento de voz inválido."))?;
        ensure!(e.error.is_none(), "O serviço interrompeu a narração.");
        if let Some(a) = e.alignment {
            let mut chunk = vec![];
            for word in a.segments {
                let t = e.chunk_audio_offset_sec + word.start;
                if !(0.0..=600.0).contains(&t) {
                    continue;
                }
                for token in clean(&word.text).split_whitespace() {
                    chunk.push((token.to_owned(), (t * RATE as f64).round() as usize));
                }
            }
            self.chunks.insert(e.chunk_seq, chunk);
        }
        let audio = e.audio_base64.as_deref().unwrap_or_default();
        let bytes = STANDARD
            .decode(audio)
            .or_else(|_| STANDARD_NO_PAD.decode(audio))
            .map_err(|_| anyhow::anyhow!("Falha na leitura do áudio da rotina."))?;
        let mut samples = Vec::with_capacity(bytes.len() / 2 + 1);
        for byte in bytes {
            if let Some(first) = self.carry.take() {
                samples.push(i16::from_le_bytes([first, byte]) as f32 / 32768.);
            } else {
                self.carry = Some(byte);
            }
        }
        Ok(samples)
    }
    fn locate(&self, anchors: &[Anchor]) -> Vec<Option<usize>> {
        let words: Vec<_> = self.chunks.values().flatten().collect();
        let mut from = usize::from(!words.is_empty());
        let mut cuts = vec![None; anchors.len()];
        for (i, target) in anchors.iter().enumerate() {
            if i == 0 {
                cuts[i] = Some(0);
                // Do not match an introduction inside the opening words, even
                // when only part of the greeting has arrived.
                from = from.max(
                    words
                        .iter()
                        .zip(target)
                        .take_while(|(a, b)| a.0 == **b)
                        .count(),
                );
                continue;
            }
            // A number, currency or date may be spoken in expanded form. Prefer
            // a full prefix, then use the shorter introductory words in order.
            for count in (2..=target.len()).rev() {
                if let Some(pos) = words[from..]
                    .windows(count)
                    .position(|w| w.iter().zip(target).all(|(a, b)| a.0 == *b))
                {
                    let at = from + pos;
                    if words[at].1 > 0 {
                        cuts[i] = Some(words[at].1);
                        from = at + count;
                        break;
                    }
                }
            }
        }
        cuts
    }
}

// Interpolate only between reliable boundaries once the final PCM length is known.
fn fill(cuts: &mut [Option<usize>], weights: &[usize], total: usize) {
    let mut start = 0;
    let mut last = 0;
    for i in 1..=cuts.len() {
        let end = if i == cuts.len() {
            total
        } else if let Some(t) = cuts[i]
            && t > last
            && t < total
        {
            t
        } else {
            cuts[i] = None;
            continue;
        };
        let sum = weights[start..i].iter().sum::<usize>().max(1);
        let mut units = 0;
        for j in start + 1..i {
            units += weights[j - 1];
            cuts[j] = Some(last + (end - last) * units / sum);
        }
        start = i;
        last = end;
    }
}

fn receive(
    reader: impl Read,
    shared: &Weak<Mutex<Data>>,
    anchors: &[Anchor],
    weights: &[usize],
) -> Result<()> {
    let mut stream = std::io::BufReader::new(reader).take(160 * 1024 * 1024);
    let mut marks = Marks::default();
    let mut line = Zeroizing::new(String::new());
    let started = Instant::now();
    loop {
        if shared.strong_count() == 0 {
            return Ok(());
        }
        ensure!(
            started.elapsed().as_secs() < 600,
            "Tempo de narração excedido."
        );
        line.clear();
        let n = stream
            .by_ref()
            .take(8 * 1024 * 1024)
            .read_line(&mut line)
            .map_err(|e| Problem::from_io(&e))?;
        if n == 0 {
            break;
        }
        ensure!(n < 8 * 1024 * 1024, "Pacote de áudio muito grande.");
        let Some(body) = line.trim().strip_prefix("data:").map(str::trim) else {
            continue;
        };
        if body == "[DONE]" {
            break;
        }
        if body.is_empty() {
            continue;
        }
        let samples = marks.event(body)?;
        let Some(shared) = shared.upgrade() else {
            return Ok(());
        };
        let mut cuts = marks.locate(anchors);
        // A later known start gives an upper bound for any missing starts
        // before it. Recalculate on every corrected snapshot.
        let mut estimated = false;
        if let Some((i, &Some(end))) = cuts.iter().enumerate().rfind(|(_, v)| v.is_some())
            && cuts[..i].contains(&None)
        {
            fill(&mut cuts[..i], &weights[..i], end);
            estimated = true;
        }
        let mut data = shared.lock().unwrap();
        ensure!(
            data.audio.len() + samples.len() <= MAX,
            "O resumo excedeu dez minutos de áudio."
        );
        data.audio.extend(samples);
        data.cuts = cuts;
        data.estimated = estimated;
    }
    ensure!(
        marks.carry.is_none() && stream.limit() > 0,
        "O áudio da rotina chegou incompleto."
    );
    if let Some(shared) = shared.upgrade() {
        let mut data = shared.lock().unwrap();
        let len = data.audio.len();
        ensure!(len > 0, "A Fish Audio não devolveu áudio.");
        let provided = data.cuts.clone();
        fill(&mut data.cuts, weights, len);
        data.estimated |= data.cuts != provided;
    }
    Ok(())
}

impl Report {
    fn start(&self, text: &str) -> Result<()> {
        let mut state = self.inner.lock().unwrap();
        if state.launched {
            return Ok(());
        }
        let c = read(&settings::home().join(FILE))?
            .map(Ok)
            .unwrap_or_else(from_env)?;
        let key = self
            .reusable
            .then(|| c.cache_key(&format!("timeline-v1 {text}")));
        let shared = Arc::downgrade(&self.inner);
        let anchors = self.anchors.clone();
        let weights = self.weights.clone();
        let text = Zeroizing::new(text.to_owned());
        std::thread::Builder::new()
            .name("fish-report".into())
            .spawn(move || {
                let mut pool = POOL.lock().unwrap_or_else(|e| e.into_inner());
                if shared.strong_count() == 0 {
                    return;
                }
                if let Some(id) = key
                    && let Some(samples) = pool.get(id)
                    && let Some(clip) = pool.entries.iter().find(|v| v.id == id)
                    && clip.marks.len() == anchors.len()
                {
                    if let Some(shared) = shared.upgrade() {
                        let mut data = shared.lock().unwrap();
                        data.audio = Zeroizing::new(samples);
                        data.estimated = clip.estimated;
                        data.cuts = clip.marks.clone();
                        data.done = Some(Ok(()));
                    }
                    return;
                }
                let result = (|| -> Result<()> {
                    let header = Zeroizing::new(format!("Bearer {}", c.key.as_str()));
                    let mut body = c.request(&text);
                    body["language"] = "pt-BR".into();
                    body["latency"] = "low".into();
                    let client = crate::model::https()?
                        .redirects(0)
                        .timeout_connect(Duration::from_secs(5))
                        .timeout_read(Duration::from_secs(22))
                        .timeout_write(Duration::from_secs(6))
                        .build();
                    let response = client
                        .post("https://api.fish.audio/v1/tts/stream/with-timestamp")
                        .set("model", "s3-pro-free")
                        .set("Authorization", &header)
                        .set("Content-Type", "application/json")
                        .set("Accept", "text/event-stream")
                        .send_string(&body.to_string())
                        .map_err(Problem::from_http)?;
                    ensure!(
                        response.status() == 200 && response.content_type() == "text/event-stream",
                        "A Fish Audio não retornou o fluxo com marcações."
                    );
                    receive(response.into_reader(), &shared, &anchors, &weights)
                })();
                if let Some(shared) = shared.upgrade() {
                    let mut data = shared.lock().unwrap();
                    if result.is_ok()
                        && let Some(id) = key
                        && data.audio.len() <= Cache::CAP
                    {
                        pool.put(id, Zeroizing::new(data.audio.to_vec()));
                        if let Some(entry) = pool.entries.back_mut()
                            && entry.id == id
                        {
                            entry.marks = data.cuts.clone();
                            entry.estimated = data.estimated;
                        }
                    }
                    data.done = Some(result.map_err(|e| e.to_string()));
                }
            })?;
        state.launched = true;
        Ok(())
    }
}

pub(crate) struct Playback {
    report: Report,
    card: usize,
    pub position: Arc<AtomicUsize>,
}
impl Playback {
    // The device callback drains real samples only. Network stalls leave this
    // cursor stationary, even as the output device keeps rendering silence.
    pub fn run(
        &self,
        text: &str,
        queue: &crate::speech::Queue,
        current: impl Fn() -> bool,
        healthy: impl Fn() -> bool,
        status: impl Fn(crate::speech::Stage),
    ) -> Result<()> {
        use crate::speech::Stage;
        status(Stage::Contacting);
        self.report.start(text)?;
        let cards = &self.report.cards;
        let first = cards
            .iter()
            .position(|&i| i == self.card)
            .context("Cartão indisponível.")?;
        let end = self.report.run_end(self.card);
        let after = first + end - self.card;
        let mut cursor = None;
        let mut playing = false;
        let started = Instant::now();
        while current() {
            ensure!(healthy(), "O Windows interrompeu a saída de áudio.");
            ensure!(
                started.elapsed() < Duration::from_secs(660),
                "Tempo de reprodução esgotado."
            );
            {
                let data = self.report.inner.lock().unwrap();
                if let Some(Err(problem)) = &data.done {
                    bail!("{problem}")
                }
                let bound = if after == cards.len() {
                    Some(data.audio.len())
                } else {
                    data.cuts[after]
                };
                if let (Some(base), Some(limit)) = (data.cuts[first], bound) {
                    let sent = cursor.get_or_insert(base);
                    let mut samples = queue.lock().unwrap();
                    let played = sent.saturating_sub(samples.len());
                    for (i, &card) in cards.iter().enumerate().take(after).skip(first + 1) {
                        if data.cuts[i].is_some_and(|at| at <= played) {
                            self.position.fetch_max(card, Ordering::Release);
                        }
                    }
                    let until = limit.min(data.audio.len()).min(played + RATE / 2);
                    if until > *sent && (playing || until - *sent >= 2880 || data.done.is_some()) {
                        samples.extend(&data.audio[*sent..until]);
                        *sent = until;
                        if !playing {
                            status(Stage::Playing);
                            playing = true;
                        }
                    }
                    if *sent >= limit
                        && samples.is_empty()
                        && (after < cards.len() || data.done.is_some())
                    {
                        return Ok(());
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(12));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn card(b: Block, s: &str) -> Item {
        Item {
            block: b,
            speech: s.into(),
            detail: "Nunca narrar o detalhe bruto".into(),
            value: String::new(),
            link: None,
            stamp: String::new(),
            failed: false,
        }
    }
    #[test]
    fn combines_only_permitted_speech_in_display_order() {
        let items = [
            card(Block::Greeting, "Bom dia, senhor."),
            card(Block::Agenda, "Reunião confidencial."),
            card(Block::Dollar, "Dólar a seis reais."),
        ];
        let mut p = Settings {
            online: true,
            calendar_speak: true,
            calendar_online: false,
            ..Default::default()
        };
        let (script, r) = Report::compose(&items, &p);
        assert!(script.starts_with("Bom dia") && script.contains("seis reais"));
        assert!(!script.contains("confidencial") && !script.contains("detalhe"));
        assert_eq!(r.cards.as_slice(), [0, 2]);
        assert_eq!(r.run_end(0), 1);
        p.calendar_online = true;
        let (script, r) = Report::compose(&items, &p);
        assert!(script.contains("confidencial"));
        assert!(!r.reusable);
        assert_eq!(r.run_end(0), 3);
        p.calendar_speak = false;
        assert!(!Report::compose(&items, &p).0.contains("confidencial"));
    }

    #[test]
    fn newest_alignment_replaces_old_snapshot_and_offsets_follow_pcm() {
        let mut marks = Marks::default();
        let plan = vec![anchor("Bom dia."), anchor("Hoje é segunda.")];
        let mut audio = Vec::new();
        for event in [
            r#"{"audio_base64":"AEA=","alignment":null}"#,
            r#"{"chunk_seq":0,"alignment":{"segments":[{"text":"Bom dia","start":0.0}]}}"#,
            r#"{"chunk_seq":1,"chunk_audio_offset_sec":1.5,"alignment":{"segments":[{"text":"Hoje é","start":0.2}]}}"#,
            r#"{"chunk_seq":1,"chunk_audio_offset_sec":1.5,"audio_base64":"AIA=","alignment":{"segments":[{"text":"Hoje é","start":0.5}]}}"#,
        ] {
            audio.extend(marks.event(event).unwrap());
        }
        assert_eq!(audio, [0.5, -1.0]);
        assert_eq!(marks.locate(&plan), vec![Some(0), Some(48000)]);
        assert!(marks.event(r#"{"audio_base64":"!"}"#).is_err());
    }

    #[test]
    fn estimates_unmarked_times_without_reordering() {
        let mut cuts = vec![Some(0), None, Some(60000), None];
        fill(&mut cuts, &[1, 2, 3, 3], 120000);
        assert_eq!(cuts, vec![Some(0), Some(20000), Some(60000), Some(90000)]);
    }

    #[test]
    fn cards_follow_consumed_pcm_during_stalls_and_replays() {
        let (script, report) = Report::compose(
            &[
                card(Block::Greeting, "Bom dia."),
                card(Block::Clock, "Hoje é sexta-feira."),
            ],
            &Settings {
                online: true,
                ..Default::default()
            },
        );
        let shared = Arc::downgrade(&report.inner);
        // Preload a short synthetic stream. No service, sound card or wall clock.
        let packet = serde_json::json!({
            "audio_base64":STANDARD.encode([0u8, 32].repeat(6000)),
            "alignment":{"segments":[{"text":"Bom dia","start":0.0},{"text":"Hoje é","start":0.25}]}
        });
        let second = serde_json::json!({"audio_base64":STANDARD.encode([0u8, 64].repeat(6000)), "alignment":null});
        let stream =
            format!("event: message\ndata: {packet}\n\ndata: {second}\n\ndata: [DONE]\n\n");
        receive(stream.as_bytes(), &shared, &report.anchors, &report.weights).unwrap();
        {
            let mut state = report.inner.lock().unwrap();
            assert!(!state.estimated);
            assert_eq!(state.cuts, [Some(0), Some(6000)]);
            state.launched = true;
            state.done = Some(Ok(()));
        }
        let playback = report.playback(0);
        let queue = crate::speech::Queue::default();
        let step = std::cell::Cell::new(0);
        playback
            .run(
                &script,
                &queue,
                || true,
                || {
                    let mut q = queue.lock().unwrap();
                    let current = playback.position.load(Ordering::Acquire);
                    let count = step.get();
                    step.set(count + 1);
                    match count {
                        0 => assert!(q.is_empty()),
                        1 => {
                            assert_eq!(q.len(), 12000);
                            assert_eq!(current, 0);
                        }
                        2 => {
                            assert_eq!(current, 0);
                            q.drain(..5999);
                        }
                        3 => {
                            assert_eq!(current, 0);
                            q.pop_front();
                        }
                        4 => {
                            assert_eq!(current, 1);
                            q.clear();
                        }
                        _ => panic!("expected playback to finish"),
                    }
                    true
                },
                |_| {},
            )
            .unwrap();
        assert_eq!(step.get(), 5);
        // Seeking and repeating must reuse the same stream from the right sample.
        for _ in 0..2 {
            let replay = report.playback(1);
            let copied = std::cell::Cell::new(0);
            replay
                .run(
                    &script,
                    &queue,
                    || true,
                    || {
                        let mut q = queue.lock().unwrap();
                        if !q.is_empty() {
                            assert_eq!(q.len(), 6000);
                            assert!(q.iter().all(|&x| x == 0.5));
                            copied.set(q.len());
                            q.clear();
                        }
                        true
                    },
                    |_| {},
                )
                .unwrap();
            assert_eq!(copied.get(), 6000);
        }
    }

    #[test]
    fn incomplete_stream_and_provider_error_do_not_return_success() {
        for s in [
            "data: {\"audio_base64\":\"AA==\"}\n\n",
            "data: {\"error\":\"unavailable\"}\n",
            "data: [DONE]\n",
        ] {
            let state = Arc::new(Mutex::new(Data::default()));
            assert!(receive(s.as_bytes(), &Arc::downgrade(&state), &[], &[]).is_err());
        }
    }
    #[test]
    fn adjacent_exchange_cards_do_not_reuse_the_first_timestamp() {
        let mut marks = Marks::default();
        let plan = vec![
            anchor("Na cotação, Dólar a seis reais."),
            anchor("Na cotação, Euro a sete reais."),
        ];
        marks.event(r#"{"audio_base64":null,"alignment":{"segments":[{"text":"Na cotação Dólar","start":0.12},{"text":"Na cotação","start":2.5}]}}"#).unwrap();
        assert_eq!(marks.locate(&plan), vec![Some(0), Some(60000)]);
    }

    #[test]
    fn a_partial_greeting_cannot_advance_to_weather_or_the_news() {
        let items = [
            card(Block::Greeting, "Bom dia, senhor."),
            card(Block::Clock, "Hoje é sexta-feira."),
            card(Block::Today, "Em uma cidade, agora faz 19 graus."),
            card(Block::Dollar, "Dólar a 5,44 reais."),
            card(Block::News, "Em tecnologia, segundo o jornal, notícia um."),
            card(Block::News, "segundo o portal, notícia dois."),
            card(Block::News, "segundo o jornal, notícia três."),
            card(Block::Agenda, "Na sua agenda. Às nove, encontro."),
        ];
        let (script, report) = Report::compose(
            &items,
            &Settings {
                online: true,
                calendar_speak: true,
                calendar_online: true,
                ..Default::default()
            },
        );
        let mut marks = Marks::default();
        marks.event(r#"{"chunk_seq":0,"alignment":{"segments":[{"text":"Bom dia senhor","start":0.0},{"text":"Aqui está o seu resumo do dia","start":1.0}]}}"#).unwrap();
        assert_eq!(
            marks.locate(&[
                anchor("Bom dia senhor aqui está o seu resumo"),
                anchor("Aqui está outra coisa")
            ]),
            [Some(0), None]
        );
        assert!(
            marks.locate(&report.anchors)[1..]
                .iter()
                .all(Option::is_none)
        );
        assert!(script.ends_with("Resumo concluído."));
        assert_eq!(script.matches("notícia três").count(), 1);
        for (i, lead) in [
            "Hoje é",
            "Vamos ao clima",
            "Agora o câmbio",
            "Agora as notícias",
            "Em outra notícia",
            "E para fechar",
            "Na sua agenda",
        ]
        .iter()
        .enumerate()
        {
            let n = i + 1;
            marks.event(&serde_json::json!({"chunk_seq":n,"chunk_audio_offset_sec":n*3,"alignment":{"segments":[{"text":lead,"start":0.0}]}}).to_string()).unwrap();
            let cuts = marks.locate(&report.anchors);
            assert_eq!(cuts[n], Some(n * 3 * RATE));
            assert!(cuts[n + 1..].iter().all(Option::is_none));
        }
    }
}

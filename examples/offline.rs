//! Explicit smoke check without recording, playing sound or controlling Skydive.
use sky_jarvis::{
    commands::{Command, classify},
    model::Recognizer,
    queries::{self, Currency, Query},
    settings::Settings,
    speech,
};
fn main() -> anyhow::Result<()> {
    speech::in_apartment(|| {
        let recognizer = Recognizer::load()?;
        let prefs = Settings::default();
        let mut hits = 0;
        let cases = [
            ("Bom dia, Jarvis!", None),
            ("Jarvis, bom dia!", None),
            ("Ei, Jarvis!", None),
            ("Jarvis!", None),
            ("Parar.", None),
            ("Chega Jarvis.", None),
            (
                "Jarvis, como está o tempo hoje?",
                Some(Query::Weather { tomorrow: false }),
            ),
            (
                "Jarvis, vai chover amanhã?",
                Some(Query::Weather { tomorrow: true }),
            ),
            (
                "Jarvis, quanto está o dólar?",
                Some(Query::Rate(Currency::Dollar)),
            ),
            (
                "Jarvis, cotação do euro.",
                Some(Query::Rate(Currency::Euro)),
            ),
            (
                "Jarvis, quanto vale o bitcoin?",
                Some(Query::Rate(Currency::Bitcoin)),
            ),
        ];
        for (phrase, query) in cases {
            let (pcm, rate) = speech::local_pcm(phrase, &prefs)?;
            let mut samples = vec![0.; 3200];
            samples.extend(
                (0..pcm.len() * 16000 / rate as usize).map(|i| pcm[i * rate as usize / 16000]),
            );
            samples.extend(vec![0.; 16000]);
            let mut detector = sky_jarvis::audio::Segmenter::commands(prefs.sensitivity);
            let clip = samples
                .as_chunks::<480>()
                .0
                .iter()
                .find_map(|frame| detector.push(frame))
                .expect("No speech detected");
            let result = recognizer.recognize(&clip);
            println!("{phrase} -> {result}");
            let book = sky_jarvis::routines::Book::default();
            if book.find(phrase, "Jarvis").is_some() {
                assert!(book.find(&result, "Jarvis").is_some(), "{result}");
                hits += 1;
            } else if query.is_some() {
                assert_eq!(queries::recognize(&result, "Jarvis"), query, "{result}");
                hits += 1;
            } else if classify(&result, "Jarvis") != Command::Other
                && classify(&result, "Jarvis") == classify(phrase, "Jarvis")
            {
                hits += 1;
            }
        }
        assert_eq!(hits, cases.len(), "Synthetic voice recognition");
        Ok(())
    })
}

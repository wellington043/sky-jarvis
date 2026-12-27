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
            ("Responda dizendo que não vou poder ir hoje.", None),
            ("Confirmar envio.", None),
            ("Corrigir.", None),
            ("Cancelar.", None),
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
        use sky_jarvis::messages::{Choice, Dialog, Notice};
        let mut dialog = Dialog::new(Notice::demo(), true, false);
        for (idx, (phrase, query)) in cases.into_iter().enumerate() {
            let (pcm, rate) = speech::local_pcm(phrase, &prefs)?;
            let mut samples = vec![0.; 3200];
            samples.extend(
                (0..pcm.len() * 16000 / rate as usize).map(|i| pcm[i * rate as usize / 16000]),
            );
            samples.extend(vec![0.; 16000]);
            let mut detector = if idx < 4 {
                sky_jarvis::audio::Segmenter::dictation(prefs.sensitivity)
            } else {
                sky_jarvis::audio::Segmenter::commands(prefs.sensitivity)
            };
            let clip = samples
                .as_chunks::<480>()
                .0
                .iter()
                .find_map(|frame| detector.push(frame))
                .expect("No speech detected");
            let result = recognizer.recognize(&clip);
            println!("{phrase} -> {result}");
            if idx < 4 {
                let c = dialog.voice(&result);
                if idx == 0 {
                    assert_eq!(c, dialog.voice(phrase));
                    assert!(dialog.transition(c));
                } else {
                    assert_eq!(
                        c,
                        [Choice::Confirm, Choice::Dictate, Choice::Cancel][idx - 1]
                    );
                }
                hits += 1;
                continue;
            }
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

//! Explicit smoke check without recording, playing sound or controlling Skydive.
use sky_jarvis::{
    commands::{Command, classify},
    model::Recognizer,
    settings::Settings,
    speech,
};
fn main() -> anyhow::Result<()> {
    speech::in_apartment(|| {
        let recognizer = Recognizer::load()?;
        let prefs = Settings::default();
        let mut hits = 0;
        for phrase in ["Ei, Jarvis!", "Jarvis!", "Parar.", "Chega Jarvis."] {
            let (pcm, rate) = speech::local_pcm(phrase, &prefs)?;
            let mut samples = vec![0.; 3200];
            samples.extend(
                (0..pcm.len() * 16000 / rate as usize).map(|i| pcm[i * rate as usize / 16000]),
            );
            samples.extend(vec![0.; 6000]);
            let mut detector = sky_jarvis::audio::Segmenter::new(prefs.sensitivity);
            samples.extend(vec![0.; 4800]);
            let clip = samples
                .as_chunks::<480>()
                .0
                .iter()
                .find_map(|frame| detector.push(frame))
                .expect("No speech detected");
            let result = recognizer.recognize(&clip);
            println!("{phrase} -> {result}");
            if classify(&result, "Jarvis") != Command::Other
                && classify(&result, "Jarvis") == classify(phrase, "Jarvis")
            {
                hits += 1;
            }
        }
        assert!(hits == 4, "Only {hits} of 4 synthetic commands matched");
        Ok(())
    })
}

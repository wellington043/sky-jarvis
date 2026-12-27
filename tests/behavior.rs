use sky_jarvis::audio::{Segmenter, signature, similar};
use sky_jarvis::commands::{Command, classify, clean, speakable, stable};
use sky_jarvis::settings::Settings;

#[test]
fn exact_phrases_only() {
    for text in [
        "Jarvis",
        "Ei, Jarvis!",
        "Járvis.",
        "Javis",
        "Jarvis, está aí?",
    ] {
        assert_eq!(classify(text, "Jarvis"), Command::Wake);
    }
    for text in [
        "Parar",
        "Chega Jarvis",
        "Encerrar, Jarvis",
        "Jarvis, parar",
        "Parar, Jarvis!",
        "Pode descansar, Jarvis",
        "Tchau Jarvis",
    ] {
        assert_eq!(classify(text, "Jarvis"), Command::Mute);
    }
    for text in [
        "Não quero parar agora",
        "Jarvis, parar o vídeo",
        "Chega de falar, Jarvis",
        "parar 2",
        "já vi",
    ] {
        assert_eq!(classify(text, "Jarvis"), Command::Other);
    }
    assert_eq!(clean("  EI!  SáBiá.  "), "ei sabia");
    assert_eq!(classify("Ei Sabiá!", "Sabiá"), Command::Wake);
    assert_eq!(classify("Jarvis", "Sabiá"), Command::Other);
}

#[test]
fn a_mute_cannot_pause_local_listening() {
    assert_eq!(
        classify("Jarvis", "Jarvis").allowed(true, false),
        Command::Wake
    );
    assert_eq!(
        classify("Parar", "Jarvis").allowed(true, true),
        Command::Mute
    );
    assert_eq!(
        classify("Jarvis", "Jarvis").allowed(true, true),
        Command::Other
    );
    for cmd in [Command::Wake, Command::Mute] {
        assert_eq!(cmd.allowed(false, false), Command::Other);
    }
}

#[test]
fn reply_filter_and_incremental_reading() {
    assert_eq!(
        speakable("Voz: Tudo pronto.", true).as_deref(),
        Some("Tudo pronto.")
    );
    assert_eq!(speakable("Resposta comum", true), None);
    assert_eq!(speakable("Voz: senha de acesso", false), None);
    assert_eq!(speakable("Voz: 123.456.789-01", false), None);
    assert_eq!(
        speakable("Temos 3 dias.", false).as_deref(),
        Some("Temos 3 dias.")
    );
    assert_eq!(stable("Tudo certo.", "Tudo certo."), None);
    assert_eq!(
        stable("Tudo certo.", "Tudo certo. Outra frase.").as_deref(),
        Some("Outra frase.")
    );
}

#[test]
fn fresh_install_has_no_personal_identifiers() {
    let prefs = Settings::default();
    assert!(prefs.device.is_empty() && prefs.voice.is_empty());
    assert!(!prefs.online && !prefs.read && prefs.marked);
    assert_eq!(prefs.wake, "Jarvis");
}

#[test]
fn energy_gate_segments_16khz_and_filters_noise() {
    let mut detector = Segmenter::new(0.01);
    let mut result = vec![];
    for (frames, level) in [(10, 0.001), (14, 0.1), (20, 0.0)] {
        for _ in 0..frames {
            if let Some(clip) = detector.push(&[level; 480]) {
                result.push(clip);
            }
        }
    }
    assert_eq!(result.len(), 1);
    assert!(result[0].len() >= 14 * 480);
    assert!(signature(&vec![0.; 16000]).is_none());
}

#[test]
fn training_compares_local_features() {
    let example = |freq: f32| {
        signature(
            &(0..12000)
                .map(|i| (i as f32 * freq * std::f32::consts::TAU / 16000.).sin() * 0.5)
                .collect::<Vec<_>>(),
        )
        .unwrap()
    };
    let a = example(220.);
    let b = example(1800.);
    assert!(similar(&a, &[a.clone(), a.clone()]));
    assert!(!similar(&b, &[a.clone(), a]));
}

#[test]
fn continuous_noise_is_discarded_until_quiet() {
    let mut d = Segmenter::new(0.01);
    for _ in 0..350 {
        assert!(d.push(&[0.12; 480]).is_none());
    }
    for _ in 0..30 {
        assert!(d.push(&[0.; 480]).is_none());
    }
    for _ in 0..10 {
        assert!(d.push(&[0.12; 480]).is_none());
    }
    assert!((0..20).filter_map(|_| d.push(&[0.; 480])).count() == 1);
}

#[test]
fn profile_is_optional_and_cannot_override_stop_or_sentences() {
    use sky_jarvis::{engine::detect, settings::Training};
    let prefs = Settings::default();
    let clip = (0..12000)
        .map(|i| (0.32 * i as f32).sin() * 0.4)
        .collect::<Vec<_>>();
    let mut train = Training {
        name: "Jarvis".into(),
        samples: vec![signature(&clip).unwrap(); 5],
    };
    assert_eq!(detect("", &clip, &prefs, &train), (Command::Wake, true));
    assert_eq!(
        detect("parar", &clip, &prefs, &train),
        (Command::Mute, false)
    );
    assert_eq!(
        detect("não", &clip, &prefs, &train),
        (Command::Other, false)
    );
    assert_eq!(
        detect("Não pare a música", &clip, &prefs, &train),
        (Command::Other, false)
    );
    train.samples.pop();
    assert_eq!(detect("", &clip, &prefs, &train), (Command::Other, false));
    assert_eq!(
        detect("Ei, Jarvis!", &clip, &prefs, &train),
        (Command::Wake, false)
    );
}

#[test]
fn aliases_cannot_replace_stop() {
    use sky_jarvis::settings::valid_name;
    for name in [
        "",
        " ",
        "x",
        "Párar",
        "encerrar",
        "Pare de ouvir",
        "123",
        "nome/errado",
    ] {
        assert!(!valid_name(name));
    }
    for name in ["Sabiá", "Luna", "Meu Assistente"] {
        assert!(valid_name(name));
        assert_eq!(classify(&format!("Encerrar {name}!"), name), Command::Mute);
        assert_eq!(classify(&format!("Ei {name}"), name), Command::Wake);
    }
}

#[test]
fn one_matching_template_is_not_enough() {
    let clip = (0..12000)
        .map(|i| (0.17 * i as f32).sin() * 0.5)
        .collect::<Vec<_>>();
    let sig = signature(&clip).unwrap();
    assert!(!similar(&sig, std::slice::from_ref(&sig)));
}

#[test]
fn reader_explains_skips_and_allows_normal_answers_after_opt_in() {
    use sky_jarvis::commands::{Skip, reading};
    assert_eq!(
        reading("O trabalho terminou.", false).unwrap(),
        "O trabalho terminou."
    );
    assert_eq!(
        reading("O trabalho terminou.", true),
        Err(Skip::MissingPrefix)
    );
    assert_eq!(
        reading("Voz： O trabalho terminou.", true).unwrap(),
        "O trabalho terminou."
    );
    assert_eq!(reading("  \n•  ", false), Err(Skip::Empty));
    for sample in [
        "Voz: minha senha",
        "chave da API aqui",
        "Código de verificação 12345",
        "e-mail exemplo@example.org",
        "Token do serviço",
        "CPF 000.000.000-00",
    ] {
        assert_eq!(reading(sample, false), Err(Skip::Sensitive));
    }
}

#[test]
fn commands_keep_the_question_after_a_natural_wake_word_pause() {
    let mut detector = Segmenter::commands(0.01);
    let mut lengths = Vec::new();
    for (length, level) in [(8, 0.1), (17, 0.), (20, 0.1), (26, 0.), (9, 0.1), (25, 0.)] {
        for _ in 0..length {
            if let Some(clip) = detector.push(&[level; 480]) {
                lengths.push(clip.len() / 480);
            }
        }
    }
    assert_eq!(lengths, [8 + 17 + 20 + 12, 1 + 9 + 12]);
}
#[test]
fn older_preferences_get_a_timeout_and_keep_user_settings() {
    use sky_jarvis::settings::FollowUp;
    let mut prefs: Settings =
        serde_json::from_str(r#"{"wake":"Luna","floating_orb":false,"volume":65}"#).unwrap();
    assert_eq!(prefs.follow_up, FollowUp::AfterReply);
    assert_eq!(prefs.idle_seconds, 15);
    assert!(!prefs.floating_orb);
    assert!(prefs.city.is_none());
    prefs.follow_up = FollowUp::Questions;
    prefs.idle_seconds = 30;
    let got: Settings = serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
    assert!(got == prefs);
}

#[test]
fn qwen_selection_preserves_windows_voice_and_never_enables_fish() {
    let old: Settings = serde_json::from_str(r#"{"voice":"pt-BR","online":true}"#).unwrap();
    let legacy = serde_json::to_value(&old).unwrap();
    assert_eq!(legacy["online"], true);
    assert_eq!(legacy["qwen"], false);
    let p: Settings =
        serde_json::from_str(r#"{"qwen":true,"timbre":2,"voice":"pt-BR","keep_warm":false}"#)
            .unwrap();
    let saved = serde_json::to_value(&p).unwrap();
    assert_eq!(saved["qwen"], true);
    assert_eq!(saved["timbre"], 2);
    assert_eq!(saved["keep_warm"], false);
    assert_eq!(saved["voice"], "pt-BR");
    assert!(!p.online);
}

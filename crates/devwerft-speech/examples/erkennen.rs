//! Erkennt WAV-Dateien mit einem echten Modell, zum Prüfen neuer Fassungen:
//! `cargo run -p devwerft-speech --example erkennen -- <modell.bin> <silero.bin> <de|en> <datei.wav>…`

use std::time::Instant;

use devwerft_speech::{Language, ModelFiles, Recognizer, Whisper, resample};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [model, voice, language, wavs @ ..] = args.as_slice() else {
        println!("Aufruf: erkennen <modell.bin> <silero.bin> <de|en> <datei.wav>…");
        return;
    };
    let language = if language == "en" {
        Language::En
    } else {
        Language::De
    };
    let files = ModelFiles {
        speech: model.into(),
        voice: voice.into(),
    };
    for file in wavs {
        let mut wav = hound::WavReader::open(file).expect("lesbare WAV-Datei");
        let spec = wav.spec();
        let samples: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => wav.samples::<f32>().flatten().collect(),
            hound::SampleFormat::Int => {
                let top = 2_f32.powi(i32::from(spec.bits_per_sample) - 1);
                wav.samples::<i32>()
                    .flatten()
                    .map(|s| s as f32 / top)
                    .collect()
            }
        };
        let mono: Vec<f32> = samples
            .chunks(usize::from(spec.channels))
            .map(|c| c.iter().sum::<f32>() / c.len() as f32)
            .collect();
        let samples = resample(&mono, spec.sample_rate);
        let start = Instant::now();
        let text = Whisper.recognize(&files, &samples, language, &Default::default());
        println!("{file} ({:.1} s): {text:?}", start.elapsed().as_secs_f32());
    }
}

//! Read-only model benchmark with fixed public sample text; no audio files or user text.
use renovel_listening::{catalog, models::ModelStore, synthesis::Engine};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicU64},
    time::Instant,
};

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 3 {
        return Err("usage: tts_throughput MODEL_ID INSTALLED_MODELS_DIRECTORY".into());
    }
    let manifest = catalog::model(&args[1])?;
    let store = ModelStore::new(PathBuf::from(&args[2]))?;
    let start = Instant::now();
    let engine = Engine::load(manifest, &store.verify(&manifest.id)?)?;
    let load_ms = start.elapsed().as_millis();
    let sentences = [
        "夜色渐深，窗外传来轻轻的风声。",
        "她翻开书页，故事从这里开始。",
        "清晨的阳光穿过树叶，在安静的小路上洒下斑驳的影子。",
        "远处的钟声缓缓响起，人们带着希望迎接新的一天。",
        "他停下脚步，仔细听着河水流过石桥的声音。",
        "春天已经来临，山坡上的花朵正在微风中轻轻摇动。",
    ];
    let generate = |text: &str| -> Result<u64, String> {
        let (samples, rate) = engine.generate(
            text,
            manifest.default_speaker_id,
            1.0,
            Arc::new(AtomicU64::new(0)),
            0,
        )?;
        if !samples.iter().any(|v| v.is_finite() && v.abs() > 0.001) {
            return Err("empty audio".into());
        }
        Ok(samples.len() as u64 * 1000 / rate as u64)
    };
    generate(sentences[0])?;
    let mut runs = vec![];
    for concurrency in [1, 2, 2, 1] {
        let started = Instant::now();
        let mut audio_ms = 0;
        for batch in sentences.chunks(concurrency) {
            audio_ms += std::thread::scope(|scope| {
                let handles: Vec<_> = batch
                    .iter()
                    .map(|text| scope.spawn(|| generate(text)))
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().map_err(|_| "synthesis thread panicked")?)
                    .collect::<Result<Vec<_>, String>>()
                    .map(|durations| durations.into_iter().sum::<u64>())
            })?;
        }
        let elapsed_ms = started.elapsed().as_millis();
        runs.push(
            serde_json::json!({"concurrency":concurrency,"elapsedMs":elapsed_ms,
            "audioMs":audio_ms,"rtf":elapsed_ms as f64 / audio_ms as f64}),
        );
    }
    println!(
        "{}",
        serde_json::json!({"model":manifest.id,"loadMs":load_ms,"runs":runs})
    );
    Ok(())
}

//! Explicit local diagnostic. Installs into a caller-owned test directory only.
use renovel_listening::{
    catalog,
    models::ModelStore,
    synthesis::{Engine, write_wave},
};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicU64},
    time::Instant,
};
fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 4 {
        return Err("usage: tts_probe MODEL_ID ARCHIVE TEST_DIRECTORY".into());
    }
    let manifest = catalog::model(&args[1])?;
    let root = PathBuf::from(&args[3]);
    let store = ModelStore::new(root.clone())?;
    if !store.installed(&manifest.id) {
        let archive = root.join("probe.part");
        std::fs::copy(&args[2], &archive).map_err(|e| e.to_string())?;
        store.install_archive(manifest, &archive)?;
    }
    let started = Instant::now();
    let engine = Engine::load(manifest, &store.verify(&manifest.id)?)?;
    let load_ms = started.elapsed().as_millis();
    let text =
        "夜色渐深，窗外传来轻轻的风声。她翻开书页，故事从这里开始。今天是二零二六年十月二十八日。";
    let mut measurements = Vec::new();
    for index in 0..3 {
        let started = Instant::now();
        let (samples, rate) = engine.generate(
            text,
            manifest.default_speaker_id,
            1.0,
            Arc::new(AtomicU64::new(0)),
            0,
        )?;
        let elapsed = started.elapsed().as_millis();
        let duration = samples.len() as u64 * 1000 / rate as u64;
        write_wave(
            &root.join(format!("{}-{index}.wav", manifest.id)),
            &samples,
            rate,
        )?;
        measurements.push(serde_json::json!({"synthesisMs": elapsed, "audioMs": duration, "sampleRate": rate, "rtf": elapsed as f64 / duration as f64}));
    }
    println!(
        "{}",
        serde_json::json!({"model":manifest.id,"speaker":manifest.default_speaker_id,"loadMs":load_ms,"runs": measurements})
    );
    Ok(())
}

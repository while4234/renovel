use crate::{catalog::model, models::ModelStore};
use runtime_contracts::listening::TtsModelManifest;
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

static ENGINE_LOCK: Mutex<()> = Mutex::new(());
pub struct Engine {
    #[cfg(any(
        target_os = "windows",
        all(target_os = "android", not(feature = "emulator-ui"))
    ))]
    inner: sherpa_onnx::OfflineTts,
    _guard: std::sync::MutexGuard<'static, ()>,
}
impl Engine {
    pub fn load(manifest: &TtsModelManifest, path: &Path) -> Result<Self, String> {
        let guard = ENGINE_LOCK.lock().map_err(|_| "语音引擎不可用")?;
        #[cfg(any(
            target_os = "windows",
            all(target_os = "android", not(feature = "emulator-ui"))
        ))]
        {
            use sherpa_onnx::*;
            let file = |name: &str| Some(path.join(name).to_string_lossy().into_owned());
            let mut config = OfflineTtsConfig {
                max_num_sentences: 1,
                silence_scale: 0.2,
                ..Default::default()
            };
            config.model.num_threads = 2;
            config.model.provider = Some("cpu".into());
            let names = if manifest.family == "vits" {
                config.model.vits = OfflineTtsVitsModelConfig {
                    model: file(&manifest.model_file),
                    lexicon: file("lexicon.txt"),
                    tokens: file("tokens.txt"),
                    ..Default::default()
                };
                ["phone.fst", "date.fst", "number.fst"]
            } else {
                config.model.kokoro = OfflineTtsKokoroModelConfig {
                    model: file(&manifest.model_file),
                    voices: file("voices.bin"),
                    tokens: file("tokens.txt"),
                    lexicon: file("lexicon-zh.txt"),
                    dict_dir: file("dict"),
                    ..Default::default()
                };
                ["phone-zh.fst", "date-zh.fst", "number-zh.fst"]
            };
            config.rule_fsts = Some(
                names
                    .iter()
                    .map(|name| path.join(name).to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join(","),
            );
            let inner = OfflineTts::create(&config).ok_or("模型加载失败，请重新安装语音模型")?;
            if manifest
                .voices
                .iter()
                .any(|voice| voice.id >= inner.num_speakers() || voice.id < 0)
            {
                return Err("模型与音色目录不匹配".into());
            }
            Ok(Self {
                inner,
                _guard: guard,
            })
        }
        #[cfg(not(any(
            target_os = "windows",
            all(target_os = "android", not(feature = "emulator-ui"))
        )))]
        {
            let _ = (manifest, path, guard);
            Err("此构建未启用语音引擎；安卓模拟器验收包仅用于非语音界面".into())
        }
    }
    pub fn generate(
        &self,
        text: &str,
        speaker: i32,
        speed: f32,
        generation: Arc<AtomicU64>,
        expected: u64,
    ) -> Result<(Vec<f32>, u32), String> {
        #[cfg(any(
            target_os = "windows",
            all(target_os = "android", not(feature = "emulator-ui"))
        ))]
        {
            let text = text.replace('\0', "");
            let config = sherpa_onnx::GenerationConfig {
                sid: speaker,
                speed,
                ..Default::default()
            };
            let cancel = Arc::clone(&generation);
            let audio = self
                .inner
                .generate_with_config(
                    &text,
                    &config,
                    Some(move |_: &[f32], _: f32| cancel.load(Ordering::Acquire) == expected),
                )
                .ok_or("语音合成失败")?;
            if generation.load(Ordering::Acquire) != expected {
                return Err("cancelled".into());
            }
            if audio.samples().is_empty() || audio.sample_rate() <= 0 {
                return Err("该句未生成可播放音频".into());
            }
            Ok((audio.samples().to_vec(), audio.sample_rate() as u32))
        }
        #[cfg(not(any(
            target_os = "windows",
            all(target_os = "android", not(feature = "emulator-ui"))
        )))]
        {
            let _ = (text, speaker, speed, generation, expected);
            Err("当前平台没有语音引擎".into())
        }
    }
}

pub fn validate_model(manifest: &TtsModelManifest, path: &Path) -> Result<(), String> {
    let engine = Engine::load(manifest, path)?;
    let (samples, rate) = engine.generate(
        "你好，欢迎使用离线听书。",
        manifest.default_speaker_id,
        1.0,
        Arc::new(AtomicU64::new(0)),
        0,
    )?;
    if samples.len() < rate as usize / 4 || !samples.iter().any(|v| v.abs() > 0.001) {
        return Err("模型试听检查没有产生有效语音".into());
    }
    Ok(())
}

pub struct SynthesisRequest {
    pub generation: u64,
    pub chapter_id: String,
    pub sentence: usize,
    pub text: String,
    pub model_id: String,
    pub speaker: i32,
    pub speed: f32,
}
pub enum SynthesisJob {
    Generate(SynthesisRequest),
    Release,
}
#[derive(Clone)]
pub struct SegmentAudio {
    pub generation: u64,
    pub chapter_id: String,
    pub sentence: usize,
    pub path: PathBuf,
    pub duration_ms: u64,
    pub synthesis_ms: u64,
    pub model_load_ms: u64,
}
pub struct SynthesisResult {
    pub generation: u64,
    pub result: Result<SegmentAudio, String>,
}

pub fn worker(
    models: Arc<ModelStore>,
    cache: PathBuf,
    generation: Arc<AtomicU64>,
) -> (mpsc::Sender<SynthesisJob>, mpsc::Receiver<SynthesisResult>) {
    let (send, receive) = mpsc::channel();
    let (complete, results) = mpsc::channel();
    std::thread::spawn(move || {
        let mut engine: Option<Engine> = None;
        let mut current_model = String::new();
        let mut last_use = Instant::now();
        loop {
            if models.validating.load(Ordering::Acquire) {
                engine = None;
                current_model.clear();
                models.active.lock().unwrap().clear();
                while models.validating.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            let job = match receive.recv_timeout(Duration::from_millis(250)) {
                Ok(job) => job,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            match job {
                SynthesisJob::Release => {
                    engine = None;
                    current_model.clear();
                    models.active.lock().unwrap().clear();
                }
                SynthesisJob::Generate(request) => {
                    if request.generation != generation.load(Ordering::Acquire) {
                        continue;
                    }
                    let result = (|| {
                        let load_started = Instant::now();
                        let mut model_load_ms = 0;
                        if current_model != request.model_id
                            || last_use.elapsed() > Duration::from_secs(300)
                        {
                            engine = None;
                            models.active.lock().unwrap().clear();
                            let manifest = model(&request.model_id)?;
                            let path = models.verify(&request.model_id)?;
                            engine = Some(Engine::load(manifest, &path)?);
                            current_model = request.model_id.clone();
                            *models.active.lock().unwrap() = current_model.clone();
                            model_load_ms = load_started.elapsed().as_millis() as u64;
                        }
                        let synthesis_started = Instant::now();
                        let (samples, rate) = engine.as_ref().ok_or("语音引擎尚未就绪")?.generate(
                            &request.text,
                            request.speaker,
                            request.speed,
                            Arc::clone(&generation),
                            request.generation,
                        )?;
                        last_use = Instant::now();
                        fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
                        let path = cache.join(format!(
                            "{}-{}.wav",
                            request.generation,
                            uuid::Uuid::new_v4()
                        ));
                        write_wave(&path, &samples, rate)?;
                        Ok(SegmentAudio {
                            generation: request.generation,
                            chapter_id: request.chapter_id,
                            sentence: request.sentence,
                            path,
                            duration_ms: samples.len() as u64 * 1000 / rate as u64,
                            synthesis_ms: synthesis_started.elapsed().as_millis() as u64,
                            model_load_ms,
                        })
                    })();
                    let _ = complete.send(SynthesisResult {
                        generation: request.generation,
                        result,
                    });
                }
            }
        }
        models.active.lock().unwrap().clear();
    });
    (send, results)
}

pub fn write_wave(path: &Path, samples: &[f32], rate: u32) -> Result<(), String> {
    let length = u32::try_from(samples.len() * 2).map_err(|_| "音频片段过大")?;
    let mut writer = File::create(path).map_err(|e| e.to_string())?;
    let mut header = Vec::new();
    header.extend(b"RIFF");
    header.extend((36 + length).to_le_bytes());
    header.extend(b"WAVEfmt ");
    header.extend(16u32.to_le_bytes());
    header.extend(1u16.to_le_bytes());
    header.extend(1u16.to_le_bytes());
    header.extend(rate.to_le_bytes());
    header.extend((rate * 2).to_le_bytes());
    header.extend(2u16.to_le_bytes());
    header.extend(16u16.to_le_bytes());
    header.extend(b"data");
    header.extend(length.to_le_bytes());
    writer.write_all(&header).map_err(|e| e.to_string())?;
    let pcm: Vec<u8> = samples
        .iter()
        .flat_map(|value| ((value.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes())
        .collect();
    writer.write_all(&pcm).map_err(|e| e.to_string())
}

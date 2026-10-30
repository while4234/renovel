use crate::{
    audio::{AudioBackend, UnavailableAudio},
    catalog::check_voice,
    models::ModelStore,
    segments::{sentence_at, split_sentences},
    synthesis::{self, SegmentAudio, SynthesisJob, SynthesisRequest, SynthesisResult},
};
use renovel_domain::EntityId;
use renovel_storage::Storage;
use runtime_contracts::listening::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    str::FromStr,
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, String>;
type EventSink = Arc<dyn Fn(&ListeningSnapshot) + Send + Sync>;
type AudioFactory = Box<dyn FnOnce() -> Result<Box<dyn AudioBackend>> + Send>;
struct Envelope {
    command: ListeningCommand,
    reply: mpsc::SyncSender<Result<()>>,
}

pub struct ListeningManager {
    commands: mpsc::Sender<Envelope>,
    state: Arc<RwLock<ListeningSnapshot>>,
    pub models: Arc<ModelStore>,
    progress_root: PathBuf,
}
impl ListeningManager {
    pub fn new(
        storage: Arc<Storage>,
        data: PathBuf,
        factory: AudioFactory,
        emit: EventSink,
    ) -> Result<Arc<Self>> {
        let progress_root = data.join("listening");
        fs::create_dir_all(&progress_root).map_err(|e| e.to_string())?;
        let models = ModelStore::new(data.join("tts-models"))?;
        let state = Arc::new(RwLock::new(ListeningSnapshot::default()));
        let (commands, receiver) = mpsc::channel();
        let manager = Arc::new(Self {
            commands,
            state: Arc::clone(&state),
            models: Arc::clone(&models),
            progress_root: progress_root.clone(),
        });
        std::thread::spawn(move || {
            Actor::new(storage, models, state, progress_root, factory, emit).run(receiver)
        });
        Ok(manager)
    }
    pub fn snapshot(&self) -> ListeningSnapshot {
        self.state.read().unwrap().clone()
    }
    pub fn command(&self, command: ListeningCommand) -> Result<()> {
        let (reply, result) = mpsc::sync_channel(1);
        self.commands
            .send(Envelope { command, reply })
            .map_err(|_| "听书服务已停止")?;
        result
            .recv_timeout(Duration::from_secs(15))
            .map_err(|_| "听书操作超时")?
    }
    pub fn history(&self, project: &str) -> Result<Option<serde_json::Value>> {
        let id = EntityId::from_str(project).map_err(|_| "项目 ID 无效")?;
        let path = self.progress_root.join(format!("{id}.json"));
        if !path.exists() {
            return Ok(None);
        }
        serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
            .map(Some)
            .map_err(|e| e.to_string())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Bookmark {
    project_id: String,
    chapter_id: String,
    content_hash: String,
    offset_utf16: usize,
    position_ms: u64,
    model_id: String,
    speaker_id: i32,
    speed: f32,
    #[serde(default = "default_prefetch_segments")]
    prefetch_segments: usize,
}
struct LoadedChapter {
    id: String,
    title: String,
    source: String,
    hash: String,
    stamp: String,
    sentences: Vec<SpeechSentence>,
}

struct PendingSynthesis {
    started: Instant,
    characters: usize,
}

struct Actor {
    storage: Arc<Storage>,
    models: Arc<ModelStore>,
    published: Arc<RwLock<ListeningSnapshot>>,
    state: ListeningSnapshot,
    progress: PathBuf,
    cache: PathBuf,
    emit: EventSink,
    backend: Box<dyn AudioBackend>,
    generation: Arc<AtomicU64>,
    synth: mpsc::Sender<SynthesisJob>,
    results: mpsc::Receiver<SynthesisResult>,
    ready: BTreeMap<(String, usize), SegmentAudio>,
    pending: BTreeMap<(String, usize), PendingSynthesis>,
    audio: Option<SegmentAudio>,
    desired_playing: bool,
    next_chapter: Option<LoadedChapter>,
    stamp: String,
    preview_restore: Option<ListeningSnapshot>,
    last_save: Instant,
    last_emit: Instant,
    last_check: Instant,
    paused_at: Option<Instant>,
}

impl Actor {
    fn new(
        storage: Arc<Storage>,
        models: Arc<ModelStore>,
        published: Arc<RwLock<ListeningSnapshot>>,
        progress: PathBuf,
        factory: AudioFactory,
        emit: EventSink,
    ) -> Self {
        let cache = progress.join("audio-cache");
        // These are disposable audio files from our own previous session only.
        if let Ok(entries) = fs::read_dir(&cache) {
            for file in entries
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|ext| ext == "wav"))
            {
                let _ = fs::remove_file(file.path());
            }
        }
        let generation = Arc::new(AtomicU64::new(0));
        let (synth, results) =
            synthesis::worker(Arc::clone(&models), cache.clone(), Arc::clone(&generation));
        let (backend, error) = match factory() {
            Ok(backend) => (backend, None),
            Err(error) => (
                Box::new(UnavailableAudio) as Box<dyn AudioBackend>,
                Some(error),
            ),
        };
        let mut state = ListeningSnapshot {
            error,
            ..Default::default()
        };
        if let Ok(data) = fs::read(progress.join("preferences.json")) {
            if let Ok(bookmark) = serde_json::from_slice::<Bookmark>(&data) {
                if check_voice(&bookmark.model_id, bookmark.speaker_id).is_ok() {
                    state.model_id = bookmark.model_id;
                    state.speaker_id = bookmark.speaker_id;
                    state.speed = if valid_speed(bookmark.speed) {
                        bookmark.speed
                    } else {
                        1.0
                    };
                    state.prefetch_segments = bookmark.prefetch_segments.clamp(1, 8);
                }
            }
        }
        Self {
            storage,
            models,
            published,
            state,
            progress,
            cache,
            emit,
            backend,
            generation,
            synth,
            results,
            ready: BTreeMap::new(),
            pending: BTreeMap::new(),
            audio: None,
            desired_playing: false,
            next_chapter: None,
            stamp: String::new(),
            preview_restore: None,
            last_save: Instant::now(),
            last_emit: Instant::now(),
            last_check: Instant::now(),
            paused_at: None,
        }
    }
    fn run(mut self, commands: mpsc::Receiver<Envelope>) {
        self.publish();
        loop {
            match commands.recv_timeout(Duration::from_millis(20)) {
                Ok(envelope) => {
                    let result = self.control(envelope.command);
                    if let Err(error) = &result {
                        self.fail(error.clone());
                    }
                    self.publish();
                    let _ = envelope.reply.send(result);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.stop_audio();
                    let _ = self.save();
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            while let Ok(completed) = self.results.try_recv() {
                self.accept_synthesis(completed);
            }
            if let Err(error) = self.tick() {
                self.fail(error);
            }
            if self.last_emit.elapsed() >= Duration::from_millis(200) {
                self.publish();
            }
            if self.last_save.elapsed() >= Duration::from_secs(2)
                && !self.state.project_id.is_empty()
            {
                if let Err(error) = self.save() {
                    self.state.notice = Some(format!("进度保存失败：{error}"));
                }
            }
        }
    }
    fn accept_synthesis(&mut self, completed: SynthesisResult) {
        if completed.generation != self.state.generation {
            if let Ok(audio) = completed.result {
                let _ = fs::remove_file(audio.path);
            }
            return;
        }
        let key = (completed.chapter_id, completed.sentence);
        if self.pending.remove(&key).is_none() {
            if let Ok(audio) = completed.result {
                let _ = fs::remove_file(audio.path);
            }
            return;
        }
        match completed.result {
            Ok(audio) => {
                self.state.buffer.last_synthesis_ms = audio.synthesis_ms;
                self.state.buffer.last_audio_ms = audio.duration_ms;
                self.state.buffer.last_model_load_ms = audio.model_load_ms;
                self.ready
                    .insert((audio.chapter_id.clone(), audio.sentence), audio);
                self.trim_buffer();
            }
            Err(error) => self.fail(error),
        }
    }
    fn publish(&mut self) {
        self.state.buffer.ready_segments = self.ready.len();
        self.state.buffer.ready_ms = self.ready.values().map(|audio| audio.duration_ms).sum();
        self.refresh_pending_diagnostics();
        *self.published.write().unwrap() = self.state.clone();
        (self.emit)(&self.state);
        self.last_emit = Instant::now();
    }
    fn refresh_pending_diagnostics(&mut self) {
        let next = self
            .pending
            .iter()
            .min_by_key(|((chapter, sentence), _)| (chapter != &self.state.chapter_id, *sentence));
        self.state.buffer.preparing_sentence = next.map(|((_, sentence), _)| *sentence);
        self.state.buffer.preparing_chapter_id = next
            .map(|((chapter, _), _)| chapter.clone())
            .unwrap_or_default();
        self.state.buffer.preparing_characters = next.map_or(0, |(_, pending)| pending.characters);
        self.state.buffer.wait_ms = next.map_or(0, |(_, pending)| {
            pending.started.elapsed().as_millis() as u64
        });
    }
    fn trim_buffer(&mut self) {
        let mut keys: Vec<_> = self.ready.keys().cloned().collect();
        keys.sort_by_key(|(chapter, sentence)| (chapter != &self.state.chapter_id, *sentence));
        for key in keys.into_iter().skip(self.state.prefetch_segments) {
            if let Some(audio) = self.ready.remove(&key) {
                let _ = fs::remove_file(audio.path);
            }
        }
    }
    fn fail(&mut self, error: String) {
        self.desired_playing = false;
        self.backend.pause();
        self.state.state = "error".into();
        self.state.error = Some(error);
        self.paused_at = Some(Instant::now());
        self.publish();
    }
    fn stop_audio(&mut self) {
        self.state.generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.backend.stop();
        if let Some(audio) = self.audio.take() {
            let _ = fs::remove_file(audio.path);
        }
        for (_, audio) in std::mem::take(&mut self.ready) {
            let _ = fs::remove_file(audio.path);
        }
        self.pending.clear();
        self.refresh_pending_diagnostics();
    }
    fn release_engine(&self) {
        let _ = self.synth.send(SynthesisJob::Release);
    }
    fn project_id(&self) -> Result<EntityId> {
        self.state
            .project_id
            .parse()
            .map_err(|_| "项目 ID 无效".into())
    }
    fn chapter_stamp(&self, chapter: &str) -> Result<String> {
        let snapshot = self
            .storage
            .get_project_snapshot(self.project_id()?)
            .map_err(|e| e.to_string())?;
        let rewrite = self
            .storage
            .current_rewrite_revision(snapshot.source_id, snapshot.source_revision, chapter)
            .map_err(|e| e.to_string())?
            .filter(|r| r.split_revision == snapshot.split_revision);
        Ok(format!(
            "{}:{}:{}:{}",
            snapshot.source_id,
            snapshot.source_revision,
            snapshot.split_revision,
            rewrite.map(|r| r.result_hash).unwrap_or_default()
        ))
    }
    fn load_chapter(&self, chapter: &str) -> Result<LoadedChapter> {
        let reader =
            runtime_core::reader::read_chapter(&self.storage, self.project_id()?, chapter, false)
                .map_err(|e| e.to_string())?;
        let text = reader["displayText"].as_str().unwrap_or_default();
        Ok(LoadedChapter {
            id: chapter.into(),
            title: reader["title"].as_str().unwrap_or("章节").into(),
            source: reader["sourceType"].as_str().unwrap_or("original").into(),
            hash: runtime_core::sha256_hex(text.as_bytes()),
            stamp: self.chapter_stamp(chapter)?,
            sentences: split_sentences(text),
        })
    }
    fn apply_chapter(&mut self, loaded: LoadedChapter) {
        self.state.chapter_index = self
            .state
            .chapters
            .iter()
            .position(|chapter| chapter.id == loaded.id)
            .unwrap_or(0);
        self.state.chapter_id = loaded.id;
        self.state.chapter_title = loaded.title;
        self.state.source_type = loaded.source;
        self.state.content_hash = loaded.hash;
        self.stamp = loaded.stamp;
        self.state.sentences = loaded.sentences;
        self.state.sentence_index = 0;
        self.state.position_ms = 0;
        self.next_chapter = None;
    }
    fn open_project(&mut self, project: String) -> Result<()> {
        let id: EntityId = project.parse().map_err(|_| "项目 ID 无效")?;
        let info = self.storage.get_project(id).map_err(|e| e.to_string())?;
        let snapshot = self
            .storage
            .get_project_snapshot(id)
            .map_err(|e| e.to_string())?;
        let split = self
            .storage
            .get_split_revision(snapshot.source_id, snapshot.split_revision)
            .map_err(|e| e.to_string())?;
        let index = self
            .storage
            .split_chapter_index(&split.node_blob_hash)
            .map_err(|e| e.to_string())?;
        self.state.project_id = project;
        self.state.project_name = info.name;
        self.state.chapters = index
            .iter()
            .map(|chapter| ListeningChapter {
                id: chapter.id.clone(),
                title: chapter
                    .title
                    .clone()
                    .unwrap_or_else(|| format!("第{}章", chapter.order + 1)),
            })
            .collect();
        Ok(())
    }
    fn control(&mut self, command: ListeningCommand) -> Result<()> {
        match command {
            ListeningCommand::Start {
                project_id,
                chapter_id,
                offset_utf16,
                restore,
            } => {
                if !self.state.preview {
                    self.save()?;
                }
                self.stop_audio();
                self.preview_restore = None;
                self.state.preview = false;
                self.open_project(project_id)?;
                let bookmark = if restore {
                    fs::read(
                        self.progress
                            .join(format!("{}.json", self.state.project_id)),
                    )
                    .ok()
                    .and_then(|data| serde_json::from_slice::<Bookmark>(&data).ok())
                } else {
                    None
                };
                let target = bookmark
                    .as_ref()
                    .map(|b| b.chapter_id.as_str())
                    .unwrap_or(&chapter_id);
                let loaded = self.load_chapter(target)?;
                self.apply_chapter(loaded);
                let mut offset = offset_utf16;
                if let Some(bookmark) = bookmark {
                    if bookmark.content_hash == self.state.content_hash {
                        offset = bookmark.offset_utf16;
                        self.state.position_ms = bookmark.position_ms;
                    } else {
                        self.state.notice = Some("正文已更新，从本章开头开始".into());
                    }
                    if check_voice(&bookmark.model_id, bookmark.speaker_id).is_ok()
                        && self.models.installed(&bookmark.model_id)
                    {
                        self.state.model_id = bookmark.model_id;
                        self.state.speaker_id = bookmark.speaker_id;
                    }
                    if valid_speed(bookmark.speed) {
                        self.state.speed = bookmark.speed;
                    }
                }
                self.state.sentence_index = sentence_at(&self.state.sentences, offset);
                self.state.error = None;
                self.desired_playing = true;
                self.state.state = "preparing".into();
                self.paused_at = None;
            }
            ListeningCommand::Pause => {
                self.desired_playing = false;
                self.backend.pause();
                self.state.state = "paused".into();
                self.paused_at = Some(Instant::now());
                self.save()?;
            }
            ListeningCommand::Resume => {
                if self.state.sentences.is_empty() {
                    return Err("请先选择章节开始听书".into());
                }
                if !self.state.preview && self.chapter_stamp(&self.state.chapter_id)? != self.stamp
                {
                    return Err("正文已更新，请重新从本章开始听书".into());
                }
                if self.state.state == "completed" {
                    self.state.sentence_index = 0;
                    self.state.position_ms = 0;
                }
                self.state.error = None;
                self.desired_playing = true;
                self.paused_at = None;
                if self.audio.is_some() {
                    self.backend.resume();
                    self.state.state = "playing".into();
                } else {
                    self.state.state = "preparing".into();
                }
            }
            ListeningCommand::Stop => {
                if self.state.preview {
                    self.restore_preview()?;
                } else {
                    self.save()?;
                    self.stop_audio();
                    self.release_engine();
                    self.desired_playing = false;
                    self.state.state = "stopped".into();
                    self.paused_at = Some(Instant::now());
                }
            }
            ListeningCommand::Previous | ListeningCommand::Next => {
                let direction: isize = if matches!(command, ListeningCommand::Previous) {
                    -1
                } else {
                    1
                };
                let index = self.state.chapter_index as isize + direction;
                let chapter = self
                    .state
                    .chapters
                    .get(usize::try_from(index).map_err(|_| "已经是第一章")?)
                    .ok_or("已经是最后一章")?
                    .id
                    .clone();
                self.seek(&chapter, 0)?;
            }
            ListeningCommand::Seek {
                chapter_id,
                offset_utf16,
            } => self.seek(&chapter_id, offset_utf16)?,
            ListeningCommand::Speed { speed } => {
                if !valid_speed(speed) {
                    return Err("不支持的语速".into());
                }
                self.state.speed = speed;
                // Finish the audible sentence. Invalidate only speculative audio.
                self.state.generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
                for (_, audio) in std::mem::take(&mut self.ready) {
                    let _ = fs::remove_file(audio.path);
                }
                self.pending.clear();
                self.refresh_pending_diagnostics();
                self.state.notice = Some("语速从下一句生效".into());
                self.save()?;
            }
            ListeningCommand::Prefetch { segments } => {
                if !(1..=8).contains(&segments) {
                    return Err("提前合成段数应为 1 到 8".into());
                }
                self.state.prefetch_segments = segments;
                // Shrinking the window drops only speculative audio, preserving
                // the audible segment and its position.
                self.trim_buffer();
                self.save()?;
            }
            ListeningCommand::Voice {
                model_id,
                speaker_id,
            } => {
                check_voice(&model_id, speaker_id)?;
                if !self.models.installed(&model_id) {
                    return Err("请先下载此模型".into());
                }
                if self.state.preview {
                    self.restore_preview()?;
                }
                self.stop_audio();
                self.state.model_id = model_id;
                self.state.speaker_id = speaker_id;
                self.state.position_ms = 0;
                self.state.error = None;
                self.state.state = if self.desired_playing {
                    "preparing"
                } else {
                    "paused"
                }
                .into();
                self.save()?;
            }
            ListeningCommand::Preview {
                model_id,
                speaker_id,
            } => {
                check_voice(&model_id, speaker_id)?;
                if !self.models.installed(&model_id) {
                    return Err("请先下载此模型，再试听音色".into());
                }
                if !self.state.preview {
                    self.save()?;
                    self.preview_restore = Some(self.state.clone());
                }
                self.stop_audio();
                self.state.preview = true;
                self.paused_at = None;
                self.state.model_id = model_id;
                self.state.speaker_id = speaker_id;
                self.state.chapter_id = "preview".into();
                self.state.chapter_title = "音色试听".into();
                self.state.project_name = "RENovel 听书".into();
                self.state.sentences =
                    split_sentences("夜色渐深，窗外传来轻轻的风声。她翻开书页，故事从这里开始。");
                self.state.sentence_index = 0;
                self.state.position_ms = 0;
                self.state.error = None;
                self.state.state = "preparing".into();
                self.desired_playing = true;
            }
        }
        Ok(())
    }
    fn seek(&mut self, id: &str, offset: usize) -> Result<()> {
        if self.state.preview {
            self.restore_preview()?;
        }
        let loaded = self.load_chapter(id)?;
        self.save()?;
        self.stop_audio();
        self.apply_chapter(loaded);
        self.state.sentence_index = sentence_at(&self.state.sentences, offset);
        self.state.error = None;
        self.state.state = if self.desired_playing {
            "preparing"
        } else {
            "paused"
        }
        .into();
        self.save()
    }
    fn restore_preview(&mut self) -> Result<()> {
        self.stop_audio();
        // Keep the current engine warm for repeated voice comparisons. The
        // worker replaces it atomically when the requested model changes.
        let generation = self.state.generation;
        let prefetch_segments = self.state.prefetch_segments;
        self.state = self.preview_restore.take().unwrap_or_default();
        self.state.generation = generation;
        self.state.prefetch_segments = prefetch_segments;
        self.state.buffer = ListeningBuffer::default();
        self.state.preview = false;
        self.desired_playing = false;
        self.paused_at = Some(Instant::now());
        self.state.state = if self.state.project_id.is_empty() {
            "idle"
        } else {
            "paused"
        }
        .into();
        // Keep the original body stamp: edits made during an audition must
        // still block resuming old sentence offsets.
        self.save()
    }
    fn tick(&mut self) -> Result<()> {
        if self
            .paused_at
            .is_some_and(|at| at.elapsed() >= Duration::from_secs(300))
        {
            self.release_engine();
            self.paused_at = None;
        }
        if !self.desired_playing {
            return Ok(());
        }
        if !self.models.installed(&self.state.model_id) {
            return Err("请先在音色与模型中安装语音模型".into());
        }
        if !self.state.preview && self.last_check.elapsed() > Duration::from_secs(2) {
            self.last_check = Instant::now();
            if self.chapter_stamp(&self.state.chapter_id)? != self.stamp {
                self.stop_audio();
                return Err("正文已更新，请重新从本章开始听书".into());
            }
        }
        if let Some(audio) = &self.audio {
            let position = self.backend.position();
            if let Some(error) = position.error {
                return Err(error);
            }
            self.state.position_ms = position.position_ms.min(audio.duration_ms);
            if position.finished {
                let audio = self.audio.take().unwrap();
                let _ = fs::remove_file(audio.path);
                self.state.sentence_index += 1;
                self.state.position_ms = 0;
            }
        }
        if self.state.sentence_index >= self.state.sentences.len() {
            if self.state.preview {
                return self.restore_preview();
            }
            if self.state.chapter_index + 1 >= self.state.chapters.len() {
                self.state.state = "completed".into();
                self.desired_playing = false;
                self.backend.stop();
                self.release_engine();
                self.save()?;
                return Ok(());
            }
            let next_id = self.state.chapters[self.state.chapter_index + 1].id.clone();
            let next = if let Some(next) = self.next_chapter.take().filter(|n| n.id == next_id) {
                if self.chapter_stamp(&next_id)? == next.stamp {
                    next
                } else {
                    self.stop_audio();
                    self.load_chapter(&next_id)?
                }
            } else {
                self.load_chapter(&next_id)?
            };
            if self.state.sentences.is_empty() {
                self.state.notice = Some("已跳过空章节".into());
            }
            self.apply_chapter(next);
            self.save()?;
            self.publish();
            if self.state.sentences.is_empty() {
                return Ok(());
            }
        }
        if self.audio.is_none() {
            if let Some(audio) = self.playable_audio() {
                self.backend.play(
                    &audio.path,
                    self.state
                        .position_ms
                        .min(audio.duration_ms.saturating_sub(1)),
                    &self.state.chapter_title,
                    &self.state.project_name,
                )?;
                self.audio = Some(audio);
                self.state.state = "playing".into();
                self.publish();
            } else {
                self.state.state = "buffering".into();
            }
        }
        self.prefetch()
    }
    fn playable_audio(&mut self) -> Option<SegmentAudio> {
        let next = self.state.sentence_index + 1;
        let needs_reserve = self.state.state != "playing"
            && !self.state.preview
            && self.state.prefetch_segments >= 2
            && crate::catalog::model(&self.state.model_id)
                .is_ok_and(|model| model.family == "kokoro")
            && next < self.state.sentences.len();
        if needs_reserve
            && !self
                .ready
                .contains_key(&(self.state.chapter_id.clone(), next))
        {
            return None;
        }
        self.ready
            .remove(&(self.state.chapter_id.clone(), self.state.sentence_index))
    }
    fn prefetch(&mut self) -> Result<()> {
        while self.pending.len() < synthesis::concurrency(&self.state.model_id)
            && self.ready.len() + self.pending.len() < self.state.prefetch_segments
        {
            if !self.schedule_next_segment()? {
                break;
            }
        }
        Ok(())
    }
    fn schedule_next_segment(&mut self) -> Result<bool> {
        if self.state.sentences.is_empty() {
            return Ok(false);
        }
        let first = self.state.sentence_index + usize::from(self.audio.is_some());
        let mut candidate = self
            .state
            .sentences
            .iter()
            .skip(first)
            .find(|sentence| {
                let key = (self.state.chapter_id.clone(), sentence.index);
                !self.ready.contains_key(&key) && !self.pending.contains_key(&key)
            })
            .map(|s| (self.state.chapter_id.clone(), s.clone()));
        if candidate.is_none()
            && !self.state.preview
            && self.state.chapter_index + 1 < self.state.chapters.len()
        {
            if self.next_chapter.is_none() {
                self.next_chapter =
                    Some(self.load_chapter(&self.state.chapters[self.state.chapter_index + 1].id)?);
            }
            if let Some(next) = &self.next_chapter {
                candidate = next
                    .sentences
                    .iter()
                    .take(self.state.prefetch_segments)
                    .find(|s| {
                        let key = (next.id.clone(), s.index);
                        !self.ready.contains_key(&key) && !self.pending.contains_key(&key)
                    })
                    .map(|s| (next.id.clone(), s.clone()));
            }
        }
        if let Some((chapter_id, sentence)) = candidate {
            let cache_bytes = fs::read_dir(&self.cache)
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.metadata().ok())
                .map(|m| m.len())
                .sum::<u64>();
            if cache_bytes > 64 * 1024 * 1024 {
                return Err("音频缓存已满，请停止后重新开始".into());
            }
            let key = (chapter_id.clone(), sentence.index);
            let pending = PendingSynthesis {
                started: Instant::now(),
                characters: sentence.text.chars().count(),
            };
            self.synth
                .send(SynthesisJob::Generate(SynthesisRequest {
                    generation: self.state.generation,
                    chapter_id,
                    sentence: sentence.index,
                    text: sentence.text,
                    model_id: self.state.model_id.clone(),
                    speaker: self.state.speaker_id,
                    speed: self.state.speed,
                }))
                .map_err(|_| "语音合成服务已停止")?;
            self.pending.insert(key, pending);
            return Ok(true);
        }
        Ok(false)
    }
    fn save(&mut self) -> Result<()> {
        self.last_save = Instant::now();
        if self.state.preview {
            return Ok(());
        }
        let bookmark = Bookmark {
            project_id: self.state.project_id.clone(),
            chapter_id: self.state.chapter_id.clone(),
            content_hash: self.state.content_hash.clone(),
            offset_utf16: self
                .state
                .sentences
                .get(self.state.sentence_index)
                .or(self.state.sentences.last())
                .map(|s| s.start_utf16)
                .unwrap_or(0),
            position_ms: self.state.position_ms,
            model_id: self.state.model_id.clone(),
            speaker_id: self.state.speaker_id,
            speed: self.state.speed,
            prefetch_segments: self.state.prefetch_segments,
        };
        let bytes = serde_json::to_vec(&bookmark).map_err(|e| e.to_string())?;
        atomic_write(self.progress.join("preferences.json"), &bytes)?;
        if !self.state.project_id.is_empty() {
            self.project_id()?;
            atomic_write(
                self.progress
                    .join(format!("{}.json", self.state.project_id)),
                &bytes,
            )?;
        }
        Ok(())
    }
}

fn valid_speed(speed: f32) -> bool {
    [0.75, 1.0, 1.25, 1.5, 2.0].contains(&speed)
}
fn default_prefetch_segments() -> usize {
    3
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod regression_tests;
fn atomic_write(path: PathBuf, bytes: &[u8]) -> Result<()> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, bytes).map_err(|e| e.to_string())?;
    fs::rename(temporary, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::DEFAULT_MODEL;
    #[test]
    fn only_catalogued_voices_and_finite_speeds_are_accepted() {
        assert!(check_voice(DEFAULT_MODEL, 57).is_ok());
        assert!(check_voice(DEFAULT_MODEL, 0).is_err());
        assert!(check_voice("kokoro-multi-lang-v1_1", 58).is_err());
        assert!(check_voice("vits-melo-tts-zh_en", 0).is_ok());
        assert!(check_voice("vits-melo-tts-zh_en", 1).is_err());
        assert!(!valid_speed(f32::NAN));
        assert!(!valid_speed(-1.0));
        assert!(valid_speed(1.25));
    }
    #[test]
    fn bookmark_replacement_preserves_unicode_and_latest_position() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("progress.json");
        atomic_write(path.clone(), "旧进度".as_bytes()).unwrap();
        atomic_write(path.clone(), "新进度😀".as_bytes()).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "新进度😀");
    }
}

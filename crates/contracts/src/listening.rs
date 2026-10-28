use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SpeechSentence {
    pub index: usize,
    pub start_utf16: usize,
    pub end_utf16: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListeningChapter {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListeningBuffer {
    pub ready_segments: usize,
    pub ready_ms: u64,
    pub preparing_chapter_id: String,
    pub preparing_sentence: Option<usize>,
    pub preparing_characters: usize,
    pub wait_ms: u64,
    pub last_synthesis_ms: u64,
    pub last_audio_ms: u64,
    pub last_model_load_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListeningSnapshot {
    pub generation: u64,
    pub state: String,
    pub project_id: String,
    pub project_name: String,
    pub chapter_id: String,
    pub chapter_title: String,
    pub source_type: String,
    pub content_hash: String,
    pub sentences: Vec<SpeechSentence>,
    pub sentence_index: usize,
    pub position_ms: u64,
    pub chapter_index: usize,
    pub chapters: Vec<ListeningChapter>,
    pub model_id: String,
    pub speaker_id: i32,
    pub speed: f32,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub preview: bool,
    pub prefetch_segments: usize,
    pub buffer: ListeningBuffer,
}

impl Default for ListeningSnapshot {
    fn default() -> Self {
        Self {
            generation: 0,
            state: "idle".into(),
            project_id: String::new(),
            project_name: String::new(),
            chapter_id: String::new(),
            chapter_title: String::new(),
            source_type: "original".into(),
            content_hash: String::new(),
            sentences: vec![],
            sentence_index: 0,
            position_ms: 0,
            chapter_index: 0,
            chapters: vec![],
            model_id: "vits-icefall-zh-aishell3".into(),
            speaker_id: 57,
            speed: 1.0,
            error: None,
            notice: None,
            preview: false,
            prefetch_segments: 3,
            buffer: ListeningBuffer::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ListeningCommand {
    Start {
        project_id: String,
        chapter_id: String,
        #[serde(default)]
        offset_utf16: usize,
        #[serde(default)]
        restore: bool,
    },
    Pause,
    Resume,
    Stop,
    Previous,
    Next,
    Seek {
        chapter_id: String,
        offset_utf16: usize,
    },
    Speed {
        speed: f32,
    },
    Prefetch {
        segments: usize,
    },
    Voice {
        model_id: String,
        speaker_id: i32,
    },
    Preview {
        model_id: String,
        speaker_id: i32,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsVoice {
    pub id: i32,
    pub name: String,
    pub tags: Vec<String>,
    pub source_name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsModelManifest {
    pub id: String,
    pub name: String,
    pub family: String,
    pub revision: String,
    pub url: String,
    pub sha256: String,
    pub download_bytes: u64,
    pub installed_bytes: u64,
    pub model_file: String,
    pub files: Vec<String>,
    pub resource_tier: String,
    pub license: String,
    pub source_url: String,
    pub default_speaker_id: i32,
    pub voices: Vec<TtsVoice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsModelStatus {
    pub manifest: TtsModelManifest,
    pub state: String,
    pub received_bytes: u64,
    pub error: Option<String>,
}

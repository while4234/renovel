use runtime_contracts::listening::TtsModelManifest;
use std::sync::OnceLock;

pub const DEFAULT_MODEL: &str = "vits-icefall-zh-aishell3";
pub fn catalog() -> &'static [TtsModelManifest] {
    static CATALOG: OnceLock<Vec<TtsModelManifest>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../../../contracts/tts-catalog.json"))
            .expect("validated built-in TTS catalog")
    })
}
pub fn model(id: &str) -> Result<&'static TtsModelManifest, String> {
    catalog()
        .iter()
        .find(|item| item.id == id)
        .ok_or_else(|| "不支持的语音模型".into())
}
pub fn check_voice(id: &str, speaker: i32) -> Result<(), String> {
    if model(id)?.voices.iter().any(|voice| voice.id == speaker) {
        Ok(())
    } else {
        Err("请选择已验证的中文女声".into())
    }
}

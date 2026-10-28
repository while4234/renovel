use std::path::Path;

#[derive(Default, Clone)]
pub struct AudioPosition {
    pub position_ms: u64,
    pub finished: bool,
    pub error: Option<String>,
}

/// Owned by the session worker; platform callbacks must never own a WebView.
pub trait AudioBackend {
    fn play(&mut self, path: &Path, offset_ms: u64, title: &str, book: &str) -> Result<(), String>;
    fn pause(&mut self);
    fn resume(&mut self);
    fn stop(&mut self);
    fn position(&self) -> AudioPosition;
}

#[cfg(target_os = "windows")]
pub struct WindowsAudio {
    stream: rodio::OutputStream,
    sink: rodio::Sink,
}
#[cfg(target_os = "windows")]
impl WindowsAudio {
    pub fn new() -> Result<Self, String> {
        let stream = rodio::OutputStreamBuilder::open_default_stream()
            .map_err(|e| format!("无法打开音频设备：{e}"))?;
        let sink = rodio::Sink::connect_new(stream.mixer());
        Ok(Self { stream, sink })
    }
}
#[cfg(target_os = "windows")]
impl AudioBackend for WindowsAudio {
    fn play(
        &mut self,
        path: &Path,
        offset_ms: u64,
        _title: &str,
        _book: &str,
    ) -> Result<(), String> {
        self.sink.stop();
        self.sink = rodio::Sink::connect_new(self.stream.mixer());
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        self.sink
            .append(rodio::Decoder::try_from(file).map_err(|e| e.to_string())?);
        if offset_ms > 0 {
            self.sink
                .try_seek(std::time::Duration::from_millis(offset_ms))
                .map_err(|e| e.to_string())?;
        }
        self.sink.play();
        Ok(())
    }
    fn pause(&mut self) {
        self.sink.pause();
    }
    fn resume(&mut self) {
        self.sink.play();
    }
    fn stop(&mut self) {
        self.sink.stop();
    }
    fn position(&self) -> AudioPosition {
        AudioPosition {
            position_ms: self.sink.get_pos().as_millis() as u64,
            finished: self.sink.empty(),
            error: None,
        }
    }
}

pub struct UnavailableAudio;
impl AudioBackend for UnavailableAudio {
    fn play(&mut self, _: &Path, _: u64, _: &str, _: &str) -> Result<(), String> {
        Err("音频设备不可用".into())
    }
    fn pause(&mut self) {}
    fn resume(&mut self) {}
    fn stop(&mut self) {}
    fn position(&self) -> AudioPosition {
        AudioPosition::default()
    }
}

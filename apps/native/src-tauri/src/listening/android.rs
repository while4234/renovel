//! Activity-independent transport. The Service owns its player and a JNI global reference;
//! the process-level manager owns storage and the inference worker.
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JObject, JString, JValue},
    sys::{jboolean, jlong},
};
use renovel_listening::{
    ListeningCommand,
    audio::{AudioBackend, AudioPosition},
    session::ListeningManager,
};
use std::{
    path::Path,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

static MANAGER: OnceLock<Arc<ListeningManager>> = OnceLock::new();
static LAST_STATE: Mutex<String> = Mutex::new(String::new());
static SERVICE: Mutex<Option<(JavaVM, GlobalRef)>> = Mutex::new(None);
struct Report {
    token: u64,
    position: u64,
    finished: bool,
    error: Option<String>,
}
static REPORT: Mutex<Report> = Mutex::new(Report {
    token: 0,
    position: 0,
    finished: false,
    error: None,
});
pub fn manager() -> Option<Arc<ListeningManager>> {
    MANAGER.get().cloned()
}
pub fn set_manager(manager: Arc<ListeningManager>) {
    let _ = MANAGER.set(manager);
}
pub fn publish(snapshot: &renovel_listening::ListeningSnapshot) {
    if SERVICE.lock().unwrap().is_none() {
        LAST_STATE.lock().unwrap().clear();
        return;
    }
    let mut previous = LAST_STATE.lock().unwrap();
    if *previous != snapshot.state {
        *previous = snapshot.state.clone();
        let _ = dispatch(serde_json::json!({"action":"state","state":snapshot.state}));
    }
}
pub fn wait_ready() -> Result<(), String> {
    let started = Instant::now();
    while SERVICE.lock().unwrap().is_none() {
        if started.elapsed() > Duration::from_secs(4) {
            return Err("Android 听书服务没有启动".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}
fn dispatch(value: serde_json::Value) -> Result<(), String> {
    let locked = SERVICE.lock().unwrap();
    let (vm, service) = locked.as_ref().ok_or("后台听书服务已停止，请点击继续")?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let payload = env
        .new_string(value.to_string())
        .map_err(|e| e.to_string())?;
    env.call_method(
        service.as_obj(),
        "onNativeCommand",
        "(Ljava/lang/String;)V",
        &[JValue::Object(&payload)],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
#[derive(Default)]
pub struct AndroidAudio {
    token: u64,
}
impl AndroidAudio {
    fn send(&self, action: &str) {
        if let Err(error) = dispatch(serde_json::json!({"action":action,"token":self.token})) {
            REPORT.lock().unwrap().error = Some(error);
        }
    }
}
impl AudioBackend for AndroidAudio {
    fn play(&mut self, path: &Path, offset_ms: u64, title: &str, book: &str) -> Result<(), String> {
        self.token += 1;
        *REPORT.lock().unwrap() = Report {
            token: self.token,
            position: offset_ms,
            finished: false,
            error: None,
        };
        dispatch(
            serde_json::json!({"action":"play","token":self.token,"path":path,"offsetMs":offset_ms,"title":title,"book":book}),
        )
    }
    fn pause(&mut self) {
        self.send("pause");
    }
    fn resume(&mut self) {
        self.send("resume");
    }
    fn stop(&mut self) {
        self.send("stop");
    }
    fn position(&self) -> AudioPosition {
        let report = REPORT.lock().unwrap();
        AudioPosition {
            position_ms: report.position,
            finished: report.finished,
            error: report.error.clone(),
        }
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_while4234_renovel_mobilebridge_ListeningService_nativeAttach(
    env: JNIEnv,
    service: JObject,
) {
    if let (Ok(vm), Ok(reference)) = (env.get_java_vm(), env.new_global_ref(service)) {
        *SERVICE.lock().unwrap() = Some((vm, reference));
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_while4234_renovel_mobilebridge_ListeningService_nativeDetach(
    _env: JNIEnv,
    _service: JObject,
) {
    *SERVICE.lock().unwrap() = None;
    if let Some(manager) = manager() {
        std::thread::spawn(move || {
            let _ = manager.command(ListeningCommand::Stop);
        });
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_while4234_renovel_mobilebridge_ListeningService_nativePosition(
    mut env: JNIEnv,
    _service: JObject,
    token: jlong,
    position: jlong,
    finished: jboolean,
    error: JString,
) {
    let mut report = REPORT.lock().unwrap();
    if token as u64 != report.token {
        return;
    }
    report.position = position.max(0) as u64;
    report.finished = finished != 0;
    if let Ok(message) = env.get_string(&error) {
        let text: String = message.into();
        if !text.is_empty() {
            report.error = Some(text);
        }
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_while4234_renovel_mobilebridge_ListeningService_nativeControl(
    mut env: JNIEnv,
    _service: JObject,
    action: JString,
) {
    let Ok(text) = env.get_string(&action) else {
        return;
    };
    let text: String = text.into();
    let command = match text.as_str() {
        "pause" => ListeningCommand::Pause,
        "resume" => ListeningCommand::Resume,
        "previous" => ListeningCommand::Previous,
        "next" => ListeningCommand::Next,
        "stop" => ListeningCommand::Stop,
        _ => return,
    };
    if let Some(manager) = manager() {
        std::thread::spawn(move || {
            let _ = manager.command(command);
        });
    }
}

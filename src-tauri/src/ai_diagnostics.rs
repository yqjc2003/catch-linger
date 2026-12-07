use serde_json::{json, Value};
use std::{io::Write, path::PathBuf, sync::{atomic::{AtomicBool, Ordering}, Mutex}};
use tauri::Emitter;

static LOG_LOCK: Mutex<()> = Mutex::new(());
struct TraceSwitch(AtomicBool);
impl TraceSwitch {
    const fn new() -> Self { Self(AtomicBool::new(false)) }
    fn set(&self, enabled: bool) { self.0.store(enabled, Ordering::SeqCst); }
    fn enabled(&self) -> bool { self.0.load(Ordering::SeqCst) }
}
static TRACE_ENABLED: TraceSwitch = TraceSwitch::new();

pub fn set_trace_enabled(enabled: bool) { TRACE_ENABLED.set(enabled); }

pub fn log_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    Ok(crate::data_dir(app)?.join("logs").join("ai-diagnostics.jsonl"))
}

// Only callers' explicitly selected metadata is persisted. Prompts, responses,
// API keys and provider error messages must never be passed as `details`.
pub fn record(app: Option<&tauri::AppHandle>, id: &str, stage: &str, details: Value) {
    let Some(app) = app else { return; };
    let Ok(_guard) = LOG_LOCK.lock() else { return; };
    let Ok(path) = log_path(app) else { return; };
    let Some(parent) = path.parent() else { return; };
    if std::fs::create_dir_all(parent).is_err() { return; }
    let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) else { return; };
    let entry = json!({"time": chrono::Local::now().to_rfc3339(), "request_id": id, "stage": stage, "details": details});
    let _ = writeln!(file, "{entry}");
}

pub fn emit(app: Option<&tauri::AppHandle>, payload: Value) {
    if TRACE_ENABLED.enabled() {
        if let Some(app) = app { let _ = app.emit("ai-call-trace", payload); }
    }
}

pub fn provider_error_category(body: &str) -> &'static str {
    let text = body.to_ascii_lowercase();
    if text.contains("context length") || text.contains("context window") || text.contains("too many tokens") { "context_limit" }
    else if text.contains("model") && (text.contains("not found") || text.contains("does not exist")) { "model_not_found" }
    else if text.contains("memory") || text.contains("out of memory") { "insufficient_memory" }
    else if text.contains("unsupported") || text.contains("not supported") { "unsupported_request" }
    else if text.contains("json") || text.contains("format") { "invalid_format" }
    else if text.contains("auth") || text.contains("api key") { "authentication" }
    else { "other" }
}

pub fn finish_reason(value: Option<&str>) -> &'static str {
    match value { Some("stop") => "stop", Some("length") => "length", Some("content_filter") => "content_filter", Some("tool_calls") => "tool_calls", None => "missing", _ => "other" }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classifies_without_returning_raw_provider_content() {
        assert_eq!(provider_error_category("model xyz not found; secret"), "model_not_found");
        assert_eq!(provider_error_category("context length too long"), "context_limit");
        assert_eq!(provider_error_category("private content or key"), "other");
        assert_eq!(finish_reason(Some("private content")), "other");
    }
    #[test]
    fn trace_switch_defaults_off_and_respects_changes() {
        let setting = TraceSwitch::new();
        assert!(!setting.enabled());
        setting.set(true);
        assert!(setting.enabled());
        setting.set(false);
        assert!(!setting.enabled());
    }
}

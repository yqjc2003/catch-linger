use rmcp::ServiceExt;
use serde_json::{json, Value};
use std::io::Write;
use std::sync::{Mutex, OnceLock};

static LOG_PATH: OnceLock<std::path::PathBuf> = OnceLock::new();
static LOG_LOCK: Mutex<()> = Mutex::new(());

fn init_log(app: &tauri::AppHandle) -> Result<(), String> {
    let dir = crate::data_dir(app)?.join("logs");
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建 MCP 日志目录：{e}"))?;
    let path = dir.join("pagehub-mcp.log");
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("无法打开 MCP 日志：{e}"))?;
    let _ = LOG_PATH.set(path);
    Ok(())
}

pub(crate) fn log_event(event: &str, details: Value) {
    let Some(path) = LOG_PATH.get() else {
        return;
    };
    let Ok(_guard) = LOG_LOCK.lock() else {
        return;
    };
    let entry = json!({"time": chrono::Local::now().to_rfc3339(), "pid": std::process::id(), "event": event, "details": details});
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{entry}");
    }
}

pub(crate) fn log_url(raw: &str) -> String {
    match url::Url::parse(raw.trim()) {
        Ok(mut url) if matches!(url.scheme(), "http" | "https") => {
            let _ = url.set_username("");
            let _ = url.set_password(None);
            url.set_query(None);
            url.set_fragment(None);
            url.to_string()
        }
        _ => "<invalid>".into(),
    }
}

pub fn is_stdio_executable() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_lowercase()))
        .is_some_and(|name| name == "pagehub-mcp.exe" || name == "pagehub-mcp")
}

// The stdio server uses the same executable with a dedicated name, so installed
// builds need no separate runtime or packaging step.
pub fn install_bridge(app: &tauri::AppHandle) -> Result<String, String> {
    let source = std::env::current_exe().map_err(|e| format!("无法定位应用程序：{e}"))?;
    #[cfg(windows)]
    {
        let bundled = source.with_file_name("pagehub-mcp.exe");
        if bundled.is_file() && source.with_file_name("uninstall.exe").is_file() {
            return Ok(bundled.to_string_lossy().into_owned());
        }
    }
    let metadata = source.metadata().map_err(|e| e.to_string())?;
    let modified = metadata
        .modified()
        .map_err(|e| e.to_string())?
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let dir = crate::data_dir(app)?
        .join("mcp")
        .join(format!("{modified}-{}", metadata.len()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建 MCP 目录：{e}"))?;
    let target = dir.join(if cfg!(windows) {
        "pagehub-mcp.exe"
    } else {
        "pagehub-mcp"
    });
    if !target.is_file() {
        let temporary = dir.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
        let result = (|| -> Result<(), String> {
            std::fs::copy(&source, &temporary).map_err(|e| format!("无法安装 MCP 程序：{e}"))?;
            match std::fs::rename(&temporary, &target) {
                Ok(()) => Ok(()),
                Err(_) if target.is_file() => Ok(()),
                Err(e) => Err(format!("无法安装 MCP 程序：{e}")),
            }
        })();
        let _ = std::fs::remove_file(temporary);
        result?;
    }
    Ok(target.to_string_lossy().into_owned())
}

pub fn run() -> Result<(), String> {
    let mut context = tauri::generate_context!();
    context.config_mut().app.windows.clear();
    let app = tauri::Builder::default()
        .build(context)
        .map_err(|e| format!("无法初始化本地 MCP：{e}"))?;
    if let Err(error) = init_log(app.handle()) {
        eprintln!("{error}");
    }
    log_event(
        "process_started",
        json!({ "data_dir": crate::data_dir(app.handle()).ok().map(|path| path.to_string_lossy().into_owned()) }),
    );
    let server = crate::local_mcp::LocalServer::new(app.handle().clone());
    // Keep the native event loop alive: browser fallback needs WebView2 even
    // when the collection is accessed only through stdio.
    let handle = app.handle().clone();
    let outcome = std::sync::Arc::new(Mutex::new(Ok(())));
    let saved_outcome = outcome.clone();
    tauri::async_runtime::spawn(async move {
        let result: Result<(), String> = async move {
            let service = server
                .serve(rmcp::transport::stdio())
                .await
                .map_err(|e| format!("MCP 启动失败：{e}"))?;
            log_event("service_ready", json!({}));
            service
                .waiting()
                .await
                .map_err(|e| format!("MCP 服务失败：{e}"))?;
            Ok(())
        }
        .await;
        match &result {
            Ok(()) => log_event("process_stopped", json!({})),
            Err(error) => log_event("service_error", json!({"message": error})),
        }
        let code = if result.is_ok() { 0 } else { 1 };
        if let Ok(mut saved) = saved_outcome.lock() {
            *saved = result;
        }
        handle.exit(code);
    });
    app.run(|_, event| {
        if let tauri::RunEvent::ExitRequested {
            code: None, api, ..
        } = event
        {
            api.prevent_exit();
        }
    });
    let result = outcome.lock().map_err(|_| "无法读取 MCP 退出状态")?.clone();
    result
}

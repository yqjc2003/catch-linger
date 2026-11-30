use rmcp::ServiceExt;

pub fn is_stdio_executable() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_lowercase()))
        .is_some_and(|name| name == "cl-mcp.exe" || name == "cl-mcp")
}

// The stdio server uses the same executable with a dedicated name, so installed
// builds need no separate runtime or packaging step.
pub fn install_bridge(app: &tauri::AppHandle) -> Result<String, String> {
    let source = std::env::current_exe().map_err(|e| format!("无法定位应用程序：{e}"))?;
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
        "cl-mcp.exe"
    } else {
        "cl-mcp"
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
    let server = crate::local_mcp::LocalServer::new(app.handle().clone());
    tauri::async_runtime::block_on(async move {
        let service = server
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|e| format!("MCP 启动失败：{e}"))?;
        service
            .waiting()
            .await
            .map_err(|e| format!("MCP 服务失败：{e}"))?;
        Ok(())
    })
}

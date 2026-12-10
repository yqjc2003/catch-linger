use std::io::{Read, Write};
use rmcp::handler::server::wrapper::Parameters;
use serde_json::{json, Value};

const MAX_MESSAGE: usize = 32 * 1024 * 1024;

pub fn is_native_executable() -> bool {
    std::env::current_exe().ok().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .is_some_and(|name| name == "pagehub-native")
}

fn read_message(input: &mut impl Read) -> Result<Value, String> {
    let mut header = [0u8; 4];
    input.read_exact(&mut header).map_err(|e| format!("无法读取消息长度：{e}"))?;
    let len = u32::from_ne_bytes(header) as usize;
    if len == 0 || len > MAX_MESSAGE { return Err("页面数据过大或消息无效。".into()); }
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes).map_err(|e| format!("无法读取消息：{e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("消息格式无效：{e}"))
}

fn write_message(output: &mut impl Write, value: &Value) -> Result<(), String> {
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if bytes.len() > 1024 * 1024 { return Err("响应过大".into()); }
    output.write_all(&(bytes.len() as u32).to_ne_bytes()).and_then(|_| output.write_all(&bytes)).and_then(|_| output.flush()).map_err(|e| e.to_string())
}

pub fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let cli = args.get(1).is_some_and(|s| s == "save");
    let request = if cli {
        json!({"url": args.get(2).ok_or("用法：pagehub-native.exe save <HTTP(S) URL>")?})
    } else {
        match read_message(&mut std::io::stdin().lock()) {
            Ok(value) => value,
            Err(error) => { write_message(&mut std::io::stdout().lock(), &json!({"ok":false,"error":error}))?; return Ok(()); }
        }
    };
    let mut context = tauri::generate_context!();
    context.config_mut().app.windows.clear();
    let app = tauri::Builder::default().build(context).map_err(|e| e.to_string())?;
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        let result: Result<Value, String> = async {
            let url = request.get("url").and_then(Value::as_str).ok_or("缺少网址")?.to_owned();
            let page = match request.get("page") { Some(value) if !value.is_null() => Some(serde_json::from_value(value.clone()).map_err(|e| format!("页面数据无效：{e}"))?), _ => None };
            let result = crate::local_mcp::LocalServer::new(handle.clone())
                .pagehub_save(Parameters(crate::local_mcp::CaptureUrl { url, page })).await.map_err(|e| e.message.to_string())?;
            let value = serde_json::to_value(result).map_err(|e| e.to_string())?;
            let content = value.pointer("/content/0/text").and_then(Value::as_str).ok_or("收录结果无效")?;
            serde_json::from_str(content).map_err(|e| format!("收录结果无效：{e}"))
        }.await;
        let response = match result { Ok(data) => json!({"ok":true,"data":data}), Err(error) => json!({"ok":false,"error":error}) };
        let success = response["ok"] == true;
        let written = if cli { writeln!(std::io::stdout().lock(), "{response}").map_err(|e| e.to_string()) } else { write_message(&mut std::io::stdout().lock(), &response) };
        handle.exit(if success && written.is_ok() { 0 } else { 1 });
    });
    app.run(|_, event| { if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event { api.prevent_exit(); } });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn message_roundtrip_and_limit() {
        let value = json!({"url":"https://example.com/", "text":"中文"});
        let mut bytes = Vec::new();
        write_message(&mut bytes, &value).unwrap();
        assert_eq!(read_message(&mut bytes.as_slice()).unwrap(), value);
        assert!(read_message(&mut ((MAX_MESSAGE as u32 + 1).to_ne_bytes()).as_slice()).is_err());
    }
}

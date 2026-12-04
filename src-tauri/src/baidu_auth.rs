use serde::Serialize;
use std::sync::Mutex;
use tauri::{Emitter, Manager};

// The session is deliberately ephemeral; an access token is a bearer credential.
static SESSION: Mutex<Option<Session>> = Mutex::new(None);
struct Session { state: String, access_token: Option<String> }

#[derive(Serialize)]
pub(crate) struct AuthorizationRequest { authorization_url: String }

#[tauri::command]
pub(crate) async fn baidu_begin_authorization(app: tauri::AppHandle) -> Result<AuthorizationRequest, String> {
    let config: serde_json::Value = serde_json::from_str(include_str!("../baidu-config.json"))
        .map_err(|_| "百度网盘配置文件无效")?;
    let app_key = config.get("app_key").and_then(|value| value.as_str()).filter(|value| !value.trim().is_empty()).ok_or("百度网盘配置缺少 AppKey")?;
    let state = uuid::Uuid::new_v4().to_string();
    let mut url = url::Url::parse("https://openapi.baidu.com/oauth/2.0/authorize").map_err(|_| "授权地址无效")?;
    url.query_pairs_mut().append_pair("response_type", "token").append_pair("client_id", app_key)
        .append_pair("redirect_uri", "oob").append_pair("scope", "basic,netdisk").append_pair("state", &state);
    *SESSION.lock().map_err(|_| "无法保存授权状态")? = Some(Session { state, access_token: None });
    if let Some(window) = app.get_webview_window("baidu-authorization") { let _ = window.destroy(); }
    let callback_app = app.clone();
    tauri::WebviewWindowBuilder::new(&app, "baidu-authorization", tauri::WebviewUrl::External(url.clone()))
        .title("百度网盘授权")
        .inner_size(900.0, 700.0)
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .on_download(|_, _| false)
        .on_navigation(move |url| {
            if url.host_str() == Some("openapi.baidu.com") && url.path().trim_end_matches('/') == "/oauth/2.0/login_success" {
                let result = baidu_finish_authorization(callback_app.clone(), url.as_str().to_string());
                let event = match result { Ok(()) => "ok".to_string(), Err(error) => error };
                let _ = callback_app.emit("baidu-authorization-result", event);
                if let Some(window) = callback_app.get_webview_window("baidu-authorization") {
                    tauri::async_runtime::spawn(async move { let _ = window.close(); });
                }
                return false;
            }
            matches!(url.scheme(), "http" | "https")
        })
        .build().map_err(|_| "无法打开百度授权窗口")?;
    Ok(AuthorizationRequest { authorization_url: url.into() })
}

#[tauri::command]
pub(crate) fn baidu_finish_authorization(app: tauri::AppHandle, callback_url: String) -> Result<(), String> {
    let url = url::Url::parse(callback_url.trim()).map_err(|_| "请粘贴完整的百度授权结果地址")?;
    if !matches!(url.scheme(), "https" | "http") || url.host_str() != Some("openapi.baidu.com") || url.path().trim_end_matches('/') != "/oauth/2.0/login_success" {
        return Err("授权结果地址不是百度的登录完成页面".into());
    }
    let fragment = url.fragment().ok_or("授权结果中没有令牌")?;
    let pairs: std::collections::HashMap<_, _> = url::form_urlencoded::parse(fragment.as_bytes()).into_owned().collect();
    let mut guard = SESSION.lock().map_err(|_| "无法保存授权状态")?;
    let session = guard.as_mut().ok_or("请先开始授权")?;
    if pairs.get("state") != Some(&session.state) { return Err("授权状态不匹配，请重新开始授权".into()); }
    let token = pairs.get("access_token").filter(|s| !s.is_empty()).ok_or("百度未返回访问令牌")?;
    let lifetime = pairs.get("expires_in").and_then(|v| v.parse::<i64>().ok()).filter(|v| *v > 0).ok_or("百度未返回有效的授权期限")?;
    let expires_at = chrono::Utc::now().timestamp().checked_add(lifetime).ok_or("授权期限无效")?;
    let contents = serde_json::json!({"token": token, "expires_at": expires_at}).to_string();
    std::fs::write(crate::data_dir(&app)?.join("baidu-session.json"), contents).map_err(|e| format!("无法保存授权：{e}"))?;
    session.access_token = Some(token.clone());
    Ok(())
}

#[tauri::command]
pub(crate) fn baidu_cancel_authorization() { if let Ok(mut guard) = SESSION.lock() { *guard = None; } }

#[tauri::command]
pub(crate) fn baidu_session_status(app: tauri::AppHandle) -> Result<bool, String> {
    let path = crate::data_dir(&app)?.join("baidu-session.json");
    let bytes = match std::fs::read(path) { Ok(bytes) => bytes, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false), Err(e) => return Err(format!("无法读取授权：{e}")) };
    let saved: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| "保存的百度授权无效，请重新授权")?;
    let token = saved.get("token").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).ok_or("保存的百度授权无效")?;
    let expires = saved.get("expires_at").and_then(|v| v.as_i64()).ok_or("保存的百度授权无效")?;
    if expires <= chrono::Utc::now().timestamp() + 60 { return Ok(false); }
    *SESSION.lock().map_err(|_| "无法恢复授权状态")? = Some(Session { state: String::new(), access_token: Some(token.to_string()) });
    Ok(true)
}

// 百度要求使用分片 MD5。采用本地系统提供的哈希实现，避免为上传引入服务端。
#[cfg(windows)]
fn md5_hex(bytes: &[u8]) -> Result<String, String> {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    // The child process receives only bytes on stdin; no paths or credentials enter the command line.
    let mut child = Command::new("powershell.exe")
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .args(["-NoProfile", "-NonInteractive", "-Command", "$h=[Security.Cryptography.MD5]::Create(); $s=[Console]::OpenStandardInput(); try { [BitConverter]::ToString($h.ComputeHash($s)).Replace('-','').ToLowerInvariant() } finally { $h.Dispose(); $s.Dispose() }"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|_| "无法计算文件校验值")?;
    let write_result = child.stdin.take().ok_or("无法计算文件校验值")?.write_all(bytes);
    let output = child.wait_with_output().map_err(|_| "无法计算文件校验值")?;
    write_result.map_err(|_| "无法计算文件校验值")?;
    if !output.status.success() { return Err("无法计算文件校验值".into()); }
    let digest = String::from_utf8(output.stdout).map_err(|_| "校验值无效")?.trim().to_string();
    if digest.len() != 32 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) { return Err("校验值无效".into()); }
    Ok(digest)
}
#[cfg(not(windows))]
fn md5_hex(_: &[u8]) -> Result<String, String> { Err("当前平台暂不支持上传".into()) }

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn computes_upload_chunk_md5() {
        assert_eq!(super::md5_hex(b"abc").unwrap(), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(super::md5_hex(b"").unwrap(), "d41d8cd98f00b204e9800998ecf8427e");
    }
    #[test]
    fn rejects_clock_for_different_cloud_file() {
        let file = super::CloudFile { fs_id: 7, size: 60, server_mtime: 12, md5: Some("abcd".into()) };
        let good = br#"{"version":1,"database_fs_id":7,"database_size":60,"database_server_mtime":12,"database_server_md5":"abcd","updated_ms":123}"#;
        assert_eq!(super::parse_remote_clock(good, &file).unwrap(), 123);
        let wrong = br#"{"version":1,"database_fs_id":8,"database_size":60,"database_server_mtime":12,"database_server_md5":"abcd","updated_ms":123}"#;
        assert!(super::parse_remote_clock(wrong, &file).is_err());
    }
}

async fn api_json(response: reqwest::Response) -> Result<serde_json::Value, String> {
    let status = response.status();
    let value: serde_json::Value = response.json().await.map_err(|_| "百度网盘返回了无效响应")?;
    if !status.is_success() { return Err(format!("百度网盘请求失败：HTTP {status}")); }
    if let Some(n) = value.get("errno").and_then(|v| v.as_i64()) { if n != 0 { return Err(format!("百度网盘请求失败，错误码 {n}")); } }
    if value.get("error_code").is_some() { return Err("百度网盘授权或接口调用失败，请重新授权".into()); }
    Ok(value)
}

#[derive(Clone, Serialize)]
struct SyncProgress { message: String, percent: Option<u8> }

fn report_progress(app: &tauri::AppHandle, message: &str, percent: Option<u8>) {
    let _ = app.emit("baidu-sync-progress", SyncProgress { message: message.into(), percent });
}

async fn upload_bytes(app: &tauri::AppHandle, client: &reqwest::Client, token: &str, remote: &str, bytes: &[u8], expected: Option<&CloudFile>) -> Result<u64, String> {
    let mut hashes = Vec::new();
    let count = bytes.chunks(4 * 1024 * 1024).len();
    if remote == CLOUD_PATH { report_progress(app, "正在计算文件校验值", Some(0)); }
    for (index, chunk) in bytes.chunks(4 * 1024 * 1024).enumerate() {
        hashes.push(md5_hex(chunk)?);
        if remote == CLOUD_PATH { report_progress(app, "正在计算文件校验值", Some((((index + 1) * 100) / count) as u8)); }
    }
    if hashes.is_empty() { return Err("数据库快照为空".into()); }
    let blocks = serde_json::to_string(&hashes).map_err(|_| "无法准备分片列表")?;
    let size = bytes.len().to_string();
    let pre = api_json(client.post("https://pan.baidu.com/rest/2.0/xpan/file")
        .query(&[("method", "precreate"), ("access_token", token)])
        .form(&[("path", remote), ("size", size.as_str()), ("isdir", "0"), ("autoinit", "1"), ("rtype", "2"), ("block_list", blocks.as_str())])
        .send().await.map_err(|_| "预上传请求失败")?).await?;
    let upload_id = pre.get("uploadid").and_then(|v| v.as_str()).ok_or("百度未返回上传标识")?;
    let needed = pre.get("block_list").and_then(|v| v.as_array()).ok_or("百度未返回分片列表")?;
    if remote == CLOUD_PATH { report_progress(app, "正在上传数据库", Some(0)); }
    for (completed, part) in needed.iter().enumerate() {
        let index = part.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or("百度返回的分片编号无效")?;
        let start = index.checked_mul(4 * 1024 * 1024).ok_or("分片编号无效")?;
        if start >= bytes.len() { return Err("百度返回的分片编号超出范围".into()); }
        let chunk = &bytes[start..(start + 4 * 1024 * 1024).min(bytes.len())];
        let boundary = format!("catchlinger{}", uuid::Uuid::new_v4().simple());
        let mut body = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"part\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        body.extend_from_slice(chunk); body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let partseq = index.to_string();
        let response = api_json(client.post("https://d.pcs.baidu.com/rest/2.0/pcs/superfile2")
            .query(&[("method", "upload"), ("access_token", token), ("type", "tmpfile"), ("path", remote), ("uploadid", upload_id), ("partseq", partseq.as_str())])
            .header(reqwest::header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}")).body(body)
            .send().await.map_err(|_| "上传分片失败")?).await?;
        if response.get("md5").and_then(|v| v.as_str()) != Some(hashes[index].as_str()) { return Err("上传分片校验失败".into()); }
        if remote == CLOUD_PATH { report_progress(app, "正在上传数据库", Some((((completed + 1) * 100) / needed.len()) as u8)); }
    }
    if remote == CLOUD_PATH { report_progress(app, "正在完成云端文件", None); }
    if find_cloud_file(client, token, remote).await?.as_ref() != expected { return Err("上传期间云端文件发生变化，请重试".into()); }
    let created = api_json(client.post("https://pan.baidu.com/rest/2.0/xpan/file")
        .query(&[("method", "create"), ("access_token", token)])
        .form(&[("path", remote), ("size", size.as_str()), ("isdir", "0"), ("rtype", "2"), ("uploadid", upload_id), ("block_list", blocks.as_str())])
        .send().await.map_err(|_| "创建云端文件失败")?).await?;
    if created.get("path").and_then(|v| v.as_str()) != Some(remote) { return Err("百度未按固定名称保存文件，请检查网盘中的重复文件".into()); }
    created.get("fs_id").and_then(|v| v.as_u64()).ok_or("百度未返回已上传文件编号".into())
}

static SYNC_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const CLOUD_PATH: &str = "/apps/CatchLinger/catchlinger.db";
const CLOCK_PATH: &str = "/apps/CatchLinger/catchlinger.sync.json";

#[derive(Clone, Debug, PartialEq, Eq)]
struct CloudFile { fs_id: u64, size: u64, server_mtime: i64, md5: Option<String> }

fn parse_remote_clock(bytes: &[u8], file: &CloudFile) -> Result<i64, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| "云端时间文件无效")?;
    if value.get("version").and_then(|v| v.as_u64()) != Some(1) || value.get("database_fs_id").and_then(|v| v.as_u64()) != Some(file.fs_id) || value.get("database_size").and_then(|v| v.as_u64()) != Some(file.size) || value.get("database_server_mtime").and_then(|v| v.as_i64()) != Some(file.server_mtime) || value.get("database_server_md5").and_then(|v| v.as_str()) != file.md5.as_deref() { return Err("云端时间文件与数据库不匹配，已停止同步".into()); }
    let time = value.get("updated_ms").and_then(|v| v.as_i64()).ok_or("云端时间文件缺少更新时间")?;
    if time < 0 { return Err("云端更新时间无效".into()); }
    Ok(time)
}

async fn find_cloud_file(client: &reqwest::Client, token: &str, path: &str) -> Result<Option<CloudFile>, String> {
    let mut start = 0usize;
    loop {
        let offset = start.to_string();
        let response = client.get("https://pan.baidu.com/rest/2.0/xpan/file")
            .query(&[("method", "list"), ("access_token", token), ("dir", "/apps/CatchLinger"), ("start", offset.as_str()), ("limit", "1000")])
            .send().await.map_err(|_| "无法读取网盘目录")?;
        let status = response.status();
        let value: serde_json::Value = response.json().await.map_err(|_| "网盘目录响应无效")?;
        let code = value.get("errno").and_then(|v| v.as_i64()).ok_or("网盘目录响应缺少状态")?;
        if status.is_success() && code == -9 { return Ok(None); }
        if !status.is_success() || code != 0 { return Err(format!("无法读取网盘目录，错误码 {code}")); }
        let list = value.get("list").and_then(|v| v.as_array()).ok_or("网盘目录响应缺少文件列表")?;
        for item in list {
            if item.get("path").and_then(|v| v.as_str()) == Some(path) {
                if item.get("isdir").and_then(|v| v.as_i64()) != Some(0) { return Err("云端同步路径不是文件".into()); }
                return Ok(Some(CloudFile { fs_id: item.get("fs_id").and_then(|v| v.as_u64()).ok_or("网盘文件编号无效")?, size: item.get("size").and_then(|v| v.as_u64()).ok_or("网盘文件大小无效")?, server_mtime: item.get("server_mtime").and_then(|v| v.as_i64()).ok_or("网盘文件时间无效")?, md5: item.get("md5").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string) }));
            }
        }
        if list.len() < 1000 { return Ok(None); }
        start = start.checked_add(list.len()).ok_or("网盘目录过大")?;
    }
}

async fn download_cloud(client: &reqwest::Client, token: &str, file: &CloudFile, progress: Option<&tauri::AppHandle>) -> Result<Vec<u8>, String> {
    if file.size == 0 || file.size > 512 * 1024 * 1024 { return Err("云端数据库大小不受支持".into()); }
    let ids = format!("[{}]", file.fs_id);
    let meta = api_json(client.get("https://pan.baidu.com/rest/2.0/xpan/multimedia")
        .query(&[("method", "filemetas"), ("access_token", token), ("fsids", ids.as_str()), ("dlink", "1")])
        .send().await.map_err(|_| "无法获取云端下载地址")?).await?;
    let entry = meta.get("list").and_then(|v| v.as_array()).and_then(|v| v.first()).ok_or("云端文件元数据无效")?;
    if entry.get("fs_id").and_then(|v| v.as_u64()) != Some(file.fs_id) { return Err("云端文件编号不匹配".into()); }
    let link = entry.get("dlink").and_then(|v| v.as_str()).ok_or("百度未提供下载地址")?;
    let parsed = url::Url::parse(link).map_err(|_| "云端下载地址无效")?;
    let host = parsed.host_str().unwrap_or("");
    if parsed.scheme() != "https" || !(host == "baidu.com" || host.ends_with(".baidu.com") || host == "baidupcs.com" || host.ends_with(".baidupcs.com")) { return Err("云端下载地址无效".into()); }
    let mut response = client.get(parsed).query(&[("access_token", token)]).header(reqwest::header::USER_AGENT, "pan.baidu.com")
        .send().await.map_err(|_| "下载云端数据库失败")?;
    if !response.status().is_success() { return Err(format!("下载云端数据库失败：HTTP {}", response.status())); }
    if response.content_length().is_some_and(|n| n != file.size) { return Err("云端数据库长度不匹配".into()); }
    let mut bytes = Vec::with_capacity(file.size as usize);
    let mut last_percent = 0;
    if let Some(app) = progress { report_progress(app, "正在下载云端数据库", Some(0)); }
    while let Some(chunk) = response.chunk().await.map_err(|_| "读取云端数据库失败")? {
        if bytes.len().saturating_add(chunk.len()) > file.size as usize { return Err("云端数据库长度不匹配".into()); }
        bytes.extend_from_slice(&chunk);
        let percent = ((bytes.len() as u64 * 100) / file.size) as u8;
        if percent != last_percent { if let Some(app) = progress { report_progress(app, "正在下载云端数据库", Some(percent)); } last_percent = percent; }
    }
    if bytes.len() as u64 != file.size { return Err("云端数据库下载不完整".into()); }
    Ok(bytes)
}

fn snapshot_time(path: &std::path::Path) -> Result<i64, String> {
    let db = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| "同步数据库无法打开")?;
    let ok: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(|_| "同步数据库校验失败")?;
    if ok != "ok" { return Err("同步数据库已损坏".into()); }
    for table in ["items", "settings", "reader_notes", "custom_tags", "item_images", "sync_clock"] {
        let exists: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)", [table], |r| r.get(0)).map_err(|_| "同步数据库结构无效")?;
        if !exists { return Err(format!("同步数据库缺少数据表：{table}")); }
    }
    db.query_row("SELECT updated_ms FROM sync_clock WHERE id=1", [], |r| r.get(0)).map_err(|_| "同步数据库缺少更新时间".into())
}

#[tauri::command]
pub(crate) async fn baidu_upload_snapshot(app: tauri::AppHandle, local_storage: std::collections::HashMap<String, String>) -> Result<String, String> {
    let _sync = SYNC_LOCK.lock().await;
    report_progress(&app, "正在比较本地和云端备份", None);
    let token = { let guard = SESSION.lock().map_err(|_| "无法读取授权状态")?; guard.as_ref().and_then(|s| s.access_token.clone()).ok_or("请先完成百度网盘授权")? };
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(300)).build().map_err(|_| "无法启动网络连接")?;
    let remote = find_cloud_file(&client, &token, CLOUD_PATH).await?;
    let remote_clock = find_cloud_file(&client, &token, CLOCK_PATH).await?;
    let dir = crate::data_dir(&app)?;
    let temp = dir.join(format!(".cloud-{}.db", uuid::Uuid::new_v4()));
    let local = dir.join(format!(".sync-local-{}.db", uuid::Uuid::new_v4()));
    let result = async {
        let observer = crate::database(&app)?;
        let version = crate::database_version(&observer).map_err(|e| e.to_string())?;
        let remote_time = match (&remote, &remote_clock) {
            (None, None) => None,
            (Some(file), Some(clock)) => {
                if clock.size > 65536 { return Err("云端时间文件过大".into()); }
                let bytes = download_cloud(&client, &token, clock, None).await?;
                Some(parse_remote_clock(&bytes, file)?)
            },
            _ => return Err("云端数据库和时间文件不完整，已停止同步".into()),
        };
        let local_time: i64 = observer.query_row("SELECT updated_ms FROM sync_clock WHERE id=1", [], |r| r.get(0)).map_err(|_| "本地更新时间无效")?;
        let decision = crate::sync_decision::decide(local_time, remote_time, remote.is_some()).map_err(str::to_string)?;
        if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("同步期间本地数据发生变化，请重试".into()); }
        if find_cloud_file(&client, &token, CLOUD_PATH).await? != remote || find_cloud_file(&client, &token, CLOCK_PATH).await? != remote_clock { return Err("同步期间云端数据发生变化，请重试".into()); }
        match decision {
            crate::sync_decision::SyncDecision::Unchanged => Ok("本地与云端已是最新".to_string()),
            crate::sync_decision::SyncDecision::Upload => {
                report_progress(&app, "正在准备数据库快照", None);
                observer.execute("VACUUM INTO ?1", [local.to_string_lossy().as_ref()]).map_err(|e| format!("创建本地快照失败：{e}"))?;
                if snapshot_time(&local)? != local_time || crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("同步期间本地数据发生变化，请重试".into()); }
                if find_cloud_file(&client, &token, CLOUD_PATH).await? != remote || find_cloud_file(&client, &token, CLOCK_PATH).await? != remote_clock { return Err("同步期间云端数据发生变化，请重试".into()); }
                let bytes = std::fs::read(&local).map_err(|_| "读取本地快照失败")?;
                let fs_id = upload_bytes(&app, &client, &token, CLOUD_PATH, &bytes, remote.as_ref()).await?;
                let uploaded = find_cloud_file(&client, &token, CLOUD_PATH).await?.ok_or("未找到刚上传的数据库")?;
                if uploaded.fs_id != fs_id || uploaded.size != bytes.len() as u64 { return Err("上传后云端数据库信息不匹配".into()); }
                let clock = serde_json::json!({"version": 1, "database_fs_id": fs_id, "database_size": bytes.len(), "database_server_mtime": uploaded.server_mtime, "database_server_md5": uploaded.md5, "updated_ms": local_time}).to_string();
                report_progress(&app, "正在更新云端时间文件", None);
                upload_bytes(&app, &client, &token, CLOCK_PATH, clock.as_bytes(), remote_clock.as_ref()).await.map_err(|e| format!("数据库已上传，但更新时间文件上传失败：{e}"))?;
                Ok("本地数据较新，已同步到百度网盘".into())
            }
            crate::sync_decision::SyncDecision::Download => {
                let file = remote.as_ref().ok_or("云端数据库不存在")?;
                let bytes = download_cloud(&client, &token, file, Some(&app)).await?;
                report_progress(&app, "正在校验云端数据库", None);
                std::fs::write(&temp, bytes).map_err(|_| "无法保存云端临时数据库")?;
                if Some(snapshot_time(&temp)?) != remote_time { return Err("云端数据库与更新时间不匹配，已停止同步".into()); }
                if find_cloud_file(&client, &token, CLOUD_PATH).await? != remote || find_cloud_file(&client, &token, CLOCK_PATH).await? != remote_clock { return Err("同步期间云端数据发生变化，请重试".into()); }
                let backup_dir = dir.join("backups");
                std::fs::create_dir_all(&backup_dir).map_err(|e| e.to_string())?;
                let safety = backup_dir.join(crate::backup_filename()?);
                report_progress(&app, "正在备份并还原本地数据库", None);
                crate::write_backup(&app, &safety, &local_storage, true)?;
                if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("同步期间本地数据发生变化，请重试".into()); }
                let staged = rusqlite::Connection::open_with_flags(&temp, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| "无法打开云端数据库")?;
                let mut target = crate::database(&app)?;
                let backup = rusqlite::backup::Backup::new(&staged, &mut target).map_err(|e| format!("无法恢复云端数据库：{e}"))?;
                backup.run_to_completion(128, std::time::Duration::from_millis(50), None).map_err(|e| format!("恢复云端数据库失败：{e}"))?;
                drop(backup);
                let _ = app.emit("collection-changed", ());
                Ok("云端数据较新，已恢复到本地；还原前数据已备份".into())
            }
        }
    }.await;
    let _ = std::fs::remove_file(&temp); let _ = std::fs::remove_file(&local);
    result
}

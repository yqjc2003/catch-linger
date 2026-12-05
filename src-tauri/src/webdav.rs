use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use tauri::Emitter;

static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
#[derive(Clone, Serialize, Deserialize)]
struct Config { url: String, username: String, password: String, #[serde(default)] allow_invalid_cert: bool, #[serde(default = "default_mode")] mode: String }
fn default_mode() -> String { "push".into() }
fn network_error(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut message = error.to_string();
    let mut cause = std::error::Error::source(&error);
    while let Some(err) = cause { message.push_str(": "); message.push_str(&err.to_string()); cause = err.source(); }
    if message.len() > 400 { message.truncate(400); }
    format!("无法连接 WebDAV：{message}。请检查内网、端口和 HTTPS 证书")
}
#[derive(Serialize)]
pub(crate) struct PublicConfig { url: String, username: String, configured: bool, allow_invalid_cert: bool, mode: String }
fn path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> { Ok(crate::data_dir(app)?.join("webdav.json")) }
fn load(app: &tauri::AppHandle) -> Result<Config, String> {
    let bytes = std::fs::read(path(app)?).map_err(|_| "请先配置 WebDAV")?;
    serde_json::from_slice(&bytes).map_err(|_| "WebDAV 配置无效".into())
}
fn endpoint(raw: &str) -> Result<url::Url, String> {
    let mut url = url::Url::parse(raw.trim()).map_err(|_| "WebDAV 地址无效")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() || url.query().is_some() || url.fragment().is_some() { return Err("请输入不含账号、查询参数或片段的 HTTP(S) 目录地址".into()); }
    if !url.path().ends_with('/') { let p = format!("{}/", url.path()); url.set_path(&p); }
    Ok(url)
}
fn client(config: &Config) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).connect_timeout(std::time::Duration::from_secs(8)).timeout(std::time::Duration::from_secs(300)).danger_accept_invalid_certs(config.allow_invalid_cert);
    if endpoint(&config.url)?.host_str().and_then(|h| h.parse::<std::net::IpAddr>().ok()).is_some_and(|ip| match ip { std::net::IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(), std::net::IpAddr::V6(v) => v.is_loopback() || v.is_unique_local() }) { builder = builder.no_proxy(); }
    builder.build().map_err(|_| "无法创建网络连接".into())
}
fn sync_decision(local: i64, remote: Option<i64>, mode: &str) -> Result<Option<crate::sync_decision::SyncDecision>, String> {
    let decision = crate::sync_decision::decide(local, remote, remote.is_some()).map_err(str::to_string)?;
    crate::sync_decision::allow_mode(decision, mode).map_err(str::to_string)
}
fn remote_directory(raw: &str) -> Result<url::Url, String> {
    endpoint(raw)?.join("app/catchlinger/").map_err(|_| "WebDAV 备份目录无效".into())
}
async fn ensure_directories(client: &reqwest::Client, config: &Config) -> Result<url::Url, String> {
    let base = endpoint(&config.url)?;
    for part in ["app/", "app/catchlinger/"] {
        let url = base.join(part).map_err(|_| "WebDAV 备份目录无效")?;
        let check = client.request(reqwest::Method::from_bytes(b"PROPFIND").unwrap(), url.clone())
            .basic_auth(&config.username, Some(&config.password)).header("Depth", "0")
            .send().await.map_err(network_error)?;
        if check.status().is_success() { continue; }
        if check.status() != reqwest::StatusCode::NOT_FOUND {
            return Err(format!("检查 WebDAV 目录 {} 失败：HTTP {}", url.path(), check.status()));
        }
        if config.mode == "pull" { return Err(format!("WebDAV 目录 {} 不存在；只读模式不会创建目录", url.path())); }
        let response = client.request(reqwest::Method::from_bytes(b"MKCOL").unwrap(), url.clone())
            .basic_auth(&config.username, Some(&config.password)).send().await.map_err(network_error)?;
        if !response.status().is_success() {
            return Err(format!("创建 WebDAV 目录 {} 失败：HTTP {}，请检查目录权限", url.path(), response.status()));
        }
    }
    remote_directory(&config.url)
}
fn status_error(status: reqwest::StatusCode) -> String { format!("WebDAV 请求失败：HTTP {status}") }
async fn probe(client: &reqwest::Client, config: &Config) -> Result<(), String> {
    let response = client.request(reqwest::Method::from_bytes(b"PROPFIND").unwrap(), endpoint(&config.url)?)
        .basic_auth(&config.username, Some(&config.password)).header("Depth", "0").send().await.map_err(network_error)?;
    if !response.status().is_success() { return Err(status_error(response.status())); }
    Ok(())
}
#[tauri::command]
pub(crate) fn webdav_config(app: tauri::AppHandle) -> Result<PublicConfig, String> {
    match load(&app) { Ok(c) => Ok(PublicConfig { url: c.url, username: c.username, configured: true, allow_invalid_cert: c.allow_invalid_cert, mode: c.mode }), Err(_) if !path(&app)?.exists() => Ok(PublicConfig { url: String::new(), username: String::new(), configured: false, allow_invalid_cert: false, mode: default_mode() }), Err(e) => Err(e) }
}
#[tauri::command]
pub(crate) async fn webdav_save(app: tauri::AppHandle, url: String, username: String, password: String, allow_invalid_cert: bool, mode: String) -> Result<(), String> {
    let _guard = LOCK.lock().await;
    let url = endpoint(&url)?.to_string();
    let username = username.trim().to_string();
    if username.is_empty() { return Err("请输入用户名".into()); }
    let password = if password.is_empty() { let old = load(&app)?; if old.url != url || old.username != username { return Err("修改地址或用户名时请输入密码".into()); } old.password } else { password };
    if mode != "push" && mode != "pull" && mode != "bidirectional" { return Err("同步模式无效".into()); }
    let config = Config { url, username, password, allow_invalid_cert, mode };
    probe(&client(&config)?, &config).await?;
    std::fs::write(path(&app)?, serde_json::to_vec(&config).map_err(|_| "无法保存配置")?).map_err(|e| format!("无法保存配置：{e}"))
}
#[tauri::command]
pub(crate) async fn webdav_sync(app: tauri::AppHandle, local_storage: HashMap<String, String>) -> Result<String, String> {
    let _guard = LOCK.lock().await;
    let config = load(&app)?;
    let client = client(&config)?;
    let url = ensure_directories(&client, &config).await?.join("catchlinger.db").map_err(|_| "WebDAV 地址无效")?;
    let response = client.get(url.clone()).basic_auth(&config.username, Some(&config.password)).send().await.map_err(network_error)?;
    let status = response.status();
    let etag = response.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()).map(str::to_owned);
    if status != reqwest::StatusCode::NOT_FOUND && !status.is_success() { return Err(format!("读取 WebDAV 备份 GET {} 失败：HTTP {status}", url.path())); }
    if status.is_success() && etag.as_ref().is_none_or(|s| s.starts_with("W/")) { return Err("服务器未提供强 ETag，无法安全同步".into()); }
    let dir = crate::data_dir(&app)?;
    let remote_path = dir.join(format!(".webdav-{}.db", uuid::Uuid::new_v4()));
    let local_path = dir.join(format!(".webdav-local-{}.db", uuid::Uuid::new_v4()));
    let result = async {
        let observer = crate::database(&app)?;
        let version = crate::database_version(&observer).map_err(|e| e.to_string())?;
        let local_time: i64 = observer.query_row("SELECT updated_ms FROM sync_clock WHERE id=1", [], |r| r.get(0)).map_err(|_| "本地更新时间无效")?;
        let remote_time = if status.is_success() {
            if response.content_length().is_some_and(|n| n > 512 * 1024 * 1024) { return Err("云端数据库超过 512 MB".into()); }
            let bytes = response.bytes().await.map_err(|_| "下载 WebDAV 备份失败")?;
            if bytes.len() > 512 * 1024 * 1024 { return Err("云端数据库超过 512 MB".into()); }
            std::fs::write(&remote_path, bytes).map_err(|_| "保存临时数据库失败")?;
            Some(crate::baidu_auth::snapshot_time(&remote_path)?)
        } else { None };
        if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("同步期间本地数据发生变化，请重试".into()); }
        match sync_decision(local_time, remote_time, &config.mode)? {
            Some(crate::sync_decision::SyncDecision::Unchanged) => Ok("本地与 WebDAV 已是最新".into()),
            Some(crate::sync_decision::SyncDecision::Upload) => {
                observer.execute("VACUUM INTO ?1", [local_path.to_string_lossy().as_ref()]).map_err(|e| format!("创建快照失败：{e}"))?;
                if crate::baidu_auth::snapshot_time(&local_path)? != local_time || crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("同步期间本地数据发生变化，请重试".into()); }
                let bytes = std::fs::read(&local_path).map_err(|_| "读取快照失败")?;
                let mut request = client.put(url.clone()).basic_auth(&config.username, Some(&config.password)).header(reqwest::header::CONTENT_TYPE, "application/octet-stream");
                request = match etag { Some(tag) => request.header(reqwest::header::IF_MATCH, tag), None => request.header(reqwest::header::IF_NONE_MATCH, "*") };
                let response = request.body(bytes).send().await.map_err(|_| "上传 WebDAV 备份失败")?;
                if !response.status().is_success() { return Err(format!("上传 WebDAV 备份 PUT {} 失败：HTTP {}", url.path(), response.status())); }
                Ok("本地数据较新，已同步到 WebDAV".into())
            },
            None => Ok("当前同步方向不允许覆盖较旧的一端，已跳过".into()),
            Some(crate::sync_decision::SyncDecision::Download) => {
                let check = client.get(url).basic_auth(&config.username, Some(&config.password)).header(reqwest::header::IF_MATCH, etag.as_ref().unwrap()).send().await.map_err(|_| "无法确认云端数据")?;

                if !check.status().is_success() || check.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()) != etag.as_deref() { return Err("云端数据已变化，请重试".into()); }
                let backup_dir = dir.join("backups"); std::fs::create_dir_all(&backup_dir).map_err(|e| e.to_string())?;
                let safety = backup_dir.join(crate::backup_filename()?);
                crate::write_backup(&app, &safety, &local_storage, true)?;
                if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("同步期间本地数据发生变化，请重试".into()); }
                let staged = rusqlite::Connection::open_with_flags(&remote_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| "无法打开云端数据库")?;
                let mut target = crate::database(&app)?;
                let backup = rusqlite::backup::Backup::new(&staged, &mut target).map_err(|e| e.to_string())?;
                backup.run_to_completion(128, std::time::Duration::from_millis(50), None).map_err(|e| e.to_string())?;
                drop(backup); let _ = app.emit("collection-changed", ());
                Ok("WebDAV 数据较新，已恢复到本地；还原前数据已备份".into())
            }
        }
    }.await;
    let _ = std::fs::remove_file(remote_path); let _ = std::fs::remove_file(local_path); result
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync_decision::SyncDecision;
    #[test]
    fn push_never_restores_a_newer_remote_snapshot() {
        assert_eq!(sync_decision(1, Some(2), "push").unwrap(), None);
        assert_eq!(sync_decision(2, Some(1), "push").unwrap(), Some(SyncDecision::Upload));
        assert_eq!(sync_decision(1, Some(2), "bidirectional").unwrap(), Some(SyncDecision::Download));
    }
    #[test]
    fn validates_and_normalizes_directory_url() {
        assert_eq!(endpoint("https://192.168.31.168:5006").unwrap().as_str(), "https://192.168.31.168:5006/");
        assert!(endpoint("https://name:secret@example.com/").is_err());
        assert_eq!(remote_directory("https://192.168.31.168:5006/").unwrap().as_str(), "https://192.168.31.168:5006/app/catchlinger/");
        assert_eq!(remote_directory("https://example.com/dav/").unwrap().as_str(), "https://example.com/dav/app/catchlinger/");
    }
}


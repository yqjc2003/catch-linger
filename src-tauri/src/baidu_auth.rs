use serde::Serialize;
use std::{sync::Mutex, time::Duration};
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
    let Some(token) = saved_token(&crate::data_dir(&app)?)? else { return Ok(false); };
    *SESSION.lock().map_err(|_| "无法恢复授权状态")? = Some(Session { state: String::new(), access_token: Some(token) });
    Ok(true)
}

fn saved_token(dir: &std::path::Path) -> Result<Option<String>, String> {
    let path = dir.join("baidu-session.json");
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("无法读取授权：{e}")),
    };
    let saved: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| "保存的百度授权无效，请重新授权")?;
    let token = saved
        .get("token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or("保存的百度授权无效")?;
    let expires = saved
        .get("expires_at")
        .and_then(|v| v.as_i64())
        .ok_or("保存的百度授权无效")?;
    Ok((expires > chrono::Utc::now().timestamp() + 60).then(|| token.to_string()))
}

// 百度要求使用分片 MD5。采用本地系统提供的哈希实现，避免为上传引入服务端。
#[cfg(windows)]
fn md5_hex(bytes: &[u8]) -> Result<String, String> {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_MD5_ALG_HANDLE};
    let mut digest = [0u8; 16];
    // The algorithm pseudo-handle is owned by Windows. The slices live through this call.
    unsafe { BCryptHash(BCRYPT_MD5_ALG_HANDLE, None, bytes, &mut digest) }.ok()
        .map_err(|e| format!("无法计算分片 MD5：{e}"))?;
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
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
    if let Some(n) = value.get("errno").and_then(|v| v.as_i64()) { if n != 0 {
        if n == 20020 { return Err("百度网盘拒绝访问该路径（错误码 20020），请检查开放平台应用名称与授权目录是否一致".into()); }
        return Err(format!("百度网盘请求失败，错误码 {n}"));
    } }
    if value.get("error_code").is_some() { return Err("百度网盘授权或接口调用失败，请重新授权".into()); }
    Ok(value)
}

#[derive(Clone, Serialize)]
struct SyncProgress { message: String, percent: Option<u8> }

fn report_progress(app: &tauri::AppHandle, message: &str, percent: Option<u8>) {
    let _ = app.emit("baidu-sync-progress", SyncProgress { message: message.into(), percent });
}

fn report_optional(app: Option<&tauri::AppHandle>, message: &str, percent: Option<u8>) {
    if let Some(app) = app { report_progress(app, message, percent); }
}

async fn upload_bytes(app: Option<&tauri::AppHandle>, client: &reqwest::Client, token: &str, remote: &str, bytes: &[u8], expected: Option<&CloudFile>, file_api: &str, upload_api: &str) -> Result<u64, String> {
    let is_database = remote == CLOUD_PATH || (remote.starts_with("/apps/PageHub/pagehub-pending-") && remote.ends_with(".db"));
    let mut hashes = Vec::new();
    let count = bytes.chunks(4 * 1024 * 1024).len();
    if is_database { report_optional(app, "正在计算文件校验值", Some(0)); }
    for (index, chunk) in bytes.chunks(4 * 1024 * 1024).enumerate() {
        hashes.push(md5_hex(chunk)?);
        if is_database { report_optional(app, "正在计算文件校验值", Some((((index + 1) * 100) / count) as u8)); }
    }
    if hashes.is_empty() { return Err("数据库快照为空".into()); }
    let blocks = serde_json::to_string(&hashes).map_err(|_| "无法准备分片列表")?;
    let size = bytes.len().to_string();
    let pre = api_json(client.post(file_api)
        .query(&[("method", "precreate"), ("access_token", token)])
        .form(&[("path", remote), ("size", size.as_str()), ("isdir", "0"), ("autoinit", "1"), ("rtype", "0"), ("block_list", blocks.as_str())])
        .send().await.map_err(|_| "预上传请求失败")?).await.map_err(|e| format!("预上传 {remote} 失败：{e}"))?;
    let upload_id = pre.get("uploadid").and_then(|v| v.as_str()).ok_or("百度未返回上传标识")?;
    let needed = pre.get("block_list").and_then(|v| v.as_array()).ok_or("百度未返回分片列表")?;
    if is_database { report_optional(app, "正在上传数据库", Some(0)); }
    for (completed, part) in needed.iter().enumerate() {
        let index = part.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or("百度返回的分片编号无效")?;
        let start = index.checked_mul(4 * 1024 * 1024).ok_or("分片编号无效")?;
        if start >= bytes.len() { return Err("百度返回的分片编号超出范围".into()); }
        let chunk = &bytes[start..(start + 4 * 1024 * 1024).min(bytes.len())];
        let boundary = format!("pagehub{}", uuid::Uuid::new_v4().simple());
        let mut body = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"part\"\r\nContent-Type: application/octet-stream\r\n\r\n").into_bytes();
        body.extend_from_slice(chunk); body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let partseq = index.to_string();
        let response = api_json(client.post(upload_api)
            .query(&[("method", "upload"), ("access_token", token), ("type", "tmpfile"), ("path", remote), ("uploadid", upload_id), ("partseq", partseq.as_str())])
            .header(reqwest::header::CONTENT_TYPE, format!("multipart/form-data; boundary={boundary}")).body(body)
            .send().await.map_err(|_| "上传分片失败")?).await.map_err(|e| format!("上传 {remote} 的分片失败：{e}"))?;
        if response.get("md5").and_then(|v| v.as_str()) != Some(hashes[index].as_str()) { return Err("上传分片校验失败".into()); }
        if is_database { report_optional(app, "正在上传数据库", Some((((completed + 1) * 100) / needed.len()) as u8)); }
    }
    if is_database { report_optional(app, "正在完成云端文件", None); }
    // An immutable image path has already been checked in the paginated inventory.
    // Creation uses rtype=0 and checks the returned path before the snapshot is published.
    if !remote.starts_with("/apps/PageHub/assets/") && find_cloud_file_at(client, token, remote, file_api).await?.as_ref() != expected { return Err("上传期间云端文件发生变化，请重试".into()); }
    let created = api_json(client.post(file_api)
        .query(&[("method", "create"), ("access_token", token)])
        .form(&[("path", remote), ("size", size.as_str()), ("isdir", "0"), ("rtype", "0"), ("uploadid", upload_id), ("block_list", blocks.as_str())])
        .send().await.map_err(|_| "创建云端文件失败")?).await.map_err(|e| format!("创建 {remote} 失败：{e}"))?;
    if created.get("path").and_then(|v| v.as_str()) != Some(remote) { return Err("百度未按固定名称保存文件，请检查网盘中的重复文件".into()); }
    created.get("fs_id").and_then(|v| v.as_u64()).ok_or("百度未返回已上传文件编号".into())
}

const CLOUD_PATH: &str = "/apps/PageHub/pagehub.db";
const CLOCK_PATH: &str = "/apps/PageHub/pagehub.sync.json";
const LEGACY_DB: &str = "/apps/CatchLinger/catchlinger.db";
const LEGACY_CLOCK: &str = "/apps/CatchLinger/catchlinger.sync.json";
const FILE_API: &str = "https://pan.baidu.com/rest/2.0/xpan/file";
const UPLOAD_API: &str = "https://d.pcs.baidu.com/rest/2.0/pcs/superfile2";

#[derive(Clone, Debug, PartialEq, Eq)]
struct CloudFile { fs_id: u64, size: u64, server_mtime: i64, md5: Option<String> }

fn parse_remote_clock(bytes: &[u8], file: &CloudFile) -> Result<i64, String> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| "云端时间文件无效")?;
    // Renaming a file may change its server timestamp without changing its
    // identity or contents; bind the clock to ID, size, and available MD5.
    if !matches!(value.get("version").and_then(|v| v.as_u64()),Some(1 | 2)) || value.get("database_fs_id").and_then(|v| v.as_u64()) != Some(file.fs_id) || value.get("database_size").and_then(|v| v.as_u64()) != Some(file.size) || value.get("database_server_md5").and_then(|v| v.as_str()) != file.md5.as_deref() { return Err("云端时间文件与数据库不匹配，已停止同步".into()); }
    let time = value.get("updated_ms").and_then(|v| v.as_i64()).ok_or("云端时间文件缺少更新时间")?;
    if time < 0 { return Err("云端更新时间无效".into()); }
    Ok(time)
}

async fn find_cloud_file(client: &reqwest::Client, token: &str, path: &str) -> Result<Option<CloudFile>, String> {
    find_cloud_file_at(client, token, path, FILE_API).await
}

async fn find_cloud_file_at(client: &reqwest::Client, token: &str, path: &str, endpoint: &str) -> Result<Option<CloudFile>, String> {
    let mut start = 0usize;
    loop {
        let offset = start.to_string();
        let response = client.get(endpoint)
            .query(&[("method", "list"), ("access_token", token), ("dir", path.rsplit_once('/').ok_or("网盘路径无效")?.0), ("start", offset.as_str()), ("limit", "1000")])
            .send().await.map_err(|_| "无法读取网盘目录")?;
        let status = response.status();
        let value: serde_json::Value = response.json().await.map_err(|_| "网盘目录响应无效")?;
        let code = value.get("errno").and_then(|v| v.as_i64()).ok_or("网盘目录响应缺少状态")?;
        if status.is_success() && (code == -9 || (code == 20020 && path.starts_with("/apps/CatchLinger/"))) { return Ok(None); }
        if code == 20020 { return Err("百度网盘未授权 PageHub 目录，请核对开放平台应用的授权目录 /apps/PageHub".into()); }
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

#[derive(Debug, PartialEq, Eq)]
struct SourceSnapshot {
    db: Option<CloudFile>,
    clock: Option<CloudFile>,
    old_name: bool,
}

async fn source_snapshot(client: &reqwest::Client, token: &str, api: &str) -> Result<SourceSnapshot, String> {
    for (db_path, clock_path, old_name) in [
        (CLOUD_PATH, CLOCK_PATH, false),
        ("/apps/PageHub/catchlinger.db", "/apps/PageHub/catchlinger.sync.json", true),
        (LEGACY_DB, LEGACY_CLOCK, true),
    ] {
        let db = find_cloud_file_at(client, token, db_path, api).await?;
        let clock = find_cloud_file_at(client, token, clock_path, api).await?;
        if db.is_some() != clock.is_some() { return Err("云端数据库和时间文件不完整，已停止同步".into()); }
        if db.is_some() { return Ok(SourceSnapshot { db, clock, old_name }); }
    }
    Ok(SourceSnapshot { db: None, clock: None, old_name: false })
}

fn dated_archive_path(path: &str, updated_ms: i64, suffix: &str) -> Result<String, String> {
    let (stem, extension) = path.rsplit_once('.').ok_or("备份文件名无效")?;
    let modified = chrono::DateTime::from_timestamp_millis(updated_ms).ok_or("备份更新时间无效")?;
    Ok(format!("{stem}_{}{suffix}.{extension}", modified.with_timezone(&chrono::Local).format("%Y%m%d_%H%M%S")))
}

async fn rename_cloud_file_at(client: &reqwest::Client, token: &str, source: &str, target: &str, expected: &CloudFile, endpoint: &str) -> Result<CloudFile, String> {
    const ROOT: &str = "/apps/PageHub/";
    let name = target.strip_prefix(ROOT).filter(|name| !name.is_empty() && !name.contains('/')).ok_or("网盘目标文件名无效")?;
    if !source.starts_with(ROOT) || source == target { return Err("网盘源文件名无效".into()); }
    if find_cloud_file_at(client, token, source, endpoint).await?.as_ref() != Some(expected) || find_cloud_file_at(client, token, target, endpoint).await?.is_some() {
        return Err("网盘文件已发生变化，已停止重命名".into());
    }
    let filelist = serde_json::json!([{ "path": source, "newname": name }]).to_string();
    let response = client.post(endpoint)
        .query(&[("method", "filemanager"), ("opera", "rename"), ("access_token", token)])
        .form(&[("async", "0"), ("filelist", filelist.as_str()), ("ondup", "fail")])
        .send().await;
    let request_result = match response {
        Ok(response) => api_json(response).await.and_then(|value| {
            if value.get("info").and_then(|v| v.as_array()).is_some_and(|items| items.iter().any(|item| item.get("errno").and_then(|v| v.as_i64()).is_some_and(|code| code != 0))) {
                Err("百度网盘重命名未成功".into())
            } else { Ok(()) }
        }),
        Err(_) => Err("百度网盘重命名请求失败".into()),
    };
    // A timeout can occur after the server has applied the rename. Check both
    // paths before deciding whether it succeeded or needs recovery.
    let old = find_cloud_file_at(client, token, source, endpoint).await?;
    let new = find_cloud_file_at(client, token, target, endpoint).await?;
    if old.is_none() && new.as_ref().is_some_and(|file| file.fs_id == expected.fs_id && file.size == expected.size) {
        return new.ok_or("网盘重命名结果无效".into());
    }
    request_result.map_err(|e| format!("重命名 {source} 为 {target} 失败：{e}"))?;
    Err("网盘重命名结果未能确认，请检查云端文件".into())
}

async fn delete_cloud_file_at(client: &reqwest::Client, token: &str, path: &str, expected: &CloudFile, endpoint: &str) -> Result<(), String> {
    if !path.starts_with("/apps/PageHub/pagehub.sync-previous-") || !path.ends_with(".tmp") {
        return Err("不允许删除此云端文件".into());
    }
    if find_cloud_file_at(client, token, path, endpoint).await?.as_ref() != Some(expected) {
        return Err("旧时间文件发生变化，未删除".into());
    }
    let filelist = serde_json::json!([path]).to_string();
    let result = match client.post(endpoint)
        .query(&[("method", "filemanager"), ("opera", "delete"), ("access_token", token)])
        .form(&[("async", "0"), ("filelist", filelist.as_str())])
        .send().await {
            Ok(response) => api_json(response).await.map(|_| ()),
            Err(_) => Err("删除旧时间文件请求失败".into()),
        };
    if find_cloud_file_at(client, token, path, endpoint).await?.is_none() { return Ok(()); }
    result?;
    Err("旧时间文件未能删除".into())
}

async fn restore_cloud_file_at(client: &reqwest::Client, token: &str, fixed: &str, archived: Option<(&str, &CloudFile)>, new_id: Option<u64>, suffix: &str, endpoint: &str) -> Result<(), String> {
    let current = find_cloud_file_at(client, token, fixed, endpoint).await?;
    if let Some(file) = current {
        if archived.is_some_and(|(_, old)| old.fs_id == file.fs_id) { return Ok(()); }
        if Some(file.fs_id) != new_id { return Err("固定文件已被其他设备更改".into()); }
        let saved_ms = file.server_mtime.checked_mul(1000).ok_or("网盘文件修改时间无效")?;
        let failed = if fixed == CLOCK_PATH {
            format!("/apps/PageHub/pagehub.sync-failed-{suffix}.tmp")
        } else { dated_archive_path(fixed, saved_ms, &format!("_未完成_{suffix}"))? };
        rename_cloud_file_at(client, token, fixed, &failed, &file, endpoint).await?;
    }
    if let Some((path, old)) = archived {
        let saved = find_cloud_file_at(client, token, path, endpoint).await?.ok_or("找不到原云端备份")?;
        if saved.fs_id != old.fs_id || saved.size != old.size { return Err("原云端备份已发生变化".into()); }
        rename_cloud_file_at(client, token, path, fixed, &saved, endpoint).await?;
    }
    Ok(())
}

/// Upload to unique temporary names first, then publish the database and its
/// timestamp together. Existing files are renamed, never overwritten.
async fn publish_cloud_snapshot(
    app: &tauri::AppHandle,
    client: &reqwest::Client,
    token: &str,
    bytes: &[u8],
    updated_ms: i64,
    old_updated_ms: Option<i64>,
    old_db: Option<&CloudFile>,
    old_clock: Option<&CloudFile>,
) -> Result<(), String> {
    publish_cloud_snapshot_at(Some(app), client, token, bytes, updated_ms, old_updated_ms, old_db, old_clock, FILE_API, UPLOAD_API).await
}

async fn publish_cloud_snapshot_at(
    app: Option<&tauri::AppHandle>,
    client: &reqwest::Client,
    token: &str,
    bytes: &[u8],
    updated_ms: i64,
    old_updated_ms: Option<i64>,
    old_db: Option<&CloudFile>,
    old_clock: Option<&CloudFile>,
    file_api: &str,
    upload_api: &str,
) -> Result<(), String> {
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let short = &suffix[..8];
    let pending_db = format!("/apps/PageHub/pagehub-pending-{suffix}.db");
    let pending_clock = format!("/apps/PageHub/pagehub.sync-pending-{suffix}.tmp");
    let old_clock_path = old_clock.map(|_| format!("/apps/PageHub/pagehub.sync-previous-{suffix}.tmp"));
    let old_db_path = if old_db.is_some() {
        let timestamp = old_updated_ms.ok_or("原有备份缺少更新时间")?;
        let mut number = 1u32;
        loop {
            let ending = if number == 1 { String::new() } else { format!("_{number}") };
            let db = dated_archive_path(CLOUD_PATH, timestamp, &ending)?;
            if find_cloud_file_at(client, token, &db, file_api).await?.is_none() { break Some(db); }
            number = number.checked_add(1).ok_or("旧备份数量过多")?;
        }
    } else { None };

    let pending_db_id = upload_bytes(app, client, token, &pending_db, bytes, None, file_api, upload_api).await?;
    let staged = find_cloud_file_at(client, token, &pending_db, file_api).await?.ok_or("找不到刚上传的临时数据库")?;
    if staged.fs_id != pending_db_id || staged.size != bytes.len() as u64 { return Err("临时数据库校验失败，原有备份未更改".into()); }

    let mut pending_clock_id: Option<u64> = None;
    let mut previous_clock: Option<CloudFile> = None;
    let result = async {
        if find_cloud_file_at(client, token, CLOUD_PATH, file_api).await?.as_ref() != old_db || find_cloud_file_at(client, token, CLOCK_PATH, file_api).await?.as_ref() != old_clock {
            return Err("上传期间云端备份发生变化，请重新同步".to_string());
        }
        report_optional(app, "正在归档旧版云端备份", None);
        if let (Some(file), Some(path)) = (old_db, old_db_path.as_deref()) {
            rename_cloud_file_at(client, token, CLOUD_PATH, path, file, file_api).await?;
        }
        let published = rename_cloud_file_at(client, token, &pending_db, CLOUD_PATH, &staged, file_api).await?;
        let clock = serde_json::json!({"version": 2, "database_fs_id": published.fs_id, "database_size": published.size, "database_server_mtime": published.server_mtime, "database_server_md5": published.md5, "updated_ms": updated_ms}).to_string();
        report_optional(app, "正在更新云端时间文件", None);
        let clock_id = upload_bytes(app, client, token, &pending_clock, clock.as_bytes(), None, file_api, upload_api).await?;
        pending_clock_id = Some(clock_id);
        let staged_clock = find_cloud_file_at(client, token, &pending_clock, file_api).await?.ok_or("找不到刚上传的临时时间文件")?;
        if staged_clock.fs_id != clock_id || staged_clock.size != clock.len() as u64 { return Err("临时时间文件校验失败".into()); }
        if find_cloud_file_at(client, token, CLOUD_PATH, file_api).await?.as_ref() != Some(&published) { return Err("更新时间文件时云端数据库发生变化".into()); }
        if let (Some(file), Some(path)) = (old_clock, old_clock_path.as_deref()) {
            previous_clock = Some(rename_cloud_file_at(client, token, CLOCK_PATH, path, file, file_api).await?);
        }
        let published_clock = rename_cloud_file_at(client, token, &pending_clock, CLOCK_PATH, &staged_clock, file_api).await?;
        if find_cloud_file_at(client, token, CLOUD_PATH, file_api).await?.as_ref() != Some(&published) || find_cloud_file_at(client, token, CLOCK_PATH, file_api).await?.as_ref() != Some(&published_clock) {
            return Err("发布后云端备份发生变化，请重新同步".into());
        }
        Ok::<(), String>(())
    }.await;

    if let Err(error) = result {
        report_optional(app, "正在恢复原有云端备份", None);
        let clock = restore_cloud_file_at(client, token, CLOCK_PATH, old_clock_path.as_deref().zip(old_clock), pending_clock_id, short, file_api).await;
        let database = restore_cloud_file_at(client, token, CLOUD_PATH, old_db_path.as_deref().zip(old_db), Some(pending_db_id), short, file_api).await;
        if clock.is_err() || database.is_err() {
            return Err(format!("同步失败：{error}；原备份已保留，但固定文件未能自动恢复，请检查网盘中的时间戳备份后重试"));
        }
        return Err(format!("同步失败：{error}；原有云端备份已恢复，请重试"));
    }
    if let (Some(path), Some(file)) = (old_clock_path.as_deref(), previous_clock.as_ref()) {
        delete_cloud_file_at(client, token, path, file, file_api).await.map_err(|error| format!("数据库已同步，但旧时间临时文件未能清理：{error}"))?;
    }
    Ok(())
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

pub(crate) fn snapshot_time(path: &std::path::Path) -> Result<i64, String> {
    let db = rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| "同步数据库无法打开")?;
    let ok: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(|_| "同步数据库校验失败")?;
    if ok != "ok" { return Err("同步数据库已损坏".into()); }
    let images = if crate::image_store::legacy(&db)? { "item_images" } else { "image_refs" };
    for table in ["items", "settings", "reader_notes", "custom_tags", images, "sync_clock"] {
        let exists: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)", [table], |r| r.get(0)).map_err(|_| "同步数据库结构无效")?;
        if !exists { return Err(format!("同步数据库缺少数据表：{table}")); }
    }
    db.query_row("SELECT updated_ms FROM sync_clock WHERE id=1", [], |r| r.get(0)).map_err(|_| "同步数据库缺少更新时间".into())
}

const IMAGE_DIR: &str = "/apps/PageHub/assets";

pub(crate) async fn fetch_image(
    dir: &std::path::Path,
    image: &crate::image_store::ImageRef,
) -> Result<Vec<u8>, String> {
    let token = saved_token(dir)?.ok_or("请先连接百度网盘")?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let remote = match find_cloud_file(&client, &token, &format!("{IMAGE_DIR}/{}", image.hash)).await? {
        Some(file) => file,
        None => find_cloud_file(&client, &token, &format!("/apps/CatchLinger/assets/{}", image.hash)).await?.ok_or("云端没有此图片")?,
    };
    if remote.size != image.size as u64 {
        return Err("图片大小不匹配".into());
    }
    download_cloud(&client, &token, &remote, None).await
}

async fn upload_images(
    app: Option<&tauri::AppHandle>,
    dir: &std::path::Path,
    client: &reqwest::Client,
    token: &str,
    snapshot: &std::path::Path,
    file_api: &str,
    upload_api: &str,
) -> Result<(), String> {
    let images = crate::image_store::snapshot_refs(snapshot)?;
    if images.is_empty() {
        return Ok(());
    }
    let res = client
        .post(file_api)
        .query(&[("method", "create"), ("access_token", token)])
        .form(&[("path", IMAGE_DIR), ("isdir", "1"), ("rtype", "0")])
        .send()
        .await
        .map_err(|_| "创建网盘图片目录失败")?;
    let status = res.status();
    let value: serde_json::Value = res.json().await.map_err(|_| "网盘目录响应无效")?;
    if !status.is_success() || !matches!(value["errno"].as_i64(), Some(0 | -8)) {
        return Err(format!("无法创建网盘图片目录，错误码 {}", value["errno"]));
    }
    let count = images.len();
    let mut existing = std::collections::HashMap::new();
    let mut start = 0;
    loop {
        let page = api_json(
            client
                .get(file_api)
                .query(&[
                    ("method", "list"),
                    ("access_token", token),
                    ("dir", IMAGE_DIR),
                    ("limit", "1000"),
                    ("start", &start.to_string()),
                ])
                .send()
                .await
                .map_err(|_| "读取网盘图片目录失败")?,
        )
        .await?;
        let list = page["list"].as_array().ok_or("网盘目录响应无效")?;
        for item in list {
            if item["isdir"].as_i64() == Some(0) {
                if let (Some(path), Some(size)) = (item["path"].as_str(), item["size"].as_u64()) {
                    existing.insert(path.to_string(), size);
                }
            }
        }
        if list.len() < 1000 {
            break;
        }
        start += list.len();
    }
    for (index, image) in images.into_iter().enumerate() {
        let path = format!("{IMAGE_DIR}/{}", image.hash);
        if let Some(size) = existing.get(&path) {
            if *size != image.size as u64 {
                return Err(format!("网盘图片大小不匹配：{}", image.hash));
            }
            continue;
        }
        report_optional(app, "正在上传缺少的图片", Some((100 * index / count) as u8));
        let bytes = image.bytes(dir).await?;
        upload_bytes(
            None, client, token, &path, &bytes, None, file_api, upload_api,
        )
        .await?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn baidu_recover_incomplete_snapshot(app: tauri::AppHandle, local_storage: std::collections::HashMap<String, String>, choice: String) -> Result<String, String> {
    if choice != "local" && choice != "cloud" { return Err("请选择本地或云端数据".into()); }
    let _sync = crate::CLOUD_SYNC_LOCK.lock().await;
    let token = { let guard = SESSION.lock().map_err(|_| "无法读取授权状态")?; guard.as_ref().and_then(|s| s.access_token.clone()).ok_or("请先完成百度网盘授权")? };
    let client = reqwest::Client::builder().timeout(Duration::from_secs(300)).build().map_err(|_| "无法启动网络连接")?;
    let download_client = reqwest::Client::new();
    let old_db = find_cloud_file(&client, &token, CLOUD_PATH).await?;
    let old_clock = find_cloud_file(&client, &token, CLOCK_PATH).await?;
    if old_db.is_some() == old_clock.is_some() { return Err("当前 PageHub 云端文件不是缺少一项的状态，请重新同步或检查旧版目录中的文件".into()); }
    if choice == "cloud" && old_db.is_none() { return Err("云端数据库不存在，无法以云端为准；请使用本地数据或先找回云端数据库".into()); }
    let dir = crate::data_dir(&app)?;
    let temp = dir.join(format!(".recovery-{}.db", uuid::Uuid::new_v4()));
    let result = async {
        let observer = crate::database(&app)?;
        let version = crate::database_version(&observer).map_err(|e| e.to_string())?;
        let timestamp;
        if choice == "local" {
            report_progress(&app, "正在准备本地快照", None);
            observer.execute("VACUUM INTO ?1", [temp.to_string_lossy().as_ref()]).map_err(|e| format!("创建本地快照失败：{e}"))?;
            timestamp = snapshot_time(&temp)?;
            crate::save_sync_backup(&app, &local_storage, Some(&temp))?;
            upload_images(Some(&app), &dir, &client, &token, &temp, FILE_API, UPLOAD_API).await?;
        } else {
            report_progress(&app, "正在下载并校验云端数据库", None);
            let bytes = download_cloud(&download_client, &token, old_db.as_ref().ok_or("云端数据库不存在")?, Some(&app)).await?;
            std::fs::write(&temp, bytes).map_err(|_| "无法保存云端临时数据库")?;
            timestamp = snapshot_time(&temp)?;
            crate::save_sync_backup(&app, &local_storage, None)?;
        }
        if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("恢复期间本地数据发生变化，请重试".into()); }
        if find_cloud_file(&client, &token, CLOUD_PATH).await? != old_db || find_cloud_file(&client, &token, CLOCK_PATH).await? != old_clock { return Err("恢复期间云端文件发生变化，请重试".into()); }
        let bytes = std::fs::read(&temp).map_err(|_| "无法读取恢复快照")?;
        let old_time = old_db.as_ref().map(|f| f.server_mtime.saturating_mul(1000));
        publish_cloud_snapshot(&app, &client, &token, &bytes, timestamp, old_time, old_db.as_ref(), old_clock.as_ref()).await?;
        if choice == "cloud" {
            if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("云端文件已修复，但本地数据发生变化；未覆盖本地，请重新同步".into()); }
            let staged = crate::image_store::prepare_restore(&temp, &dir)?;
            if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("云端文件已修复，但本地数据发生变化；未覆盖本地，请重新同步".into()); }
            let mut target = crate::database(&app)?;
            let backup = rusqlite::backup::Backup::new(&staged, &mut target).map_err(|e| format!("无法恢复云端数据库：{e}"))?;
            backup.run_to_completion(128, Duration::from_millis(50), None).map_err(|e| format!("恢复云端数据库失败：{e}"))?;
            drop(backup);
            let _ = std::fs::write(dir.join("image-provider"), "baidu");
            let _ = app.emit("collection-changed", ());
        }
        Ok(if choice == "local" && old_db.is_some() { "已以本地数据修复云端同步文件，原云端数据库已保留备份。" } else if choice == "local" { "已以本地数据修复云端同步文件。" } else { "已校验并恢复云端数据库，同步文件已修复；恢复前的本地数据已备份。" }.to_string())
    }.await;
    let _ = std::fs::remove_file(&temp);
    result
}

#[tauri::command]
pub(crate) async fn baidu_upload_snapshot(app: tauri::AppHandle, local_storage: std::collections::HashMap<String, String>, mode: String) -> Result<String, String> {
    let _sync = crate::CLOUD_SYNC_LOCK.lock().await;
    report_progress(&app, "正在比较本地和云端备份", None);
    let token = { let guard = SESSION.lock().map_err(|_| "无法读取授权状态")?; guard.as_ref().and_then(|s| s.access_token.clone()).ok_or("请先完成百度网盘授权")? };
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(300)).build().map_err(|_| "无法启动网络连接")?;
    // Cloud downloads can take arbitrarily long when the provider throttles transfer speeds.
    let download_client = reqwest::Client::new();
    let source = source_snapshot(&client, &token, FILE_API).await?;
    let remote = &source.db;
    let remote_clock = &source.clock;
    let dir = crate::data_dir(&app)?;
    let temp = dir.join(format!(".cloud-{}.db", uuid::Uuid::new_v4()));
    let local = dir.join(format!(".sync-local-{}.db", uuid::Uuid::new_v4()));
    let result = async {
        let observer = crate::database(&app)?;
        let version = crate::database_version(&observer).map_err(|e| e.to_string())?;
        let mut legacy_remote = false;
        let remote_time = match (remote, remote_clock) {
            (None, None) => None,
            (Some(file), Some(clock)) => {
                if clock.size > 65536 { return Err("云端时间文件过大".into()); }
                let bytes = download_cloud(&download_client, &token, clock, None).await?;
                let time = parse_remote_clock(&bytes, file)?;
                legacy_remote = serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|e| e.to_string())?["version"].as_u64() == Some(1);
                Some(time)
            },
            _ => return Err("云端数据库和时间文件不完整，已停止同步".into()),
        };
        let local_time: i64 = observer.query_row("SELECT updated_ms FROM sync_clock WHERE id=1", [], |r| r.get(0)).map_err(|_| "本地更新时间无效")?;
        let decision = crate::sync_decision::decide(local_time, remote_time, remote.is_some()).map_err(str::to_string)?;
        if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("同步期间本地数据发生变化，请重试".into()); }
        if source_snapshot(&client, &token, FILE_API).await? != source { return Err("同步期间云端数据发生变化，请重试".into()); }
        let decision = crate::sync_decision::upgrade_snapshot(decision, legacy_remote || source.old_name, &mode);
        match crate::sync_decision::allow_mode(decision, &mode).map_err(str::to_string)? {
            None => Ok("当前同步方向不允许覆盖较旧的一端，已跳过".into()),
            Some(crate::sync_decision::SyncDecision::Unchanged) => Ok("本地与云端已是最新".to_string()),
            Some(crate::sync_decision::SyncDecision::Upload) => {
                report_progress(&app, "正在准备数据库快照", None);
                observer.execute("VACUUM INTO ?1", [local.to_string_lossy().as_ref()]).map_err(|e| format!("创建本地快照失败：{e}"))?;
                if snapshot_time(&local)? != local_time || crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("同步期间本地数据发生变化，请重试".into()); }
                if source_snapshot(&client, &token, FILE_API).await? != source { return Err("同步期间云端数据发生变化，请重试".into()); }
                crate::save_sync_backup(&app, &local_storage, Some(&local))?;
                upload_images(Some(&app),&dir,&client,&token,&local,FILE_API,UPLOAD_API).await?;
                if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("上传图片期间本地数据发生变化，请重试".into()); }
                let bytes = std::fs::read(&local).map_err(|_| "读取本地快照失败")?;
                if source_snapshot(&client, &token, FILE_API).await? != source { return Err("同步期间云端数据发生变化，请重试".into()); }
                let (old_db, old_clock) = if source.old_name { (None, None) } else { (remote.as_ref(), remote_clock.as_ref()) };
                publish_cloud_snapshot(&app, &client, &token, &bytes, local_time, remote_time, old_db, old_clock).await?;
                Ok("本地数据较新，已同步到百度网盘".into())
            }
            Some(crate::sync_decision::SyncDecision::Download) => {
                let file = remote.as_ref().ok_or("云端数据库不存在")?;
                let bytes = download_cloud(&download_client, &token, file, Some(&app)).await?;
                report_progress(&app, "正在校验云端数据库", None);
                std::fs::write(&temp, bytes).map_err(|_| "无法保存云端临时数据库")?;
                if Some(snapshot_time(&temp)?) != remote_time { return Err("云端数据库与更新时间不匹配，已停止同步".into()); }
                if source_snapshot(&client, &token, FILE_API).await? != source { return Err("同步期间云端数据发生变化，请重试".into()); }
                report_progress(&app, "正在备份并还原本地数据库", None);
                crate::save_sync_backup(&app, &local_storage, None)?;
                if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("同步期间本地数据发生变化，请重试".into()); }
                let staged = crate::image_store::prepare_restore(&temp,&dir)?;
                if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("同步期间本地数据发生变化，请重试".into()); }
                let mut target = crate::database(&app)?;
                let backup = rusqlite::backup::Backup::new(&staged, &mut target).map_err(|e| format!("无法恢复云端数据库：{e}"))?;
                backup.run_to_completion(128, std::time::Duration::from_millis(50), None).map_err(|e| format!("恢复云端数据库失败：{e}"))?;
                drop(backup);
                let _ = std::fs::write(dir.join("image-provider"), "baidu");
                let _ = app.emit("collection-changed", ());
                Ok("云端数据较新，已恢复到本地；还原前数据已备份".into())
            }
        }
    }.await;
    let _ = std::fs::remove_file(&temp); let _ = std::fs::remove_file(&local);
    result
}

#[cfg(test)]
mod cloud_publication_tests {
    use super::*;
    use axum::{extract::{Query, State}, routing::{get, post}, Form, Json, Router};
    use std::collections::{BTreeMap, HashMap};
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct Entry { file: CloudFile, bytes: Vec<u8> }
    #[derive(Default)]
    struct FakeCloud {
        files: BTreeMap<String, Entry>,
        uploads: HashMap<String, Vec<u8>>,
        next_id: u64,
        fail_clock_promotion: bool,
        deleted_old_clock: bool,
    }
    type Shared = Arc<Mutex<FakeCloud>>;

    async fn list(State(state): State<Shared>, Query(query): Query<HashMap<String, String>>) -> Json<serde_json::Value> {
        assert_eq!(query.get("method").map(String::as_str), Some("list"));
        let cloud = state.lock().unwrap();
        let list: Vec<_> = cloud.files.iter().map(|(path, e)| serde_json::json!({"path": path, "fs_id": e.file.fs_id, "size": e.file.size, "server_mtime": e.file.server_mtime, "md5": e.file.md5, "isdir": 0})).collect();
        Json(serde_json::json!({"errno": 0, "list": list}))
    }

    async fn file_action(State(state): State<Shared>, Query(query): Query<HashMap<String, String>>, Form(form): Form<HashMap<String, String>>) -> Json<serde_json::Value> {
        let mut cloud = state.lock().unwrap();
        match query.get("method").map(String::as_str) {
            Some("precreate") => {
                assert_eq!(form.get("rtype").map(String::as_str), Some("0"));
                cloud.next_id += 1;
                let upload_id = format!("upload-{}", cloud.next_id);
                cloud.uploads.insert(upload_id.clone(), Vec::new());
                Json(serde_json::json!({"errno": 0, "uploadid": upload_id, "block_list": [0]}))
            }
            Some("create") if form.get("isdir").map(String::as_str) == Some("1") => {
                assert_eq!(form["path"],IMAGE_DIR);
                Json(serde_json::json!({"errno":0,"path":IMAGE_DIR}))
            }
            Some("create") => {
                assert_eq!(form.get("rtype").map(String::as_str), Some("0"));
                let path = form.get("path").unwrap().clone();
                if cloud.files.contains_key(&path) { return Json(serde_json::json!({"errno": -8})); }
                let bytes = cloud.uploads.remove(form.get("uploadid").unwrap()).unwrap();
                cloud.next_id += 1;
                let id = cloud.next_id;
                let file = CloudFile { fs_id: id, size: bytes.len() as u64, server_mtime: 1_700_000_000 + id as i64, md5: None };
                cloud.files.insert(path.clone(), Entry { file, bytes });
                Json(serde_json::json!({"errno": 0, "path": path, "fs_id": id}))
            }
            Some("filemanager") => {
                assert_eq!(form.get("async").map(String::as_str), Some("0"));
                let list: serde_json::Value = serde_json::from_str(form.get("filelist").unwrap()).unwrap();
                match query.get("opera").map(String::as_str) {
                    Some("rename") => {
                        assert_eq!(form.get("ondup").map(String::as_str), Some("fail"));
                        let source = list[0]["path"].as_str().unwrap();
                        let name = list[0]["newname"].as_str().unwrap();
                        let target = format!("/apps/PageHub/{name}");
                        if cloud.fail_clock_promotion && target == CLOCK_PATH && source.contains("pending-") {
                            cloud.fail_clock_promotion = false;
                            return Json(serde_json::json!({"errno": -8}));
                        }
                        if cloud.files.contains_key(&target) { return Json(serde_json::json!({"errno": -8})); }
                        let Some(mut entry) = cloud.files.remove(source) else { return Json(serde_json::json!({"errno": -9})); };
                        entry.file.server_mtime += 1;
                        cloud.files.insert(target, entry);
                        Json(serde_json::json!({"errno": 0, "info": [{"errno": 0}]}))
                    }
                    Some("delete") => {
                        assert!(cloud.files.contains_key(CLOUD_PATH) && cloud.files.contains_key(CLOCK_PATH));
                        let path = list[0].as_str().unwrap();
                        assert!(path.contains("pagehub.sync-previous-") && path.ends_with(".tmp"));
                        cloud.files.remove(path);
                        cloud.deleted_old_clock = true;
                        Json(serde_json::json!({"errno": 0}))
                    }
                    _ => panic!("unexpected file manager operation"),
                }
            }
            _ => panic!("unexpected file operation"),
        }
    }

    async fn slice(State(state): State<Shared>, Query(query): Query<HashMap<String, String>>, headers: axum::http::HeaderMap, body: axum::body::Bytes) -> Json<serde_json::Value> {
        let content_type = headers.get("content-type").unwrap().to_str().unwrap();
        let boundary = content_type.split("boundary=").nth(1).unwrap();
        let start = body.windows(4).position(|v| v == b"\r\n\r\n").unwrap() + 4;
        let end_marker = format!("\r\n--{boundary}--\r\n");
        let end = body.windows(end_marker.len()).rposition(|v| v == end_marker.as_bytes()).unwrap();
        let bytes = body[start..end].to_vec();
        let digest = md5_hex(&bytes).unwrap();
        *state.lock().unwrap().uploads.get_mut(query.get("uploadid").unwrap()).unwrap() = bytes;
        Json(serde_json::json!({"md5": digest}))
    }

    fn entry(id: u64, content: &[u8]) -> Entry {
        Entry { file: CloudFile { fs_id: id, size: content.len() as u64, server_mtime: 1_700_000_000, md5: None }, bytes: content.to_vec() }
    }

    async fn fake_server(cloud: Shared) -> (String, String, tokio::task::JoinHandle<()>) {
        let router = Router::new().route("/file", get(list).post(file_action)).route("/upload", post(slice)).with_state(cloud);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap(); });
        (format!("http://{addr}/file"), format!("http://{addr}/upload"), server)
    }

    #[test]
    fn uploads_missing_images_and_reuses_the_provider_inventory() {
        tauri::async_runtime::block_on(async {
            let state = Arc::new(Mutex::new(FakeCloud::default()));
            let (file_api,upload_api,server) = fake_server(state.clone()).await;
            let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
            let bytes = b"GIF89a";
            let image = crate::image_store::save(&dir,"first.gif".into(),"image/gif".into(),bytes).unwrap();
            let path = dir.join("articles.db");
            let db = rusqlite::Connection::open(&path).unwrap();
            crate::initialize_database(&db).unwrap();
            crate::image_store::insert(&db,1,&image).unwrap();
            crate::image_store::insert(&db,2,&image).unwrap();
            drop(db);
            let client = reqwest::Client::new();
            upload_images(None,&dir,&client,"test",&path,&file_api,&upload_api).await.unwrap();
            let id = state.lock().unwrap().next_id;
            upload_images(None,&dir,&client,"test",&path,&file_api,&upload_api).await.unwrap();
            let remote = state.lock().unwrap();
            assert_eq!(remote.next_id,id);
            assert_eq!(remote.files.len(),1);
            assert_eq!(remote.files[&format!("{IMAGE_DIR}/{}",image.hash)].bytes,bytes);
            server.abort();
            std::fs::remove_dir_all(dir).unwrap();
        });
    }

    #[test]
    fn reads_legacy_snapshot_until_a_complete_pagehub_snapshot_exists() {
        tauri::async_runtime::block_on(async {
            let state = Arc::new(Mutex::new(FakeCloud::default()));
            state.lock().unwrap().files.insert(LEGACY_DB.into(), entry(1, b"db"));
            state.lock().unwrap().files.insert(LEGACY_CLOCK.into(), entry(2, b"clock"));
            let (api, _, server) = fake_server(state.clone()).await;
            let client = reqwest::Client::new();
            assert!(source_snapshot(&client, "test", &api).await.unwrap().old_name);
            state.lock().unwrap().files.insert(CLOUD_PATH.into(), entry(3, b"db"));
            assert!(source_snapshot(&client, "test", &api).await.is_err());
            state.lock().unwrap().files.insert(CLOCK_PATH.into(), entry(4, b"clock"));
            assert!(!source_snapshot(&client, "test", &api).await.unwrap().old_name);
            server.abort();
        });
    }

    #[test]
    fn publishes_fixed_database_and_removes_only_old_clock() {
        tauri::async_runtime::block_on(async {
            let mut initial = FakeCloud { next_id: 100, ..Default::default() };
            initial.files.insert(CLOUD_PATH.into(), entry(1, b"old database"));
            initial.files.insert(CLOCK_PATH.into(), entry(2, b"old clock"));
            initial.files.insert("/apps/PageHub/pagehub(1).db".into(), entry(3, b"older extra"));
            let timestamp = 1_700_000_123_000i64;
            let occupied = dated_archive_path(CLOUD_PATH, timestamp, "").unwrap();
            initial.files.insert(occupied.clone(), entry(4, b"existing archive"));
            let old_db = initial.files[CLOUD_PATH].file.clone();
            let old_clock = initial.files[CLOCK_PATH].file.clone();
            let state = Arc::new(Mutex::new(initial));
            let (file_api, upload_api, server) = fake_server(state.clone()).await;
            publish_cloud_snapshot_at(None, &reqwest::Client::new(), "test", b"new database", timestamp + 1000, Some(timestamp), Some(&old_db), Some(&old_clock), &file_api, &upload_api).await.unwrap();
            let cloud = state.lock().unwrap();
            assert_eq!(cloud.files[CLOUD_PATH].bytes, b"new database");
            let expected_archive = dated_archive_path(CLOUD_PATH, timestamp, "_2").unwrap();
            assert_eq!(cloud.files[&expected_archive].file.fs_id, old_db.fs_id);
            assert_eq!(cloud.files[&occupied].bytes, b"existing archive");
            assert_eq!(cloud.files["/apps/PageHub/pagehub(1).db"].bytes, b"older extra");
            assert!(cloud.deleted_old_clock);
            assert_eq!(cloud.files.keys().filter(|path| path.ends_with(".json")).count(), 1);
            assert!(!cloud.files.keys().any(|path| path.ends_with(".tmp") || path.contains("pending-")));
            assert_eq!(parse_remote_clock(&cloud.files[CLOCK_PATH].bytes, &cloud.files[CLOUD_PATH].file).unwrap(), timestamp + 1000);
            server.abort();
        });
    }

    #[test]
    fn repairs_incomplete_pairs_without_discarding_existing_database() {
        tauri::async_runtime::block_on(async {
            for database_exists in [true, false] {
                let mut initial = FakeCloud { next_id: 100, ..Default::default() };
                if database_exists { initial.files.insert(CLOUD_PATH.into(), entry(1, b"old database")); }
                else { initial.files.insert(CLOCK_PATH.into(), entry(2, b"old clock")); }
                let old_db = initial.files.get(CLOUD_PATH).map(|entry| entry.file.clone());
                let old_clock = initial.files.get(CLOCK_PATH).map(|entry| entry.file.clone());
                let state = Arc::new(Mutex::new(initial));
                let (file_api, upload_api, server) = fake_server(state.clone()).await;
                publish_cloud_snapshot_at(None, &reqwest::Client::new(), "test", b"recovered database", 1_700_000_124_000, old_db.as_ref().map(|file| file.server_mtime * 1000), old_db.as_ref(), old_clock.as_ref(), &file_api, &upload_api).await.unwrap();
                let cloud = state.lock().unwrap();
                assert_eq!(cloud.files[CLOUD_PATH].bytes, b"recovered database");
                assert_eq!(parse_remote_clock(&cloud.files[CLOCK_PATH].bytes, &cloud.files[CLOUD_PATH].file).unwrap(), 1_700_000_124_000);
                if database_exists { assert!(cloud.files.values().any(|entry| entry.bytes == b"old database")); }
                server.abort();
            }
        });
    }

    #[test]
    fn failed_clock_promotion_restores_original_pair() {
        tauri::async_runtime::block_on(async {
            let mut initial = FakeCloud { next_id: 100, fail_clock_promotion: true, ..Default::default() };
            initial.files.insert(CLOUD_PATH.into(), entry(1, b"old database"));
            initial.files.insert(CLOCK_PATH.into(), entry(2, b"old clock"));
            let old_db = initial.files[CLOUD_PATH].file.clone();
            let old_clock = initial.files[CLOCK_PATH].file.clone();
            let state = Arc::new(Mutex::new(initial));
            let (file_api, upload_api, server) = fake_server(state.clone()).await;
            let result = publish_cloud_snapshot_at(None, &reqwest::Client::new(), "test", b"new database", 1_700_000_124_000, Some(1_700_000_123_000), Some(&old_db), Some(&old_clock), &file_api, &upload_api).await;
            assert!(result.is_err());
            let cloud = state.lock().unwrap();
            assert_eq!(cloud.files[CLOUD_PATH].file.fs_id, old_db.fs_id);
            assert_eq!(cloud.files[CLOCK_PATH].file.fs_id, old_clock.fs_id);
            assert_eq!(cloud.files[CLOUD_PATH].bytes, b"old database");
            assert_eq!(cloud.files[CLOCK_PATH].bytes, b"old clock");
            assert!(!cloud.deleted_old_clock);
            assert!(cloud.files.iter().any(|(path, value)| path.contains("_未完成_") && value.bytes == b"new database"));
            server.abort();
        });
    }
}

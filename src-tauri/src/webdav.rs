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
    load_from(&crate::data_dir(app)?)
}
fn load_from(dir: &std::path::Path) -> Result<Config,String> {
    let bytes = std::fs::read(dir.join("webdav.json")).map_err(|_| "请先配置 WebDAV")?;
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
    endpoint(raw)?.join("app/pagehub/").map_err(|_| "WebDAV 备份目录无效".into())
}
const LEGACY_DIRECTORY: &str = "app/catchlinger/";

async fn ensure_directories(client: &reqwest::Client, config: &Config) -> Result<url::Url, String> {
    let base = endpoint(&config.url)?;
    for part in ["app/", "app/pagehub/"] {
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
pub(crate) async fn fetch_image(
    dir: &std::path::Path,
    image: &crate::image_store::ImageRef,
) -> Result<Vec<u8>, String> {
    let config = load_from(dir)?;
    let url = remote_directory(&config.url)?
        .join(&format!("assets/{}", image.hash))
        .map_err(|_| "图片路径无效")?;
    let client = client(&config)?;
    let get = |url| client.get(url).basic_auth(&config.username, Some(&config.password)).send();
    let mut res = get(url).await.map_err(network_error)?;
    if res.status() == reqwest::StatusCode::NOT_FOUND {
        let legacy = endpoint(&config.url)?.join(&format!("{LEGACY_DIRECTORY}assets/{}", image.hash)).map_err(|_| "图片路径无效")?;
        res = get(legacy).await.map_err(network_error)?;
    }
    if !res.status().is_success() {
        return Err(status_error(res.status()));
    }
    let mut bytes = Vec::with_capacity(image.size);
    while let Some(chunk) = res.chunk().await.map_err(network_error)? {
        if bytes.len() + chunk.len() > image.size {
            return Err("图片大小不匹配".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn upload_images(
    dir: &std::path::Path,
    client: &reqwest::Client,
    config: &Config,
    snapshot: &std::path::Path,
) -> Result<(), String> {
    let images = crate::image_store::snapshot_refs(snapshot)?;
    if images.is_empty() {
        return Ok(());
    }
    let directory = remote_directory(&config.url)?
        .join("assets/")
        .map_err(|_| "图片目录无效")?;
    let auth =
        |req: reqwest::RequestBuilder| req.basic_auth(&config.username, Some(&config.password));
    let status = auth(client.request(
        reqwest::Method::from_bytes(b"MKCOL").unwrap(),
        directory.clone(),
    ))
    .send()
    .await
    .map_err(network_error)?
    .status();
    if !status.is_success() && status != reqwest::StatusCode::METHOD_NOT_ALLOWED {
        return Err(status_error(status));
    }
    use futures_util::{stream, TryStreamExt};
    stream::iter(images.into_iter().map(Ok::<_, String>))
        .try_for_each_concurrent(6, |image| {
            let directory = &directory;
            async move {
                let url = directory.join(&image.hash).map_err(|_| "图片路径无效")?;
                let check = auth(client.head(url.clone()))
                    .send()
                    .await
                    .map_err(network_error)?;
                if check.status().is_success() {
                    if check
                        .headers()
                        .get(reqwest::header::CONTENT_LENGTH)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.parse::<usize>().ok())
                        .is_some_and(|size| size != image.size)
                    {
                        return Err(format!("云端图片长度不匹配：{}", image.hash));
                    }
                    return Ok(());
                }
                if check.status() != reqwest::StatusCode::NOT_FOUND {
                    return Err(status_error(check.status()));
                }
                let res = auth(client.put(url))
                    .header(reqwest::header::IF_NONE_MATCH, "*")
                    .body(image.bytes(dir).await?)
                    .send()
                    .await
                    .map_err(network_error)?;
                if !res.status().is_success() {
                    return Err(status_error(res.status()));
                }
                Ok(())
            }
        })
        .await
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
    let _sync = crate::CLOUD_SYNC_LOCK.lock().await;
    let config = load(&app)?;
    let client = client(&config)?;
    let url = remote_directory(&config.url)?.join("pagehub.db").map_err(|_| "WebDAV 地址无效")?;
    let get = |url| client.get(url).basic_auth(&config.username, Some(&config.password)).send();
    let mut source = url.clone();
    let mut response = get(source.clone()).await.map_err(network_error)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        let old = endpoint(&config.url)?.join(&format!("{LEGACY_DIRECTORY}catchlinger.db")).map_err(|_| "旧备份地址无效")?;
        response = get(old.clone()).await.map_err(network_error)?;
        if response.status().is_success() { source = old; }
    }
    let old_name = source != url;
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
        let legacy = if remote_time == Some(local_time) && config.mode != "pull" {
            let db = rusqlite::Connection::open_with_flags(&remote_path,rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())?;
            crate::image_store::legacy(&db)?
        } else { false };
        match sync_decision(local_time, remote_time, &config.mode)?.map(|decision| crate::sync_decision::upgrade_snapshot(decision,legacy || old_name,&config.mode)) {
            Some(crate::sync_decision::SyncDecision::Unchanged) => Ok("本地与 WebDAV 已是最新".into()),
            Some(crate::sync_decision::SyncDecision::Upload) => {
                observer.execute("VACUUM INTO ?1", [local_path.to_string_lossy().as_ref()]).map_err(|e| format!("创建快照失败：{e}"))?;
                if crate::baidu_auth::snapshot_time(&local_path)? != local_time || crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("同步期间本地数据发生变化，请重试".into()); }
                crate::save_sync_backup(&app, &local_storage, Some(&local_path))?;
                ensure_directories(&client,&config).await?;
                upload_images(&dir,&client,&config,&local_path).await?;
                if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("上传图片期间本地数据发生变化，请重试".into()); }
                let bytes = std::fs::read(&local_path).map_err(|_| "读取快照失败")?;
                let mut request = client.put(url.clone()).basic_auth(&config.username, Some(&config.password)).header(reqwest::header::CONTENT_TYPE, "application/octet-stream");
                if old_name {
                    let check = client.head(source.clone()).basic_auth(&config.username, Some(&config.password)).header(reqwest::header::IF_MATCH, etag.as_deref().unwrap()).send().await.map_err(network_error)?;
                    if !check.status().is_success() || check.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()) != etag.as_deref() { return Err("旧版云端备份已变化，请重试".into()); }
                }
                request = match etag.filter(|_| !old_name) { Some(tag) => request.header(reqwest::header::IF_MATCH, tag), None => request.header(reqwest::header::IF_NONE_MATCH, "*") };
                let response = request.body(bytes).send().await.map_err(|_| "上传 WebDAV 备份失败")?;
                if !response.status().is_success() { return Err(format!("上传 WebDAV 备份 PUT {} 失败：HTTP {}", url.path(), response.status())); }
                Ok("本地数据较新，已同步到 WebDAV".into())
            },
            None => Ok("当前同步方向不允许覆盖较旧的一端，已跳过".into()),
            Some(crate::sync_decision::SyncDecision::Download) => {
                if old_name && client.head(url).basic_auth(&config.username, Some(&config.password)).send().await.map_err(network_error)?.status() != reqwest::StatusCode::NOT_FOUND { return Err("云端已出现 PageHub 备份，请重试".into()); }
                let check = client.get(source).basic_auth(&config.username, Some(&config.password)).header(reqwest::header::IF_MATCH, etag.as_ref().unwrap()).send().await.map_err(|_| "无法确认云端数据")?;

                if !check.status().is_success() || check.headers().get(reqwest::header::ETAG).and_then(|v| v.to_str().ok()) != etag.as_deref() { return Err("云端数据已变化，请重试".into()); }
                crate::save_sync_backup(&app, &local_storage, None)?;
                if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("同步期间本地数据发生变化，请重试".into()); }
                let staged = crate::image_store::prepare_restore(&remote_path,&dir)?;
                if crate::database_version(&observer).map_err(|e| e.to_string())? != version { return Err("同步期间本地数据发生变化，请重试".into()); }
                let mut target = crate::database(&app)?;
                let backup = rusqlite::backup::Backup::new(&staged, &mut target).map_err(|e| e.to_string())?;
                backup.run_to_completion(128, std::time::Duration::from_millis(50), None).map_err(|e| e.to_string())?;
                drop(backup);
                let _ = std::fs::write(dir.join("image-provider"), "webdav");
                let _ = app.emit("collection-changed", ());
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
    fn uploads_each_hash_once_and_recovers_verified_images_on_demand() {
        use axum::{body::Bytes, extract::State, http::{Method, StatusCode}, response::IntoResponse, routing::any, Router};
        use std::sync::{Arc,Mutex};
        #[derive(Default)]
        struct Remote { bytes: Vec<u8>, puts: usize, gets: usize }
        async fn serve(State(shared): State<Arc<Mutex<Remote>>>, method: Method, bytes: Bytes) -> axum::response::Response {
            let mut remote = shared.lock().unwrap();
            match method {
                Method::HEAD if !remote.bytes.is_empty() => (StatusCode::OK,[("Content-Length",remote.bytes.len().to_string())]).into_response(),
                Method::PUT => { remote.bytes = bytes.to_vec(); remote.puts += 1; StatusCode::CREATED.into_response() }
                Method::GET => { remote.gets += 1; remote.bytes.clone().into_response() }
                m if m.as_str() == "MKCOL" => StatusCode::CREATED.into_response(),
                _ => StatusCode::NOT_FOUND.into_response()
            }
        }
        tauri::async_runtime::block_on(async {
            let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
            let bytes = b"\x89PNG\r\n\x1a\n";
            let image = crate::image_store::save(&dir,"pic".into(),"image/png".into(),bytes).unwrap();
            let db_path = dir.join("snapshot.db");
            let db = rusqlite::Connection::open(&db_path).unwrap();
            crate::initialize_database(&db).unwrap();
            crate::image_store::insert(&db,1,&image).unwrap();
            crate::image_store::insert(&db,2,&image).unwrap();
            drop(db);
            let remote = Arc::new(Mutex::new(Remote::default()));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let config = Config { url: format!("http://{}/",listener.local_addr().unwrap()), username: "test".into(), password: "test".into(), allow_invalid_cert: false, mode: "bidirectional".into() };
            let router = Router::new().fallback(any(serve)).with_state(remote.clone());
            let server = tokio::spawn(async move { axum::serve(listener,router).await.unwrap() });
            std::fs::write(dir.join("webdav.json"),serde_json::to_vec(&config).unwrap()).unwrap();
            for _ in 0..2 { upload_images(&dir,&client(&config).unwrap(),&config,&db_path).await.unwrap(); }
            assert_eq!(remote.lock().unwrap().puts,1);
            let file = dir.join("assets").join(&image.hash[..2]).join(&image.hash);
            std::fs::remove_file(&file).unwrap();
            let restored = crate::image_store::prepare_restore(&db_path,&dir).unwrap();
            assert_eq!(crate::image_store::refs(&restored,Some(2)).unwrap().len(),1);
            drop(restored);
            assert_eq!(remote.lock().unwrap().gets,0);
            assert_eq!(image.bytes(&dir).await.unwrap(),bytes);
            assert_eq!(image.bytes(&dir).await.unwrap(),bytes);
            assert_eq!(remote.lock().unwrap().gets,1);
            std::fs::remove_file(&file).unwrap();
            remote.lock().unwrap().bytes = vec![0;bytes.len()];
            assert!(image.bytes(&dir).await.is_err());
            assert!(!file.exists());
            server.abort();
            std::fs::remove_dir_all(dir).unwrap();
        });
    }

    #[test]
    fn validates_and_normalizes_directory_url() {
        assert_eq!(endpoint("https://192.168.31.168:5006").unwrap().as_str(), "https://192.168.31.168:5006/");
        assert!(endpoint("https://name:secret@example.com/").is_err());
        assert_eq!(remote_directory("https://192.168.31.168:5006/").unwrap().as_str(), "https://192.168.31.168:5006/app/pagehub/");
        assert_eq!(remote_directory("https://example.com/dav/").unwrap().as_str(), "https://example.com/dav/app/pagehub/");
    }
}


use serde::Deserialize;
use std::time::{Duration, Instant};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

use rmcp::schemars;

#[derive(Deserialize, schemars::JsonSchema)]
pub struct Page {
    pub title: String,
    pub html: String,
    pub url: String,
    pub text: String,
    pub metadata: String,
    #[serde(default)]
    pub incomplete: bool,
}

pub enum Capture {
    Page(Page),
    Deleted,
}

struct CaptureWindow(tauri::WebviewWindow);
impl Drop for CaptureWindow {
    fn drop(&mut self) {
        let _ = self.0.destroy();
    }
}

/// Remote pages receive no app capabilities. Read DOM through native evaluation,
/// never by granting a remote origin permission to invoke local commands.
pub async fn capture(
    app: &tauri::AppHandle,
    raw_url: &str,
    stop_on_protection: bool,
) -> Result<Capture, String> {
    let url = url::Url::parse(raw_url).map_err(|_| "网址无效")?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("浏览器仅支持 HTTP 或 HTTPS 网址".into());
    }
    let window = WebviewWindowBuilder::new(
        app,
        format!("capture-{}", uuid::Uuid::new_v4()),
        WebviewUrl::External(url),
    )
    .title("网页收录 · 正在后台加载网页")
    .visible(false)
    .focused(false)
    .inner_size(1050.0, 760.0)
    .data_directory(crate::data_dir(app)?.join("capture-browser"))
    .on_navigation(|url| matches!(url.scheme(), "http" | "https"))
    .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
    .on_download(|_, _| false)
    .build()
    .map_err(|error| format!("无法打开收录浏览器：{error}"))?;
    let window = CaptureWindow(window);
    let started = Instant::now();
    let deadline = started + Duration::from_secs(120);
    let mut previous = String::new();
    let mut stable = 0;
    let mut last_state = String::new();
    let mut verification_since = None;
    let mut revealed = false;
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if app.get_webview_window(window.0.label()).is_none() {
            return Err("已关闭收录浏览器，原有内容未更改。".into());
        }
        if Instant::now() >= deadline {
            return Err("浏览器未获取到可读取的正文；页面可能需要登录、验证，或仅为应用首页。请重试并在收录窗口完成登录或验证。".into());
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        let tx = std::sync::Mutex::new(Some(tx));
        window
            .0
            .eval_with_callback(include_str!("browser_capture.js"), move |value| {
                if let Ok(mut sender) = tx.lock() {
                    if let Some(sender) = sender.take() {
                        let _ = sender.send(value);
                    }
                }
            })
            .map_err(|error| format!("无法读取浏览器页面：{error}"))?;
        let Ok(Ok(value)) = tokio::time::timeout(Duration::from_secs(5), rx).await else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&value) else {
            continue;
        };
        if let Some(error) = value["error"].as_str() {
            return Err(error.into());
        }
        let state = value["state"].as_str().unwrap_or("extracting");
        if state == "deleted" {
            return Ok(Capture::Deleted);
        }
        if state == "verification" {
            if stop_on_protection {
                return Err("网页访问受限：浏览器页面需要登录或安全验证".into());
            }
            let since = verification_since.get_or_insert_with(Instant::now);
            // Brief automatic checks can complete without interrupting reading.
            // Reveal only when the page continues to require user interaction.
            if !revealed && since.elapsed() >= Duration::from_secs(3) {
                window
                    .0
                    .show()
                    .map_err(|error| format!("无法显示网页验证窗口：{error}"))?;
                let _ = window.0.set_focus();
                revealed = true;
            }
        } else {
            verification_since = None;
        }
        if state != last_state {
            let description = match state {
                "loading" => "正在加载网页",
                "verification" => "请完成网页中的登录或验证，随后自动提取",
                "waiting" => "正在等待文章标题和正文",
                _ => "正在提取正文，完成后自动关闭",
            };
            let _ = window.0.set_title(&format!("网页收录 · {description}"));
            last_state = state.to_string();
        }
        let Ok(page) = serde_json::from_value::<Page>(value) else {
            previous.clear();
            stable = 0;
            continue;
        };
        if page.html.len() > 2 * 1024 * 1024 {
            return Err("浏览器正文超过 2 MB".into());
        }
        let fingerprint = format!("{}\n{}\n{}", page.url, page.title, page.html);
        if fingerprint == previous {
            stable += 1;
        } else {
            stable = 0;
            previous = fingerprint;
        }
        // Wait for three matching snapshots, rather than collecting the app shell
        // immediately when the first load event fires.
        if stable >= 2 && started.elapsed() >= Duration::from_secs(5) {
            return Ok(Capture::Page(page));
        }
    }
}

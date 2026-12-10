use crate::ReaderItem;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn filename(title: &str, extension: &str) -> String {
    let title: String = title
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .take(100)
        .collect();
    let title = title.trim().trim_end_matches(['.', ' ']);
    let title = if title.is_empty() { "收藏" } else { title };
    let first = title
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&first.as_str())
        || (first.len() == 4
            && (first.starts_with("COM") || first.starts_with("LPT"))
            && matches!(first.as_bytes()[3], b'1'..=b'9'));
    format!("{}{title}.{extension}", if reserved { "收藏-" } else { "" })
}

async fn save_path(item: &ReaderItem, extension: &'static str) -> Result<Option<PathBuf>, String> {
    let name = filename(&item.title, extension);
    tauri::async_runtime::spawn_blocking(move || {
        rfd::FileDialog::new()
            .set_title(if extension == "pdf" {
                "导出 PDF"
            } else {
                "导出 Markdown"
            })
            .add_filter(
                if extension == "pdf" {
                    "PDF 文档"
                } else {
                    "Markdown 文档"
                },
                &[extension],
            )
            .set_file_name(&name)
            .save_file()
    })
    .await
    .map_err(|e| e.to_string())
}

pub async fn markdown(item: ReaderItem, images: Vec<crate::assets::LocalImage>) -> Result<Option<String>, String> {
    let Some(path) = save_path(&item, "md").await? else {
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let mut body = crate::markdown::reading_markdown(&item.body, &item.url).into_owned();
        for image in images {
            body = body.replace(
                &image.source,
                &format!("data:{};base64,{}", image.mime, image.data),
            );
        }
        let source = if item.url.is_empty() {
            String::new()
        } else {
            format!("\n来源：{}\n", item.url)
        };
        std::fs::write(&path, format!("# {}\n{}\n{}\n", item.title, source, body))
            .map_err(|e| format!("导出失败：{e}"))?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

struct ExportWindow(tauri::WebviewWindow);
impl Drop for ExportWindow {
    fn drop(&mut self) {
        let _ = self.0.destroy();
    }
}

pub async fn pdf(app: &tauri::AppHandle, item: ReaderItem, images: Vec<crate::assets::LocalImage>) -> Result<Option<String>, String> {
    let Some(path) = save_path(&item, "pdf").await? else {
        return Ok(None);
    };
    let html = crate::markdown::render(&crate::markdown::reading_markdown(&item.body, &item.url), &images)?;
    let payload = serde_json::json!({"title": item.title, "url": item.url, "html": html});
    let script = format!(
        r#"addEventListener('DOMContentLoaded', async () => {{
        try {{
            const payload = {payload};
            document.title = payload.title;
            document.querySelector('#title').textContent = payload.title;
            document.querySelector('#source').textContent = payload.url ? '来源：' + payload.url : '';
            document.querySelector('#article').innerHTML = payload.html;
            await document.fonts.ready;
            await Promise.all([...document.images].map(image => image.complete ? Promise.resolve() : new Promise(resolve => {{ image.onload = image.onerror = resolve; }})));
            window.__exportReady = true;
        }} catch {{ window.__exportError = true; }}
    }}, {{ once: true }});"#
    );
    let window = ExportWindow(
        tauri::WebviewWindowBuilder::new(
            app,
            format!("pdf-export-{}", uuid::Uuid::new_v4()),
            tauri::WebviewUrl::App("pdf-export.html".into()),
        )
        .title("导出 PDF")
        .visible(false)
        .focused(false)
        .inner_size(900.0, 1200.0)
        .initialization_script(&script)
        .build()
        .map_err(|e| format!("无法创建 PDF 导出页面：{e}"))?,
    );
    let ready = async {
        loop {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let tx = std::sync::Mutex::new(Some(tx));
            window
                .0
                .eval_with_callback(
                    "window.__exportError ? 'error' : window.__exportReady ? 'ready' : 'waiting'",
                    move |value| {
                        if let Some(tx) = tx.lock().ok().and_then(|mut t| t.take()) {
                            let _ = tx.send(value);
                        }
                    },
                )
                .map_err(|e| e.to_string())?;
            let value = rx.await.map_err(|e| e.to_string())?;
            if value == "\"error\"" {
                return Err("PDF 内容渲染失败".to_string());
            }
            if value == "\"ready\"" {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(30), ready)
        .await
        .map_err(|_| "PDF 页面加载超时".to_string())??;
    print_pdf(&window.0, &path).await?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[cfg(windows)]
async fn print_pdf(window: &tauri::WebviewWindow, path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::{ICoreWebView2Environment6, ICoreWebView2_7},
        PrintToPdfCompletedHandler,
    };
    use windows::core::{Interface, PCWSTR};
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let sender = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));
    window
        .with_webview(move |webview| {
            let completed = sender.clone();
            let result = (|| -> windows::core::Result<()> {
                unsafe {
                    let core: ICoreWebView2_7 = webview.controller().CoreWebView2()?.cast()?;
                    let environment: ICoreWebView2Environment6 = webview.environment().cast()?;
                    let settings = environment.CreatePrintSettings()?;
                    settings.SetPageWidth(210.0 / 25.4)?;
                    settings.SetPageHeight(297.0 / 25.4)?;
                    settings.SetMarginTop(16.0 / 25.4)?;
                    settings.SetMarginBottom(16.0 / 25.4)?;
                    settings.SetMarginLeft(16.0 / 25.4)?;
                    settings.SetMarginRight(16.0 / 25.4)?;
                    settings.SetShouldPrintBackgrounds(true)?;
                    settings.SetShouldPrintHeaderAndFooter(false)?;
                    core.PrintToPdf(
                        PCWSTR(path.as_ptr()),
                        &settings,
                        &PrintToPdfCompletedHandler::create(Box::new(move |error, success| {
                            let result =
                                error
                                    .map_err(|e| format!("PDF 导出失败：{e}"))
                                    .and_then(|_| {
                                        if success {
                                            Ok(())
                                        } else {
                                            Err("PDF 文件写入失败，请检查保存路径或文件是否被占用"
                                                .into())
                                        }
                                    });
                            if let Some(tx) = completed.lock().ok().and_then(|mut t| t.take()) {
                                let _ = tx.send(result);
                            }
                            Ok(())
                        })),
                    )
                }
            })();
            if let Err(error) = result {
                if let Some(tx) = sender.lock().ok().and_then(|mut t| t.take()) {
                    let _ = tx.send(Err(format!("无法导出 PDF：{error}")));
                }
            }
        })
        .map_err(|e| e.to_string())?;
    tokio::time::timeout(Duration::from_secs(60), rx)
        .await
        .map_err(|_| "PDF 导出超时".to_string())?
        .map_err(|e| e.to_string())?
}

#[cfg(not(windows))]
async fn print_pdf(_: &tauri::WebviewWindow, _: &Path) -> Result<(), String> {
    Err("当前平台暂不支持直接导出 PDF".into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn export_names_are_valid_windows_filenames() {
        assert_eq!(super::filename("文章:标题? ", "pdf"), "文章_标题_.pdf");
        assert_eq!(super::filename(" . ", "md"), "收藏.md");
        assert_eq!(super::filename("CON", "md"), "收藏-CON.md");
    }
}

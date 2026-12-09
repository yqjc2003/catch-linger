use serde_json::Value;
use std::time::Duration;
use url::Url;
use crate::BookmarkImportEntry;

fn source_id(source: &str, input: &str) -> Result<String, String> {
    let input = input.trim();
    let id = if let Ok(url) = Url::parse(input) {
        let host = url.host_str().unwrap_or("");
        match source {
            "github" if host.eq_ignore_ascii_case("github.com") || host.eq_ignore_ascii_case("www.github.com") => url.path_segments().and_then(|mut p| p.next()).unwrap_or("").to_string(),
            "youtube" if ["youtube.com", "www.youtube.com", "m.youtube.com"].contains(&host) => url.query_pairs().find(|(k, _)| k == "list").map(|(_, v)| v.into_owned()).unwrap_or_default(),
            "bilibili" if host == "space.bilibili.com" || host == "www.bilibili.com" => url.query_pairs().find(|(k, _)| k == "fid" || k == "media_id").map(|(_, v)| v.into_owned()).unwrap_or_default(),
            _ => return Err("链接来源不正确，请检查后重试。".into()),
        }
    } else { input.to_string() };
    let valid = match source {
        "github" => !id.is_empty() && id.len() <= 39 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
        "youtube" => !id.is_empty() && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
        "bilibili" => !id.is_empty() && id.len() <= 24 && id.chars().all(|c| c.is_ascii_digit()),
        _ => false,
    };
    if valid { Ok(id) } else { Err("无法识别用户名或收藏夹 ID，请检查后重试。".into()) }
}

fn string<'a>(value: &'a Value, pointer: &str) -> &'a str { value.pointer(pointer).and_then(Value::as_str).unwrap_or("") }
fn entry(url: String, title: &str) -> BookmarkImportEntry {
    BookmarkImportEntry { title: if title.trim().is_empty() { url.clone() } else { title.to_string() }, url, tags: vec![] }
}

async fn json(response: reqwest::Response) -> Result<Value, String> {
    let status = response.status();
    if !status.is_success() { return Err(format!("平台返回 HTTP {status}，请检查收藏是否公开、网络及访问凭据。")); }
    response.json().await.map_err(|_| "平台返回的数据无法读取，请稍后重试。".into())
}

pub async fn fetch(source: &str, input: &str, api_key: &str) -> Result<Vec<BookmarkImportEntry>, String> {
    let id = source_id(source, input)?;
    let client = reqwest::Client::builder().user_agent("CatchLinger/0.2.0").timeout(Duration::from_secs(30)).redirect(reqwest::redirect::Policy::none()).build().map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    match source {
        "github" => {
            for page in 1..=1000 {
                let url = format!("https://api.github.com/users/{id}/starred?per_page=100&page={page}");
                let data = json(client.get(url).header("Accept", "application/vnd.github+json").send().await.map_err(|_| "无法连接 GitHub，请检查网络。")?).await?;
                let list = data.as_array().ok_or("GitHub 返回的数据格式不正确。")?;
                for item in list { let url = string(item, "/html_url"); if !url.is_empty() { entries.push(entry(url.into(), string(item, "/full_name"))); } }
                if list.len() < 100 { return Ok(entries); }
            }
        }
        "youtube" => {
            let key = api_key.trim();
            if key.is_empty() { return Err("请输入 YouTube Data API 密钥。".into()); }
            let mut token = String::new();
            for _ in 0..1000 {
                let mut req = client.get("https://www.googleapis.com/youtube/v3/playlistItems").header("x-goog-api-key", key).query(&[("part", "snippet,contentDetails"), ("playlistId", id.as_str()), ("maxResults", "50")]);
                if !token.is_empty() { req = req.query(&[("pageToken", token.as_str())]); }
                let data = json(req.send().await.map_err(|_| "无法连接 YouTube，请检查网络和 API 密钥。")?).await?;
                let list = data.get("items").and_then(Value::as_array).ok_or("YouTube 返回的数据格式不正确。")?;
                for item in list {
                    let video = string(item, "/contentDetails/videoId"); let title = string(item, "/snippet/title");
                    if !video.is_empty() && title != "Deleted video" && title != "Private video" && video.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') { entries.push(entry(format!("https://www.youtube.com/watch?v={video}"), title)); }
                }
                let next = string(&data, "/nextPageToken");
                if next.is_empty() { return Ok(entries); }
                if next == token { return Err("YouTube 返回了重复的分页信息，未导入任何内容。".into()); }
                token = next.to_string();
            }
        }
        "bilibili" => {
            for page in 1..=1000 {
                let data = json(client.get("https://api.bilibili.com/x/v3/fav/resource/list").header("Referer", "https://www.bilibili.com/").query(&[("media_id", id.as_str()), ("pn", &page.to_string()), ("ps", "20"), ("platform", "web")]).send().await.map_err(|_| "无法连接哔哩哔哩，请检查网络。")?).await?;
                if data.get("code").and_then(Value::as_i64) != Some(0) { return Err(format!("哔哩哔哩无法读取收藏夹：{}。请确认收藏夹公开且链接有效。", string(&data, "/message"))); }
                let list = data.pointer("/data/medias").and_then(Value::as_array);
                if let Some(list) = list { for item in list {
                    let bvid = match string(item, "/bvid") { "" => string(item, "/bv_id"), id => id };
                    if item.get("type").and_then(Value::as_i64) == Some(2) && bvid.starts_with("BV") && bvid.chars().all(|c| c.is_ascii_alphanumeric()) && item.get("attr").and_then(Value::as_i64).unwrap_or(0) & 1 == 0 { entries.push(entry(format!("https://www.bilibili.com/video/{bvid}"), string(item, "/title"))); }
                }}
                if !data.pointer("/data/has_more").and_then(Value::as_bool).unwrap_or(false) { return Ok(entries); }
                if list.is_none_or(|v| v.is_empty()) { return Err("哔哩哔哩返回了不完整的分页信息，未导入任何内容。".into()); }
            }
        }
        _ => return Err("不支持的收藏来源。".into()),
    }
    Err("收藏数量超过单次导入上限，未导入任何内容。".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_supported_source_identifiers() {
        assert_eq!(source_id("github", "https://github.com/octocat?tab=stars").unwrap(), "octocat");
        assert_eq!(source_id("youtube", "https://www.youtube.com/playlist?list=PL123_Ab-9").unwrap(), "PL123_Ab-9");
        assert_eq!(source_id("bilibili", "https://space.bilibili.com/42/favlist?fid=1234").unwrap(), "1234");
        assert!(source_id("github", "https://evil.example/octocat").is_err());
        assert!(source_id("youtube", "../../bad").is_err());
    }
}

use serde_json::Value;
use std::time::Duration;
use url::Url;

const FALLBACK_CONTEXT: usize = 4096;
const MAX_CONTEXT: usize = 131_072;

fn valid_context(value: u64) -> Option<usize> {
    (value >= 256).then_some((value as usize).min(MAX_CONTEXT))
}

fn same_model(a: &str, b: &str) -> bool {
    a == b || format!("{a}:latest") == b || format!("{b}:latest") == a
}

fn loaded_context(data: &Value, model: &str) -> Option<usize> {
    data.get("models")?.as_array()?.iter().find_map(|entry| {
        let matches = ["name", "model"].iter().filter_map(|key| entry.get(*key)?.as_str()).any(|name| same_model(name, model));
        if matches { valid_context(entry.get("context_length")?.as_u64()?) } else { None }
    })
}

fn model_context(data: &Value) -> Option<usize> {
    let params = data.get("parameters").and_then(Value::as_str).unwrap_or("");
    let configured = params.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        (words.next()? == "num_ctx").then(|| words.next()?.parse::<u64>().ok()).flatten().and_then(valid_context)
    });
    let trained = data.get("model_info").and_then(Value::as_object).and_then(|fields| fields.iter()
        .find_map(|(key, value)| key.ends_with(".context_length").then(|| value.as_u64().and_then(valid_context)).flatten()));
    match (configured, trained) {
        (Some(configured), Some(trained)) => Some(configured.min(trained)),
        (Some(configured), None) => Some(configured),
        (None, Some(trained)) => Some(trained.min(FALLBACK_CONTEXT)),
        _ => None,
    }
}

fn remote_context(data: &Value, model: &str) -> Option<usize> {
    data.get("data")?.as_array()?.iter().find_map(|item| {
        if !same_model(item.get("id")?.as_str()?, model) { return None; }
        ["context_length", "context_window", "max_context_length"].iter()
            .find_map(|key| item.get(*key).and_then(Value::as_u64).and_then(valid_context))
    })
}

pub async fn effective_context(base: &str, model: &str, key: &str) -> usize {
    let Ok(client) = reqwest::Client::builder().timeout(Duration::from_secs(3)).redirect(reqwest::redirect::Policy::none()).build() else { return FALLBACK_CONTEXT; };
    let Ok(mut url) = Url::parse(base) else { return FALLBACK_CONTEXT; };
    if crate::is_local_ai_url(base) && url.path().trim_end_matches('/') == "/v1" {
        url.set_path("/api/ps");
        if let Ok(response) = client.get(url.clone()).send().await {
            if let Ok(data) = response.json::<Value>().await {
                if let Some(context) = loaded_context(&data, model) { return context; }
            }
        }
        url.set_path("/api/show");
        if let Ok(response) = client.post(url).json(&serde_json::json!({"model": model})).send().await {
            if let Ok(data) = response.json::<Value>().await { return model_context(&data).unwrap_or(FALLBACK_CONTEXT); }
        }
    } else if !crate::is_local_ai_url(base) {
        let request = client.get(format!("{base}/models"));
        let request = if key.is_empty() { request } else { request.bearer_auth(key) };
        if let Ok(response) = request.send().await {
            if let Ok(data) = response.json::<Value>().await { return remote_context(&data, model).unwrap_or(FALLBACK_CONTEXT); }
        }
    }
    FALLBACK_CONTEXT
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn prefers_running_context_and_does_not_treat_training_max_as_loaded_context() {
        assert_eq!(loaded_context(&json!({"models":[{"name":"qwen:latest","context_length":4096}]}), "qwen"), Some(4096));
        assert_eq!(loaded_context(&json!({"models":[{"name":"other","context_length":4096}]}), "qwen"), None);
        assert_eq!(model_context(&json!({"model_info":{"qwen.context_length":262144}})), Some(4096));
        assert_eq!(model_context(&json!({"parameters":"num_ctx 8192", "model_info":{"qwen.context_length":16384}})), Some(8192));
        assert_eq!(remote_context(&json!({"data":[{"id":"test", "context_length":32768}]}), "test"), Some(32768));
    }
}

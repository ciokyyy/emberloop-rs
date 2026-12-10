use serde_json::{json, Map, Value};
use std::path::Path;

const URL: &str = "https://pi.dev/api/models/providers";
const OPENCODE_URL: &str = "https://opencode.ai/zen/go/v1/models";
const USER_AGENT: &str = "pi/1.7.0";

pub async fn refresh(path: &Path, providers: &[String]) -> Result<(), String> {
    let client = reqwest::Client::new();
    let mut saved: Map<String, Value> = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let fetched = futures::future::join_all(providers.iter().map(|id| fetch(&client, id))).await;
    let mut errors = Vec::new();
    for (id, result) in providers.iter().zip(fetched) {
        match result {
            Ok(models) => {
                saved.insert(id.clone(), Value::Array(models));
            }
            Err(error) => errors.push(format!("{id}: {error}")),
        }
    }
    let dir = path.parent().ok_or("cache path has no parent")?;
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, Value::Object(saved).to_string())
        .and_then(|()| std::fs::rename(&temp, path))
        .map_err(|error| error.to_string())?;
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

async fn fetch(client: &reqwest::Client, provider: &str) -> Result<Vec<Value>, String> {
    let response = client
        .get(format!("{URL}/{provider}"))
        .query(&[("types", "chat")])
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(Vec::new());
    }
    let list: Value = response
        .error_for_status()
        .map_err(|error| error.to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())?;
    let mut models = pi_models(&list);
    if provider == "opencode-go" {
        match opencode_list(client).await {
            Ok(list) => {
                for model in opencode_models(&list) {
                    if !models.iter().any(|known| known["id"] == model["id"]) {
                        models.push(model);
                    }
                }
            }
            Err(error) => {
                tracing::warn!(%error, "opencode model list unavailable; using pi.dev only")
            }
        }
    }
    Ok(models)
}

async fn opencode_list(client: &reqwest::Client) -> Result<Value, String> {
    client
        .get(OPENCODE_URL)
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .timeout(std::time::Duration::from_secs(20))
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| error.to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())
}

fn opencode_models(list: &Value) -> Vec<Value> {
    list["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(opencode_model)
        .collect()
}

fn opencode_model(model: &Value) -> Option<Value> {
    if model["type"] != "chat" {
        return None;
    }
    let api = match model["recommended_api"].as_str()? {
        "chat-completions" => "openai-completions",
        "responses" => "openai-responses",
        "messages" => "anthropic-messages",
        _ => return None,
    };
    let reasoning = &model["capabilities"]["reasoning"];
    let efforts = reasoning["effort"].as_array();
    let levels: Map<String, Value> = ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
        .into_iter()
        .map(|level| {
            let offered = efforts.is_some_and(|list| list.iter().any(|effort| effort == level));
            (
                level.to_string(),
                if offered { level.into() } else { Value::Null },
            )
        })
        .collect();
    let mut input = vec!["text"];
    let sees = |media: &Value| {
        media
            .as_str()
            .is_some_and(|kind| kind.starts_with("image/"))
    };
    if model["modalities"]["input"].as_array()?.iter().any(sees) {
        input.push("image");
    }
    let price = |path: &Value| path.as_f64().unwrap_or(0.0);
    let text = &model["cost"]["text"];
    let mut entry = json!({
        "id": model["id"],
        "name": model["name"],
        "api": api,
        "reasoning": reasoning["supported"] == true,
        "input": input,
        "cost": {
            "input": price(&text["input"]["price"]),
            "output": price(&text["output"]["price"]),
            "cacheRead": price(&text["input"]["cache"]["read"]),
            "cacheWrite": price(&text["input"]["cache"]["write"]),
        },
        "contextWindow": model["limit"]["context"],
        "maxTokens": model["limit"]["output"],
    });
    if reasoning["supported"] == true {
        entry["thinkingLevelMap"] = Value::Object(levels);
    }
    Some(entry)
}

fn pi_models(list: &Value) -> Vec<Value> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|model| model["id"].is_string())
        .filter(|model| model["type"].as_str().is_none_or(|kind| kind == "chat"))
        .filter_map(|model| {
            let mut model = model.as_object()?.clone();
            for key in ["type", "provider", "baseUrl"] {
                model.remove(key);
            }
            Some(Value::Object(model))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_chat_models_without_the_fields_that_would_bypass_the_proxy() {
        let list = json!([
            {"type": "chat", "id": "a", "provider": "x", "baseUrl": "https://x", "api": "anthropic-messages", "reasoning": true},
            {"type": "image", "id": "b"},
            {"name": "no id"}
        ]);
        assert_eq!(
            pi_models(&list),
            vec![json!({"id": "a", "api": "anthropic-messages", "reasoning": true})]
        );
    }

    #[test]
    fn maps_an_opencode_listing_entry_pi_dev_lacks() {
        let list = json!({"data": [
            {"id": "subq-savant-1.4-free", "name": "SubQ Savant 1.4 Free", "type": "chat",
             "recommended_api": "responses",
             "modalities": {"input": ["text", "image/png", "application/pdf"]},
             "capabilities": {"reasoning": {"supported": true, "effort": ["low", "high", "max"]}},
             "limit": {"context": 4194304, "output": 4194304},
             "cost": {"text": {"input": {"price": 0, "cache": {"read": 0}}, "output": {"price": 0}}}},
            {"id": "embed", "type": "embedding", "recommended_api": "embeddings"},
            {"id": "odd", "type": "chat", "recommended_api": "interactions"}
        ]});
        let models = opencode_models(&list);
        assert_eq!(models.len(), 1);
        let model = &models[0];
        assert_eq!(model["id"], "subq-savant-1.4-free");
        assert_eq!(model["api"], "openai-responses");
        assert_eq!(model["input"], json!(["text", "image"]));
        assert_eq!(model["contextWindow"], 4_194_304);
        assert_eq!(model["thinkingLevelMap"]["max"], "max");
        assert!(model["thinkingLevelMap"]["medium"].is_null());
        assert!(model.get("baseUrl").is_none());
    }
}

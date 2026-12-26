//! 模型目录：Pirten 唯一可用模型 gpt-6.3-astra。
//! 目录来自站点公开设置与首页说明，不做远程刷新。

use agent2api_wasm_sdk::{json, Result, Value};

use crate::endpoints;

pub fn rows() -> Vec<Value> {
    vec![json!({
        "id": endpoints::DEFAULT_MODEL,
        "name": "gpt-6.3-astra · Pirten",
        "supportsToolCall": true,
        "supportsReasoning": true,
        "supportsImages": true,
        "supportsJsonMode": true,
        "contextWindow": 872_000,
        "maxOutputTokens": 128_000,
        "source": "reference",
        "verified": false
    })]
}

pub fn list() -> Result<Value> {
    Ok(json!({ "models": rows(), "meta": { "remote": false, "refreshed_at": 0 } }))
}

pub fn refresh() -> Result<Value> {
    let mut result = list()?;
    result["refreshed"] = json!(false);
    result["count"] = json!(rows().len());
    result["message"] =
        json!("Pirten 仅提供 gpt-6.3-astra，模型目录为固定清单，未执行远程刷新");
    Ok(result)
}
//! 对话转发：OpenAI 兼容 /v1/chat/completions，SSE 原样透传。
//! 插件只做转发与错误语义，不做协议改写。
//!
//! 错误分类要点：
//!   - 401/403 → token_expired（宿主会刷新凭证后重试一次）
//!   - 402/429/503 → quota_limited（宿主会冷却账号并换号；Pirten 的 503 是
//!     「算力水位紧张」的限流，带 retry-after，属于典型的容量型拒绝）
//!   - 400 + 内容策略 → content_blocked
//!   - 其它 → fatal

use agent2api_wasm_sdk::{http, json, Error, Result, Value};

use crate::{account, endpoints, errors};

pub fn forward(params: Value) -> Result<()> {
    let secret = account::current()?;
    let credentials = account::current_credentials()?;
    if credentials.token.is_empty() {
        return Err(account::missing_token());
    }
    let body = params
        .get("body")
        .cloned()
        .ok_or_else(|| errors::invalid("Pirten 对话缺少请求体"))?;

    let headers = json!({
        "Authorization": credentials.header(),
        "Content-Type": "application/json",
        "Accept": "text/event-stream",
        "User-Agent": endpoints::USER_AGENT
    });

    let response = http::open_timeout(
        "POST",
        &format!("{}{}", endpoints::BASE, endpoints::CHAT_PATH),
        headers,
        Some(&body),
        600_000,
    )?;

    if !(200..300).contains(&response.status) {
        let status = response.status;
        let bytes = response.bytes(endpoints::MAX_RESPONSE_BYTES).unwrap_or_default();
        let parsed: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        let classified = errors::classify(status, &parsed);
        // 把上游原文带进 message，便于用户看到真实原因（已脱敏）。
        let upstream = parsed["error"]["message"]
            .as_str()
            .map(|text| errors::redact(text, &credentials.secrets()))
            .filter(|text| !text.is_empty());
        let message = match upstream {
            Some(text) => format!("{}：{}", classified["message"].as_str().unwrap_or("Pirten 对话失败"), text),
            None => classified["message"].as_str().unwrap_or("Pirten 对话失败").to_string(),
        };
        return Err(Error::http(status, message)
            .with_code(classified["code"].as_str().unwrap_or("pirten_upstream")));
    }

    // 账号在请求期间被换掉就中止，避免把响应写到别的账号。
    account::unchanged(&secret)?;

    agent2api_wasm_sdk::stream_head(response.status)?;
    let mut response = response;
    while let Some(chunk) = response.read()? {
        agent2api_wasm_sdk::stream_bytes(&chunk)?;
    }
    Ok(())
}
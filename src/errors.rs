//! 错误语义：宿主只接受四种 kind。
//!
//! 宿主 `UpstreamErrorClass` 的取值是封闭枚举：
//!   quota_limited / token_expired / content_blocked / fatal
//! 任何其它取值都会让宿主报「插件返回的错误分类无法解析」，
//! 所以这里必须把上游状态码收敛到这四个桶里。
//!
//! 动作语义（宿主侧）：
//!   quota_limited   → 标记账号冷却并换下一个账号
//!   token_expired   → 刷新凭证后用同一账号重试一次
//!   content_blocked → 不罚账号，换中性提示词后同账号重试一次
//!   fatal           → 透传给客户端，不重试

use agent2api_wasm_sdk::{json, Error, Value};

use crate::endpoints;

#[allow(dead_code)]
pub fn host(error: Error) -> Error {
    if error.code.is_some() {
        return error;
    }
    error.with_code("pirten_host_unavailable")
}

pub fn invalid(message: impl Into<String>) -> Error {
    Error::http(400, message).with_code("pirten_invalid")
}

pub fn changed() -> Error {
    Error::http(409, "账号在本次请求期间已改变，请重试").with_code("pirten_account_changed")
}

pub fn expired() -> Error {
    Error::http(401, "Pirten 登录态已失效，请重新注册或导入凭据")
        .with_code("pirten_auth_expired")
}

/// 把上游响应收敛到宿主认可的四种 kind。
pub fn classify(status: u16, body: &Value) -> Value {
    let text = body.to_string().to_ascii_lowercase();
    let content_blocked = text.contains("content_policy")
        || text.contains("content policy")
        || text.contains("content_filter")
        || text.contains("sensitive")
        || text.contains("unsafe")
        || text.contains("审核")
        || text.contains("敏感");

    let (kind, code, message, retryable) = if status == 401 || status == 403 {
        // 403 在 Pirten 上多为登录态/权限问题，按凭证失效处理（宿主会刷新后重试一次）。
        (
            "token_expired",
            "pirten_auth_expired",
            "Pirten 登录态已失效，请重新注册或导入凭据",
            false,
        )
    } else if status == 402 || status == 429 || status == 503 {
        (
            "quota_limited",
            "pirten_quota_limited",
            "Pirten 限流：当前算力水位紧张，优先保障高通过率贡献者，请稍后重试",
            true,
        )
    } else if status == 400 && content_blocked {
        (
            "content_blocked",
            "pirten_content_blocked",
            "Pirten 内容策略拒绝了本次请求",
            false,
        )
    } else if status == 400 {
        (
            "fatal",
            "pirten_invalid_request",
            "Pirten 未接受本次请求参数",
            false,
        )
    } else if status == 404 {
        (
            "fatal",
            "pirten_not_found",
            "Pirten 端点不存在",
            false,
        )
    } else if (500..=599).contains(&status) && status != 503 {
        // 上游 5xx：宿主没有「上游错误」这一类，归入 fatal 由客户端提示稍后重试。
        (
            "fatal",
            "pirten_upstream_unavailable",
            "Pirten 上游暂时不可用，请稍后重试",
            true,
        )
    } else {
        (
            "fatal",
            "pirten_upstream_unexpected",
            "Pirten 返回未预期响应",
            false,
        )
    };
    json!({ "kind": kind, "status": status, "message": message, "code": code, "retryable": retryable })
}

/// 错误策略：只在明确的请求级错误上停止重试。
pub fn policy(body: &Value) -> Value {
    let stopped = body["error"]["type"] == "invalid_request_error"
        || body["error"]["code"] == "context_length_exceeded"
        || body["code"] == "context_length_exceeded";
    json!({ "stop": stopped })
}

pub fn is_error_response(status: u64, body: &Value) -> bool {
    status >= 400 || failed(body)
}

pub fn failed(body: &Value) -> bool {
    body["error"].is_object() && !body["error"].is_null()
}

/// 把响应体里可能出现的令牌/邮箱抹掉，用于错误信息。
pub fn sanitize(value: &Value, secrets: &[String]) -> Value {
    let mut out = value.clone();
    redact_in_place(&mut out, secrets);
    out
}

fn redact_in_place(value: &mut Value, secrets: &[String]) {
    match value {
        Value::String(text) => {
            for secret in secrets {
                if secret.len() >= 8 {
                    *text = text.replace(secret, "***");
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_in_place(item, secrets);
            }
        }
        Value::Object(map) => {
            for (_, item) in map.iter_mut() {
                redact_in_place(item, secrets);
            }
        }
        _ => {}
    }
}

pub fn redact(text: &str, secrets: &[String]) -> String {
    let mut out = text.to_string();
    for secret in secrets {
        if secret.len() >= 8 {
            out = out.replace(secret, "***");
        }
    }
    out
}

/// 账号里需要保密的字段集合。
#[allow(dead_code)]
pub fn secret_values(secret: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for key in ["accessToken", "token", "cookie", "authToken"] {
        if let Some(value) = secret[key].as_str() {
            if value.len() >= 8 {
                out.push(value.to_string());
            }
        }
    }
    if let Some(cookie) = secret["cookie"].as_str() {
        if let Some(token) = crate::util::cookie_value(cookie, endpoints::TOKEN_COOKIE) {
            if token.len() >= 8 {
                out.push(token);
            }
        }
    }
    out
}
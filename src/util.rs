//! 有界纯解析；时间、随机数与网络只来自宿主能力。

use agent2api_wasm_sdk::{self as sdk, Error, Result, Value};

use crate::errors;

pub fn text(value: &Value, fields: &[&str]) -> String {
    fields
        .iter()
        .find_map(|field| scalar(value.get(*field)).filter(|text| !text.trim().is_empty()))
        .unwrap_or_default()
        .trim()
        .to_string()
}

pub fn scalar(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

pub fn safe_text(text: &str, maximum: usize) -> String {
    text.trim().chars().filter(|ch| !ch.is_control()).take(maximum).collect()
}

#[allow(dead_code)]
pub fn now() -> Result<i64> {
    sdk::host("clock.now", Value::Null)
        .map_err(errors::host)?
        .as_i64()
        .filter(|time| *time > 0)
        .ok_or_else(|| {
            Error::http(503, "宿主未提供有效时间，未把目录记为已刷新")
                .with_code("pirten_clock_unavailable")
        })
}

/// 从 Cookie 头里取指定名字的值（不 trim 值内部）。
pub fn cookie_value(header: &str, name: &str) -> Option<String> {
    for part in header.split(';') {
        let part = part.trim();
        let Some((key, value)) = part.split_once('=') else { continue };
        if key.trim().eq_ignore_ascii_case(name) {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// 把 `a=1; b=2` 形式的 Cookie 头规范化成同名去重的单行。
pub fn normalize_cookie(header: &str) -> String {
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for part in header.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some((key, value)) = part.split_once('=') else { continue };
        let key = key.trim();
        let value = value.trim();
        if key.is_empty() || value.is_empty() {
            continue;
        }
        let lower = key.to_ascii_lowercase();
        if seen.iter().any(|existing: &String| existing == &lower) {
            continue;
        }
        seen.push(lower);
        out.push(format!("{key}={value}"));
    }
    out.join("; ")
}

/// 只保留 JWT 的三段形状，避免把整段 Cookie 当成令牌。
pub fn looks_like_jwt(token: &str) -> bool {
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(signature)) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    !header.is_empty()
        && !payload.is_empty()
        && !signature.is_empty()
        && token.len() <= 8192
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// 从 JWT 的 payload 段解出 JSON（失败返回 None，不抛错）。
pub fn jwt_claims(token: &str) -> Option<Value> {
    use base64::Engine;
    let payload = token.split('.').nth(1)?;
    let mut padded = payload.to_string();
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    let bytes = base64::engine::general_purpose::URL_SAFE
        .decode(padded.as_bytes())
        .or_else(|_| base64::engine::general_purpose::STANDARD.decode(padded.as_bytes()))
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// 从 JWT 里取邮箱（Pirten 的 sub/email 字段）。
pub fn email_from_token(token: &str) -> Option<String> {
    let claims = jwt_claims(token)?;
    for key in ["email", "sub", "username"] {
        if let Some(value) = claims[key].as_str() {
            let value = value.trim();
            if value.contains('@') && value.len() <= 254 {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// 账号标识：邮箱优先，其次令牌尾号。
pub fn identity_of(email: &str, token: &str) -> String {
    if !email.is_empty() {
        return format!("pirten-{email}");
    }
    let tail: String = token
        .chars()
        .rev()
        .take(8)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if tail.is_empty() {
        "pirten-account".to_string()
    } else {
        format!("pirten-{tail}")
    }
}

#[allow(dead_code)]
pub fn json_object(text: &str, maximum: usize) -> Result<Value> {
    if text.len() > maximum {
        return Err(errors::invalid("凭据文本超过 128 KiB 上限"));
    }
    let value: Value = serde_json::from_str(text.trim())
        .map_err(|_| errors::invalid("凭据不是有效 JSON，请提供单账号对象"))?;
    if !value.is_object() {
        return Err(errors::invalid("凭据 JSON 必须是单账号对象"));
    }
    Ok(value)
}
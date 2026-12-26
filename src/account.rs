//! 账号归一化、公开视图与身份标识。
//!
//! 三种来源统一成同一份 secret：
//!   - 桌面窗口注册/登录（`source.kind = browser`）：宿主回传 Cookie
//!   - 输入 API Key（`source.kind = manual`，`methodIndex = 2`）：用户粘贴的密钥
//!   - 粘贴 Cookie / 令牌 JSON（兼容旧格式）

use agent2api_wasm_sdk::{json, Error, Result, Value};

use crate::{credentials::Credentials, endpoints, errors, util};

pub fn identity(secret: &Value) -> Result<String> {
    let c = Credentials::from_secret(secret)?;
    if c.email.is_empty() && c.token.len() < 16 {
        return Err(errors::invalid("Pirten 账号缺少稳定身份"));
    }
    Ok(util::identity_of(&c.email, &c.token))
}

pub fn view(secret: &Value) -> Result<Value> {
    let c = Credentials::from_secret(secret)?;
    let explicit = util::text(secret, &["name"]);
    let name = if !explicit.is_empty() {
        explicit
    } else if !c.email.is_empty() {
        c.email.clone()
    } else if c.kind == "key" {
        "Pirten API Key".to_string()
    } else {
        "Pirten 账号".to_string()
    };
    let public = errors::sanitize(
        &json!({
            "name": util::safe_text(&name, 64),
            "email": util::safe_text(&c.email, 254),
            "loginName": util::safe_text(&c.email, 254),
            "hasSession": true,
            "canRefresh": false,
            "source": util::safe_text(&c.source, 32),
            "kind": util::safe_text(&c.kind, 16),
            "available": true
        }),
        &c.secrets(),
    );
    Ok(public)
}

pub fn normalize(params: &Value) -> Result<Value> {
    let source = &params["source"];
    let kind = source["kind"].as_str().unwrap_or("");
    let payload = &source["payload"];

    let parsed = match kind {
        "manual" => {
            if let Some(index) = payload.get("methodIndex") {
                if payload
                    .get("provider")
                    .and_then(Value::as_str)
                    .is_some_and(|provider| provider != endpoints::PROVIDER)
                {
                    return Err(errors::invalid("登录材料不属于 Pirten"));
                }
                let fields = payload["inputs"]
                    .as_object()
                    .ok_or_else(|| errors::invalid("Pirten 登录字段必须是对象"))?;
                // methodIndex 0 = API Key，1 = 登录 Cookie；两者都只接受对应字段。
                let index = index.as_u64().unwrap_or(0);
                let (allowed, required): (&[&str], &str) = match index {
                    1 => (&["cookie", "name"], "cookie"),
                    _ => (&["apiKey", "name"], "apiKey"),
                };
                if fields
                    .iter()
                    .any(|(name, value)| !allowed.contains(&name.as_str()) || !value.is_string())
                {
                    return Err(errors::invalid("Pirten 登录包含未允许字段"));
                }
                let raw = fields.get(required).and_then(Value::as_str).unwrap_or("");
                if raw.trim().is_empty() {
                    return Err(errors::invalid(if index == 1 {
                        "Pirten 登录缺少 Cookie"
                    } else {
                        "Pirten 登录缺少 API Key"
                    }));
                }
                Credentials::from_payload(&json!(raw))?
            } else {
                Credentials::from_payload(payload)?
            }
        }
        "browser" | "loopback" | "poll" => Credentials::from_payload(payload)?,
        _ => Credentials::from_payload(payload)?,
    };

    let verified = parsed.verify()?;
    let name = params["name"]
        .as_str()
        .filter(|name| !name.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if !verified.email.is_empty() {
                verified.email.clone()
            } else if verified.kind == "key" {
                "Pirten API Key".to_string()
            } else {
                "Pirten 账号".to_string()
            }
        });

    let secret = json!({
        "accessToken": verified.token,
        "email": verified.email,
        "source": verified.source,
        "kind": verified.kind,
        "name": util::safe_text(&errors::redact(&name, &verified.secrets()), 64)
    });

    Ok(json!({
        "identity": identity(&secret)?,
        "secret": secret,
        "public": view(&secret)?,
        "desktop": false
    }))
}

/// 当前账号 secret（conversation 用）。
pub fn current() -> Result<Value> {
    let account = agent2api_wasm_sdk::account()?;
    Ok(account["secret"].clone())
}

pub fn current_credentials() -> Result<Credentials> {
    Credentials::from_secret(&current()?)
}

pub fn unchanged(secret: &Value) -> Result<()> {
    let current = current()?;
    if current != *secret {
        return Err(errors::changed());
    }
    Ok(())
}

pub fn missing_token() -> Error {
    Error::http(401, "Pirten 缺少登录令牌，请重新注册或输入 API Key")
        .with_code("pirten_auth_expired")
}
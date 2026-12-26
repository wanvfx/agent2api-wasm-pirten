//! 账号凭据：从 Cookie / API Key / 令牌 JSON 归一到统一 secret。
//!
//! Pirten 的 `/v1` 接受 `Authorization: Bearer <token>`，登录态 Cookie 与 API Key 都可作 Bearer。
//! 因此插件统一保存 `accessToken`，并按形态标注 `kind`（`jwt` / `key`）。

use agent2api_wasm_sdk::{http, json, Error, Result, Value};

use crate::{endpoints, errors, util};

pub const MAX_COOKIE_BYTES: usize = 32 * 1024;
/// API Key 形态：`sk-` 前缀或长随机串。
const MAX_KEY_BYTES: usize = 512;

/// 统一后的凭据视图。
pub struct Credentials {
    pub token: String,
    pub email: String,
    pub source: String,
    /// `jwt`（登录态）或 `key`（API Key）。
    pub kind: String,
}

impl Credentials {
    pub fn header(&self) -> String {
        format!("Bearer {}", self.token)
    }

    pub fn secrets(&self) -> Vec<String> {
        vec![self.token.clone()]
    }

    /// 从 secret 还原（account.view / identity / token.ensure 都走这里）。
    pub fn from_secret(secret: &Value) -> Result<Self> {
        let token = util::text(secret, &["accessToken", "token", "authToken"]);
        let cookie = util::text(secret, &["cookie"]);
        let (token, kind) = if !token.is_empty() {
            let kind = classify(&token);
            (token, kind)
        } else if !cookie.is_empty() {
            let value = util::cookie_value(&cookie, endpoints::TOKEN_COOKIE)
                .ok_or_else(|| errors::invalid("Cookie 中缺少 auth_token"))?;
            (value, "jwt".to_string())
        } else {
            return Err(errors::invalid("凭据缺少 accessToken 或 auth_token"));
        };
        if !is_usable(&token) {
            return Err(errors::invalid("凭据格式无效"));
        }
        let email = util::text(secret, &["email"]);
        let email = if email.contains('@') {
            email
        } else if kind == "jwt" {
            util::email_from_token(&token).unwrap_or_default()
        } else {
            String::new()
        };
        let source = util::text(secret, &["source"]);
        Ok(Self { token, email, source, kind })
    }

    /// 从浏览器回调 / 手工导入的原始载荷解析。
    pub fn from_payload(payload: &Value) -> Result<Self> {
        // 1) 纯 Cookie 字符串
        if let Some(text) = payload.as_str() {
            let trimmed = text.trim();
            if trimmed.contains('=') && trimmed.contains(';') {
                let cookie = util::normalize_cookie(trimmed);
                if cookie.is_empty() || cookie.len() > MAX_COOKIE_BYTES {
                    return Err(errors::invalid("Cookie 为空或超过 32 KiB"));
                }
                let token = util::cookie_value(&cookie, endpoints::TOKEN_COOKIE)
                    .ok_or_else(|| errors::invalid("Cookie 中缺少 auth_token"))?;
                return Self::from_token(&token, "manual");
            }
            return Self::from_key(trimmed);
        }
        // 2) { cookie: "..." } / { accessToken: "..." } / { authToken: "..." }
        if payload.is_object() {
            if let Some(cookie) = payload["cookie"].as_str() {
                let cookie = util::normalize_cookie(cookie);
                let token = util::cookie_value(&cookie, endpoints::TOKEN_COOKIE)
                    .ok_or_else(|| errors::invalid("Cookie 中缺少 auth_token"))?;
                return Self::from_token(&token, "manual");
            }
            if let Some(token) = payload["accessToken"]
                .as_str()
                .or_else(|| payload["token"].as_str())
                .or_else(|| payload["authToken"].as_str())
                .or_else(|| payload["apiKey"].as_str())
            {
                return Self::from_token(token, "manual");
            }
            // 3) 站点导出的 JSON 里可能带 cookies 数组
            if let Some(items) = payload["cookies"].as_array() {
                for item in items {
                    if item["name"].as_str() == Some(endpoints::TOKEN_COOKIE) {
                        if let Some(value) = item["value"].as_str() {
                            return Self::from_token(value, "manual");
                        }
                    }
                }
            }
        }
        Err(errors::invalid("无法从凭据中解析 accessToken 或 auth_token"))
    }

    /// 用户直接输入的 API Key / 令牌。
    pub fn from_key(raw: &str) -> Result<Self> {
        let token = raw.trim();
        // 允许 `auth_token=…` 这种整段粘贴。
        let token = if let Some(value) = util::cookie_value(token, endpoints::TOKEN_COOKIE) {
            value
        } else {
            token.to_string()
        };
        if !is_usable(&token) {
            return Err(errors::invalid("API Key 格式无效"));
        }
        let kind = classify(&token);
        let email = if kind == "jwt" {
            util::email_from_token(&token).unwrap_or_default()
        } else {
            String::new()
        };
        Ok(Self { token, email, source: "manual".to_string(), kind })
    }

    fn from_token(token: &str, source: &str) -> Result<Self> {
        let token = token.trim();
        if !is_usable(token) {
            return Err(errors::invalid("凭据格式无效"));
        }
        let kind = classify(token);
        let email = if kind == "jwt" {
            util::email_from_token(token).unwrap_or_default()
        } else {
            String::new()
        };
        Ok(Self { token: token.to_string(), email, source: source.to_string(), kind })
    }

    /// 用 /api/v1/auth/me 验证登录态并补齐邮箱。
    ///
    /// API Key 同样能通过该端点验证；若上游只对登录态开放，则回退为「格式可用」而不阻断添加。
    pub fn verify(self) -> Result<Self> {
        let response = http::open_timeout(
            "GET",
            &format!("{}{}", endpoints::BASE, endpoints::ME_PATH),
            json!({
                "Authorization": self.header(),
                "Accept": "application/json",
                "User-Agent": endpoints::USER_AGENT
            }),
            None,
            20_000,
        )?;
        let status = response.status;
        let bytes = response.bytes(endpoints::MAX_RESPONSE_BYTES)?;
        if status == 401 || status == 403 {
            // API Key 可能不被 /auth/me 接受；登录态则明确失效。
            if self.kind == "jwt" {
                return Err(errors::expired());
            }
            return Ok(self);
        }
        if !(200..300).contains(&status) {
            if self.kind == "key" {
                return Ok(self);
            }
            return Err(Error::http(status, format!("Pirten 账号校验返回 HTTP {status}"))
                .with_code("pirten_account_verify_failed"));
        }
        let body: Value = serde_json::from_slice(&bytes)
            .map_err(|_| Error::http(502, "Pirten 账号校验返回非 JSON").with_code("pirten_verify_bad_json"))?;
        let data = &body["data"];
        let email = data["email"].as_str().unwrap_or("").trim();
        let email = if email.contains('@') {
            email.to_string()
        } else {
            self.email
        };
        Ok(Self { token: self.token, email, source: self.source, kind: self.kind })
    }
}

/// 令牌形态：JWT → `jwt`，否则 → `key`。
fn classify(token: &str) -> String {
    if util::looks_like_jwt(token) {
        "jwt".to_string()
    } else {
        "key".to_string()
    }
}

/// 令牌是否可用：JWT 走严格三段校验，API Key 走长度与字符集。
fn is_usable(token: &str) -> bool {
    if token.is_empty() || token.len() > MAX_KEY_BYTES {
        return false;
    }
    if token.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return false;
    }
    if util::looks_like_jwt(token) {
        return true;
    }
    // API Key：至少 16 位，允许字母数字与常见分隔符
    token.len() >= 16
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~'))
}
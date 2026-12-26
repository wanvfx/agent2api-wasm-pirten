//! 打开系统浏览器完成注册/登录，用户在面板粘贴登录态回来。
//!
//! 为什么不自动捕获：第三方 WASM 插件的托管登录只支持 `browserMode: "external"`
//! （系统浏览器），宿主没有给 WASM 插件内嵌窗口 + Cookie 捕获能力；Pirten 注册后
//! 跳 /dashboard 且不回调本机，所以用 `manualCallback` + `callbackInput: "code"`，
//! 由用户把浏览器里的 Cookie 头贴回来。

use agent2api_wasm_sdk::{self as sdk, json, Error, Result, Value};

use crate::{account, endpoints, errors};

const FLOW_PREFIX: &str = "pirten_web_";
const FLOW_TTL_MS: i64 = 300_000;

/// 生成登录流程号并存入会话状态。
fn open_flow(index: u64) -> Result<String> {
    let raw = sdk::host("random.bytes", json!({ "length": 24 }))
        .map_err(errors::host)?
        .as_str()
        .unwrap_or("")
        .to_string();
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw.as_bytes())
        .map_err(|_| Error::http(503, "宿主随机数格式无效").with_code("pirten_random_invalid"))?;
    if bytes.len() != 24 {
        return Err(Error::http(503, "宿主随机数长度无效").with_code("pirten_random_invalid"));
    }
    let flow = format!(
        "{FLOW_PREFIX}{}",
        bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>()
    );
    sdk::session_put(
        &flow,
        json!({ "provider": endpoints::PROVIDER, "state": "waiting", "methodIndex": index }),
        FLOW_TTL_MS,
    )?;
    Ok(flow)
}

fn entry_for(index: u64) -> &'static str {
    match index {
        1 => endpoints::LOGIN_URL,
        _ => endpoints::REGISTER_URL,
    }
}

fn instructions_for(index: u64, locale: &str) -> String {
    let zh = !matches!(locale, "en" | "ja" | "zh-Hant");
    match (index, zh) {
        (1, true) => "浏览器已打开 Pirten 登录页。用邮箱和密码登录后，从开发者工具复制 Cookie 头（需包含 auth_token），粘贴到面板的「登录态」输入框并提交。".to_string(),
        (1, false) => "The browser opened the Pirten sign-in page. Sign in with your email and password, copy the Cookie header (it must contain auth_token) from developer tools, and paste it into the login-state box.".to_string(),
        (_, true) => "浏览器已打开 Pirten 注册页。注册完成后，从开发者工具复制 Cookie 头（需包含 auth_token），粘贴到面板的「登录态」输入框并提交。".to_string(),
        (_, false) => "The browser opened the Pirten registration page. After registering, copy the Cookie header (it must contain auth_token) from developer tools and paste it into the login-state box.".to_string(),
    }
}

pub fn start(params: &Value) -> Result<Value> {
    let payload = &params["payload"];
    let index = payload["methodIndex"].as_u64().unwrap_or(0);
    if index > 1 {
        return Err(errors::invalid("Pirten 的网页登录只支持注册或登录"));
    }
    // 只接受系统浏览器：内嵌窗口需要宿主能力，WASM 插件没有。
    if payload["mode"] == "embedded" {
        return Err(Error::http(
            400,
            "Pirten 网页登录使用系统浏览器；如需自动捕获登录态，请在本机桌面版 Agent2API 中使用",
        )
        .with_code("pirten_external_required"));
    }
    // 不接受自动填充：页面里的邮箱/密码由用户在浏览器里填写。
    if payload
        .get("inputs")
        .is_some_and(|value| value.as_object().is_none_or(|fields| !fields.is_empty()))
    {
        return Err(errors::invalid("Pirten 网页登录不接受自动填充字段"));
    }

    let flow = open_flow(index)?;
    let locale = payload["locale"].as_str().unwrap_or("zh-CN");
    Ok(json!({
        "flow": flow,
        "url": entry_for(index),
        "poll_interval_ms": 0,
        "instructions": instructions_for(index, locale),
        "external_browser": true,
        "allowed_hosts": ["free.pirten.com"]
    }))
}

pub fn callback(params: &Value) -> Result<Value> {
    let flow = params["flow"]
        .as_str()
        .filter(|flow| flow.starts_with(FLOW_PREFIX) && flow.len() <= 128)
        .ok_or_else(|| errors::invalid("Pirten 登录流程无效"))?;
    let pending = sdk::session_get(flow)?;
    if pending["provider"] != endpoints::PROVIDER || pending["state"] != "waiting" {
        return Err(Error::http(409, "Pirten 登录流程已取消、过期或不属于本次登录").with_code("pirten_flow_invalid"));
    }
    // 一次性消费：先清状态，避免重复提交。
    sdk::session_remove(flow)?;

    let code = params["code"]
        .as_str()
        .map(str::trim)
        .filter(|code| !code.is_empty())
        .ok_or_else(|| errors::invalid("请粘贴登录后的 Cookie 头"))?;
    if code.len() > 32 * 1024 {
        return Err(errors::invalid("登录态超过 32 KiB 上限"));
    }
    if code.chars().any(|ch| ch.is_control() && ch != '\n' && ch != '\r' && ch != '\t') {
        return Err(errors::invalid("登录态包含不可见控制字符"));
    }

    // 复用 account::normalize 的 manual 分支：把 Cookie 当成手动凭据。
    let mut source = json!({
        "kind": "manual",
        "payload": { "cookie": code }
    });
    if let Some(name) = params["name"].as_str().filter(|name| !name.trim().is_empty()) {
        source["name"] = json!(name);
    }
    account::normalize(&json!({ "source": source, "name": source["name"].clone() }))
}

pub fn poll(params: &Value) -> Result<Value> {
    let flow = params["flow"]
        .as_str()
        .filter(|flow| flow.starts_with(FLOW_PREFIX) && flow.len() <= 128)
        .ok_or_else(|| errors::invalid("Pirten 登录流程无效"))?;
    let pending = sdk::session_get(flow)?;
    if pending["provider"] != endpoints::PROVIDER || pending["state"] != "waiting" {
        return Ok(json!({ "state": "failed", "message": "Pirten 登录已取消或过期，请重新发起" }));
    }
    Ok(json!({ "state": "pending" }))
}

pub fn cancel(params: &Value) -> Result<Value> {
    if let Some(flow) = params["flow"].as_str().filter(|flow| flow.starts_with(FLOW_PREFIX)) {
        sdk::session_remove(flow)?;
    }
    Ok(Value::Null)
}

/// 注册/登录完成后的仪表盘地址（UI 可在账号添加后打开，供用户签署授权协议）。
pub fn dashboard() -> Value {
    json!({ "url": endpoints::DASHBOARD, "title": "Pirten 仪表盘", "afterLogin": true })
}
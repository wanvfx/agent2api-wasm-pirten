//! Pirten provider 插件入口。
//!
//! 能力：邮箱注册（桌面内嵌窗口）→ 账号自动添加 → 模型目录 → 对话转发。
//! 无 WASI：时间、随机数、网络、状态全部经宿主能力取得。

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod account;
mod balance;
mod catalog;
mod conversation;
mod credentials;
mod endpoints;
mod errors;
mod login_methods;
mod util;
mod web_login;

use agent2api_wasm_sdk::{self as sdk, json, Error, Result, Value};

sdk::export_provider!(handle);

fn metadata() -> Value {
    use sdk::error_rules::{attach, class};
    let meta = json!({
        "id": endpoints::PROVIDER,
        "label": endpoints::LABEL,
        "order": 35,
        "capabilities": {
            "chat": true,
            "stateful": false,
            "refresh": false,
            "model_refresh": false,
            "usage": true,
            "checkin": false,
            "claims": false,
            "web_login": true,
            "sse_model_rewrite": false,
            "sse_strip_newline_chunks": false,
            "anonymous_default_session": false,
            "env_credentials": false,
            "system_proxy_when_unset": false,
            "refresh_uses_account": true,
            "supports_default_model": true
        },
        "login_methods": [
            { "kind": "browser", "button": "Pirten 邮箱注册",
              "hint": "输入 QQ 邮箱，在桌面窗口完成安全校验与邮箱验证码" },
            { "kind": "browser", "button": "Pirten 邮箱密码登录",
              "hint": "在桌面窗口登录，登录态自动取得" },
            { "kind": "token", "label": "输入 API Key",
              "placeholder": "sk-… 或 auth_token=…",
              "extra_fields": [] }
        ],
        "account_features": {
            "usage": true,
            "credit_detail": false,
            "credit_expiry": false,
            "identifier": ["email"],
            "expiry": [],
            "long_lived": true,
            "claim": false
        },
        "default_models": catalog::rows(),
    });
    attach(
        meta,
        vec![
            class("auth", &[401], &["pirten_auth_expired"]),
            class("bad_request", &[400], &["pirten_invalid"]),
            class("rate_limit", &[429, 503], &["pirten_rate_limited"]),
            class("balance", &[402], &["pirten_quota_exhausted"]),
        ],
        // 覆盖两条默认规则：
        //   rate_limit  += 503  —— Pirten 算力紧张时返回 503 + retry-after，
        //                          属于容量型限流，不是连接故障；
        //   transient   -= 503  —— 否则 503 会被默认的 transient 规则先匹配，
        //                          提示成「连接或服务异常」。
        vec![
            sdk::error_rules::rule(
                "rate_limit",
                "请求限流",
                "上游触发限流时优先按上游恢复时间冷却；未提供时间时短冷却并逐次拉长等待，立即切换到可用账号。Pirten 在算力水位紧张时返回 503 + retry-after，同样按此处理。",
                "rate_limit",
                &[429, 503],
                "",
                "switch_account",
                "upstream",
                60,
                true,
                1800,
                "auto",
            ),
            sdk::error_rules::rule(
                "transient",
                "连接或服务异常",
                "上游网络抖动或临时服务异常时先按重发策略重试，失败后进入保护 retreat 并切换账号。",
                "transient",
                &[408, 425, 500, 502, 504, 520, 521, 522, 524, 529],
                "",
                "retry_then_switch",
                "protection",
                60,
                true,
                600,
                "model",
            ),
        ],
    )
}

fn admin(params: &Value) -> Result<Value> {
    match params["action"].as_str() {
        Some("auth.methods") => Ok(login_methods::methods(
            params["payload"]["locale"].as_str().unwrap_or("zh-CN"),
        )),
        Some("login.note") => Ok(login_methods::note(
            params["payload"]["locale"].as_str().unwrap_or("zh-CN"),
        )),
        // 注册完成后由 UI 打开仪表盘，用户在此签署授权协议。
        Some("dashboard") => Ok(web_login::dashboard()),
        Some("network.user-agent") => Ok(json!({ "accountWide": true })),
        _ => Err(Error::unsupported()),
    }
}

fn handle(method: &str, params: Value) -> Result<Value> {
    if params
        .get("provider")
        .is_some_and(|provider| provider != endpoints::PROVIDER)
    {
        return Err(errors::invalid("登录材料不属于 Pirten"));
    }
    match method {
        "init" => Ok(json!([metadata()])),
        "provider.info" => Ok(metadata()),
        "ping" => Ok(json!(true)),
        "shutdown" => Ok(Value::Null),

        "account.normalize" => account::normalize(&params),
        "account.view" => account::view(&params["secret"]),
        "account.identity" => Ok(json!(account::identity(&params["secret"])?)),

        "token.ensure" => {
            let credentials = account::current_credentials()?;
            Ok(json!(credentials.token))
        }
        "token.refresh" => Err(errors::expired()),
        // Cookie 无可靠可读有效期，false 仅表示不能确认临期。
        "token.expiring" => Ok(json!(false)),

        "usage.query" => balance::query(),
        "models.list" => catalog::list(),
        "models.refresh" => catalog::refresh(),

        "conversation" => {
            conversation::forward(params)?;
            Ok(Value::Null)
        }

        "login.start" => web_login::start(&params),
        "login.callback" => web_login::callback(&params),
        "login.poll" => web_login::poll(&params),
        "login.cancel" => web_login::cancel(&params),

        "admin.action" => admin(&params),

        "classify" => Ok(errors::classify(
            params["status"]
                .as_u64()
                .and_then(|status| u16::try_from(status).ok())
                .unwrap_or(502),
            &params["body"],
        )),
        "is_error_response" => Ok(json!(errors::is_error_response(
            params["status"].as_u64().unwrap_or(200),
            &params["body"]
        ))),
        "error.policy" => Ok(errors::policy(&params["body"])),
        "retry.decision" => Ok(json!({ "action": "default" })),
        "retry_advice" => Ok(Value::Null),
        "cooldown_models" => Ok(json!({ "models": [] })),
        "refusal_markers" => Ok(json!({ "finishes": [], "markers": [] })),
        "images.capabilities" => Ok(json!({ "generation": false, "editing": false })),
        _ => Err(Error::unsupported()),
    }
}
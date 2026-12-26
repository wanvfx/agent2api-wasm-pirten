//! 余额查询：`/api/v1/auth/me` 返回的 `data.balance`。
//! 余额是账号级货币余额（美元），不是单次调用额度。

use agent2api_wasm_sdk::{http, json, Error, Result, Value};

use crate::{account, endpoints, errors};

pub fn query() -> Result<Value> {
    let credentials = account::current_credentials()?;
    if credentials.token.is_empty() {
        return Err(account::missing_token());
    }
    let response = http::open_timeout(
        "GET",
        &format!("{}{}", endpoints::BASE, endpoints::ME_PATH),
        json!({
            "Authorization": credentials.header(),
            "Accept": "application/json",
            "User-Agent": endpoints::USER_AGENT
        }),
        None,
        20_000,
    )?;
    let status = response.status;
    let bytes = response.bytes(endpoints::MAX_RESPONSE_BYTES)?;
    // API Key 不被 /auth/me 接受（该端点只认登录态 JWT）。
    // 此时余额属于账号维度、API Key 无法读取，降级为「未知」而不是让账号添加失败。
    if (status == 401 || status == 403) && credentials.kind == "key" {
        return Ok(json!({
            "available": null,
            "unit": "USD",
            "wallets": [],
            "subscription": null,
            "raw": null,
            "message": "API Key 不暴露账号余额；如需查看余额请改用打开注册页方式添加账号",
            "quotaSources": []
        }));
    }
    if status == 401 || status == 403 {
        return Err(errors::expired());
    }
    if !(200..300).contains(&status) {
        return Err(Error::http(status, format!("Pirten 余额查询返回 HTTP {status}"))
            .with_code("pirten_balance_failed"));
    }
    let body: Value = serde_json::from_slice(&bytes)
        .map_err(|_| Error::http(502, "Pirten 余额响应不是 JSON").with_code("pirten_balance_bad_json"))?;
    let data = &body["data"];
    let balance = data["balance"].as_f64().or_else(|| {
        data["balance"].as_str().and_then(|text| text.trim().parse::<f64>().ok())
    });
    let frozen = data["frozen_balance"].as_f64().unwrap_or(0.0);
    let concurrency = data["concurrency"].as_u64();

    let mut report = json!({
        "available": balance,
        "unit": "USD",
        "wallets": [{ "type": "balance", "displayName": "余额", "balance": balance }],
        "subscription": null,
        "raw": {
            "balance": balance,
            "frozenBalance": frozen,
            "concurrency": concurrency
        }
    });
    if balance.is_none() {
        report["message"] = json!("Pirten 未返回有效余额，未知不显示为 0");
    }
    report["quotaSources"] = json!([{
        "provider": endpoints::PROVIDER,
        "id": "account",
        "label": "账号余额",
        "unit": "USD",
        "remaining": balance,
        "total": null,
        "used": null
    }]);
    Ok(errors::sanitize(&report, &credentials.secrets()))
}
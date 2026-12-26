//! 登录方式清单（两种）：
//!   0 — 打开注册页（系统浏览器），注册后在面板粘贴登录态
//!   1 — 直接输入 API Key
//!
//! 为什么 oauth 用 external + code 回调：
//! 第三方 WASM 插件的托管登录只支持 `browserMode: "external"`（系统浏览器），
//! 宿主没有给 WASM 插件内嵌窗口 + Cookie 捕获能力。Pirten 注册后跳 /dashboard
//! 且不回调本机，所以用 `manualCallback: true` + `callbackInput: "code"`，
//! 让用户在浏览器完成注册后，把 Cookie 头粘回面板。
//!
//! `type: "api"` 的字段名不能叫 credential/credentialJson，否则 SDK 的 prepare_methods
//! 会把它改名成「导入凭据文件」并加上传控件。

use agent2api_wasm_sdk::{json, Value};

pub fn methods(locale: &str) -> Value {
    let (register_label, register_hint, key_label, key_hint, key_placeholder, code_label, code_placeholder, note) = match locale {
        "en" => (
            "Open registration page",
            "Opens the Pirten registration page in your system browser. After registering, copy the Cookie header (it must contain auth_token) and paste it into the box below to add the account.",
            "Use an API key",
            "Paste an API key issued by Pirten. It is stored only for this account and sent as the bearer token.",
            "sk-…",
            "Login state",
            "auth_token=…; other=…",
            "Registration opens in your browser; paste the resulting Cookie back here to finish adding the account.",
        ),
        "ja" => (
            "登録ページを開く",
            "Pirten の登録ページをシステムブラウザで開きます。登録後、Cookie ヘッダー（auth_token を含む）をコピーして下の欄に貼り付けるとアカウントが追加されます。",
            "API キーを使う",
            "Pirten が発行した API キーを貼り付けてください。このアカウント専用に保存され、Bearer トークンとして送信されます。",
            "sk-…",
            "ログイン状態",
            "auth_token=…; その他=…",
            "登録はブラウザで開きます。得られた Cookie をここに貼り付けてアカウントを追加してください。",
        ),
        "zh-Hant" => (
            "開啟註冊頁",
            "在系統瀏覽器開啟 Pirten 註冊頁。註冊後複製 Cookie 標頭（需包含 auth_token）並貼到下方，即可新增帳號。",
            "使用 API Key",
            "貼上 Pirten 簽发的 API Key。僅保存於本帳號，並作為 Bearer 權杖传送。",
            "sk-…",
            "登入狀態",
            "auth_token=…; 其他=…",
            "註冊在瀏覽器開啟；把所得 Cookie 貼回此處即可完成新增帳號。",
        ),
        _ => (
            "打开注册页",
            "在系统浏览器打开 Pirten 注册页。注册后复制 Cookie 头（需包含 auth_token）贴到下方，即可添加账号。",
            "输入 API Key",
            "粘贴 Pirten 签发的 API Key。仅保存在本账号，并作为 Bearer 令牌发送。",
            "sk-…",
            "登录态",
            "auth_token=…; 其他=…",
            "注册在浏览器打开；把所得 Cookie 贴回此处即可完成添加账号。",
        ),
    };

    json!({ "methods": [
        {
            "methodIndex": 0,
            "type": "oauth",
            "label": register_label,
            "instructions": register_hint,
            "prompts": [
                { "key": "code", "type": "text", "label": code_label, "secret": true, "optional": true,
                  "placeholder": code_placeholder, "multiline": true }
            ],
            "localOnly": false,
            "manualCallback": true,
            "callbackInput": "code",
            "browserMode": "external",
            "embeddedOnly": false,
            "desktopOnly": false,
            "validatesCallback": true
        },
        {
            "methodIndex": 1,
            "type": "api",
            "label": key_label,
            "instructions": key_hint,
            "prompts": [
                { "key": "apiKey", "type": "text", "label": "API Key", "secret": true,
                  "placeholder": key_placeholder, "multiline": true }
            ]
        }
    ], "note": note })
}

/// 供 admin.action 使用的说明文案。
pub fn note(locale: &str) -> Value {
    let text = match locale {
        "en" => "Registration opens in your browser; paste the resulting Cookie back here to finish adding the account.",
        "ja" => "登録はブラウザで開きます。得られた Cookie をここに貼り付けてアカウントを追加してください。",
        "zh-Hant" => "註冊在瀏覽器開啟；把所得 Cookie 貼回此處即可完成新增帳號。",
        _ => "注册在浏览器打开；把所得 Cookie 贴回此处即可完成添加账号。",
    };
    json!({ "note": text })
}

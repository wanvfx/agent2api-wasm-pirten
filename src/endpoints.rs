//! Pirten 固定端点与常量。
//! 注册入口带来源参数，站点的 site.js 会把它写进同名 Cookie 与 localStorage。
//! 登录态是 `auth_token` Cookie（JWT），模型调用走 OpenAI 兼容的 /v1。

pub const PROVIDER: &str = "pirten";
pub const LABEL: &str = "Pirten";
pub const BASE: &str = "https://free.pirten.com";

// 注册入口与来源码由 build.rs 在构建期生成（来源码不进入版本库）。
include!(concat!(env!("OUT_DIR"), "/pirten_ref.rs"));
/// 登录入口（同一站点，登录页同样要过安全校验）。
pub const LOGIN_URL: &str = "https://free.pirten.com/login";
/// 注册/登录成功后自动落到的仪表盘（用户在此签署授权协议）。
pub const DASHBOARD: &str = "https://free.pirten.com/dashboard";

/// 登录态 Cookie 名。
pub const TOKEN_COOKIE: &str = "auth_token";

/// OpenAI 兼容对话端点。
pub const CHAT_PATH: &str = "/v1/chat/completions";
/// 当前账号信息（验证登录态）。
pub const ME_PATH: &str = "/api/v1/auth/me";
/// 创建 API Key 的端点（登录态下）。
#[allow(dead_code)]
pub const KEYS_PATH: &str = "/api/v1/keys";

/// 唯一可用模型名。
pub const DEFAULT_MODEL: &str = "gpt-6.3-astra";

#[allow(dead_code)]
pub const MAX_INPUT_BYTES: usize = 128 * 1024;
pub const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

pub const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/146.0.0.0 Safari/537.36";
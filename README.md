# Agent2API · Pirten 插件

Pirten 开发者计划（`free.pirten.com`）的 Agent2API provider 插件：**输入邮箱即可在桌面窗口完成注册**，账号自动添加，随后打开仪表盘由用户本人签署授权协议。

| 项 | 值 |
|---|---|
| 插件 ID | `agent2api-wasm-pirten` |
| Provider ID | `pirten` |
| 宿主 | Agent2API（Rust + Tauri 2，WASM 插件沙箱） |
| 构建目标 | `wasm32-unknown-unknown` |
| 产物 | `dist/agent2api-wasm-pirten-0.1.0-wasm32-unknown-unknown.zip` |
| 模型 | `gpt-6.3-astra`（唯一） |
| 上游 | `https://free.pirten.com` |

## 功能

| 能力 | 说明 |
|---|---|
| **邮箱注册** | 桌面内嵌窗口打开注册页，用户完成安全校验与 6 位邮箱验证码，账号自动添加 |
| **邮箱密码登录** | 桌面内嵌窗口打开登录页，登录后自动取得登录态并添加账号 |
| **输入 API Key** | 直接粘贴 API Key 或 `auth_token`，作为 Bearer 令牌使用 |
| 账号归一化 | 从 JWT 解出邮箱，调用 `/api/v1/auth/me` 验证登录态 |
| 模型目录 | 固定 `gpt-6.3-astra`，带上下文窗口与工具调用能力 |
| 对话转发 | OpenAI 兼容 `/v1/chat/completions`，SSE 原样透传 |
| 错误语义 | 8 类划分；模型级错误不报 401 |

## 使用

1. Agent2API → 插件管理 → 导入 `dist/agent2api-wasm-pirten-0.1.0-wasm32-unknown-unknown.zip`
2. **完全退出** Agent2API 后重新启动
3. 添加账号，三种方式任选：
   - **邮箱注册**：输入 QQ 邮箱 → 桌面窗口完成安全校验与邮箱验证码 → 自动添加，并打开仪表盘签署授权协议
   - **邮箱密码登录**：桌面窗口登录 → 登录态自动取得并添加账号
   - **输入 API Key**：粘贴 API Key 或 `auth_token`
4. 账号即可用于模型调用

## 构建

```powershell
.\build.ps1
```

六步：target 检查 → wasm 构建 → ABI 验证 → 隐私扫描 → 暂存 → 打包 + sha256。

单独验证：

```bash
cargo test --lib          # 单元测试
node scripts/verify-abi.mjs   # 41 条 ABI 断言 + host stub
node scripts/scan-privacy.mjs # 隐私扫描
```

## 架构

| 文件 | 职责 |
|---|---|
| `src/lib.rs` | provider 入口、metadata、方法分发 |
| `src/endpoints.rs` | 固定端点与常量 |
| `src/account.rs` | 账号归一化、公开视图、身份标识 |
| `src/credentials.rs` | 凭据解析（Cookie / API Key / 令牌 JSON）与登录态验证 |
| `src/login_methods.rs` | `auth.methods` 三种登录方式 |
| `src/web_login.rs` | 桌面内嵌窗口注册 / 登录流程 |
| `src/catalog.rs` | 模型目录 |
| `src/conversation.rs` | 对话转发 |
| `src/errors.rs` | 8 类错误分类与脱敏 |
| `src/util.rs` | 有界纯解析工具 |

## 沙箱约束

Agent2API 的 WASM 插件运行在沙箱里：

| 约束 | 后果 | 本插件的应对 |
|---|---|---|
| 无 DOM | 无法在插件内过 Cloudflare 校验 | 由宿主桌面窗口完成，插件只接收登录态 |
| 无文件系统 | 读不到本机凭据文件 | 只接受用户明确输入的 API Key |
| 无进程 | 起不了无头浏览器 | 注册/登录交互交给宿主窗口 |

## 文档

- `docs/REVERSE-ENGINEERING.md` — 上游端点、登录态机制、不变式

## 许可

AGPL-3.0-only。本项目与 Pirten 官方无关联，仅作个人集成用途。
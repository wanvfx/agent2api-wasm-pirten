// Agent2API WASM ABI 验证：用 host stub 实例化 wasm，跑通关键分支。
// 用法：node scripts/verify-abi.mjs
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const WASM = join(ROOT, 'target', 'wasm32-unknown-unknown', 'release', 'agent2api_wasm_pirten.wasm');

let passed = 0;
let failed = 0;
const failures = [];

function check(name, condition, detail = '') {
  if (condition) {
    passed += 1;
  } else {
    failed += 1;
    failures.push(`${name}${detail ? ` — ${detail}` : ''}`);
  }
}

function eq(name, actual, expected) {
  check(name, JSON.stringify(actual) === JSON.stringify(expected), `got ${JSON.stringify(actual)} want ${JSON.stringify(expected)}`);
}

// ---- host stub ----------------------------------------------------------

const store = { account: null, state: new Map(), sessions: new Map() };

function makeHost() {
  const calls = [];
  const methods = {
    'clock.now': () => 1_780_000_000_000,
    'clock.sleep': () => null,
    'random.bytes': ({ length }) => Buffer.alloc(length, 7).toString('base64'),
    'account.get': () => store.account ?? { secret: { accessToken: 'a.b.c', email: 'tester@example.com', source: 'manual', kind: 'jwt' } },
    'state.get': ({ scope, key }) => {
      const hit = store.state.get(`${scope}:${key}`);
      return { revision: hit ? hit.revision : 0, schema: 1, value: hit ? hit.value : null, compatible: true };
    },
    'state.compare_exchange': ({ scope, key, revision, value }) => {
      const id = `${scope}:${key}`;
      const hit = store.state.get(id);
      if (hit && hit.revision !== revision) return { updated: false };
      store.state.set(id, { revision: revision + 1, value });
      return { updated: true };
    },
    'session.get': ({ id }) => store.sessions.get(id) ?? { error: { message: 'missing session' } },
    'session.put': ({ id, value }) => { store.sessions.set(id, value); return null; },
    'session.remove': ({ id }) => { store.sessions.delete(id); return null; },
    'lock.acquire': () => 'lock-1',
    'lock.release': () => null,
    'http.open': ({ method, url }) => {
      // 每个请求一个唯一 id，避免 read 状态串味。
      const id = `h${(host.__seq = (host.__seq ?? 0) + 1)}`;
      calls.push({ method, url, id });
      if (url.endsWith('/api/v1/auth/me')) {
        return { status: 200, headers: {}, headers_raw: [], id };
      }
      if (url.includes('/v1/chat/completions')) {
        return { status: 200, headers: {}, headers_raw: [], id };
      }
      return { status: 404, headers: {}, headers_raw: [], id };
    },
    'http.read': ({ id }) => {
      // 每个响应第一次返回数据，之后返回 done，避免插件侧死循环。
      const key = `read:${id}`;
      if (store.sessions.has(key)) return { done: true };
      store.sessions.set(key, true);
      const url = calls.find((call) => call.id === id)?.url ?? '';
      if (url.endsWith('/api/v1/auth/me')) {
        return { done: false, data: Buffer.from(JSON.stringify({ code: 0, data: { email: 'tester@example.com' } })).toString('base64') };
      }
      if (url.includes('/v1/chat/completions')) {
        return { done: false, data: Buffer.from('data: {"choices":[{"delta":{"content":"hi"}}]}\n\n').toString('base64') };
      }
      return { done: true };
    },
    'http.close': () => null,
    'stream.head': () => null,
    'stream.chunk': () => null,
  };
  return { calls, methods };
}

function makeInstance(host) {
  // wasm 自己导出 memory；宿主侧必须读写同一个 buffer。
  let wasmMemory = null;
  let lastOut = new Uint8Array(0);

  const imports = {
    agent2api: {
      // 宿主导入协议：call 返回响应长度（i32），read 把响应写入插件指针。
      call(ptr, len) {
        const mem = wasmMemory ?? { buffer: new ArrayBuffer(0) };
        const bytes = new Uint8Array(mem.buffer, ptr, len);
        const request = JSON.parse(new TextDecoder().decode(bytes));
        const handler = host.methods[request.method];
        let result;
        if (!handler) {
          result = { error: { message: `unhandled host method ${request.method}` } };
        } else {
          try {
            result = { result: handler(request.params ?? {}) };
          } catch (error) {
            result = { error: { message: String(error.message ?? error) } };
          }
        }
        lastOut = new TextEncoder().encode(JSON.stringify(result));
        return lastOut.length;
      },
      read(ptr, capacity) {
        const mem = wasmMemory ?? { buffer: new ArrayBuffer(0) };
        const take = Math.min(capacity, lastOut.length);
        new Uint8Array(mem.buffer, ptr, take).set(lastOut.subarray(0, take));
        return take;
      },
    },
  };
  return WebAssembly.instantiate(readFileSync(WASM), imports).then((result) => {
    wasmMemory = result.instance.exports.memory;
    return result;
  });
}

function callHost(instance, host, method, params) {
  const exports = instance.exports;
  const payload = new TextEncoder().encode(JSON.stringify({ method, params }));
  const ptr = exports.a2a_alloc(payload.length);
  new Uint8Array(exports.memory.buffer, ptr, payload.length).set(payload);
  const packed = exports.a2a_call(ptr, payload.length);
  const value = typeof packed === 'bigint' ? packed : BigInt(packed);
  const pointer = Number(value & 0xffffffffn);
  const length = Number((value >> 32n) & 0xffffffffn);
  const out = new Uint8Array(exports.memory.buffer, pointer, length);
  return JSON.parse(new TextDecoder().decode(out));
}

// 0. 包清单：provider 默认启用（否则安装后 provider 是关闭的）
const pack = JSON.parse(readFileSync(join(ROOT, 'pack.json'), 'utf8').replace(/^\uFEFF/, ''));
eq('pack.json provider 数', pack.providers.length, 1);
eq('pack.json default_enabled', pack.providers[0].default_enabled, true);
eq('pack.json entry 键', Object.keys(pack.entry)[0], 'wasm32-unknown-unknown');
eq('pack.json entry 文件名', pack.entry['wasm32-unknown-unknown'], 'pirten.wasm');
// ---- 测试 ---------------------------------------------------------------

const host = makeHost();
const { instance } = await makeInstance(host);

// 1. ABI 版本与消息上限
check('a2a_abi_version = 1', instance.exports.a2a_abi_version() === 1);
check('a2a_message_limit > 0', instance.exports.a2a_message_limit() > 0);

// 2. init 返回 provider 元数据
const init = callHost(instance, host, 'init', {});
check('init 返回数组', Array.isArray(init.result), JSON.stringify(init).slice(0, 200));
const meta = init.result?.[0] ?? {};
eq('provider id', meta.id, 'pirten');
eq('provider label', meta.label, 'Pirten');
check('capabilities.chat', meta.capabilities?.chat === true);
check('capabilities.web_login', meta.capabilities?.web_login === true);
check('default_models 含 gpt-6.3-astra', meta.default_models?.some((m) => m.id === 'gpt-6.3-astra'));

// 2b. metadata 声明了 503 限流规则
const rateRule = meta.error_rules?.find((rule) => rule.statuses?.includes(503));
check('metadata 有 503 规则', !!rateRule, JSON.stringify(meta.error_rules ?? null).slice(0, 200));
eq('503 规则 kind', rateRule?.kind, 'rate_limit');
eq('503 规则 action', rateRule?.action, 'switch_account');
eq('503 规则 cooldown', rateRule?.cooldown, 'upstream');
// 3. provider.info 与 ping
eq('provider.info id', callHost(instance, host, 'provider.info', {}).result.id, 'pirten');
eq('ping', callHost(instance, host, 'ping', {}).result, true);

// 4. 登录方式（打开注册页 / 输入 API Key）
const methods = callHost(instance, host, 'admin.action', { action: 'auth.methods', payload: { locale: 'zh-CN' } }).result;
check('auth.methods 有 2 种方式', methods.methods?.length === 2, JSON.stringify(methods).slice(0, 200));
eq('method 0 是 oauth', methods.methods[0].type, 'oauth');
eq('method 0 browserMode', methods.methods[0].browserMode, 'external');
eq('method 0 manualCallback', methods.methods[0].manualCallback, true);
eq('method 0 callbackInput', methods.methods[0].callbackInput, 'code');
eq('method 0 字段名是 code', methods.methods[0].prompts[0].key, 'code');
check('method 0 code 是 optional', methods.methods[0].prompts[0].optional === true);
eq('method 1 是 api', methods.methods[1].type, 'api');
eq('method 1 字段名是 apiKey', methods.methods[1].prompts[0].key, 'apiKey');

// 4b. login.start 返回系统浏览器入口
const started = callHost(instance, host, 'login.start', {
  payload: { methodIndex: 0, locale: 'zh-CN' },
}).result;
check('login.start 有 flow', typeof started?.flow === 'string' && started.flow.startsWith('pirten_web_'), JSON.stringify(started).slice(0, 200));
check('login.start 打开注册页', String(started?.url).includes('free.pirten.com/register'), String(started?.url));
check('login.start 用系统浏览器', started?.external_browser === true);
check('login.start 声明白名单', Array.isArray(started?.allowed_hosts) && started.allowed_hosts.includes('free.pirten.com'));

// 4c. usage.query 返回余额
const usage = callHost(instance, host, 'usage.query', {}).result;
check('usage.query 有 available 字段', usage && 'available' in usage, JSON.stringify(usage ?? null).slice(0, 200));
check('usage.query 有 wallets', Array.isArray(usage?.wallets) && usage.wallets.length > 0);
check('usage.query 有 quotaSources', Array.isArray(usage?.quotaSources) && usage.quotaSources.length > 0);
eq('usage.query unit', usage?.unit, 'USD');
// 4e. API Key 账号的余额查询（/auth/me 401 时降级）
const keyHost = makeHost();
keyHost.methods['account.get'] = () => ({ secret: { accessToken: 'sk-test-placeholder-not-a-real-key', email: '', source: 'manual', kind: 'key' } });
keyHost.methods['http.open'] = () => ({ status: 401, headers: {}, headers_raw: [], id: 'k1' });
keyHost.methods['http.read'] = () => ({ done: true });
const { instance: keyInstance } = await makeInstance(keyHost);
const keyBalance = callHost(keyInstance, keyHost, 'usage.query', {});
check('API Key 余额降级不报错', !!keyBalance.result, JSON.stringify(keyBalance).slice(0, 200));
eq('API Key 余额 available 为 null', keyBalance.result?.available, null);
check('API Key 余额带说明', typeof keyBalance.result?.message === 'string' && keyBalance.result.message.length > 0);
// 4f. 打开注册页 → 贴 Cookie → login.callback 归一化（端到端）
const startedFlow = callHost(instance, host, 'login.start', { payload: { methodIndex: 0, locale: 'zh-CN' } }).result;
check('login.start 返回 flow', typeof startedFlow?.flow === 'string' && startedFlow.flow.startsWith('pirten_web_'));
const cookieHeader = 'auth_token=eyJhbGciOiJub25lIn0.eyJlbWFpbCI6InRlc3RlckBleGFtcGxlLmNvbSIsInN1YiI6InRlc3QifQ.test-signature; theme=dark; token_expires_at=1790000000';
const cbResult = callHost(instance, host, 'login.callback', { flow: startedFlow.flow, code: cookieHeader, url: cookieHeader });
check('贴 Cookie 后归一化成功', !!cbResult.result, JSON.stringify(cbResult).slice(0, 300));
eq('回调身份', cbResult.result?.identity, 'pirten-tester@example.com');
eq('回调 public.email', cbResult.result?.public?.email, 'tester@example.com');
eq('回调 kind', cbResult.result?.secret?.kind, 'jwt');
// 5. 模型目录
const models = callHost(instance, host, 'models.list', {}).result;
eq('models 数量', models.models.length, 1);
eq('model id', models.models[0].id, 'gpt-6.3-astra');

// 6. 错误分类：kind 必须是宿主封闭枚举之一
const KINDS = new Set(['quota_limited', 'token_expired', 'content_blocked', 'fatal']);
const cases = [
  [401, {}, 'token_expired'],
  [403, {}, 'token_expired'],
  [402, {}, 'quota_limited'],
  [429, {}, 'quota_limited'],
  [400, { error: { message: 'content policy' } }, 'content_blocked'],
  [400, {}, 'fatal'],
  [404, {}, 'fatal'],
  [500, {}, 'fatal'],
  [503, {}, 'quota_limited'],
];
for (const [status, body, expected] of cases) {
  const r = callHost(instance, host, 'classify', { status, body }).result;
  eq(`classify ${status} kind`, r.kind, expected);
  check(`classify ${status} kind 在宿主枚举内`, KINDS.has(r.kind), r.kind);
  check(`classify ${status} 有 code`, typeof r.code === 'string' && r.code.length > 0);
  check(`classify ${status} 有 message`, typeof r.message === 'string' && r.message.length > 0);
}
check('429 可重试', callHost(instance, host, 'classify', { status: 429, body: {} }).result.retryable === true);
check('401 不重试', callHost(instance, host, 'classify', { status: 401, body: {} }).result.retryable === false);

// 7. 账号归一化（伪造 JWT，走窗口登录来源）
const header = Buffer.from(JSON.stringify({ alg: 'none' })).toString('base64url');
const payload = Buffer.from(JSON.stringify({ email: 'tester@example.com', sub: '123' })).toString('base64url');
const jwt = `${header}.${payload}.sig`;
const normalized = callHost(instance, host, 'account.normalize', {
  source: { kind: 'browser', payload: { accessToken: jwt } },
});
check('normalize 成功', !!normalized.result, JSON.stringify(normalized).slice(0, 300));
eq('identity', normalized.result?.identity, 'pirten-tester@example.com');
eq('public.email', normalized.result?.public?.email, 'tester@example.com');
check('secret 不含明文 Cookie', !JSON.stringify(normalized.result?.secret).includes('cookie'));
// 2c. 公开视图不得泄漏令牌
const publicKeys = Object.keys(normalized.result?.public ?? {});
check('public 不含令牌尾部字段', !('tokenTail' in (normalized.result?.public ?? {})), JSON.stringify(publicKeys));
check('public 不含 accessToken', !('accessToken' in (normalized.result?.public ?? {})));
check('public 不含 cookie', !('cookie' in (normalized.result?.public ?? {})));
const publicJson = JSON.stringify(normalized.result?.public ?? {});
check('public 不含 JWT 特征', !/eyJ[A-Za-z0-9_-]{10,}/.test(publicJson), publicJson.slice(0, 200));



// 8. 输入 API Key（methodIndex 0）
const keyNormalized = callHost(instance, host, 'account.normalize', {
  source: { kind: 'manual', payload: { methodIndex: 0, inputs: { apiKey: 'sk-test-placeholder-not-a-real-key' } } },
});
check('API Key 归一化成功', !!keyNormalized.result, JSON.stringify(keyNormalized).slice(0, 300));
eq('API Key kind', keyNormalized.result?.secret?.kind, 'key');
eq('API Key public.kind', keyNormalized.result?.public?.kind, 'key');

// 9. 错误凭据被拒
const bad = callHost(instance, host, 'account.normalize', {
  source: { kind: 'manual', payload: { methodIndex: 0, inputs: { apiKey: 'short' } } },
});
check('非法 API Key 被拒', !!bad.error, JSON.stringify(bad).slice(0, 200));

// 10. 旧格式（methodIndex 1）在窗口登录下被拒
const oldForm = callHost(instance, host, 'account.normalize', {
  source: { kind: 'manual', payload: { methodIndex: 1, inputs: { credential: jwt } } },
});
check('旧 methodIndex 1 被拒', !!oldForm.error, JSON.stringify(oldForm).slice(0, 200));

// 11. dashboard 动作
const dash = callHost(instance, host, 'admin.action', { action: 'dashboard' }).result;
eq('dashboard url', dash.url, 'https://free.pirten.com/dashboard');

// 12. 包内字符串：注册入口带来源参数
const wasmText = readFileSync(WASM).toString('latin1');
check('wasm 含注册入口', wasmText.includes('free.pirten.com/register'));
check('wasm 含登录入口', wasmText.includes('free.pirten.com/login'));
check('wasm 含来源参数', wasmText.includes('ref='));

// ---- 汇总 ---------------------------------------------------------------

console.log(`\nABI 验证：${passed} 通过 / ${failed} 失败`);
if (failed > 0) {
  console.log('失败项：');
  for (const item of failures) console.log('  - ' + item);
  process.exit(1);
}
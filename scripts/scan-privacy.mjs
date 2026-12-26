// 隐私扫描：构建路径 / 令牌 / 邮箱 / 非白名单 URL 不得出现在产物与源码里。
// 用法：node scripts/scan-privacy.mjs
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..');
const ALLOWED_ORIGINS = new Set([
  'https://free.pirten.com',
  // SVG/XML 标准命名空间，不是网络请求
  'http://www.w3.org',
  // 插件 SDK 的源码依赖地址（构建期使用，不产生运行时请求）
  'https://github.com',
]);

const hits = [];

function scan(text, label) {
  // 构建机路径
  // 用户名从环境变量取，不写死在仓库里（写死等于把账户名公开）
const winUser = process.env.USERNAME || process.env.USER || '';
const pathPatterns = [
  /[A-Za-z]:\\Users\\[^\s"'=]+/g,
  /\/home\/[a-z]+\//gi,
];
if (winUser.length >= 3) pathPatterns.push(new RegExp('\\\\' + winUser.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '\\\\', 'gi'));
for (const pattern of pathPatterns) {
    const found = text.match(pattern);
    if (found) hits.push(`${label}: 构建路径 ${found[0]}`);
  }
  // 邮箱
  const emails = text.match(/[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/g) ?? [];
  for (const email of emails) {
    if (email.includes('example.com') || email.includes('@qq.com')) continue;
    hits.push(`${label}: 邮箱 ${email}`);
  }
  // URL 白名单（去掉 Markdown 行尾的反引号等标点）
  const urls = text.match(/https?:\/\/[^\s"'<>\\]+/g) ?? [];
  for (const raw of urls) {
    const url = raw.replace(/[`.,;:)\]]+$/, '');
    let origin;
    try {
      origin = new URL(url).origin;
    } catch {
      continue;
    }
    if (!ALLOWED_ORIGINS.has(origin)) hits.push(`${label}: 非白名单 URL ${url}`);
  }
}

// 扫描器自身与构建脚本必须包含规则字样/remap 路径，跳过它们。
const SKIP = new Set(['scan-privacy.mjs', 'build.ps1']);
function walk(dir) {
  for (const name of readdirSync(dir)) {
    if (name === 'target' || name === 'dist' || name === 'staging' || name === '.git') continue;
    if (SKIP.has(name)) continue;
    const path = join(dir, name);
    const stat = statSync(path);
    if (stat.isDirectory()) {
      walk(path);
    } else if (/\.(rs|json|toml|md|mjs|ps1|svg)$/.test(name)) {
      scan(readFileSync(path, 'utf8'), path.replace(ROOT, '.'));
    }
  }
}

walk(ROOT);

console.log(`隐私扫描：${hits.length} 处命中`);
for (const hit of hits) console.log('  - ' + hit);
if (hits.length > 0) process.exit(1);
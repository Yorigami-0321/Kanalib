#!/usr/bin/env node
/**
 * 卡面文字对比度抽样的「取样」阶段（DQ-11）。
 *
 * 在当前视口里挑出可见卡片的标题 / 角标 / 次级行，按元素矩形裁剪截图，
 * 连同几何与计算样式写进 samples.json；随后由
 * `python scripts/check_wall_contrast.py <dir>` 计算渲染后的 WCAG 对比度。
 *
 * 用法：
 *   node scripts/wall_contrast_shots.mjs --base http://127.0.0.1:4283/ --out .tmp/contrast --limit 18
 */
import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const CANDIDATES = [
  'C:/Program Files/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
  'C:/Program Files/Microsoft/Edge/Application/msedge.exe',
];

function parseArgs(argv) {
  const out = { base: 'http://127.0.0.1:4283/', out: '.tmp/contrast', limit: 18, chrome: '' };
  for (let i = 0; i < argv.length; i += 1) {
    const key = argv[i];
    const value = argv[i + 1];
    if (key === '--base') { out.base = value.endsWith('/') ? value : value + '/'; i += 1; }
    else if (key === '--out') { out.out = value; i += 1; }
    else if (key === '--limit') { out.limit = Number(value); i += 1; }
    else if (key === '--chrome') { out.chrome = value; i += 1; }
  }
  return out;
}

const opts = parseArgs(process.argv.slice(2));
const outDir = resolve(opts.out);
mkdirSync(join(outDir, 'crops'), { recursive: true });

const chrome = existsSync(opts.chrome) ? opts.chrome : CANDIDATES.find((path) => existsSync(path));
if (!chrome) {
  console.error('找不到 Chrome/Edge');
  process.exit(2);
}

class Cdp {
  constructor(url) { this.url = url; this.nextId = 1; this.pending = new Map(); }
  async connect() {
    this.ws = new WebSocket(this.url);
    await new Promise((ok, no) => {
      this.ws.addEventListener('open', ok, { once: true });
      this.ws.addEventListener('error', () => no(new Error('CDP 连接失败')), { once: true });
    });
    this.ws.addEventListener('message', (event) => {
      const message = JSON.parse(typeof event.data === 'string' ? event.data : '');
      if (message.id && this.pending.has(message.id)) {
        const { resolve: done, reject } = this.pending.get(message.id);
        this.pending.delete(message.id);
        if (message.error) reject(new Error(message.method + ': ' + message.error.message));
        else done(message.result);
      }
    });
  }
  send(method, params = {}) {
    const id = this.nextId++;
    return new Promise((done, no) => {
      this.pending.set(id, { resolve: done, reject: no });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }
  close() { try { this.ws.close(); } catch { /* 已关闭 */ } }
}

const profile = mkdtempSync(join(tmpdir(), 'kanalib-contrast-'));
const port = 10400 + Math.floor(Math.random() * 400);
const child = spawn(
  chrome,
  [
    '--headless=new',
    // 本机 Chrome 158 在受限会话里必须关掉进程沙箱，否则 CDP 连接会立即断开。
    '--no-sandbox',
    `--remote-debugging-port=${port}`,
    `--user-data-dir=${profile}`,
    '--no-first-run',
    '--no-default-browser-check',
    '--hide-scrollbars',
    '--window-size=1440,900',
    'about:blank',
  ],
  { stdio: 'ignore' },
);

let cdp;
try {
  for (let i = 0; i < 100; i += 1) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/json/version`);
      if (res.ok) break;
    } catch { /* 等浏览器起来 */ }
    await sleep(120);
  }
  const target = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: 'PUT' })).json();
  cdp = new Cdp(target.webSocketDebuggerUrl);
  await cdp.connect();
  await cdp.send('Page.enable');
  await cdp.send('Runtime.enable');

  const evaluate = async (expression) => {
    const result = await cdp.send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
    return result.result.value;
  };

  await cdp.send('Page.navigate', { url: opts.base });
  for (let i = 0; i < 100; i += 1) {
    if (await evaluate(`document.querySelectorAll('.tile').length > 0`).catch(() => false)) break;
    await sleep(200);
  }
  await sleep(1200);
  // 入场动画会让卡片在取样期间还在位移，先收掉再量。
  await evaluate(`(() => {
    document.querySelectorAll('.tile--enter').forEach((node) => node.classList.remove('tile--enter'));
    return true;
  })()`);
  await sleep(400);

  // 默认只出图（硬规则 4）：压暗 / 角标 / 标题 / 次级行都只在 hover、键盘焦点、
  // 当前项、聚焦卡时可见。取样必须复现"文字看得见"的状态，否则量到的是纯图片像素。
  const samples = await evaluate(`(() => {
    document
      .querySelectorAll('.tile__shade, .tile__chip, .tile__copy strong, .tile__copy small')
      .forEach((node) => { node.style.opacity = '1'; });
    const viewport = { w: innerWidth, h: innerHeight };
    // 导航是覆盖层：压在它下面的卡片文字不是真实可读状态，不能拿来量对比度。
    const seamBox = document.querySelector('.seam')?.getBoundingClientRect();
    const bottomBar = seamBox && seamBox.height < innerHeight * 0.5;
    const safe = bottomBar
      ? { left: 0, top: 0, right: viewport.w, bottom: seamBox.top }
      : { left: Math.round(seamBox ? seamBox.right : 0), top: 0, right: viewport.w, bottom: viewport.h };
    const out = [];
    const kinds = [
      { kind: 'title', selector: '.tile__copy strong' },
      { kind: 'chip', selector: '.tile__chip' },
      { kind: 'small', selector: '.tile__copy small', force: true },
    ];
    for (const tile of document.querySelectorAll('.tile')) {
      const tileBox = tile.getBoundingClientRect();
      if (tileBox.width < 120 || tileBox.height < 80) continue;
      if (tileBox.left < safe.left || tileBox.top < safe.top || tileBox.right > safe.right || tileBox.bottom > safe.bottom) continue;
      for (const { kind, selector, force } of kinds) {
        const node = tile.querySelector(selector);
        if (!node) continue;
        if (node.textContent.trim().length === 0) continue;
        if (force) node.style.opacity = '1';
        const box = node.getBoundingClientRect();
        if (box.width < 8 || box.height < 6) continue;
        const style = getComputedStyle(node);
        out.push({
          kind,
          text: node.textContent.trim().slice(0, 40),
          tileId: tile.dataset.id ?? null,
          rect: {
            x: Math.max(0, Math.floor(box.left) - 3),
            y: Math.max(0, Math.floor(box.top) - 3),
            width: Math.min(viewport.w, Math.ceil(box.right) + 3) - Math.max(0, Math.floor(box.left) - 3),
            height: Math.min(viewport.h, Math.ceil(box.bottom) + 3) - Math.max(0, Math.floor(box.top) - 3),
          },
          fontSize: style.fontSize,
          color: style.color,
          fontWeight: style.fontWeight,
        });
      }
      if (out.length >= ${opts.limit * 3}) break;
    }
    // 每类按顺序取前 limit 个，避免标题太多把角标挤掉。
    const picked = [];
    for (const kind of ['title', 'chip', 'small']) {
      picked.push(...out.filter((item) => item.kind === kind).slice(0, ${opts.limit}));
    }
    return picked;
  })()`);

  for (let i = 0; i < samples.length; i += 1) {
    const sample = samples[i];
    const { data } = await cdp.send('Page.captureScreenshot', {
      format: 'png',
      fromSurface: true,
      clip: { ...sample.rect, scale: 2 },
    });
    sample.file = 'crops/' + String(i).padStart(3, '0') + '-' + sample.kind + '.png';
    writeFileSync(join(outDir, sample.file), Buffer.from(data, 'base64'));
  }

  writeFileSync(join(outDir, 'samples.json'), JSON.stringify({ base: opts.base, samples }, null, 2));
  console.log(`取样 ${samples.length} 块（标题/角标/次级行），输出 ${outDir}`);
} catch (error) {
  console.error('取样失败：' + (error?.stack ?? error));
  process.exitCode = 1;
} finally {
  cdp?.close();
  child.kill();
  await sleep(150);
  try { rmSync(profile, { recursive: true, force: true }); } catch { /* Windows 偶发占用 */ }
}

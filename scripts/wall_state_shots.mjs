#!/usr/bin/env node
/**
 * 状态矩阵截图（DQ-10）：空态 / 失败 / 骨架 / 禁用 / hover / focus。
 *
 * 每个状态各出一张 1440×900 与一张 390×844，输出到 --out 目录，
 * 并把断言结果写进 report.json。弱网与失败态用 CDP 的网络模拟/拦截制造。
 *
 * 用法：
 *   node scripts/wall_state_shots.mjs --base http://127.0.0.1:4283/ --out web/screenshots/.../states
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
  const out = { base: 'http://127.0.0.1:4283/', out: 'web/screenshots/design-qa-2026-12-01/followup/states', chrome: '' };
  for (let i = 0; i < argv.length; i += 1) {
    const key = argv[i];
    const value = argv[i + 1];
    if (key === '--base') { out.base = value.endsWith('/') ? value : value + '/'; i += 1; }
    else if (key === '--out') { out.out = value; i += 1; }
    else if (key === '--chrome') { out.chrome = value; i += 1; }
  }
  return out;
}

const opts = parseArgs(process.argv.slice(2));
const outDir = resolve(opts.out);
mkdirSync(outDir, { recursive: true });
const chrome = existsSync(opts.chrome) ? opts.chrome : CANDIDATES.find((path) => existsSync(path));
if (!chrome) {
  console.error('找不到 Chrome/Edge');
  process.exit(2);
}

class Cdp {
  constructor(url) { this.url = url; this.nextId = 1; this.pending = new Map(); this.listeners = []; }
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
        return;
      }
      for (const listener of this.listeners) listener(message);
    });
  }
  on(listener) { this.listeners.push(listener); }
  send(method, params = {}) {
    const id = this.nextId++;
    return new Promise((done, no) => {
      this.pending.set(id, { resolve: done, reject: no });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }
  close() { try { this.ws.close(); } catch { /* 已关闭 */ } }
}

const profile = mkdtempSync(join(tmpdir(), 'kanalib-states-'));
const port = 10800 + Math.floor(Math.random() * 400);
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

const report = { base: opts.base, shots: {}, checks: [], failures: [] };
const check = (name, ok, detail) => {
  report.checks.push({ name, ok, detail });
  if (!ok) report.failures.push(name + (detail ? '：' + detail : ''));
};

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
  await cdp.send('Network.enable');
  // 失败态必须在"没有磁盘缓存"的前提下制造，否则被拦的图会直接从缓存命中。
  await cdp.send('Network.setCacheDisabled', { cacheDisabled: true });

  // 弱网骨架用 Fetch 拦截只拖慢数据请求，别把整页 JS 一起限速。
  let delayData = false;
  cdp.on(async (message) => {
    if (message.method !== 'Fetch.requestPaused') return;
    if (delayData) await sleep(2600);
    await cdp.send('Fetch.continueRequest', { requestId: message.params.requestId }).catch(() => {});
  });

  const evaluate = async (expression) => {
    const result = await cdp.send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (result.exceptionDetails) throw new Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
    return result.result.value;
  };
  const shot = async (name) => {
    const { data } = await cdp.send('Page.captureScreenshot', { format: 'png', fromSurface: true });
    const path = join(outDir, name + '.png');
    writeFileSync(path, Buffer.from(data, 'base64'));
    report.shots[name] = path;
  };
  const viewport = async (width, height) => {
    await cdp.send('Emulation.setDeviceMetricsOverride', {
      width,
      height,
      deviceScaleFactor: width < 700 ? 2 : 1,
      mobile: width < 700,
    });
  };
  const go = async (hash, wait = 1600) => {
    await cdp.send('Page.navigate', { url: opts.base + hash });
    await sleep(wait);
  };
  /** 需要真正重新发请求的状态：先定位 hash，再强制 reload（同 hash 的 navigate 不会重载文档）。 */
  const reloadTo = async (hash, wait = 1600) => {
    await cdp.send('Page.navigate', { url: opts.base + hash });
    await sleep(60);
    await cdp.send('Page.reload', { ignoreCache: true });
    await sleep(wait);
  };
  const waitTiles = async (limit = 12000) => {
    const started = Date.now();
    while (Date.now() - started < limit) {
      if (await evaluate(`document.querySelectorAll('.tile').length > 0`).catch(() => false)) return true;
      await sleep(200);
    }
    return false;
  };
  const reset = async () => {
    await cdp.send('Network.setBlockedURLs', { urls: [] });
    await cdp.send('Network.emulateNetworkConditions', {
      offline: false,
      latency: 0,
      downloadThroughput: -1,
      uploadThroughput: -1,
    });
  };

  await viewport(1440, 900);
  await go('#/', 400);
  await waitTiles();
  const FIRST_ID = await evaluate(`document.querySelector('.tile')?.dataset.id ?? null`);

  for (const [width, height, suffix] of [[1440, 900, '1440'], [390, 844, '390']]) {
    await viewport(width, height);
    await reset();

    // 空态：收藏 / 不存在的标签 / 不存在的分组
    for (const [name, hash] of [
      ['empty-fav', '#/fav'],
      ['empty-tag', '#/t/__no_such_tag__'],
      ['empty-group', '#/g/__no_such_group__'],
    ]) {
      await go(hash, 1500);
      const state = await evaluate(`(() => {
        const note = document.querySelector('.wall__note');
        return { note: note?.textContent?.trim() ?? null, action: !!document.querySelector('.wall__note-actions button') };
      })()`);
      check(`${name} ${suffix} 有空态与动作`, Boolean(state.note) && state.action, JSON.stringify(state));
      await shot(`${name}-${suffix}`);
    }

    // 禁用上/下一张：用只命中 1 张图的搜索（q=4chan）做单元素列表。
    // 搜索词会带进详情 hash，列表不会被重置成 937 张的首页墙。
    await go('#/?q=4chan', 1600);
    await waitTiles(8000);
    const rare = await evaluate(`(() => {
      const tile = document.querySelector('.tile');
      if (!tile) return null;
      tile.focus({ preventScroll: true });
      return { id: tile.dataset.id ?? null };
    })()`);
    if (rare) {
      // 键盘 Enter 与双击等价，且不受触屏模拟影响。
      await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: '\r' });
      await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
      await sleep(1500);
      const readEnds = () => evaluate(`(() => {
        const find = (prefix) => [...document.querySelectorAll('.seam__ops--detail .seam__tab')]
          .find((node) => (node.getAttribute('aria-label') ?? '').startsWith(prefix));
        const prev = find('上一张');
        const next = find('下一张');
        return {
          open: !!document.querySelector('.view'),
          prev: { found: !!prev, disabled: !!prev?.disabled },
          next: { found: !!next, disabled: !!next?.disabled },
        };
      })()`);
      const ends = await readEnds();
      check(`disabled-prev ${suffix} 单元素列表禁用上一张`, ends.open && ends.prev.found && ends.prev.disabled, JSON.stringify(ends));
      check(`disabled-next ${suffix} 单元素列表禁用下一张`, ends.open && ends.next.found && ends.next.disabled, JSON.stringify(ends));
      await shot(`disabled-prev-${suffix}`);
      await shot(`disabled-next-${suffix}`);
    } else {
      check(`disabled ${suffix} 找不到单元素搜索墙`, false);
    }

    // hover / focus-visible
    await go('#/', 1400);
    await waitTiles();
    const tileBox = await evaluate(`(() => {
      const tile = document.querySelector('.tile');
      if (!tile) return null;
      const box = tile.getBoundingClientRect();
      return { x: Math.round(box.left + box.width / 2), y: Math.round(box.top + box.height / 2) };
    })()`);
    if (tileBox) {
      await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: tileBox.x, y: tileBox.y });
      await sleep(450);
      await shot(`hover-${suffix}`);
      // 第一个 Tab 停靠的是 skip-link（可访问性要求），继续 Tab 到卡片为止。
      let focused = false;
      for (let i = 0; i < 40; i += 1) {
        await cdp.send('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
        await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
        await sleep(60);
        focused = await evaluate(`document.activeElement?.classList?.contains('tile') ?? false`);
        if (focused) break;
      }
      check(`focus ${suffix} Tab 能聚焦卡片`, focused);
      await shot(`focus-${suffix}`);
    }

    // active（D8）：按住左键不放截图——CDP 的 mousePressed 不释放时元素处于 :active。
    // 验在标签卡而不是墙上的 .tile：Wall 的 onPointerDown 会 setPointerCapture 到画布，
    // 实测 .tile 永不进入 :active（激活链只剩 HTML），所以卡片的按下态不能用 :active 实现。
    await go('#/tags', 1800);
    const cardBox = await evaluate(`(() => {
      const el = document.querySelector('.tagcard');
      if (!el) return null;
      const b = el.getBoundingClientRect();
      return { x: Math.round(b.left + b.width / 2), y: Math.round(b.top + b.height / 2) };
    })()`);
    if (cardBox) {
      await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: cardBox.x, y: cardBox.y });
      await cdp.send('Input.dispatchMouseEvent', {
        type: 'mousePressed',
        x: cardBox.x,
        y: cardBox.y,
        button: 'left',
        buttons: 1,
        clickCount: 1,
      });
      await sleep(320);
      const activeInk = await evaluate(`(() => {
        const card = document.querySelector('.tagcard:active');
        const shade = card?.querySelector('.tagcard__shade');
        if (!shade) return { found: false };
        const shadow = getComputedStyle(shade).boxShadow;
        return { found: true, shadow, painted: shadow !== 'none' };
      })()`);
      check(
        `active ${suffix} 按下态有 ink 底`,
        Boolean(activeInk?.painted),
        JSON.stringify(activeInk),
      );
      await shot(`active-${suffix}`);
      await cdp.send('Input.dispatchMouseEvent', {
        type: 'mouseReleased',
        x: cardBox.x,
        y: cardBox.y,
        button: 'left',
        buttons: 0,
        clickCount: 1,
      });
      await sleep(200);
    }

    // 弱网骨架：只延迟数据请求（整页限速会把 350KB 的 JS 也拖死，页面根本起不来）。
    delayData = true;
    await cdp.send('Fetch.enable', { patterns: [{ urlPattern: '*/data/index.json*' }, { urlPattern: '*/data/m/*.json*' }] });
    await reloadTo('#/', 200);
    let skeleton = false;
    for (let i = 0; i < 40; i += 1) {
      skeleton = await evaluate(`!!document.querySelector('.wall-skeleton')`).catch(() => false);
      if (skeleton) break;
      await sleep(200);
    }
    check(`skeleton ${suffix} 弱网出现首屏骨架`, skeleton);
    await shot(`skeleton-${suffix}`);
    await cdp.send('Fetch.disable');
    delayData = false;
    await reset();

    // 分片失败：拦掉数据分片，画布右下角应出错误条 + 重试。
    await cdp.send('Network.setBlockedURLs', { urls: ['*/data/m/*.json'] });
    await reloadTo('#/', 500);
    let errorBar = null;
    for (let i = 0; i < 40; i += 1) {
      errorBar = await evaluate(`(() => {
        const bar = document.querySelector('.canvas__error');
        const note = document.querySelector('.wall__note');
        return {
          visible: !!bar,
          retry: !!document.querySelector('.canvas__error-retry') || !!document.querySelector('.wall__note button'),
          text: bar?.textContent?.trim() ?? note?.textContent?.trim()?.slice(0, 60) ?? null,
        };
      })()`).catch(() => null);
      if (errorBar?.retry) break;
      await sleep(250);
    }
    // 本仓库只有 1 个分片：全失败时走 `.wall__note` 空态（同一语义、同一重试入口），
    // 有卡片时的 `.canvas__error` 需要多分片数据才能触发，这里接受任一入口。
    check(`error-shard ${suffix} 有失败提示与重试`, Boolean(errorBar?.retry), JSON.stringify(errorBar));
    await shot(`error-shard-${suffix}`);
    await reset();

    // 详情全档失败：拦掉全部档位（含大图的 t2048，否则锐利层会成功、失败态不出现）。
    // 不要拦 /data/m/：那是分片 JSON，拦了详情页就定位不到条目。
    await cdp.send('Network.setBlockedURLs', { urls: ['*/t256/*', '*/t512/*', '*/t1024/*', '*/t2048/*'] });
    // 首页已经加载过这张图的 t512，不清缓存的话详情会直接命中内存/磁盘缓存，
    // 看不到失败态。
    await cdp.send('Network.clearBrowserCache');
    if (FIRST_ID) {
      await reloadTo('#/d/' + FIRST_ID, 2200);
      const fail = await evaluate(`(() => {
        const view = document.querySelector('.view');
        return {
          open: !!view,
          retry: !!document.querySelector('.view__retry, [class*="retry"]'),
          text: view?.textContent?.trim()?.slice(0, 80) ?? null,
        };
      })()`);
      check(`detail-fail ${suffix} 有失败提示/重试`, fail.open && fail.retry, JSON.stringify(fail));
      await shot(`detail-fail-${suffix}`);
    }
    await reset();
  }

  report.pass = report.failures.length === 0;
  writeFileSync(join(outDir, 'state-report.json'), JSON.stringify(report, null, 2));
  console.log(JSON.stringify({ pass: report.pass, failures: report.failures, checks: report.checks }, null, 2));
  process.exitCode = report.pass ? 0 : 1;
} catch (error) {
  console.error('状态矩阵失败：' + (error?.stack ?? error));
  process.exitCode = 1;
} finally {
  cdp?.close();
  child.kill();
  await sleep(150);
  try { rmSync(profile, { recursive: true, force: true }); } catch { /* Windows 偶发占用 */ }
}

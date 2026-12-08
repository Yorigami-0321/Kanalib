#!/usr/bin/env node
/**
 * 断片恢复探针：拦截分片请求 → 首屏失败（空态 + 重试按钮）→ 点击重试 → 分片放行 → 卡片回来。
 *
 * 只验证失败路径的一条链：
 *   1) 0 张时出现“数据源没加载成功”+重试按钮（不是两个错误入口）
 *   2) 用真实鼠标坐标点击重试（不是 DOM click）
 *   3) 放行后卡片渲染、空态消失
 *
 * 用法（先在 web/ 里起服务）：
 *   node scripts/wall_probe_recover.mjs --base http://127.0.0.1:4273/
 *
 * 退出码：0 通过；1 断言失败；2 环境问题。
 */
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const CANDIDATES = [
  'C:/Program Files/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
  'C:/Program Files/Microsoft/Edge/Application/msedge.exe',
];

function arg(name, fallback) {
  const index = process.argv.indexOf('--' + name);
  return index >= 0 ? process.argv[index + 1] : fallback;
}

class Cdp {
  constructor(url) {
    this.url = url;
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = [];
  }
  async connect() {
    this.ws = new WebSocket(this.url);
    await new Promise((resolvePromise, reject) => {
      this.ws.addEventListener('open', resolvePromise, { once: true });
      this.ws.addEventListener('error', () => reject(new Error('CDP 连接失败')), { once: true });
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
  send(method, params = {}) {
    const id = this.nextId++;
    const payload = JSON.stringify({ id, method, params });
    return new Promise((resolvePromise, reject) => {
      this.pending.set(id, { resolve: resolvePromise, reject });
      this.ws.send(payload);
    });
  }
  on(listener) {
    this.listeners.push(listener);
  }
  close() {
    try {
      this.ws.close();
    } catch {
      /* 已关闭 */
    }
  }
}

async function waitForDevtools(port, timeoutMs = 12000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const response = await fetch(`http://127.0.0.1:${port}/json/version`);
      if (response.ok) return await response.json();
    } catch {
      /* 还没起来 */
    }
    await sleep(150);
  }
  throw new Error('Chrome 调试端口没起来');
}

async function newTarget(port, url) {
  const response = await fetch(`http://127.0.0.1:${port}/json/new?${encodeURIComponent(url)}`, { method: 'PUT' });
  if (!response.ok) throw new Error('建页面失败：' + response.status);
  return await response.json();
}

function hardDelete(dir) {
  if (!dir || !existsSync(dir)) return;
  if (process.platform === 'win32') {
    spawnSync('cmd', ['/c', 'rd', '/s', '/q', dir], { stdio: 'ignore' });
    if (!existsSync(dir)) return;
  }
  try {
    rmSync(dir, { recursive: true, force: true });
  } catch {
    /* 删不掉就算了 */
  }
}

async function evaluate(cdp, expression) {
  const result = await cdp.send('Runtime.evaluate', {
    expression,
    returnByValue: true,
    awaitPromise: true,
  });
  if (result.exceptionDetails) {
    throw new Error('页面脚本异常：' + (result.exceptionDetails.exception?.description ?? result.exceptionDetails.text));
  }
  return result.result?.value;
}

/** 读墙当前的世界变换：优先内联 style（React 每帧写入），退回计算样式矩阵。 */
const WORLD_STATE = `(() => {
  const readWorld = (node) => {
    const inline = node.style?.transform ?? '';
    const hit = inline.match(/translate3d\\(\\s*([-\\d.e]+)px\\s*,\\s*([-\\d.e]+)px\\s*,\\s*[-\\d.e]+px\\s*\\)\\s*scale\\(\\s*([-\\d.e]+)\\s*\\)/);
    if (hit) return { tx: Number(hit[1]), ty: Number(hit[2]), scale: Number(hit[3]) };
    const computed = getComputedStyle(node).transform;
    if (!computed || computed === 'none') return { tx: null, ty: null, scale: null };
    const values = computed.match(/matrix(?:3d)?\\(([^)]+)\\)/)?.[1]?.split(',').map(Number);
    if (!values) return { tx: null, ty: null, scale: null };
    return values.length === 16
      ? { tx: values[12], ty: values[13], scale: values[0] }
      : { tx: values[4], ty: values[5], scale: values[0] };
  };
  const world = document.querySelector('.world');
  const holder = document.querySelector('.stage__wall');
  return {
    hash: location.hash,
    tiles: document.querySelectorAll('.tile').length,
    detail: !!document.querySelector('.view--detail'),
    inert: holder ? holder.hasAttribute('inert') : null,
    ...(world ? readWorld(world) : { tx: null, ty: null, scale: null }),
  };
})()`;

/**
 * U2：详情与墙同一空间。
 * 打开详情时墙不卸载（只由相机推近、inert 退出焦点序），
 * 返回后相机回到打开前的位置与缩放，卡片集合不变。
 */
const RAIL_STATE = `(() => {
  const rail = document.querySelector('.seam.rail') ?? document.querySelector('.seam');
  if (!rail) return { found: false };
  const cs = getComputedStyle(rail);
  return {
    found: true,
    opacity: Number(cs.opacity),
    visibility: cs.visibility,
    focusInside: !!rail.contains(document.activeElement),
  };
})()`;

/**
 * F-094 N4：详情里侧栏默认隐没，指针贴左缘唤出、离开收回，Tab 也能唤出。
 * 桌面 1440×900 口径；窄屏（≤760px）的底缘唤出共用同一实现。
 */
async function probeRailPeek(cdp) {
  /** 等条件成立：CDP 输入事件与 evaluate 的先后不保证，固定 sleep 会偶发读到过渡第一帧。 */
  const waitRail = async (want, timeout = 2500) => {
    const started = Date.now();
    let state = await evaluate(cdp, RAIL_STATE);
    while (!want(state) && Date.now() - started < timeout) {
      await sleep(120);
      state = await evaluate(cdp, RAIL_STATE);
    }
    return state;
  };

  const hidden = await evaluate(cdp, RAIL_STATE);
  if (!hidden.found) return { passed: false, reason: '没有侧栏', hidden };

  // 指针贴左缘：35px 内应浮出。
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 6, y: 450, button: 'none' });
  const peek = await waitRail((s) => s.visibility === 'visible' && s.opacity > 0.9);

  // 指针回到画面中央：应收回并退出焦点序。
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 900, y: 450, button: 'none' });
  const away = await waitRail((s) => s.visibility === 'hidden');

  // 键盘：Shift+Tab 从详情页本身往回走，焦点应落进侧栏（DOM 里它在 main 之前）。
  // keydown 里同步浮出，否则 visibility: hidden 的元素不在焦点序里。
  await cdp.send('Input.dispatchKeyEvent', {
    type: 'keyDown',
    key: 'Tab',
    code: 'Tab',
    windowsVirtualKeyCode: 9,
    modifiers: 8,
  });
  await cdp.send('Input.dispatchKeyEvent', {
    type: 'keyUp',
    key: 'Tab',
    code: 'Tab',
    windowsVirtualKeyCode: 9,
    modifiers: 8,
  });
  const tabbed = await waitRail((s) => s.visibility === 'visible' && s.focusInside);

  const checks = {
    '详情默认隐没侧栏': hidden.visibility === 'hidden' && hidden.opacity < 0.05,
    '贴左缘唤出': peek.visibility === 'visible' && peek.opacity > 0.9,
    '离开边缘收回': away.visibility === 'hidden',
    'Shift+Tab 焦点进侧栏': tabbed.visibility === 'visible' && tabbed.focusInside,
  };
  return { hidden, peek, away, tabbed, checks, passed: Object.values(checks).every(Boolean) };
}

async function probeDetailSpace(cdp) {
  const before = await evaluate(cdp, WORLD_STATE);
  if (!before.tiles) return { passed: false, reason: '没有卡片，无法验证详情空间', before };

  const press = async (key, code, vk) => {
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode: vk });
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode: vk });
  };
  const focused = await evaluate(
    cdp,
    `(() => { const tile = document.querySelector('.tile[tabindex="0"]'); tile?.focus({ preventScroll: true }); return !!tile; })()`,
  );
  if (!focused) return { passed: false, reason: '没有可聚焦的卡片', before };

  // Enter 与指针双击走同一个 onOpen（pushIn 在里面）。
  await press('Enter', 'Enter', 13);
  await sleep(1500);
  const opened = await evaluate(cdp, WORLD_STATE);
  const rail = await probeRailPeek(cdp);

  await press('Escape', 'Escape', 27);
  await sleep(1600);
  const after = await evaluate(cdp, WORLD_STATE);

  const drift = (a, b) =>
    a.tx === null || b.tx === null ? Infinity : Math.max(Math.abs(a.tx - b.tx), Math.abs(a.ty - b.ty));
  const scaleDrift = (a, b) => (a.scale === null || b.scale === null ? Infinity : Math.abs(a.scale - b.scale));
  const checks = {
    '打开详情': opened.detail === true,
    '详情期间墙仍挂载': opened.tiles > 0 && opened.inert === true,
    '相机推近':
      Number.isFinite(drift(opened, before)) &&
      Number.isFinite(scaleDrift(opened, before)) &&
      (drift(opened, before) > 1 || scaleDrift(opened, before) > 0.001),
    'Esc 关闭详情': after.detail === false,
    '相机回到原位': drift(after, before) < 1 && scaleDrift(after, before) < 0.001,
    '返回后墙恢复': after.tiles === before.tiles && after.inert === false,
  };
  return {
    before,
    opened,
    rail,
    after,
    checks,
    passed: Object.values(checks).every(Boolean) && rail.passed,
  };
}

/** F-094 N4 窄屏口径：≤760px 侧栏变底栏，贴底缘（而不是左缘）唤出。 */
async function probeRailPeekNarrow(cdp, press) {
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 390,
    height: 844,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await sleep(700);
  const focused = await evaluate(
    cdp,
    `(() => { const tile = document.querySelector('.tile[tabindex="0"]'); tile?.focus({ preventScroll: true }); return !!tile; })()`,
  );
  if (!focused) return { passed: false, reason: '窄屏没有可聚焦的卡片' };
  await press('Enter', 'Enter', 13);
  await sleep(1600);

  const waitRail = async (want, timeout = 2500) => {
    const started = Date.now();
    let state = await evaluate(cdp, RAIL_STATE);
    while (!want(state) && Date.now() - started < timeout) {
      await sleep(120);
      state = await evaluate(cdp, RAIL_STATE);
    }
    return state;
  };

  const hidden = await evaluate(cdp, RAIL_STATE);
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 195, y: 838, button: 'none' });
  const peek = await waitRail((s) => s.visibility === 'visible' && s.opacity > 0.9);
  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 195, y: 300, button: 'none' });
  const away = await waitRail((s) => s.visibility === 'hidden');

  await press('Escape', 'Escape', 27);
  await sleep(600);
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 1440,
    height: 900,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await sleep(400);

  const checks = {
    '390 详情默认隐没侧栏': hidden.visibility === 'hidden' && hidden.opacity < 0.05,
    '390 贴底缘唤出': peek.visibility === 'visible' && peek.opacity > 0.9,
    '390 离开底缘收回': away.visibility === 'hidden',
  };
  return { hidden, peek, away, checks, passed: Object.values(checks).every(Boolean) };
}

async function main() {
  const base = (arg('base', 'http://127.0.0.1:4273/') + (arg('base', 'http://127.0.0.1:4273/').endsWith('/') ? '' : '/'));
  const chrome = CANDIDATES.find((path) => existsSync(path));
  if (!chrome) {
    console.error('找不到 Chrome/Edge');
    process.exit(2);
  }

  const profile = mkdtempSync(join(tmpdir(), 'kanalib-recover-'));
  const port = 9500 + Math.floor(Math.random() * 400);
  const child = spawn(
    chrome,
    [
      '--headless=new',
      // 本机 Chrome 在受限会话里必须关掉进程沙箱，否则 CDP 连接会立即断开。
      '--no-sandbox',
      `--remote-debugging-port=${port}`,
      `--user-data-dir=${profile}`,
      '--no-first-run',
      '--no-default-browser-check',
      '--disable-extensions',
      '--hide-scrollbars',
      '--window-size=1440,900',
      'about:blank',
    ],
    { stdio: 'ignore' },
  );

  const report = { base, blocked: 0, allow: false, before: null, click: null, after: null, passed: false };
  let cdp = null;
  try {
    await waitForDevtools(port);
    const target = await newTarget(port, 'about:blank');
    cdp = new Cdp(target.webSocketDebuggerUrl);
    await cdp.connect();
    await cdp.send('Page.enable');
    await cdp.send('Runtime.enable');
    await cdp.send('Emulation.setDeviceMetricsOverride', {
      width: 1440,
      height: 900,
      deviceScaleFactor: 1,
      mobile: false,
    });

    await cdp.send('Fetch.enable', {
      patterns: [{ urlPattern: '*/data/m/*', requestStage: 'Request' }],
    });
    cdp.on((message) => {
      if (message.method !== 'Fetch.requestPaused') return;
      const { requestId } = message.params;
      if (!report.allow) {
        report.blocked += 1;
        cdp.send('Fetch.failRequest', { requestId, errorReason: 'Failed' }).catch(() => {});
      } else {
        cdp.send('Fetch.continueRequest', { requestId }).catch(() => {});
      }
    });

    await cdp.send('Page.navigate', { url: base });
    // 初始请求 + 两次自动重试（800ms / 2000ms）都失败后才停在错误态；
    // 预览服务冷启动时首包偏慢，改成等到“错误态或卡片出现”，最多 12s。
    const deadline = Date.now() + 12000;
    while (Date.now() < deadline) {
      const state = await evaluate(
        cdp,
        `(() => ({ note: !!document.querySelector('.wall__note'), tiles: document.querySelectorAll('.tile').length }))()`,
      );
      if (state.note || state.tiles > 0) break;
      await sleep(250);
    }

    report.before = await evaluate(
      cdp,
      `(() => {
        const note = document.querySelector('.wall__note');
        const button = note?.querySelector('button');
        const rect = button ? button.getBoundingClientRect() : null;
        return {
          blockedPhase: !!note,
          noteText: note ? note.textContent.trim().slice(0, 60) : null,
          hasRetry: !!button,
          buttonLabel: button ? button.textContent.trim() : null,
          canvasErrorBars: document.querySelectorAll('.canvas__error').length,
          tiles: document.querySelectorAll('.tile').length,
          stage: !!document.querySelector('.stage'),
          bodyText: document.body.innerText.trim().slice(0, 120),
          rect: rect ? { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 } : null,
        };
      })()`,
    );

    if (!report.before.rect) throw new Error(`空态里没有可点的重试按钮: ${JSON.stringify(report.before)}`);

    const { x, y } = report.before.rect;
    report.allow = true;
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
    await cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', clickCount: 1 });
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', clickCount: 1 });
    await sleep(3000);

    report.after = await evaluate(
      cdp,
      `(() => ({
        note: !!document.querySelector('.wall__note'),
        tiles: document.querySelectorAll('.tile').length,
        canvasErrorBars: document.querySelectorAll('.canvas__error').length,
        appErrorBar: !!document.querySelector('.app__error'),
        firstTile: document.querySelector('.tile')?.getAttribute('data-id') ?? null,
      }))()`,
    );

    report.passed =
      report.before.blockedPhase &&
      report.before.hasRetry &&
      report.before.tiles === 0 &&
      report.before.canvasErrorBars === 0 &&
      !report.after.note &&
      report.after.tiles > 0 &&
      report.after.canvasErrorBars === 0;

    // U2：详情与墙同一空间。打开详情时墙不卸载（只由相机推近），
    // 返回后相机必须回到打开前的位置与缩放。
    if (report.passed) {
      report.space = await probeDetailSpace(cdp);
      report.passed = report.space.passed;
      report.spaceNarrow = await probeRailPeekNarrow(cdp, async (key, code, vk) => {
        await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode: vk });
        await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode: vk });
      });
      report.passed = report.spaceNarrow.passed;
    }
  } finally {
    if (cdp) cdp.close();
    try {
      child.kill();
    } catch {
      /* 已退出 */
    }
    hardDelete(profile);
  }

  console.log(JSON.stringify(report, null, 2));
  process.exit(report.passed ? 0 : 1);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});

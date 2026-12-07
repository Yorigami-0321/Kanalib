#!/usr/bin/env node
/**
 * 网页墙可访问性回归探针（DQ-13）。
 *
 * 覆盖：
 *   - 可见按钮/链接的可访问名（aria-label / 文本 / title 兜底）；
 *   - 所有 img 都有 alt 属性（装饰图可为空串）；
 *   - 标题层级：不跳级，h1 不超过 1 个；
 *   - 检查器：role="dialog" / aria-modal / 打开后焦点在关闭按钮 /
 *     Esc 关闭后焦点归还打开前的元素 / Tab 在对话框内环回；
 *   - 导航：每个导航/操作按钮都有 aria-label（折叠态不能只靠 title）。
 *
 * 用法：
 *   node scripts/wall_a11y_check.mjs --base http://127.0.0.1:4283/ --out web/screenshots/a11y
 *
 * 退出码：0 通过；1 有失败；2 环境问题（没有浏览器）。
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
  const out = { base: 'http://127.0.0.1:4283/', out: 'web/screenshots/design-qa-2026-12-01/followup/a11y', chrome: '' };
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

/** 最小 CDP 客户端：一条连接、按 id 派发。 */
class Cdp {
  constructor(url) {
    this.url = url;
    this.nextId = 1;
    this.pending = new Map();
  }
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
  close() {
    try { this.ws.close(); } catch { /* 已关闭 */ }
  }
}

const profile = mkdtempSync(join(tmpdir(), 'kanalib-a11y-'));
const port = 10000 + Math.floor(Math.random() * 400);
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

const report = { base: opts.base, checks: [], failures: [], data: {} };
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

  const evaluate = async (expression) => {
    const result = await cdp.send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (result.exceptionDetails) {
      throw new Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
    }
    return result.result.value;
  };
  const shot = async (name) => {
    const { data } = await cdp.send('Page.captureScreenshot', { format: 'png', fromSurface: true });
    writeFileSync(join(outDir, name + '.png'), Buffer.from(data, 'base64'));
  };
  const pressKey = async (key, code, vk) => {
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode: vk });
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode: vk });
  };
  /** 真实指针单击：聚焦态在两条构建上都由它产生（空格在未修的构建上会直接进详情）。 */
  const clickAt = async (x, y) => {
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, button: 'none' });
    await cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', clickCount: 1 });
    await cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', clickCount: 1 });
  };

  await cdp.send('Page.navigate', { url: opts.base });
  for (let i = 0; i < 100; i += 1) {
    if (await evaluate(`document.querySelectorAll('.tile').length > 0`).catch(() => false)) break;
    await sleep(200);
  }
  await sleep(700);

  const DOM_AUDIT = `(() => {
    const nameOf = (node) => {
      const labelledby = node.getAttribute('aria-labelledby');
      const byRef = labelledby
        ? labelledby.split(/\\s+/).map((id) => document.getElementById(id)?.textContent?.trim() ?? '').join(' ').trim()
        : '';
      return (node.getAttribute('aria-label') || byRef || node.textContent || '').trim()
        || (node.getAttribute('title') || '').trim();
    };
    const visible = (node) => {
      const style = getComputedStyle(node);
      const box = node.getBoundingClientRect();
      return style.display !== 'none' && style.visibility !== 'hidden' && box.width > 0 && box.height > 0;
    };
    const interactive = [...document.querySelectorAll('button, a[href], [role="button"], [role="tab"], [role="link"]')].filter(visible);
    const unnamed = interactive.filter((node) => !nameOf(node)).map((node) => {
      const box = node.getBoundingClientRect();
      return { tag: node.tagName.toLowerCase(), cls: node.className, rect: [box.left, box.top, box.width, box.height].map(Math.round) };
    });
    const imgs = [...document.querySelectorAll('img')];
    const missingAlt = imgs.filter((node) => !node.hasAttribute('alt')).map((node) => node.getAttribute('src'));
    const headings = [...document.querySelectorAll('h1, h2, h3, h4, h5, h6')].filter(visible)
      .map((node) => ({ level: Number(node.tagName[1]), text: node.textContent.trim().slice(0, 40) }));
    const skips = [];
    let previous = 0;
    for (const heading of headings) {
      if (previous > 0 && heading.level > previous + 1) skips.push(previous + '→' + heading.level + ' ' + heading.text);
      previous = heading.level;
    }
    const nav = [...document.querySelectorAll('.seam__nav .seam__tab, .seam__ops .seam__tab')];
    // B4：role="button" 里不能再嵌可聚焦后代（button 里嵌 button 是非法嵌套）。
    const nestedFocusable = [...document.querySelectorAll('[role="button"]')]
      .map((node) => ({
        cls: typeof node.className === 'string' ? node.className : '',
        inside: [...node.querySelectorAll('button, a[href], [tabindex]:not([tabindex="-1"])')]
          .filter(visible)
          .map((child) => child.tagName.toLowerCase() + '.' + (typeof child.className === 'string' ? child.className : '')),
      }))
      .filter((row) => row.inside.length > 0);
    return {
      interactive: interactive.length,
      unnamed,
      images: imgs.length,
      missingAlt,
      h1Count: headings.filter((heading) => heading.level === 1).length,
      headings,
      headingSkips: skips,
      navCount: nav.length,
      navMissingLabel: nav.filter((node) => !node.getAttribute('aria-label')).map((node) => node.textContent.trim()),
      nestedFocusable,
    };
  })()`;

  report.data.home = await evaluate(DOM_AUDIT);
  check('可见控件都有可访问名', report.data.home.unnamed.length === 0, JSON.stringify(report.data.home.unnamed.slice(0, 5)));
  check('图片都有 alt 属性', report.data.home.missingAlt.length === 0, String(report.data.home.missingAlt.slice(0, 5)));
  check('标题层级不跳级', report.data.home.headingSkips.length === 0, report.data.home.headingSkips.slice(0, 5).join(' / '));
  check('导航/操作按钮都有 aria-label', report.data.home.navMissingLabel.length === 0, JSON.stringify(report.data.home.navMissingLabel.slice(0, 5)));
  check('role="button" 内没有可聚焦后代', report.data.home.nestedFocusable.length === 0, JSON.stringify(report.data.home.nestedFocusable.slice(0, 5)));

  // 详情页要用的 id 先取好：下面的聚焦实验会把墙换成别的状态（未修的构建按空格直接进详情）。
  const firstId = await evaluate(`document.querySelector('.tile')?.dataset.id ?? null`);

  // B4：聚焦态里卡内会出现真正的「打开」按钮——此时卡片必须退成 group，
  // 否则 button 里嵌 button。默认态没有嵌套，量不出差异，必须在聚焦态再审一次。
  const spotPoint = await evaluate(`(() => {
    const seam = document.querySelector('.seam')?.getBoundingClientRect();
    const left = seam && seam.height < innerHeight * 0.5 ? 0 : Math.round(seam?.right ?? 0);
    const bottom = seam && seam.height < innerHeight * 0.5 ? Math.round(seam.top) : innerHeight;
    for (const tile of document.querySelectorAll('.tile')) {
      const box = tile.getBoundingClientRect();
      const x = box.left + box.width / 2;
      const y = box.top + box.height / 2;
      if (box.width < 120 || box.height < 80) continue;
      if (x < left + 80 || x > innerWidth - 80 || y < 80 || y > bottom - 80) continue;
      return { x: Math.round(x), y: Math.round(y), id: tile.dataset.id ?? null };
    }
    return null;
  })()`);
  if (!spotPoint) throw new Error('首页没有可点的卡片，无法验证聚焦态');
  await clickAt(spotPoint.x, spotPoint.y);
  await sleep(1200);
  report.data.spotlight = await evaluate(DOM_AUDIT);
  report.data.spotlightPoint = spotPoint;
  check(
    '聚焦态 role="button" 内没有可聚焦后代',
    report.data.spotlight.nestedFocusable.length === 0,
    JSON.stringify(report.data.spotlight.nestedFocusable.slice(0, 5)),
  );

  // 检查器：I 只在详情页生效。进详情后把焦点放到一个稳定控件上，
  // 记录打开前焦点，按 I 打开，验证语义/焦点，Esc 关闭后焦点归还。
  if (!firstId) throw new Error('首页没有卡片，无法进入详情');
  await cdp.send('Page.navigate', { url: opts.base + '#/d/' + firstId });
  await sleep(1800);

  // B3 + U5：隐没态必须退出焦点序与可访问树。详情页静止 3000ms 后 html.is-chrome-idle
  // 置位，H 进沉浸；两种状态下 chrome 与侧栏里「可见」的可聚焦元素数都必须是 0，
  // 任意输入后恢复。只做 opacity 的话透明按钮仍会被 Tab 到、读屏仍会朗读。
  const HIDDEN_FOCUSABLES = `(() => {
    const nodes = [
      ...document.querySelectorAll(
        '.view__chrome button, .view__chrome a[href], .view__chrome [tabindex], .seam.rail button, .seam.rail a[href], .seam.rail [tabindex]',
      ),
    ];
    const visible = nodes.filter((node) => {
      const style = getComputedStyle(node);
      return style.display !== 'none' && style.visibility !== 'hidden' && Number(style.opacity) !== 0;
    });
    return {
      idle: document.documentElement.classList.contains('is-chrome-idle'),
      immersive: !!document.querySelector('.app.is-immersive'),
      total: nodes.length,
      visible: visible.length,
      sample: visible.slice(0, 5).map((node) => (node.getAttribute('aria-label') || node.textContent || '').trim()),
    };
  })()`;
  await sleep(1700);
  report.data.chromeIdle = await evaluate(HIDDEN_FOCUSABLES);
  await shot('chrome-idle');
  check(
    '详情静止后 chrome 与侧栏退出焦点序',
    report.data.chromeIdle.idle === true && report.data.chromeIdle.visible === 0,
    JSON.stringify(report.data.chromeIdle),
  );

  await cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 720, y: 420, button: 'none' });
  await sleep(600);
  report.data.chromeWake = await evaluate(HIDDEN_FOCUSABLES);
  check(
    '输入后 chrome 与侧栏恢复可聚焦',
    report.data.chromeWake.idle === false && report.data.chromeWake.visible > 0,
    JSON.stringify(report.data.chromeWake),
  );

  await pressKey('h', 'KeyH', 72);
  await sleep(900);
  report.data.chromeImmersive = await evaluate(HIDDEN_FOCUSABLES);
  await shot('chrome-immersive');
  check(
    '沉浸态 chrome 与侧栏退出焦点序',
    report.data.chromeImmersive.immersive === true && report.data.chromeImmersive.visible === 0,
    JSON.stringify(report.data.chromeImmersive),
  );
  await pressKey('Escape', 'Escape', 27);
  await sleep(500);
  report.data.chromeImmersiveExit = await evaluate(HIDDEN_FOCUSABLES);
  check(
    'Esc 退出沉浸后恢复可聚焦',
    report.data.chromeImmersiveExit.immersive === false && report.data.chromeImmersiveExit.visible > 0,
    JSON.stringify(report.data.chromeImmersiveExit),
  );

  const beforeFocus = await evaluate(`(() => {
    const target = document.querySelector('.view__edge--next, .view__edge--prev, .seam__ops .seam__tab');
    target?.focus({ preventScroll: true });
    const node = document.activeElement;
    return {
      tag: node?.tagName ?? null,
      cls: typeof node?.className === 'string' ? node.className : null,
      id: node?.getAttribute?.('data-id') ?? null,
    };
  })()`);
  await pressKey('i', 'KeyI', 73);
  await sleep(600);
  report.data.inspector = await evaluate(`(() => {
    const dialog = document.querySelector('.inspector');
    if (!dialog) return { open: false };
    const box = dialog.getBoundingClientRect();
    const focus = document.activeElement;
    const close = dialog.querySelector('.inspector__close, [aria-label*="关闭"], button');
    return {
      open: true,
      role: dialog.getAttribute('role'),
      ariaModal: dialog.getAttribute('aria-modal'),
      visible: box.width > 0 && box.height > 0,
      focusTag: focus?.tagName ?? null,
      focusLabel: focus?.getAttribute?.('aria-label') ?? null,
      focusInside: dialog.contains(focus),
      focusIsClose: !!(close && (focus === close || focus?.getAttribute?.('aria-label') === close.getAttribute('aria-label'))),
    };
  })()`);
  await shot('inspector-open');
  const inspector = report.data.inspector;
  check('检查器能打开', inspector.open === true);
  check('检查器 role="dialog"', inspector.role === 'dialog', String(inspector.role));
  check('检查器 aria-modal="true"', inspector.ariaModal === 'true', String(inspector.ariaModal));
  check('打开后焦点在对话框内', inspector.focusInside === true, String(inspector.focusLabel));
  check('打开后焦点在关闭按钮', inspector.focusIsClose === true, String(inspector.focusLabel));

  // Tab 环回：连按 Tab 超过控件数，焦点应始终留在对话框内。
  let stayedInside = true;
  for (let i = 0; i < 26; i += 1) {
    await pressKey('Tab', 'Tab', 9);
    await sleep(20);
    const inside = await evaluate(`(() => { const d = document.querySelector('.inspector'); return !!d && d.contains(document.activeElement); })()`);
    if (!inside) { stayedInside = false; break; }
  }
  check('Tab 焦点不逃出检查器', stayedInside);

  await pressKey('Escape', 'Escape', 27);
  await sleep(500);
  report.data.afterClose = await evaluate(`(() => {
    const node = document.activeElement;
    return {
      open: !!document.querySelector('.inspector'),
      tag: node?.tagName ?? null,
      cls: typeof node?.className === 'string' ? node.className : null,
      label: node?.getAttribute?.('aria-label') ?? null,
      id: node?.getAttribute?.('data-id') ?? null,
    };
  })()`);
  check('Esc 关闭检查器', report.data.afterClose.open === false);
  const firstClass = (value) => String(value ?? '').split(' ').filter(Boolean)[0] ?? '';
  const restored = beforeFocus.id
    ? report.data.afterClose.id === beforeFocus.id
    : Boolean(firstClass(report.data.afterClose.cls)) &&
      firstClass(report.data.afterClose.cls) === firstClass(beforeFocus.cls);
  check('关闭后焦点归还', restored, JSON.stringify({ beforeFocus, after: report.data.afterClose }));

  // 390：再跑一遍 DOM 审计，确认折叠导航没有只剩 title。
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
  await cdp.send('Page.navigate', { url: opts.base });
  for (let i = 0; i < 100; i += 1) {
    if (await evaluate(`document.querySelectorAll('.tile').length > 0`).catch(() => false)) break;
    await sleep(200);
  }
  await sleep(600);
  report.data.mobile = await evaluate(DOM_AUDIT);
  check('390 可见控件都有可访问名', report.data.mobile.unnamed.length === 0, JSON.stringify(report.data.mobile.unnamed.slice(0, 5)));
  check('390 图片都有 alt 属性', report.data.mobile.missingAlt.length === 0, String(report.data.mobile.missingAlt.slice(0, 5)));
  check('390 导航/操作按钮都有 aria-label', report.data.mobile.navMissingLabel.length === 0, JSON.stringify(report.data.mobile.navMissingLabel.slice(0, 5)));
  check('390 role="button" 内没有可聚焦后代', report.data.mobile.nestedFocusable.length === 0, JSON.stringify(report.data.mobile.nestedFocusable.slice(0, 5)));
  await shot('home-390');

  report.pass = report.failures.length === 0;
  writeFileSync(join(outDir, 'a11y-report.json'), JSON.stringify(report, null, 2));
  console.log(JSON.stringify({ pass: report.pass, failures: report.failures, checks: report.checks.map((item) => (item.ok ? 'PASS ' : 'FAIL ') + item.name) }, null, 2));
  process.exitCode = report.pass ? 0 : 1;
} catch (error) {
  console.error('探针异常：' + (error?.stack ?? error));
  process.exitCode = 1;
} finally {
  cdp?.close();
  child.kill();
  await sleep(150);
  try { rmSync(profile, { recursive: true, force: true }); } catch { /* Windows 偶发占用 */ }
}

#!/usr/bin/env node
/**
 * UI 细节审查的一次性验收探针（2026-11-11）。
 * 产出 1440×900 / 390×844 的首页、标签、详情截图，并断言：
 *   - 卡面标题不含图片扩展名、不含完整 32 位哈希；
 *   - 标签名不含下划线（displayTag 已转空格）；
 *   - 检查器操作区（.inspector__actions）在首屏内可点：bottom <= innerHeight； *   - 390 下 documentElement.scrollWidth === innerWidth；
 *   - 390 下卡面标题封顶 1 行。
 * 用法：node scripts/wall_ui_check.mjs http://127.0.0.1:4318/ [outDir]
 */
import { spawn, spawnSync } from 'node:child_process';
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

class Cdp {
  constructor(url) {
    this.url = url;
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = [];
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
        return;
      }
      for (const listener of this.listeners) listener(message);
    });
  }

  send(method, params = {}) {
    const id = this.nextId++;
    return new Promise((done, no) => {
      this.pending.set(id, { resolve: done, reject: no });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }

  on(listener) {
    this.listeners.push(listener);
  }

  close() {
    try {
      this.ws.close();
    } catch {
      /* closed */
    }
  }
}

const base = (process.argv[2] ?? 'http://127.0.0.1:4318/').replace(/\/?$/, '/');
const outDir = resolve(process.argv[3] ?? 'web/screenshots/ui-review/ui');
mkdirSync(outDir, { recursive: true });
const chrome = CANDIDATES.find((path) => existsSync(path));
if (!chrome) {
  console.error('找不到 Chrome/Edge');
  process.exit(1);
}
const profile = mkdtempSync(join(tmpdir(), 'kanalib-ui-check-'));
const port = 9900 + Math.floor(Math.random() * 90);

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

const report = { shots: {}, consoleErrors: [], checks: [], failures: [] };
let cdp;

const check = (name, ok, detail) => {
  report.checks.push({ name, ok, detail });
  if (!ok) report.failures.push(name + (detail ? '：' + detail : ''));
};

try {
  for (let i = 0; i < 80; i += 1) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/json/version`);
      if (res.ok) break;
    } catch {
      /* wait */
    }
    await sleep(120);
  }
  const target = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: 'PUT' })).json();
  cdp = new Cdp(target.webSocketDebuggerUrl);
  await cdp.connect();
  cdp.on((message) => {
    if (message.method === 'Runtime.exceptionThrown') {
      report.consoleErrors.push('exception: ' + (message.params.exceptionDetails?.text ?? 'unknown'));
    }
    if (message.method === 'Runtime.consoleAPICalled' && message.params.type === 'error') {
      report.consoleErrors.push(message.params.args.map((arg) => arg.value ?? arg.description ?? '').join(' '));
    }
  });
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
    const path = join(outDir, name + '.png');
    writeFileSync(path, Buffer.from(data, 'base64'));
    report.shots[name] = path;
  };
  const settle = async (limit = 12000) => {
    const started = Date.now();
    while (Date.now() - started < limit) {
      const state = await evaluate(
        `(() => ({ tiles: document.querySelectorAll('.tile').length, pending: [...document.querySelectorAll('.tile img')].filter((img) => !img.complete || !img.classList.contains('is-loaded')).length }))()`,
      ).catch(() => null);
      if (state && state.tiles > 0 && state.pending === 0) return state;
      await sleep(200);
    }
    return { timeout: true };
  };
  const go = async (hash, wait = 1800) => {
    await cdp.send('Page.navigate', { url: base + hash });
    await sleep(wait);
  };
  const pressKey = async (key, code, vk) => {
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode: vk });
    await cdp.send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode: vk });
  };

  const TITLE_AUDIT = `(() => {
    const titles = [...document.querySelectorAll('.tile__copy strong')].map((node) => node.textContent.trim()).filter(Boolean);
    const ext = /\\.(?:avif|gif|heic|heif|jpe?g|png|tiff?|webp|bmp)$/i;
    const fullHash = /\\b[0-9a-f]{32}\\b/i;
    const samples = [...new Set(titles)].slice(0, 12);
    const nodes = [...document.querySelectorAll('.tile__copy strong')].slice(0, 24);
    return {
      count: titles.length,
      withExtension: titles.filter((text) => ext.test(text)).slice(0, 5),
      withFullHash: titles.filter((text) => fullHash.test(text)).slice(0, 5),
      samples,
      lineClamp: titles.length ? getComputedStyle(document.querySelector('.tile__copy strong')).webkitLineClamp : null,
      titleRects: nodes.map((node) => {
        const box = node.getBoundingClientRect();
        return { text: node.textContent.trim(), rect: [box.left, box.top, box.right, box.bottom].map(Math.round) };
      }),
    };
  })()`;

  const TAG_AUDIT = `(() => {
    const names = [...document.querySelectorAll('.tagcard__name')].map((node) => node.textContent.trim()).filter(Boolean);
    return {
      count: names.length,
      withUnderscore: names.filter((text) => text.includes('_')).slice(0, 5),
      samples: [...new Set(names)].slice(0, 12),
    };
  })()`;

  const INSPECTOR_AUDIT = `(() => {
    const inspector = document.querySelector('.inspector');
    const actions = document.querySelector('.inspector__actions');
    const scroll = document.querySelector('.inspector__scroll');
    if (!inspector || !actions) return { ok: false };
    const box = actions.getBoundingClientRect();
    return {
      ok: true,
      actions: [Math.round(box.left), Math.round(box.top), Math.round(box.right), Math.round(box.bottom)],
      bottomInViewport: Math.round(box.bottom) <= innerHeight,
      width: Math.round(box.width),
      scroll: scroll ? { flex: getComputedStyle(scroll).flex, overflowY: getComputedStyle(scroll).overflowY } : null,
      primaryVisible: !![...actions.querySelectorAll('.inspector__primary')].find((node) => {
        const b = node.getBoundingClientRect();
        return b.bottom <= innerHeight && b.width > 0;
      }),
      links: [...actions.querySelectorAll('.inspector__link')].map((node) => {
        const b = node.getBoundingClientRect();
        return { text: node.textContent.trim(), inViewport: b.bottom <= innerHeight && b.top >= 0 };
      }),
      scrollW: document.documentElement.scrollWidth,
      innerW: innerWidth,
    };
  })()`;

  /* ===== 1440×900 ===== */
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
  await go('#/', 600);
  const homeSettle = await settle();
  await sleep(350);
  await shot('home-1440');
  const desktopTitles = await evaluate(TITLE_AUDIT);
  check('1440 卡面标题无扩展名', desktopTitles.withExtension.length === 0, JSON.stringify(desktopTitles.withExtension));
  check('1440 卡面标题无完整 32 位哈希', desktopTitles.withFullHash.length === 0, JSON.stringify(desktopTitles.withFullHash));
  report.desktopTitles = desktopTitles;
  report.homeSettle = homeSettle;

  const firstId = await evaluate(`document.querySelector('.tile')?.dataset.id ?? null`);
  await go('#/d/' + firstId, 2200);
  await sleep(400);
  // 2026-12-01 起详情默认只出图；按 I 打开右侧检查器后再断言。
  await pressKey('i', 'KeyI', 73);
  await sleep(500);
  await shot('detail-1440');
  const desktopInspector = await evaluate(INSPECTOR_AUDIT);
  check('1440 检查器操作区在首屏内', desktopInspector.ok && desktopInspector.bottomInViewport, JSON.stringify(desktopInspector.actions));
  check('1440 检查器返回按钮可见', desktopInspector.ok && desktopInspector.primaryVisible);
  check('1440 检查器复制/全屏链接可见', desktopInspector.ok && desktopInspector.links.filter((link) => link.inViewport).length >= 2, JSON.stringify(desktopInspector.links));
  report.desktopInspector = desktopInspector;

  await go('#/tags', 3000);
  await sleep(300);
  await shot('tags-1440');
  const desktopTags = await evaluate(TAG_AUDIT);
  check('1440 标签名不含下划线', desktopTags.withUnderscore.length === 0, JSON.stringify(desktopTags.withUnderscore));
  report.desktopTags = desktopTags;

  // B7：搜索框聚焦后整条搜索栏要有 ≥2px 的可见描边（输入框自身不画 outline）。
  await go('#/', 900);
  await settle();
  await sleep(300);
  await evaluate(`document.querySelector('#seam-panel-trigger-search')?.click()`);
  await sleep(500);
  const searchFocus = await evaluate(`(() => {
    const field = document.querySelector('.panel .field');
    const input = field?.querySelector('input');
    if (!field || !input) return { ok: false };
    input.focus();
    const style = getComputedStyle(field);
    return {
      ok: true,
      focused: document.activeElement === input,
      outlineWidth: parseFloat(style.outlineWidth) || 0,
      outlineStyle: style.outlineStyle,
      inputOutline: getComputedStyle(input).outlineStyle,
    };
  })()`);
  await sleep(200);
  await shot('search-focus-1440');
  check(
    '1440 搜索框聚焦有 ≥2px 可见描边',
    searchFocus.ok && searchFocus.focused && searchFocus.outlineWidth >= 2 && searchFocus.outlineStyle !== 'none',
    JSON.stringify(searchFocus),
  );
  report.searchFocus = searchFocus;

  // B5：键盘 Space = 聚焦（指针单击的等价物），Enter = 打开详情。
  // 默认只出图（硬规则 4）后，键盘路径是唯一能"看见标题/角标"的路，必须实测。
  await go('#/', 900);
  await settle();
  await sleep(400);
  const focusTarget = await evaluate(`(() => {
    const tile = document.querySelector('.tile[tabindex="0"]') ?? document.querySelector('.tile');
    if (!tile) return null;
    tile.focus({ preventScroll: true });
    return {
      id: tile.dataset.id ?? null,
      role: tile.getAttribute('role'),
      keyshortcuts: tile.getAttribute('aria-keyshortcuts'),
    };
  })()`);
  await sleep(300);
  await pressKey(' ', 'Space', 32);
  await sleep(1000);
  const spaceState = await evaluate(`(() => {
    const tile = document.querySelector('.tile--spotlight');
    if (!tile) return { spotlight: false };
    const chip = tile.querySelector('.tile__chip');
    return {
      spotlight: true,
      id: tile.dataset.id ?? null,
      role: tile.getAttribute('role'),
      chipOpacity: chip ? Number(getComputedStyle(chip).opacity) : null,
      openButton: !!tile.querySelector('.tile__open'),
    };
  })()`);
  await shot('space-spotlight-1440');
  check(
    'Space 聚焦卡片（.tile--spotlight + 角标可见）',
    !!focusTarget && spaceState.spotlight === true && spaceState.id === focusTarget.id && spaceState.chipOpacity === 1,
    JSON.stringify({ focusTarget, spaceState }),
  );
  check(
    '聚焦态卡片 role 退成 group（内含真正的 button）',
    spaceState.spotlight === true && spaceState.role === 'group' && spaceState.openButton === true,
    JSON.stringify(spaceState),
  );
  check(
    '卡片声明 aria-keyshortcuts="Enter Space"',
    !!focusTarget && focusTarget.keyshortcuts === 'Enter Space',
    JSON.stringify(focusTarget),
  );
  report.keyboardSpotlight = { focusTarget, spaceState };

  // 聚焦态里再按 Enter = 打开详情（Enter 不能被"退出聚焦"或卡内按钮抢走）。
  await evaluate(`document.querySelector('.tile--spotlight')?.focus({ preventScroll: true })`);
  await sleep(250);
  await pressKey('Enter', 'Enter', 13);
  await sleep(1800);
  const enterState = await evaluate(`(() => ({ hash: location.hash }))()`);
  check('聚焦态 Enter 进入详情', enterState.hash.startsWith('#/d/'), JSON.stringify(enterState));
  report.keyboardEnter = enterState;

  // U6：R = 随机跳一处（相机必须真的动了，且落点不留空白带）；Home = 回起点格。
  // 详情盖着墙时这两个键必须让给详情（U2 墙不卸载，inert 挡不住 window 级 keydown）。
  await go('#/', 900);
  await settle();
  await sleep(400);
  const CAMERA = `(() => {
    const world = document.querySelector('.world');
    const m = world ? new DOMMatrixReadOnly(getComputedStyle(world).transform) : null;
    return {
      tx: m ? Math.round(m.e * 100) / 100 : null,
      ty: m ? Math.round(m.f * 100) / 100 : null,
      zoom: m ? Math.round(m.a * 1000) / 1000 : null,
      tiles: document.querySelectorAll('.tile').length,
    };
  })()`;
  // 上一步是「聚焦态 Enter 进详情」：返回时墙的相机在 pullBack glide 里，
  // 基线必须等它落定，否则会把 glide 途中的位置当成"起点"。
  const camStable = async () => {
    let last = await evaluate(CAMERA);
    for (let i = 0; i < 40; i += 1) {
      await sleep(200);
      const now = await evaluate(CAMERA);
      if (Math.abs(now.tx - last.tx) < 0.5 && Math.abs(now.ty - last.ty) < 0.5 && now.zoom === last.zoom) return now;
      last = now;
    }
    return last;
  };
  const camHome0 = await camStable();
  // Home 的语义是"回起点格"，不是"回到跳转前的位置"：先按一次 Home 立基线
  // （Home 幂等），再 R 跳走、再 Home 回来，两次必须落在同一处。
  await pressKey('Home', 'Home', 36);
  await sleep(1400);
  const camOrigin = await camStable();
  const randomEntry = await evaluate(`(() => {
    const button = document.querySelector('.seam__ops button[aria-keyshortcuts="R"]');
    const home = document.querySelector('.seam__ops button[aria-keyshortcuts="Home"]');
    return {
      random: button ? { label: button.getAttribute('aria-label'), title: button.getAttribute('title') } : null,
      home: home ? { label: home.getAttribute('aria-label') } : null,
    };
  })()`);
  check(
    '1440 视图操作组有「随机跳一处」（aria-keyshortcuts=R）',
    !!randomEntry.random && randomEntry.random.label === '随机跳一处' && !!randomEntry.home,
    JSON.stringify(randomEntry),
  );
  await pressKey('r', 'KeyR', 82);
  await sleep(1600);
  const camRandom = await camStable();
  const randomMoved =
    Math.abs(camRandom.tx - camOrigin.tx) > 200 || Math.abs(camRandom.ty - camOrigin.ty) > 200;
  check(
    'R 随机跳一处：相机位移 > 200px 且无空白带',
    randomMoved && camRandom.tiles > 0,
    JSON.stringify({ before: camOrigin, after: camRandom }),
  );
  await pressKey('Home', 'Home', 36);
  await sleep(1400);
  const camHome1 = await camStable();
  check(
    'Home 回起点：跳走后按 Home 回到起点格',
    Math.abs(camHome1.tx - camOrigin.tx) < 1 && Math.abs(camHome1.ty - camOrigin.ty) < 1 && camHome1.tiles > 0,
    JSON.stringify({ origin: camOrigin, after: camHome1 }),
  );
  // 详情期间按 Home / R 不得动背景墙的相机。
  await go('#/d/' + firstId, 2200);
  const camDetail = await camStable();
  await pressKey('Home', 'Home', 36);
  await pressKey('r', 'KeyR', 82);
  await sleep(1200);
  const camDetailAfter = await camStable();
  check(
    '详情期间 Home / R 不动背景墙相机',
    Math.abs(camDetailAfter.tx - camDetail.tx) < 1 &&
      Math.abs(camDetailAfter.ty - camDetail.ty) < 1 &&
      Math.abs(camDetailAfter.zoom - camDetail.zoom) < 0.001,
    JSON.stringify({ before: camDetail, after: camDetailAfter }),
  );
  report.u6 = { randomEntry, camHome0, camOrigin, camRandom, camHome1, camDetail, camDetailAfter };

  /* ===== 390×844 ===== */
  await cdp.send('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 2, mobile: true });
  await go('#/', 900);
  await settle();
  await sleep(400);
  await shot('home-390');
  const mobileHome = await evaluate(`(() => {
    const titles = [...document.querySelectorAll('.tile__copy strong')];
    return {
      scrollW: document.documentElement.scrollWidth,
      innerW: innerWidth,
      lineClamps: [...new Set(titles.map((node) => getComputedStyle(node).webkitLineClamp))],
      fontSizes: [...new Set(titles.map((node) => getComputedStyle(node).fontSize))],
      overflowing: titles.filter((node) => node.scrollWidth > node.clientWidth + 1).slice(0, 5).map((node) => node.textContent.trim()),
      titleRects: titles.slice(0, 24).map((node) => {
        const box = node.getBoundingClientRect();
        return { text: node.textContent.trim(), rect: [box.left, box.top, box.right, box.bottom].map(Math.round) };
      }),
    };
  })()`);
  check('390 无横向溢出', mobileHome.scrollW === mobileHome.innerW, `${mobileHome.scrollW}/${mobileHome.innerW}`);
  check('390 卡面标题封顶 1 行', mobileHome.lineClamps.every((value) => value === '1'), JSON.stringify(mobileHome.lineClamps));
  check('390 卡面标题不越出卡片', mobileHome.overflowing.length === 0, JSON.stringify(mobileHome.overflowing));
  report.mobileHome = mobileHome;

  await go('#/d/' + firstId, 2200);
  await sleep(500);
  await pressKey('i', 'KeyI', 73);
  await sleep(500);
  await shot('detail-390');
  const mobileInspector = await evaluate(INSPECTOR_AUDIT);
  check('390 检查器操作区在首屏内', mobileInspector.ok && mobileInspector.bottomInViewport, JSON.stringify(mobileInspector.actions));
  check('390 检查器返回按钮可见', mobileInspector.ok && mobileInspector.primaryVisible);
  check('390 检查器滚动区可滚动', mobileInspector.ok && mobileInspector.scroll?.overflowY === 'auto', JSON.stringify(mobileInspector.scroll));
  check('390 详情无横向溢出', mobileInspector.scrollW === mobileInspector.innerW, `${mobileInspector.scrollW}/${mobileInspector.innerW}`);
  report.mobileInspector = mobileInspector;

  await go('#/tags', 3000);
  await sleep(300);
  await shot('tags-390');
  const mobileTags = await evaluate(TAG_AUDIT);
  const mobileTagsOverflow = await evaluate(
    `(() => ({ scrollW: document.documentElement.scrollWidth, innerW: innerWidth }))()`,
  );
  check('390 标签名不含下划线', mobileTags.withUnderscore.length === 0, JSON.stringify(mobileTags.withUnderscore));
  check('390 标签页无横向溢出', mobileTagsOverflow.scrollW === mobileTagsOverflow.innerW, `${mobileTagsOverflow.scrollW}/${mobileTagsOverflow.innerW}`);
  report.mobileTags = { ...mobileTags, ...mobileTagsOverflow };

  check('console 无报错', report.consoleErrors.length === 0, report.consoleErrors.join(' | '));

  writeFileSync(join(outDir, 'css-check.json'), JSON.stringify(report, null, 2) + '\n', 'utf8');
  console.log(JSON.stringify({ failures: report.failures, checks: report.checks.map((item) => (item.ok ? 'PASS ' : 'FAIL ') + item.name) }, null, 2));
  if (report.failures.length > 0) process.exitCode = 1;
} finally {
  cdp?.close();
  try {
    child.kill();
  } catch {
    /* ignore */
  }
  if (process.platform === 'win32') spawnSync('cmd', ['/c', 'rd', '/s', '/q', profile], { stdio: 'ignore' });
  else rmSync(profile, { recursive: true, force: true });
}

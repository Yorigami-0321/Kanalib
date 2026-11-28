#!/usr/bin/env node
/**
 * P2 打磨回归探针：沉浸模式、检查器降噪、最近搜索、排序摘要与访客文案。
 *
 * 用法（先在 web/ 里起 preview）：
 *   node scripts/wall_probe_p2_polish.mjs --base http://127.0.0.1:4273/
 *
 * 退出码：0 通过；1 断言失败；2 环境问题。
 */
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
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
  const response = await fetch(`http://127.0.0.1:${port}/json/new?${encodeURIComponent(url)}`, {
    method: 'PUT',
  });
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

function firstId(dataRoot) {
  try {
    const index = JSON.parse(readFileSync(join(dataRoot, 'index.json'), 'utf8'));
    const shard = JSON.parse(readFileSync(join(dataRoot, index.shards[0].path), 'utf8'));
    return shard.items[0].id;
  } catch {
    return null;
  }
}

async function main() {
  const raw = arg('base', 'http://127.0.0.1:4273/');
  const base = raw.endsWith('/') ? raw : raw + '/';
  const out = arg('out', '');
  const dataRoot = arg('data', 'D:/Code/Kanalib/web/public/data');
  const id = firstId(dataRoot);
  if (!id) {
    console.error('读不到数据 id');
    process.exit(2);
  }
  const chrome = CANDIDATES.find((path) => existsSync(path));
  if (!chrome) {
    console.error('找不到 Chrome/Edge');
    process.exit(2);
  }

  const profile = mkdtempSync(join(tmpdir(), 'kanalib-p2-'));
  const port = 10700 + Math.floor(Math.random() * 300);
  const child = spawn(
    chrome,
    [
      '--headless=new',
      `--remote-debugging-port=${port}`,
      `--user-data-dir=${profile}`,
      '--no-first-run',
      '--no-default-browser-check',
      '--disable-extensions',
      '--disable-gpu',
      '--no-sandbox',
      '--hide-scrollbars',
      '--window-size=1440,900',
      'about:blank',
    ],
    { stdio: 'ignore' },
  );

  const report = { base, id, checks: {}, consoleErrors: [], passed: false };
  let cdp = null;
  try {
    await waitForDevtools(port);
    const target = await newTarget(port, 'about:blank');
    cdp = new Cdp(target.webSocketDebuggerUrl);
    await cdp.connect();
    cdp.on((message) => {
      if (message.method === 'Runtime.exceptionThrown') {
        report.consoleErrors.push('exception: ' + (message.params.exceptionDetails?.text ?? 'unknown'));
      } else if (message.method === 'Runtime.consoleAPICalled' && message.params.type === 'error') {
        report.consoleErrors.push(
          message.params.args.map((item) => item.value ?? item.description ?? '').join(' '),
        );
      }
    });
    await cdp.send('Page.enable');
    await cdp.send('Runtime.enable');
    await cdp.send('Emulation.setFocusEmulationEnabled', { enabled: true });

    const evaluate = async (expression) => {
      const result = await cdp.send('Runtime.evaluate', {
        expression,
        returnByValue: true,
        awaitPromise: true,
      });
      if (result.exceptionDetails) {
        throw new Error(
          '页面脚本异常：' +
            (result.exceptionDetails.exception?.description ?? result.exceptionDetails.text),
        );
      }
      return result.result?.value;
    };

    const setViewport = async (width, height, mobile, scale = 1) => {
      await cdp.send('Emulation.setDeviceMetricsOverride', {
        width,
        height,
        deviceScaleFactor: scale,
        mobile,
      });
    };

    const navigate = async (hash, waitMs = 900) => {
      await cdp.send('Page.navigate', { url: base + hash });
      await sleep(waitMs);
    };

    const waitFor = async (expression, timeoutMs = 10000) => {
      const deadline = Date.now() + timeoutMs;
      while (Date.now() < deadline) {
        if (await evaluate(expression)) return true;
        await sleep(200);
      }
      return false;
    };

    const pressKey = (key) =>
      evaluate(`window.dispatchEvent(new KeyboardEvent('keydown', {
        key: ${JSON.stringify(key)},
        bubbles: true,
        cancelable: true,
      }))`);

    // ---- 桌面详情：检查器降噪 ----
    await setViewport(1440, 900, false);
    await navigate('#/d/' + encodeURIComponent(id));
    await waitFor(`Boolean(document.querySelector('article.view--detail'))`);
    await sleep(900);

    report.checks.inspector = await evaluate(`(() => {
      const more = document.querySelector('details.inspector__more');
      const related = document.querySelector('#inspector-similar');
      const chips = [...document.querySelectorAll('.inspector__chip')];
      const styleWords = ['风格', '元信息', '其他'];
      const labels = [...document.querySelectorAll('.inspector__taggroup-label')]
        .map((node) => node.textContent.trim());
      return {
        moreExists: Boolean(more),
        moreOpen: more ? more.open : null,
        moreSummary: more?.querySelector('summary')?.textContent?.replace(/\\s+/g, ' ').trim() ?? null,
        moreChips: more ? more.querySelectorAll('.inspector__chip').length : 0,
        moreVisible: more ? more.getClientRects().length > 0 : false,
        primaryChips: chips.filter((chip) => !chip.closest('.inspector__more')).length,
        toggleLabel: document.querySelector('.inspector__toggle')?.textContent?.trim() ?? null,
        related: related?.textContent?.trim() ?? null,
        hasStyleMetaGroup: labels.some((label) => styleWords.includes(label)),
      };
    })()`);

    // 详情页的搜索面板：Esc 只关面板，不应顺手退出详情。
    await evaluate(`document.getElementById('seam-panel-trigger-search')?.click()`);
    await sleep(300);
    report.checks.panelEscape = {
      opened: await evaluate(`Boolean(document.querySelector('#seam-panel'))`),
    };
    await evaluate(`document.dispatchEvent(new KeyboardEvent('keydown', {
      key: 'Escape',
      bubbles: true,
      cancelable: true,
    }))`);
    await sleep(300);
    Object.assign(
      report.checks.panelEscape,
      await evaluate(`(() => ({
        panelOpen: Boolean(document.querySelector('#seam-panel')),
        inDetail: Boolean(document.querySelector('article.view--detail')),
      }))()`),
    );

    // ---- 桌面沉浸模式 ----
    report.checks.desktopStart = await evaluate(`(() => {
      const stage = document.querySelector('.view__stage');
      const inspector = document.querySelector('.inspector');
      const rect = stage?.getBoundingClientRect() ?? null;
      return {
        left: rect ? Math.round(rect.left) : null,
        width: rect ? Math.round(rect.width) : null,
        inspectorVisible: inspector ? getComputedStyle(inspector).visibility : null,
      };
    })()`);

    await pressKey('h');
    await sleep(600);
    report.checks.desktopImmersive = await evaluate(`(() => {
      const app = document.querySelector('.app');
      const stage = document.querySelector('.view__stage');
      const rail = document.querySelector('.seam.rail');
      const inspector = document.querySelector('.inspector');
      const exit = document.querySelector('.view__immersive-exit');
      const rect = stage?.getBoundingClientRect() ?? null;
      return {
        classOn: app?.classList.contains('is-immersive') ?? false,
        left: rect ? Math.round(rect.left) : null,
        width: rect ? Math.round(rect.width) : null,
        railVisibility: rail ? getComputedStyle(rail).visibility : null,
        inspectorVisibility: inspector ? getComputedStyle(inspector).visibility : null,
        exitExists: Boolean(exit),
        exitText: exit?.textContent?.trim() ?? null,
        activeClass: document.activeElement?.className ?? null,
      };
    })()`);

    await pressKey('Escape');
    await sleep(500);
    report.checks.escapeRestores = await evaluate(`(() => {
      const app = document.querySelector('.app');
      const stage = document.querySelector('.view__stage');
      const inspector = document.querySelector('.inspector');
      const rect = stage?.getBoundingClientRect() ?? null;
      return {
        classOn: app?.classList.contains('is-immersive') ?? false,
        inDetail: Boolean(document.querySelector('article.view--detail')),
        left: rect ? Math.round(rect.left) : null,
        inspectorVisibility: inspector ? getComputedStyle(inspector).visibility : null,
        activeClass: document.activeElement?.className ?? null,
      };
    })()`);

    await evaluate(`document.querySelector('.seam__ops--detail button[title^="沉浸模式"]')?.click()`);
    await sleep(500);
    const buttonOn = await evaluate(
      `document.querySelector('.app')?.classList.contains('is-immersive') ?? false`,
    );
    await evaluate(`document.querySelector('.view__immersive-exit')?.click()`);
    await sleep(400);
    report.checks.buttonToggle = {
      on: buttonOn,
      off: await evaluate(
        `!(document.querySelector('.app')?.classList.contains('is-immersive') ?? false)`,
      ),
    };

    // ---- 更多标签展开 ----
    report.checks.moreExpanded = await evaluate(`(() => {
      const more = document.querySelector('details.inspector__more');
      if (!more) return { before: 0, after: 0, open: null };
      const visible = () => [...more.querySelectorAll('.inspector__chip')]
        .filter((chip) => chip.checkVisibility
          ? chip.checkVisibility()
          : chip.getClientRects().length > 0).length;
      const before = visible();
      more.querySelector('summary')?.click();
      return {
        before,
        after: visible(),
        open: more.open,
        visible: more.getBoundingClientRect().height > 0,
      };
    })()`);

    // ---- 搜索：最近搜索 + 排序摘要 ----
    await navigate('#/');
    await waitFor(`document.querySelectorAll('.tile').length > 0`);
    await sleep(500);
    await evaluate(`document.getElementById('seam-panel-trigger-search')?.click()`);
    await sleep(250);
    await evaluate(`(() => {
      const input = document.querySelector('.panel .field input');
      if (!input) return;
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
      setter.call(input, '1girl');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await sleep(300);
    await evaluate(`(() => {
      const input = document.querySelector('.panel .field input');
      input?.dispatchEvent(new KeyboardEvent('keydown', {
        key: 'Enter',
        isComposing: true,
        bubbles: true,
        cancelable: true,
      }));
    })()`);
    await sleep(200);
    report.checks.recent = {
      imeKeepsPanel: await evaluate(`Boolean(document.querySelector('#seam-panel'))`),
    };
    await evaluate(`(() => {
      const buttons = [...document.querySelectorAll('.panel__actions .ghost')];
      buttons.find((node) => node.textContent.trim() === '查看结果')?.click();
    })()`);
    await sleep(300);
    await evaluate(`document.getElementById('seam-panel-trigger-search')?.click()`);
    await sleep(250);
    await evaluate(`(function () {
      const clear = [...document.querySelectorAll('.panel__actions .ghost')]
        .find((node) => node.textContent.trim() === '清空');
      clear?.click();
    })()`);
    await sleep(300);
    Object.assign(report.checks.recent, await evaluate(`(() => {
      const chips = [...document.querySelectorAll('.panel__chip')].map((node) => node.textContent.trim());
      return {
        chips,
        stored: JSON.parse(localStorage.getItem('kanalib.search.recent') || '[]'),
      };
    })()`));
    await evaluate(`document.querySelector('.panel__chip')?.click()`);
    await sleep(300);
    report.checks.recent.chipApplied = await evaluate(
      `document.querySelector('.panel .field input')?.value ?? null`,
    );
    await pressKey('Escape');
    await sleep(200);

    await evaluate(`document.getElementById('seam-panel-trigger-sort')?.click()`);
    await sleep(250);
    report.checks.sortPanel = await evaluate(`(() => {
      const panel = document.querySelector('.panel');
      return {
        summary: panel?.querySelector('.panel__hint')?.textContent?.trim() ?? null,
        rows: panel ? panel.querySelectorAll('.list__row').length : 0,
      };
    })()`);
    await evaluate(`(function () {
      const row = [...document.querySelectorAll('.panel .list__row')]
        .find((node) => node.textContent.includes('发布时间'));
      row?.click();
    })()`);
    await sleep(300);
    await evaluate(`document.getElementById('seam-panel-trigger-sort')?.click()`);
    await sleep(250);
    report.checks.sortChanged = await evaluate(`(() => {
      const panel = document.querySelector('.panel');
      const railTitle = document.getElementById('seam-panel-trigger-sort')?.title ?? null;
      return {
        summary: panel?.querySelector('.panel__hint')?.textContent?.trim() ?? null,
        railTitle,
        active: panel?.querySelector('.list__row.is-on')?.textContent?.trim() ?? null,
      };
    })()`);
    await pressKey('Escape');
    await sleep(200);

    // ---- 收藏空态：面向访客的文案 ----
    await navigate('#/fav', 1200);
    await waitFor(`Boolean(document.querySelector('.wall__note'))`, 8000);
    report.checks.favEmpty = await evaluate(`(() => {
      const note = document.querySelector('.wall__note');
      return {
        text: note?.textContent?.replace(/\\s+/g, ' ').trim() ?? null,
        hasWorkbench: note?.textContent?.includes('工作台') ?? false,
      };
    })()`);

    // ---- 移动沉浸：底栏与 sheet 一起退场 ----
    await setViewport(390, 844, true, 2);
    await navigate('#/d/' + encodeURIComponent(id), 1400);
    await waitFor(`Boolean(document.querySelector('article.view--detail'))`);
    await sleep(600);
    await pressKey('h');
    await sleep(600);
    report.checks.mobileImmersive = await evaluate(`(() => {
      const rail = document.querySelector('.seam.rail');
      const inspector = document.querySelector('.inspector');
      const view = document.querySelector('.view');
      const exit = document.querySelector('.view__immersive-exit');
      const rect = exit?.getBoundingClientRect() ?? null;
      return {
        railVisibility: rail ? getComputedStyle(rail).visibility : null,
        inspectorVisibility: inspector ? getComputedStyle(inspector).visibility : null,
        viewBottom: view ? Math.round(view.getBoundingClientRect().bottom) : null,
        viewportHeight: window.innerHeight,
        exitVisible: rect ? rect.width > 0 && rect.height > 0 : false,
        exitBottom: rect ? Math.round(rect.bottom) : null,
      };
    })()`);
    await pressKey('Escape');
    await sleep(500);
    report.checks.mobileRestored = await evaluate(`(() => {
      const rail = document.querySelector('.seam.rail');
      const inspector = document.querySelector('.inspector');
      return {
        inDetail: Boolean(document.querySelector('article.view--detail')),
        immersive: document.querySelector('.app')?.classList.contains('is-immersive') ?? false,
        railVisibility: rail ? getComputedStyle(rail).visibility : null,
        inspectorVisibility: inspector ? getComputedStyle(inspector).visibility : null,
      };
    })()`);

    await pressKey('h');
    await sleep(400);
    report.checks.leaveImmersive = {
      before: await evaluate(`(() => ({
        immersive: document.querySelector('.app')?.classList.contains('is-immersive') ?? false,
        inDetail: Boolean(document.querySelector('article.view--detail')),
      }))()`),
    };
    await evaluate('history.back()');
    await sleep(900);
    Object.assign(
      report.checks.leaveImmersive,
      await evaluate(`(() => ({
        hash: location.hash,
        immersive: document.querySelector('.app')?.classList.contains('is-immersive') ?? false,
        railVisibility: document.querySelector('.seam.rail')
          ? getComputedStyle(document.querySelector('.seam.rail')).visibility
          : null,
      }))()`),
    );
  } finally {
    if (cdp) cdp.close();
    try {
      child.kill();
    } catch {
      /* 已退出 */
    }
    hardDelete(profile);
  }

  const c = report.checks;
  report.passed =
    report.consoleErrors.length === 0 &&
    c.inspector.moreExists === true &&
    c.inspector.moreOpen === false &&
    c.inspector.moreSummary?.includes('更多标签') === true &&
    c.inspector.moreChips > 0 &&
    c.inspector.moreVisible === true &&
    c.inspector.primaryChips > 0 &&
    c.inspector.toggleLabel?.startsWith('展开') === true &&
    c.inspector.toggleLabel?.includes('全部') === false &&
    c.inspector.related !== null &&
    c.inspector.related !== '同标签' &&
    ['相关作品', '同分组', '相似'].includes(c.inspector.related) &&
    c.panelEscape.opened === true &&
    c.panelEscape.panelOpen === false &&
    c.panelEscape.inDetail === true &&
    c.desktopStart.left > 400 &&
    c.desktopImmersive.classOn === true &&
    c.desktopImmersive.left === 0 &&
    c.desktopImmersive.width === 1440 &&
    c.desktopImmersive.railVisibility === 'hidden' &&
    c.desktopImmersive.inspectorVisibility === 'hidden' &&
    c.desktopImmersive.exitExists === true &&
    c.desktopImmersive.exitText?.includes('退出') === true &&
    c.desktopImmersive.activeClass?.includes('view__immersive-exit') === true &&
    c.escapeRestores.classOn === false &&
    c.escapeRestores.inDetail === true &&
    c.escapeRestores.left === c.desktopStart.left &&
    c.escapeRestores.inspectorVisibility === 'visible' &&
    c.escapeRestores.activeClass?.includes('view--detail') === true &&
    c.buttonToggle.on === true &&
    c.buttonToggle.off === true &&
    c.moreExpanded.open === true &&
    c.moreExpanded.after > c.moreExpanded.before &&
    c.recent.imeKeepsPanel === true &&
    c.recent.chips.includes('1girl') &&
    c.recent.stored.includes('1girl') &&
    c.recent.chipApplied === '1girl' &&
    c.sortPanel.summary?.startsWith('当前：') === true &&
    c.sortPanel.rows === 4 &&
    c.sortChanged.summary?.includes('发布时间') === true &&
    c.sortChanged.railTitle?.includes('发布时间') === true &&
    c.sortChanged.active?.includes('发布时间') === true &&
    c.favEmpty.text?.includes('这个收藏夹还没有公开图片。') === true &&
    c.favEmpty.hasWorkbench === false &&
    c.mobileImmersive.railVisibility === 'hidden' &&
    c.mobileImmersive.inspectorVisibility === 'hidden' &&
    c.mobileImmersive.viewBottom === c.mobileImmersive.viewportHeight &&
    c.mobileImmersive.exitVisible === true &&
    c.mobileImmersive.exitBottom <= c.mobileImmersive.viewportHeight &&
    c.mobileRestored.inDetail === true &&
    c.mobileRestored.immersive === false &&
    c.mobileRestored.railVisibility === 'visible' &&
    c.mobileRestored.inspectorVisibility === 'visible' &&
    c.leaveImmersive.before.immersive === true &&
    c.leaveImmersive.before.inDetail === true &&
    c.leaveImmersive.hash.startsWith('#/d/') === false &&
    c.leaveImmersive.immersive === false &&
    c.leaveImmersive.railVisibility === 'visible';

  if (out) writeFileSync(out, JSON.stringify(report, null, 2));
  console.log(JSON.stringify({ passed: report.passed, checks: report.checks, errors: report.consoleErrors }));
  process.exit(report.passed ? 0 : 1);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});

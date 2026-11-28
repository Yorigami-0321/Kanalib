#!/usr/bin/env node
/**
 * P1 体验回归探针：发现性、搜索面板、卡片 roving、标签过滤、图片预算与详情语义。
 *
 * 用法（先在 web/ 里起 preview）：
 *   node scripts/wall_probe_p1_experience.mjs --base http://127.0.0.1:4273/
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

  const profile = mkdtempSync(join(tmpdir(), 'kanalib-p1-'));
  const port = 10400 + Math.floor(Math.random() * 300);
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

    // ---- 桌面首页 ----
    await setViewport(1440, 900, false);
    await navigate('#/');
    await waitFor(`document.querySelectorAll('.tile').length > 0`);
    await sleep(500);

    report.checks.shell = await evaluate(`(() => {
      const skip = document.querySelector('.skip-link');
      skip?.focus();
      const skipFocused = document.activeElement === skip;
      skip?.click();
      return {
        skipExists: Boolean(skip),
        skipFocused,
        activeAfterSkip: document.activeElement?.id ?? null,
        h1: [...document.querySelectorAll('h1')].map((node) => node.textContent.trim()),
      };
    })()`);

    report.checks.roving = await evaluate(`(() => {
      const tiles = [...document.querySelectorAll('.tile')];
      return {
        total: tiles.length,
        zero: tiles.filter((tile) => tile.getAttribute('tabindex') === '0').length,
        minus: tiles.filter((tile) => tile.getAttribute('tabindex') === '-1').length,
      };
    })()`);

    const arrowBefore = await evaluate(`(() => {
      const tiles = [...document.querySelectorAll('.tile')];
      const first = tiles.find((tile) => tile.getAttribute('tabindex') === '0') ?? tiles[0];
      if (!first) return null;
      first.focus({ preventScroll: true });
      const id = first.dataset.id;
      first.dispatchEvent(new KeyboardEvent('keydown', {
        key: 'ArrowRight',
        bubbles: true,
        cancelable: true,
      }));
      return id;
    })()`);
    await sleep(250);
    report.checks.arrow = await evaluate(`(() => {
      const active = document.activeElement;
      return active && active.classList.contains('tile')
        ? { id: active.dataset.id, tabindex: active.getAttribute('tabindex') }
        : { id: null, tabindex: null };
    })()`);
    report.checks.arrow.before = arrowBefore;

    report.checks.budget = await evaluate(`(() => {
      const sets = [...document.querySelectorAll('img.tile__img')]
        .map((img) => img.getAttribute('srcset') || '');
      const resources = performance.getEntriesByType('resource')
        .filter((entry) => /\\.(jpe?g|png|webp)$/i.test(entry.name));
      return {
        total: sets.length,
        has2048: sets.some((set) => set.includes('2048w')),
        with1024: sets.filter((set) => set.includes('1024w')).length,
        with512: sets.filter((set) => set.includes('512w')).length,
        imageBytes: resources.reduce(
          (sum, entry) => sum + (entry.encodedBodySize || entry.transferSize || 0),
          0,
        ),
      };
    })()`);

    await evaluate(`document.body.dispatchEvent(new KeyboardEvent('keydown', {
      key: '/',
      bubbles: true,
      cancelable: true,
    }))`);
    await sleep(300);
    report.checks.desktopSearch = await evaluate(`(() => {
      const panel = document.querySelector('.panel');
      const scrim = document.querySelector('.panel__scrim');
      return {
        open: Boolean(panel),
        count: panel?.querySelector('.panel__hint--count')?.textContent?.trim() ?? null,
        advanced: Boolean(panel?.querySelector('.panel__syntax')),
        scrimDisplay: scrim ? getComputedStyle(scrim).display : null,
        focusedInput: document.activeElement?.tagName === 'INPUT',
      };
    })()`);
    await evaluate(`document.body.dispatchEvent(new KeyboardEvent('keydown', {
      key: 'Escape',
      bubbles: true,
      cancelable: true,
    }))`);
    await sleep(200);

    // ---- 移动首页 ----
    await setViewport(390, 844, true, 2);
    await navigate('#/');
    await cdp.send('Page.reload', { ignoreCache: true });
    await sleep(2400);
    await waitFor(`document.querySelectorAll('.tile__chip').length > 0`);
    await sleep(1600);
    report.checks.mobileHome = await evaluate(`(() => {
      const hint = document.querySelector('.canvas__hint');
      const mobileHint = document.querySelector('.canvas__hint--mobile');
      const desktopHint = document.querySelector('.canvas__hint--desktop');
      const chip = document.querySelector('.tile__chip');
      const railTab = [...document.querySelectorAll('.seam.rail .seam__nav .seam__tab')]
        .find((node) => node.getBoundingClientRect().height > 0) ?? null;
      const sets = [...document.querySelectorAll('img.tile__img')]
        .map((img) => img.getAttribute('srcset') || '');
      const resources = performance.getEntriesByType('resource')
        .filter((entry) => /\\.(jpe?g|png|webp)$/i.test(entry.name));
      return {
        hint: hint?.textContent?.trim() ?? null,
        mobileHintDisplay: mobileHint ? getComputedStyle(mobileHint).display : null,
        desktopHintDisplay: desktopHint ? getComputedStyle(desktopHint).display : null,
        chipDisplay: chip ? getComputedStyle(chip).display : null,
        chipText: chip?.textContent?.trim() ?? null,
        railTabHeight: railTab ? Math.round(railTab.getBoundingClientRect().height) : null,
        budgetHas2048: sets.some((set) => set.includes('2048w')),
        imageCount: resources.length,
        imageBytes: resources.reduce(
          (sum, entry) => sum + (entry.encodedBodySize || entry.transferSize || 0),
          0,
        ),
      };
    })()`);

    await evaluate(`document.getElementById('seam-panel-trigger-search')?.click()`);
    await sleep(350);
    report.checks.mobileSearch = await evaluate(`(() => {
      const panel = document.querySelector('.panel');
      const scrim = document.querySelector('.panel__scrim');
      const rect = panel?.getBoundingClientRect() ?? null;
      const rail = document.querySelector('.seam.rail')?.getBoundingClientRect() ?? null;
      return {
        open: Boolean(panel),
        scrimDisplay: scrim ? getComputedStyle(scrim).display : null,
        top: rect ? Math.round(rect.top) : null,
        bottom: rect ? Math.round(rect.bottom) : null,
        railTop: rail ? Math.round(rail.top) : null,
        count: panel?.querySelector('.panel__hint--count')?.textContent?.trim() ?? null,
      };
    })()`);
    await evaluate(`document.querySelector('.panel__scrim')?.click()`);
    await sleep(250);

    // ---- 标签总览 ----
    await navigate('#/tags', 1200);
    await waitFor(`document.querySelectorAll('.tagcard').length > 0`, 12000);
    await sleep(400);
    report.checks.tagsBefore = await evaluate(`(() => ({
      total: document.querySelectorAll('.tagcard').length,
      animated: document.querySelectorAll('.tagcard--enter').length,
      anchors: document.querySelectorAll('.tags__anchor').length,
      rovingZero: document.querySelectorAll('.tagcard[tabindex="0"]').length,
      rovingMinus: document.querySelectorAll('.tagcard[tabindex="-1"]').length,
      count: document.querySelector('.tags__filter-count')?.textContent?.trim() ?? null,
      hasSearch: Boolean(document.querySelector('.tags__search input')),
    }))()`);

    const tagArrowBefore = await evaluate(`(() => {
      const card = document.querySelector('.tagcard[tabindex="0"]');
      if (!card) return null;
      card.focus({ preventScroll: true });
      const tag = card.dataset.tag;
      card.dispatchEvent(new KeyboardEvent('keydown', {
        key: 'ArrowRight',
        bubbles: true,
        cancelable: true,
      }));
      return tag;
    })()`);
    await sleep(250);
    report.checks.tagRoving = {
      before: tagArrowBefore,
      after: await evaluate(`(() => {
        const active = document.activeElement;
        return active && active.classList.contains('tagcard') ? active.dataset.tag : null;
      })()`),
    };

    await evaluate(`(() => {
      const input = document.querySelector('.tags__search input');
      if (!input) return;
      const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
      setter.call(input, '1girl');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await sleep(500);
    report.checks.tagsFiltered = await evaluate(`(() => ({
      total: document.querySelectorAll('.tagcard').length,
      count: document.querySelector('.tags__filter-count')?.textContent?.trim() ?? null,
      hasClear: Boolean(document.querySelector('.tags__clear')),
      rovingZero: document.querySelectorAll('.tagcard[tabindex="0"]').length,
    }))()`);
    await evaluate(`document.querySelector('.tags__clear')?.click()`);
    await sleep(300);

    const firstTag = await evaluate(`document.querySelector('.tagcard')?.dataset.tag ?? null`);
    report.checks.tagWall = { active: firstTag, repeated: null, chips: 0 };
    if (firstTag) {
      await evaluate(`document.querySelector('.tagcard')?.click()`);
      await waitFor(`location.hash.startsWith('#/t/') && document.querySelectorAll('.tile__chip').length > 0`);
      await sleep(600);
      report.checks.tagWall = await evaluate(`(() => {
        const active = decodeURIComponent(location.hash.replace(/^#\\/t\\//, '').split('?')[0])
          .replace(/_/g, ' ')
          .toLowerCase();
        const chips = [...document.querySelectorAll('.tile__chip')]
          .map((node) => node.textContent.trim())
          .filter(Boolean);
        return {
          active,
          chips: chips.length,
          repeated: chips.filter((text) => text.toLowerCase().startsWith(active)).length,
          sample: chips.slice(0, 4),
        };
      })()`);
    }

    // ---- 详情语义与触控 ----
    await evaluate(`performance.clearResourceTimings()`);
    await navigate('#/d/' + encodeURIComponent(id));
    await waitFor(`Boolean(document.querySelector('article.view--detail'))`);
    await sleep(500);
    report.checks.detail = await evaluate(`(() => {
      const article = document.querySelector('article.view--detail');
      const resources = performance.getEntriesByType('resource')
        .filter((entry) => /\\.(jpe?g|png|webp)$/i.test(entry.name));
      return {
        role: article?.getAttribute('role') ?? null,
        labelledby: article?.getAttribute('aria-labelledby') ?? null,
        title: document.querySelector('#detail-title')?.textContent?.trim() ?? null,
        h1Count: document.querySelectorAll('h1').length,
        imageBytes: resources.reduce(
          (sum, entry) => sum + (entry.encodedBodySize || entry.transferSize || 0),
          0,
        ),
      };
    })()`);

    await evaluate(`document.querySelector('.inspector__handle')?.click()`);
    await sleep(500);
    report.checks.touch = await evaluate(`(() => {
      const measure = (selector) => {
        const node = document.querySelector(selector);
        return node ? Math.round(node.getBoundingClientRect().height) : null;
      };
      return {
        close: measure('.inspector__close'),
        chip: measure('.inspector__chip'),
        toggle: measure('.inspector__toggle'),
        link: measure('.inspector__link--button'),
      };
    })()`);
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
  const tagsLarge = c.tagsBefore.total > 300;
  report.passed =
    report.consoleErrors.length === 0 &&
    c.shell.skipExists === true &&
    c.shell.skipFocused === true &&
    c.shell.activeAfterSkip === 'wall-main' &&
    c.shell.h1.length >= 1 &&
    c.shell.h1.some((text) => text.includes('图片墙')) &&
    c.roving.total > 1 &&
    c.roving.zero === 1 &&
    c.roving.minus > 0 &&
    c.arrow.id !== null &&
    c.arrow.id !== c.arrow.before &&
    c.budget.total > 0 &&
    c.budget.has2048 === false &&
    c.budget.with512 > 0 &&
    c.budget.imageBytes <= 3 * 1024 * 1024 &&
    c.desktopSearch.open === true &&
    c.desktopSearch.count?.startsWith('全部') === true &&
    c.desktopSearch.advanced === true &&
    c.desktopSearch.scrimDisplay === 'none' &&
    c.desktopSearch.focusedInput === true &&
    c.mobileHome.mobileHintDisplay === 'inline' &&
    c.mobileHome.desktopHintDisplay === 'none' &&
    c.mobileHome.hint?.includes('轻点聚焦') === true &&
    c.mobileHome.chipDisplay === 'block' &&
    Boolean(c.mobileHome.chipText) &&
    c.mobileHome.railTabHeight >= 44 &&
    c.mobileHome.budgetHas2048 === false &&
    c.mobileHome.imageBytes <= 2.5 * 1024 * 1024 &&
    c.mobileSearch.open === true &&
    c.mobileSearch.scrimDisplay === 'block' &&
    c.mobileSearch.top > 0 &&
    c.mobileSearch.bottom <= c.mobileSearch.railTop + 1 &&
    c.tagsBefore.hasSearch === true &&
    c.tagsBefore.anchors > 0 &&
    c.tagsBefore.count?.startsWith('共') === true &&
    c.tagsBefore.rovingZero === 1 &&
    c.tagsBefore.rovingMinus > 0 &&
    c.tagRoving.before !== null &&
    c.tagRoving.after !== null &&
    c.tagRoving.after !== c.tagRoving.before &&
    c.tagsFiltered.count?.startsWith('匹配') === true &&
    c.tagsFiltered.hasClear === true &&
    c.tagsFiltered.rovingZero === 1 &&
    c.tagsFiltered.total < c.tagsBefore.total &&
    (!tagsLarge || c.tagsBefore.animated <= 60) &&
    c.tagWall.active !== null &&
    c.tagWall.chips > 0 &&
    c.tagWall.repeated === 0 &&
    c.detail.role === null &&
    c.detail.labelledby === 'detail-title' &&
    c.detail.title?.includes('图片详情') === true &&
    c.detail.h1Count === 1 &&
    c.detail.imageBytes <= 1024 * 1024 &&
    (c.touch.close === null || c.touch.close >= 36) &&
    (c.touch.chip === null || c.touch.chip >= 36) &&
    (c.touch.toggle === null || c.touch.toggle >= 36) &&
    (c.touch.link === null || c.touch.link >= 36);

  if (out) writeFileSync(out, JSON.stringify(report, null, 2));
  console.log(JSON.stringify({ passed: report.passed, checks: report.checks, errors: report.consoleErrors }));
  process.exit(report.passed ? 0 : 1);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});

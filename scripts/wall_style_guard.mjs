#!/usr/bin/env node
/**
 * 网页墙样式护栏（DQ-03 / DQ-04 验收）。
 *
 * 规则：
 *   1. CSS / TSX 里的 `font-size` 只允许引用 --fs-* token（v3 §2.2 四档 + micro/nav）；
 *   2. `border-radius` 只允许 --r-* token、0、50%、inherit；
 *   3. 裸 rgba()/hex 只统计、不失败；`--strict` 时才和阈值比较；
 *   4. 强调色只作状态出现（v3 §2.1）：`--accent` 只能出现在 outline / inset 描边 /
 *      细线与状态点 background / 背景光晕 / token 定义里，不能当文字色、渐变或外发光；
 *   5. 界面只用白/灰/黑：源码里不许出现红/绿状态色字面量；
 *   6. §2.5 不许 `will-change`；百分比字面量不许带 ≥6 位小数（生成物残留）；
 *   7. F-087 §4 不许 `writing-mode` / `text-orientation`（导航文字一律横排）。
 *
 * 用法：
 *   node scripts/wall_style_guard.mjs            # 只检查 token，打印裸色值计数
 *   node scripts/wall_style_guard.mjs --strict   # 裸色值超过基线 1.2 倍也失败
 *
 * 退出码：0 通过；1 有违例。
 */
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join, relative, resolve } from 'node:path';

const ROOT = resolve(import.meta.dirname, '..');
const SRC = join(ROOT, 'web', 'src');
const strict = process.argv.includes('--strict');

/** 红/绿状态色字面量（M4）：状态改用 ink 透明度 + 文案表达。 */
const BANNED_COLORS = ['#ff9d8f', '#9fe0b4', 'rgba(220,70,70'];

/** `--accent` 允许出现的上下文（M3）：状态描边、细线/状态点、背景光晕、token 自身。 */
const ACCENT_ALLOWED = [
  /^\s*outline(-color)?\s*:/,
  /^\s*box-shadow\s*:[^;]*inset/,
  /^\s*background(-color)?\s*:/,
  /radial-gradient/,
  /^\s*--[a-z0-9-]+\s*:/,
  /^\s*@property\s+--accent/,
  /^\s*transition\s*:/,
  /setProperty\('--accent'/,
  /^\s*(\/\*|\*)/,
];

// 当前基线：迁移完成后重新计数，留 20% 余量给后续必要的新样式。
const RGBA_BASELINE = Number(process.env.WALL_RGBA_BASELINE ?? 70);
const HEX_BASELINE = Number(process.env.WALL_HEX_BASELINE ?? 50);

const files = [];
function walk(dir) {
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) walk(full);
    else if (/\.(css|tsx)$/.test(entry)) files.push(full);
  }
}
walk(SRC);

const violations = [];
let rgbaCount = 0;
let hexCount = 0;

for (const file of files) {
  const text = readFileSync(file, 'utf8');
  const name = relative(ROOT, file).replaceAll('\\', '/');

  text.split(/\r?\n/).forEach((line, index) => {
    const font = line.match(/font-size\s*:\s*([^;]+);/);
    if (font) {
      const value = font[1].trim();
      if (!/^var\(--fs-[a-z-]+\)$/.test(value)) {
        violations.push(`${name}:${index + 1} font-size 未走 token：${value}`);
      }
    }

    const radius = line.match(/border-radius\s*:\s*([^;]+);/);
    if (radius) {
      const value = radius[1].trim();
      const ok = value
        .split(/\s+/)
        .every((part) => /^var\(--r-[a-z0-9-]+\)$/.test(part) || ['0', '50%', 'inherit'].includes(part));
      if (!ok) violations.push(`${name}:${index + 1} border-radius 未走档位：${value}`);
    }

    if (/font-size\s*:\s*var\(--fs-/.test(line)) return;
    rgbaCount += (line.match(/rgba?\(/g) ?? []).length;
    hexCount += (line.match(/#[0-9a-fA-F]{3,8}\b/g) ?? []).length;

    if (/will-change/.test(line)) {
      violations.push(`${name}:${index + 1} 出现 will-change（§2.5 禁止）：${line.trim()}`);
    }
    // F-087 §4：导航改为横排文字，「不使用 writing-mode；删除所有 vertical-rl 规则」。
    // 竖排声明一律禁止——包括用来覆盖它的 horizontal-tb（默认就是横排，留着只会掩盖回归）。
    if (/writing-mode\s*:/.test(line) || /text-orientation\s*:/.test(line)) {
      violations.push(`${name}:${index + 1} 出现 writing-mode / text-orientation（F-087 §4 禁止）：${line.trim()}`);
    }
    for (const literal of BANNED_COLORS) {
      if (line.includes(literal)) {
        violations.push(`${name}:${index + 1} 出现红/绿状态色 ${literal}（M4）：${line.trim()}`);
      }
    }
    if (/\d+\.\d{6,}%/.test(line)) {
      violations.push(`${name}:${index + 1} 百分比字面量带 ≥6 位小数（D4）：${line.trim()}`);
    }
    if (line.includes('--accent') && !ACCENT_ALLOWED.some((pattern) => pattern.test(line))) {
      violations.push(`${name}:${index + 1} 强调色出现在白名单外（§2.1）：${line.trim()}`);
    }
  });
}

console.log(`扫描 ${files.length} 个文件：裸色值 rgba()=${rgbaCount}，hex=${hexCount}`);
if (strict) {
  if (rgbaCount > RGBA_BASELINE * 1.2) {
    violations.push(`裸 rgba() 数量 ${rgbaCount} 超过基线 ${RGBA_BASELINE} 的 1.2 倍`);
  }
  if (hexCount > HEX_BASELINE * 1.2) {
    violations.push(`裸 hex 数量 ${hexCount} 超过基线 ${HEX_BASELINE} 的 1.2 倍`);
  }
}

if (violations.length > 0) {
  console.error(`\n${violations.length} 处违例：`);
  for (const item of violations.slice(0, 40)) console.error('  - ' + item);
  if (violations.length > 40) console.error(`  …还有 ${violations.length - 40} 处`);
  process.exit(1);
}

console.log('token 检查通过。');

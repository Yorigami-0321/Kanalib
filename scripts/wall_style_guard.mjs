#!/usr/bin/env node
/**
 * 网页墙样式护栏（DQ-03 / DQ-04 验收）。
 *
 * 规则：
 *   1. CSS / TSX 里的 `font-size` 只允许引用 --fs-* token（v3 §2.2 四档 + micro/nav）；
 *   2. `border-radius` 只允许 --r-* token、0、50%、inherit；
 *   3. 裸 rgba()/hex 只统计、不失败；`--strict` 时才和阈值比较。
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

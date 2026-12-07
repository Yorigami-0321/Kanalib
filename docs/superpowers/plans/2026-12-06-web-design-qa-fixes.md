# 网页墙 Design QA 与无界改造 实施计划

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 修掉 2026-12-06 Design QA 找出的 7 条阻断、7 条主要、8 条债务，并落地「详情与墙同一空间（相机推近）」「弱化格子感」「导航退场」「方位感」四项无界改造。

**Architecture:** `web/` 是 React 19 + TypeScript + Vite 的只读静态 SPA，手写 CSS（无 Tailwind、无组件库），hash 路由，`StaticSource`/`ApiSource` 抽象。墙是「世界坐标 + 相机 + 格子排布」模型：`world.ts` 负责无限世界的确定性排布，`Wall.tsx` 负责相机/手势/虚拟化，`WallCard.tsx` 负责单卡，`Detail.tsx` 负责详情。本轮改动集中在 `world.ts`（分配器回绕 + rebase 纯函数）、`Wall.tsx`（参考系、键盘聚焦、相机推近/拉回、随机跳一处）、`WallCard.tsx`（role、键盘、信息默认隐藏、不透明文件名）、`App.tsx`（详情与墙并存、强调色取样）、三份 CSS（token、状态色、隐没态、格子感）。

**Tech Stack:** React 19、TypeScript 5、Vite、Vitest（`web/src/**/*.test.ts`）、手写 CSS、CDP 探针（`web/scripts/wall_*.mjs`，Chrome 必须 `--no-sandbox`）。

**Spec:** [docs/backlog/pending/web-design-qa-2026-12-06.md](../../backlog/pending/web-design-qa-2026-12-06.md)（F-093，问题登记与验收命令）；视觉契约 [docs/backlog/photo-wall-v3.md](../../backlog/photo-wall-v3.md)（含 F-087 附录与 §2.6 详情状态机）；现状 [docs/backlog/photo-wall-status.md](../../backlog/photo-wall-status.md)。

## Global Constraints

- 视觉契约唯一来源是 `photo-wall-v3.md`：界面只用白/灰/黑；`--accent` 只作 2px 内描边与少量状态点出现，不作装饰、不发光、不渐变、不当文字色；背景光晕是 §2.1 明写的例外。
- 硬规则 4：卡片信息默认隐藏，只在 hover / 键盘焦点 / 当前项 / 聚焦卡 / 详情出现。
- 硬规则 5：角标 11px / 800 / .12em / 直角 / `rgba(0,0,0,.62)`，不 blur、不圆角、不渐变。
- 硬规则 6：描边一律内描边，无外发光。
- 硬规则 11：任意方向拖 20000px 始终有新图、无空白带。
- §2.5：只动 `transform` / `opacity` / `filter`；**禁止 `will-change: transform`**；reduced-motion 只关位移/缩放，保留 180ms 淡入。
- §2.6：详情 chrome 静止 3000ms 自动隐没（`html.is-chrome-idle`）、`H` 沉浸、`heroTitleOf` 三处一致、键盘 `I/H/Esc/F/P/M/←/→`。
- F-087 附录：**禁止 `writing-mode` / `vertical-rl`**；导航 13px/500/letter-spacing 0；选中 = ink 9% 底 + 2px accent 左条；焦点 `outline: 2px solid var(--accent); outline-offset: -2px`；≤760 保留文字标签；≤560 只留 5 个主入口。
- 字号只允许 `--fs-micro 11 / --fs-body 13 / --fs-lead 15 / --fs-title 20 / --fs-display clamp(22px,2vw,36px) / --fs-display-lg clamp(28px,3vw,44px)`，源码不出现字面量 `font-size`（`scripts/wall_style_guard.mjs` 守住）。
- 圆角只用 `--r-0 / --r-8 / --r-12 / --r-full`。
- 状态色不得引入红/绿；状态靠文字、图标与 ink 透明度表达。
- 不做 U3（四入口第二层统一无界）——`photo-wall-status.md` §1.1 已拍板只有「随机 + 无搜索 + ≥8 张」的标签墙无界。
- 不引入第二套 UI 组件库 / WebGL / 新动画库 / Tailwind；不改服务端、schema、发布器、部署、`web/public/data` 契约。
- **提交需用户正文确认**：每个任务的「提交」步骤由主代理在用户确认后执行，不得自行 `git commit`。
- 文档不写工时/排期；规模只用轮次·臂数·牵连面。

---

## 文件职责地图

| 文件 | 本轮职责 |
|---|---|
| `web/src/lib/world.ts` | 分配器回绕（B1）、rebase 纯函数（B6）、`GAP` 无关（常量在 `Wall.tsx`） |
| `web/src/lib/world.test.ts`（新建） | B1 / B6 的单测 |
| `web/src/lib/format.ts` | 新增 `isOpaqueName()`（M2），卡面与详情标题共用 |
| `web/src/lib/format.test.ts`（新建或扩展） | `isOpaqueName` 样本覆盖 |
| `web/src/lib/itemDetail.ts` | `heroTitleOf` 对不透明文件名返回「未命名作品」（M2） |
| `web/src/components/Wall.tsx` | 参考系与 rebase 接线（B6）、键盘聚焦回调（B5）、相机推近/拉回（U2）、随机跳一处（U6）、`GAP` 4px（U7） |
| `web/src/components/WallCard.tsx` | role 随状态切换（B4）、Space 聚焦（B5）、不透明文件名（M2）、注释修正（D6） |
| `web/src/components/Detail.tsx` | 隐没态不聚焦（B3）配合、详情覆盖在墙之上（U2） |
| `web/src/components/Sidebar.tsx` | 回起点可见性 + 随机跳一处入口（U6） |
| `web/src/App.tsx` | 墙与详情并存（U2）、强调色渐进取样（M6） |
| `web/src/styles.css` | B2 / B7 / M1 / M3 / M4 / D1 / D2 / D3 / D4 / D6 / U5 / U7 |
| `web/src/components/sidebar.css` | B2 归属确认、U5 |
| `web/src/components/detail.css` | B3 / M3 / M4 / M5 / D7 |
| `web/src/components/inspector.css` | M3 / M4 |
| `web/index.html` | 冷启动栅格对齐 U7 |
| `web/scripts/wall_*.mjs` | 新增断言（B2 档位、B3 不可聚焦、B4 嵌套、B5 键盘、B7 焦点环、U2 相机复位） |
| `docs/backlog/photo-wall-status.md` | M7 口径对齐 |
| `docs/backlog/photo-wall-v3.md` | 缝隙/圆角口径改写（U7）、状态机补充（U2/U5/U6） |

---

### Task 1: 备份与基线

**Files:**
- Create: `web/.backup-2026-12-06/`（临时，任务 15 结束后删除）

**Interfaces:**
- Produces: 一份可回滚的 `web/src` + `web/scripts` + `web/index.html` 归档，以及改动前的基线截图目录。

- [ ] **Step 1: 确认子模块干净**

```bash
cd /d/Code/Kanalib/web && git status --short && git rev-parse --short HEAD
```
Expected: 输出为空（工作区干净），HEAD 为 `d2f4f24`。若非空，停下向用户报告，不得自行 reset。

- [ ] **Step 2: 归档源码**

```bash
cd /d/Code/Kanalib/web && mkdir -p .backup-2026-12-06 && tar -czf .backup-2026-12-06/src.tar.gz src scripts index.html && tar -tzf .backup-2026-12-06/src.tar.gz | head -5
```
Expected: 归档可列出，`src/`、`scripts/`、`index.html` 都在。

- [ ] **Step 3: 记录基线**

```bash
cd /d/Code/Kanalib/web && pnpm run typecheck && pnpm run test 2>&1 | tail -20
```
Expected: typecheck 无错误；现有 vitest 全绿（记下用例数，作为后续回归基线）。

---

### Task 2: B1 无限墙空白带（分配器回绕）

**Files:**
- Modify: `web/src/lib/world.ts:425-511`（`layoutCell`）
- Test: `web/src/lib/world.test.ts`（新建）

**Interfaces:**
- Consumes: `layoutCell(spec: CellSpec, b: number, c: number): PlacedTile[]`（现有签名不变）
- Produces: `layoutCell` 在池子小于单格需求时仍返回填满格子的 tiles（允许格内重复，避开与上一张相邻重复）。

- [ ] **Step 1: 写失败的单测**

```ts
// web/src/lib/world.test.ts
import { describe, expect, it } from 'vitest';
import { layoutCell, type CellSpec } from './world';
import type { WallItem } from '../source/types';

function item(id: string, w: number, h: number): WallItem {
  return { id, n: id, w, h, ph: '', tags: [], rt: 'G', st: 0, fav: false, mtime: 0, group: '' } as WallItem;
}

function spec(count: number): CellSpec {
  const items = Array.from({ length: count }, (_, i) => item(`i${i}`, 1600, 1000 + i * 37));
  return { items, seed: 7, cellWidth: 1200, cellHeight: 800, gap: 4 };
}

describe('layoutCell 池子取尽不留空白带', () => {
  it('8 张池子也铺满整格', () => {
    const tiles = layoutCell(spec(8), 0, 0);
    expect(tiles.length).toBeGreaterThan(0);
    const covered = tiles.reduce((sum, t) => sum + t.rect.w * t.rect.h, 0);
    // 格子面积（扣掉缝隙）应被覆盖到 85% 以上——留白带会远低于此。
    expect(covered).toBeGreaterThan(1200 * 800 * 0.85);
  });

  it('池子小于单格需求时不出现空条带', () => {
    for (const count of [1, 2, 3, 5, 8]) {
      const tiles = layoutCell(spec(count), 3, -2);
      expect(tiles.length).toBeGreaterThan(0);
      for (const tile of tiles) expect(tile.rect.w).toBeGreaterThan(0);
    }
  });
});
```

- [ ] **Step 2: 跑测试确认失败**

```bash
cd /d/Code/Kanalib/web && pnpm exec vitest run src/lib/world.test.ts
```
Expected: FAIL（8 张池子时 `tiles` 为空或覆盖不足）。

- [ ] **Step 3: 实现回绕**

在 `layoutCell` 里给 `used` 加一层「取尽即回绕」的门闩，并避免与上一张相邻重复：

```ts
// layoutCell 内，const used = new Set<number>(); 之后
const total0 = total;
/** 池子被本格取尽时回绕：清空 used，只保留上一张，避免同一张图相邻出现。 */
const refill = (lastIndex: number) => {
  if (used.size < total0) return;
  used.clear();
  if (total0 >= 3 && lastIndex >= 0) used.add(lastIndex);
  if (used.size >= total0) used.clear();
};
const lastPlaced = () => (tiles.length > 0 ? tiles[tiles.length - 1].index : -1);
```

在每一次 `pickStrip(...)` / `pickColumn(...)` 调用之前插入 `refill(lastPlaced());`——共 5 处（主图后的 `pickColumn`、下方两条或一条 `pickStrip`、常规排法的循环内 `pickStrip`）。

- [ ] **Step 4: 跑测试确认通过**

```bash
cd /d/Code/Kanalib/web && pnpm exec vitest run src/lib/world.test.ts && pnpm run typecheck
```
Expected: PASS；typecheck 无错误。

- [ ] **Step 5: 探针验证**

```bash
cd /d/Code/Kanalib/web && pnpm run build && (pnpm exec vite preview --port 4273 &) && sleep 3 && node scripts/wall_probe_tag_threshold.mjs && node scripts/wall_probe_tag360.mjs
```
Expected: 两个探针全绿；截图里阈值边界不再有空白带。

- [ ] **Step 6: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add src/lib/world.ts src/lib/world.test.ts && git commit -m "fix(world): wrap pool when a cell exhausts it so no blank bands appear"
```

---

### Task 3: B6 rebase 参考系（相机收敛且画面不动）

**Files:**
- Modify: `web/src/lib/world.ts`（新增纯函数）
- Modify: `web/src/components/Wall.tsx:396-404`（`viewRect`）、`:588-603`（rebase effect）、`:849-863`（`centerOnWorld`）、`:784-801`（`zoomByFactor`）、`:985-990` 与 `:1053-1054`（pinch）、`:1207-1219`（wheel zoom）、`:1423-1440`（聚焦最小平移）、`:1483-1484`（wave 起点）、`:1272-1279`（变换）、`:866-875`（`goHome`）、`:550-575`（reset effect）
- Test: `web/src/lib/world.test.ts`

**Interfaces:**
- Produces: `rebaseCamera(camera, origin, cellWidth, cellHeight, limit)` → `{ camera, origin } | null`；`Wall.tsx` 里 `camera` 变为「相对相机」，绝对相机 = `camera + origin * zoom`。

- [ ] **Step 1: 写失败的单测**

```ts
// 追加到 web/src/lib/world.test.ts
import { rebaseCamera } from './world';

describe('rebaseCamera', () => {
  const cell = { w: 1200, h: 800 };

  it('量级不足时不重定基', () => {
    expect(rebaseCamera({ x: 1000, y: -2000 }, { x: 0, y: 0 }, cell.w, cell.h, 1e7)).toBeNull();
  });

  it('重定基后同一绝对世界点的屏幕坐标不变，且相机量级收敛', () => {
    const zoom = 1.25;
    const camera = { x: 2.4e7, y: -1.8e7 };
    const origin = { x: 0, y: 0 };
    const next = rebaseCamera(camera, origin, cell.w, cell.h, 1e7);
    expect(next).not.toBeNull();
    const worldX = 123456;
    const screenBefore = (worldX - origin.x) * zoom - camera.x;
    const screenAfter = (worldX - next!.origin.x) * zoom - next!.camera.x;
    expect(screenAfter).toBeCloseTo(screenBefore, 6);
    expect(Math.abs(next!.camera.x)).toBeLessThan(Math.abs(camera.x));
    // 绝对视口原点不变：可见格子集合不变
    expect(next!.camera.x / zoom + next!.origin.x).toBeCloseTo(camera.x / zoom + origin.x, 6);
  });
});
```

- [ ] **Step 2: 跑测试确认失败**

```bash
cd /d/Code/Kanalib/web && pnpm exec vitest run src/lib/world.test.ts
```
Expected: FAIL（`rebaseCamera` 未导出）。

- [ ] **Step 3: 在 world.ts 实现纯函数**

```ts
/**
 * 坐标防漂移：相机量级超过 limit 时把参考系整体平移整数个格子。
 * camera 是相对相机（px），绝对相机 = camera + origin * zoom；DOM 坐标 = 绝对世界坐标 - origin。
 * 返回 null 表示无需重定基。重定基前后：同一绝对世界点的屏幕坐标不变、可见格子集合不变。
 */
export function rebaseCamera(
  camera: { x: number; y: number },
  origin: { x: number; y: number },
  cellWidth: number,
  cellHeight: number,
  limit: number,
): { camera: { x: number; y: number }; origin: { x: number; y: number } } | null {
  if (Math.abs(camera.x) < limit && Math.abs(camera.y) < limit) return null;
  const zoom = 1; // 调用方传入的 camera 已含 zoom 语义时由 Wall 侧换算；此处按 1 处理见下
  const kx = Math.round(camera.x / (cellWidth * zoom));
  const ky = Math.round(camera.y / (cellHeight * zoom));
  if (kx === 0 && ky === 0) return null;
  return {
    camera: { x: camera.x - kx * cellWidth * zoom, y: camera.y - ky * cellHeight * zoom },
    origin: { x: origin.x + kx * cellWidth, y: origin.y + ky * cellHeight },
  };
}
```

> 实现时把 `zoom` 作为显式参数传入（签名 `rebaseCamera(camera, origin, cellWidth, cellHeight, zoom, limit)`），单测同步带上 `zoom`，删除上面注释里的占位 `zoom = 1`。

- [ ] **Step 4: 跑测试确认通过**

```bash
cd /d/Code/Kanalib/web && pnpm exec vitest run src/lib/world.test.ts
```
Expected: PASS。

- [ ] **Step 5: Wall.tsx 接线（参考系改造）**

按下列逐处修改，全部是「绝对 ↔ 相对」换算，`origin` 在未触发 rebase 时恒为 0，因此当前行为不变：

1. 加 `originRef` 并在每次 `setOrigin` 处同步：

```ts
const [origin, setOrigin] = useState({ x: 0, y: 0 });
const originRef = useRef(origin);
originRef.current = origin;
const setOriginSync = useCallback((next: { x: number; y: number }) => {
  originRef.current = next;
  setOrigin(next);
}, []);
```

2. `viewRect` 计入 origin：

```ts
const viewRect = {
  x: camera.x / camera.zoom + origin.x,
  y: camera.y / camera.zoom + origin.y,
  w: viewWidth / camera.zoom,
  h: size.h / camera.zoom,
};
```
（`cellTiles` 的依赖数组已含 `viewRect.x/y/w/h`，无需改。）

3. rebase effect 改为减法并同步 ref：

```ts
useEffect(() => {
  if (!infinite) return;
  const next = rebaseCamera(camera, originRef.current, cellWidth, cellHeight, camera.zoom || 1, REBASE_LIMIT);
  if (!next) return;
  setOriginSync(next.origin);
  moveCamera({ ...camera, x: next.camera.x, y: next.camera.y });
}, [camera, cellHeight, cellWidth, infinite, moveCamera, setOriginSync]);
```

4. 变换去掉 `origin * zoom`：

```ts
(-camera.x + bounce.x) + ',' + (-camera.y + bounce.y + verticalSlack)
```
（依赖数组里的 `origin.x` / `origin.y` 去掉。）

5. `centerOnWorld` 用相对相机：

```ts
x: (wx - originRef.current.x) * zoom - rightInset - availableW / 2,
y: (wy - originRef.current.y) * zoom - availableH / 2,
```

6. `goHome` 与 reset effect 里 `setOrigin({ x: 0, y: 0 })` 改为 `setOriginSync({ x: 0, y: 0 })`，保证紧随其后的 `centerOnWorld` 读到新 origin。

7. `zoomByFactor` / pinch / wheel zoom 的世界点换算加 origin、回写时减 origin：

```ts
const worldX = (cam.x + cx) / cam.zoom + originRef.current.x;
const worldY = (cam.y + cy) / cam.zoom + originRef.current.y;
moveCamera({ zoom: nextZoom, x: (worldX - originRef.current.x) * nextZoom - cx, y: (worldY - originRef.current.y) * nextZoom - cy });
```
pinch 同理（`:989-990` 取世界点、`:1053-1054` 回写相机）。

8. 聚焦最小平移（`:1430-1431`）用 DOM 坐标：

```ts
const sx = (spotlightHeroRect.x - originRef.current.x) * zoom - cam.x;
const sy = verticalSlack + (spotlightHeroRect.y - originRef.current.y) * zoom - cam.y;
```

9. wave 起点（`:1483-1484`）：

```ts
const waveLeft = camera.x / camera.zoom;
const waveTop = camera.y / camera.zoom;
```

10. 复查 `viewTop/viewBottom`（`:336-337`、`:1242-1243`、`:1303-1304`）：若这些值参与无限世界的过滤或翻页判定，同样加 `origin`；若只服务有限世界（`!infinite` 分支），保持不变。

- [ ] **Step 6: 类型与构建检查**

```bash
cd /d/Code/Kanalib/web && pnpm run typecheck && pnpm run test && pnpm run build
```
Expected: 全绿。

- [ ] **Step 7: 行为验证**

```bash
cd /d/Code/Kanalib/web && (pnpm exec vite preview --port 4273 &) && sleep 3 && node scripts/wall_probe_edge.mjs && node scripts/wall_probe_tag360.mjs && node scripts/wall_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/shots
```
Expected: 探针全绿；截图与改动前一致（`origin` 恒 0，行为不变）。

- [ ] **Step 8: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add src/lib/world.ts src/lib/world.test.ts src/components/Wall.tsx && git commit -m "fix(wall): rebase the world frame so the camera converges without moving the picture"
```

---

### Task 4: B2 底栏文字 + B7 搜索焦点环

**Files:**
- Modify: `web/src/styles.css:1996-2001`（删除 ≤760 的 `.seam__label` 隐藏规则）、`:662-670`（`.field input`）
- Modify: `web/scripts/wall_shots.mjs`、`web/scripts/wall_ui_check.mjs`（新增 561–760 档断言）

**Interfaces:**
- Produces: ≤760 全部档位保留文字标签；`.field:focus-within` 有 2px accent 内描边。

- [ ] **Step 1: 删除 B2 规则**

删除 `styles.css` 中 `@media (max-width: 760px)` 内的：

```css
.seam.rail .seam__nav .seam__label {
  display: none;
}
```

标签可见性此后只由 `sidebar.css` 决定（≤760 `13px`、≤560 `11px`）。

- [ ] **Step 2: 补 B7 焦点环**

在 `.field input { outline: none }` 所在规则之后追加：

```css
.field:focus-within {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}
```

- [ ] **Step 3: 探针补档位与断言**

`wall_shots.mjs`：在视口列表里补 `640` 与 `561` 两档（若尚未存在），并在导航断言里加「底栏导航项文字标签可见」检查（每个 `.seam__nav .seam__label` 的 `getComputedStyle(...).display !== 'none'`）。

`wall_ui_check.mjs`：加一条「聚焦搜索框后 `.field` 的 outline 宽度 ≥ 2px」断言。

- [ ] **Step 4: 验证**

```bash
cd /d/Code/Kanalib/web && pnpm run build && (pnpm exec vite preview --port 4273 &) && sleep 3 && node scripts/wall_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/shots && node scripts/wall_ui_check.mjs http://127.0.0.1:4273/ web/screenshots/review-2026-12-06/fixed/ui-check
```
Expected: 760 / 640 / 561 三档都有文字标签；≤560 仍是 5 个主入口 + 「更多」；搜索框聚焦有 2px 描边。

- [ ] **Step 5: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add src/styles.css scripts/wall_shots.mjs scripts/wall_ui_check.mjs && git commit -m "fix(nav): keep rail labels at 561-760px and give the search field a focus ring"
```

---

### Task 5: M1 卡面默认只出图 + U7 弱化格子感

**Files:**
- Modify: `web/src/styles.css:845-905`（`.tile` / `.tile--spotlight`）、`:1093-1188`（`.tile__shade` / `.tile__chip` / `.tile__copy`）、`:1402-1404`（概要态规则复查）
- Modify: `web/src/components/Wall.tsx:33`（`GAP`）
- Modify: `web/src/components/WallCard.tsx:217-221`（注释）
- Modify: `web/index.html`（冷启动栅格）

**Interfaces:**
- Produces: 默认无卡面文字/压暗/发丝线；卡片圆角 0、缝隙 4px；hover / 键盘焦点 / 当前项 / 聚焦卡 / 概要态显示信息。

- [ ] **Step 1: 卡片几何**

`Wall.tsx:33`：

```ts
const GAP = 4;
```

`styles.css` `.tile`：把 `border-radius: var(--r-12)` 改 `var(--r-0)`，并删掉 `box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--ink) 5.5%, transparent)`（发丝线是格子感的主要来源）。`.tile--spotlight` 的 `border-radius` 同步改 `var(--r-0)`。

- [ ] **Step 2: 信息与压暗默认隐藏**

```css
.tile__shade,
.tile__chip,
.tile__copy strong {
  opacity: 0;
  transition: opacity 160ms var(--ease);
}

.tile:hover .tile__shade,
.tile:focus-visible .tile__shade,
.tile[data-current='true'] .tile__shade,
.tile--spotlight .tile__shade,
.tile[data-summary='true'] .tile__shade,
.tile:hover .tile__chip,
.tile:focus-visible .tile__chip,
.tile[data-current='true'] .tile__chip,
.tile--spotlight .tile__chip,
.tile[data-summary='true'] .tile__chip,
.tile:hover .tile__copy strong,
.tile:focus-visible .tile__copy strong,
.tile[data-current='true'] .tile__copy strong,
.tile--spotlight .tile__copy strong,
.tile[data-summary='true'] .tile__copy strong {
  opacity: 1;
}
```

复查 `:1402-1404` 的 `.tile[data-summary='true'] .tile__chip, .tile[data-summary='true'] .tile__copy` 规则：概要态下信息由 `.tile__info` 承载，卡面 chip/copy 应保持隐藏——若该规则是「隐藏」，把它从上面的显示列表里去掉。

- [ ] **Step 3: 注释修正（D6）**

`WallCard.tsx:217-221` 的「标题常驻在左下角（不是 hover 才出现）」改为「标题与角标默认隐藏，hover / 键盘焦点 / 当前项 / 聚焦卡 / 概要态显示（硬规则 4）」。`styles.css` 里 `.tile__copy small` 上方「标题常驻合规」的注释同步改写。

- [ ] **Step 4: 冷启动栅格对齐**

`web/index.html` 的 `.boot__grid`：缝隙 `12px` → `4px`、格圆角 `10px` → `0`。

- [ ] **Step 5: 验证**

```bash
cd /d/Code/Kanalib/web && pnpm run typecheck && pnpm run build && (pnpm exec vite preview --port 4273 &) && sleep 3 && node scripts/wall_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/shots && node scripts/wall_contrast_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/contrast && python scripts/check_wall_contrast.py web/screenshots/review-2026-12-06/fixed/contrast && node scripts/wall_a11y_check.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/a11y
```
Expected: 默认截图无卡面文字；hover / 焦点 / 聚焦卡有文字；对比度仍 ≥ 4.5:1；可访问名不回归（`opacity: 0` 不移出可访问树）。

- [ ] **Step 6: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add src/styles.css src/components/Wall.tsx src/components/WallCard.tsx index.html && git commit -m "feat(wall): hide card info by default and soften the grid (4px seams, square cards, shade on hover only)"
```

---

### Task 6: M2 不透明文件名不再当标题

**Files:**
- Modify: `web/src/lib/format.ts`（新增 `isOpaqueName`）
- Modify: `web/src/components/WallCard.tsx:147-158`（`cardTitleOf`）
- Modify: `web/src/lib/itemDetail.ts:41-66`（`heroTitleOf`）
- Test: `web/src/lib/format.test.ts`（新建）

**Interfaces:**
- Produces: `isOpaqueName(base: string): boolean`（`base` = 去掉扩展名的文件名），卡面与详情标题共用。

- [ ] **Step 1: 写失败的单测**

```ts
// web/src/lib/format.test.ts
import { describe, expect, it } from 'vitest';
import { isOpaqueName } from './format';

describe('isOpaqueName', () => {
  it('认纯数字与纯 hex', () => {
    expect(isOpaqueName('1234567890')).toBe(true);
    expect(isOpaqueName('ec43126f2bc1a4d5e6f70819a2b3c4d5')).toBe(true);
  });

  it('认带前缀/后缀的哈希', () => {
    expect(isOpaqueName('maomi_2648729d0f1a4c3b8e5d6f7a9b0c1d2e3f4b05cb')).toBe(true);
    expect(isOpaqueName('2648729d0f1a4c3b8e5d6f7a9b0c1d2e3f4b05cb_raw')).toBe(true);
  });

  it('认混入非 hex 字符的长串', () => {
    expect(isOpaqueName('ec43126f2bc1l6a4d5e6f70819a2b3c4d5')).toBe(true);
  });

  it('不误伤语义文件名', () => {
    expect(isOpaqueName('illust_106877856_20230820_141506')).toBe(false);
    expect(isOpaqueName('my summer trip 2024')).toBe(false);
    expect(isOpaqueName('cafe')).toBe(false);
    expect(isOpaqueName('v1.2')).toBe(false);
  });
});
```

- [ ] **Step 2: 跑测试确认失败**

```bash
cd /d/Code/Kanalib/web && pnpm exec vitest run src/lib/format.test.ts
```
Expected: FAIL（未导出）。

- [ ] **Step 3: 实现**

```ts
// web/src/lib/format.ts
/**
 * 文件名是否「不透明」：没有可读语义（纯数字 / 哈希 / 带前后缀的哈希）。
 * 命中时卡面与详情都不把它当标题，避免整屏哈希与 44px 的无意义大标题。
 */
export function isOpaqueName(base: string): boolean {
  if (!base) return false;
  if (/^\d{10,13}$/.test(base)) return true;
  if (/^[a-f0-9]{16,}(?:[_-]raw)?$/i.test(base)) return true;
  // 含 ≥12 位连续 hex 段、且段外只剩少量字母：maomi_<hash>、<hash>_raw、<hash> 混入个别字母。
  const hashRun = /[0-9a-f]{12,}/i.test(base);
  if (!hashRun) return false;
  const outside = base.replace(/[0-9a-f]{12,}/gi, '').replace(/[^a-z0-9]+/gi, '');
  return outside.length <= 10;
}
```

- [ ] **Step 4: 跑测试确认通过**

```bash
cd /d/Code/Kanalib/web && pnpm exec vitest run src/lib/format.test.ts
```
Expected: PASS。若某个真实样本被误判，把样本加进测试并调整 `outside.length` 阈值（阈值必须同时满足「前缀哈希判真」与「语义名判假」）。

- [ ] **Step 5: 卡面与详情接入**

`WallCard.tsx` 的 `cardTitleOf`：把
```ts
const opaque = /^\d{10,13}$/.test(base) || /^[a-f0-9]{24,}(?:[_-]raw)?$/i.test(base);
```
换成
```ts
const opaque = isOpaqueName(base);
```
（`isOpaqueName` 从 `../lib/format` 导入。）

`itemDetail.ts` 的 `heroTitleOf` 末尾兜底改为：

```ts
if (artist) return displayTag(artist);
return isOpaqueName(item.n.replace(/\.[^.]+$/, '')) ? '未命名作品' : displayTitle(item.n);
```

- [ ] **Step 6: 验证**

```bash
cd /d/Code/Kanalib/web && pnpm run typecheck && pnpm run test && pnpm run build && (pnpm exec vite preview --port 4273 &) && sleep 3 && node scripts/wall_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/shots
```
Expected: 卡面不再出现哈希标题（无标题时只留日期 meta 行）；详情 44px 标题显示「未命名作品」或语义名。

- [ ] **Step 7: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add src/lib/format.ts src/lib/format.test.ts src/components/WallCard.tsx src/lib/itemDetail.ts && git commit -m "fix(title): treat prefixed and mixed hashes as opaque names on cards and in detail"
```

---

### Task 7: B4 卡片 role + B5 键盘聚焦

**Files:**
- Modify: `web/src/components/WallCard.tsx:223-241`（props）、`:354-384`（根节点与 onKeyDown）
- Modify: `web/src/components/Wall.tsx:1148-1179`（抽出聚焦回调）、`:1600-1610`（传给 WallCard）
- Modify: `web/scripts/wall_a11y_check.mjs`、`web/scripts/wall_ui_check.mjs`（新增断言）

**Interfaces:**
- Consumes: `onSpotlightChange?: (item, anchor?, rect?, index?) => void`（Wall 现有 prop）
- Produces: `WallCard` 新增 prop `onSpotlight?: (item: WallItem, index: number, tile: HTMLElement) => void`；根节点 role 随状态切换。

- [ ] **Step 1: 抽出 Wall 的聚焦回调**

在 `Wall.tsx` 里把 pointerup 里的聚焦计算抽成 callback（保持现有行为），并支持「再次触发 = 退出聚焦」：

```ts
const spotlightTile = useCallback(
  (tile: HTMLElement | null, item: WallItem, index: number) => {
    if (activeIdRef.current === item.id) {
      setActiveId(null);
      setActiveIndex(null);
      onSpotlightChange?.(null);
      return;
    }
    setActiveId(item.id);
    setActiveIndex(index);
    const box = tile?.getBoundingClientRect();
    const hostBox = viewportRef.current?.getBoundingClientRect();
    const cam = cameraRef.current;
    const worldRect =
      box && hostBox
        ? {
            x: (box.left - hostBox.left + cam.x) / cam.zoom + originRef.current.x,
            y: (box.top - hostBox.top + cam.y) / cam.zoom + originRef.current.y - verticalSlack / cam.zoom,
            w: box.width / cam.zoom,
            h: box.height / cam.zoom,
          }
        : undefined;
    const anchor = worldRect ? { x: worldRect.x + worldRect.w / 2, y: worldRect.y + worldRect.h / 2 } : undefined;
    onSpotlightChange?.(item, anchor, worldRect, index);
  },
  [onSpotlightChange, verticalSlack],
);
```

`activeIdRef`：`const activeIdRef = useRef(activeId); activeIdRef.current = activeId;`。pointerup 的单击分支改为调用 `spotlightTile(tile, item, index)`（保留双击判定与 `lastClick` 逻辑不动）。

- [ ] **Step 2: WallCard 接入键盘聚焦与 role**

props 增加 `onSpotlight?: (item: WallItem, index: number, tile: HTMLElement) => void;`

根节点：

```tsx
role={spotlight || infoMounted ? 'group' : 'button'}
aria-keyshortcuts="Enter Space"
```

onKeyDown：

```tsx
onKeyDown={(event) => {
  if (focusCardNeighbor(event)) return;
  if (event.key !== 'Enter' && event.key !== ' ') return;
  event.preventDefault();
  event.stopPropagation();
  if (event.key === ' ') onSpotlight?.(item, index, event.currentTarget);
  else onOpen(item, index);
}}
```

`Wall.tsx` 传 `onSpotlight={(item, index, tile) => spotlightTile(tile, item, index)}`。

- [ ] **Step 3: 探针断言**

`wall_a11y_check.mjs`：加断言「任意 `role="button"` 元素内不含可聚焦后代（button / a[href] / [tabindex]:not([tabindex="-1"])）」。

`wall_ui_check.mjs`：加断言「Tab 到卡片后按 Space 出现 `.tile--spotlight` 且 `.tile__chip` 的 opacity 为 1；按 Enter 进入详情」。

- [ ] **Step 4: 验证**

```bash
cd /d/Code/Kanalib/web && pnpm run typecheck && pnpm run build && (pnpm exec vite preview --port 4273 &) && sleep 3 && node scripts/wall_ui_check.mjs http://127.0.0.1:4273/ web/screenshots/review-2026-12-06/fixed/ui-check && node scripts/wall_a11y_check.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/a11y
```
Expected: 两个探针全绿。

- [ ] **Step 5: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add src/components/WallCard.tsx src/components/Wall.tsx scripts/wall_a11y_check.mjs scripts/wall_ui_check.mjs && git commit -m "fix(card): switch role when nested controls appear and add a keyboard path to spotlight"
```

---

### Task 8: M3 强调色收敛 + M4 状态色 + M5 will-change + D4 浮点 + D7 reduced-motion

**Files:**
- Modify: `web/src/components/detail.css:43`（M5）、`:151-159`（M3 播放条）、`:506-508`（M3 胶卷当前项）、`:409`（M4）、`:47-53`（D7）
- Modify: `web/src/styles.css:97`（M3 选区）、`:398-399`（M3 状态点发光）、`:1489`（M3 文字色）、`:309`（M4）、`:1210`（D4 浮点）
- Modify: `web/src/components/inspector.css:384`（M3）、`:403`（M4）
- Modify: `web/scripts/wall_style_guard.mjs`（新增护栏）

**Interfaces:**
- Produces: 源码里 accent 只出现在 `outline`、`box-shadow: inset`、背景光晕与 2px 进度线；无红/绿状态色；无 `will-change`。

- [ ] **Step 1: M3 强调色收敛**

```css
/* detail.css 播放条：平涂 2px，去掉渐变与外发光 */
.view__playbar { background: var(--accent); box-shadow: none; }

/* detail.css 胶卷当前项：外环改内描边 */
.view__filmstrip .is-current {
  border-color: color-mix(in srgb, var(--ink) 28%, transparent);
  box-shadow: inset 0 0 0 2px var(--accent);
}

/* styles.css 状态点：去掉外发光 */
.seam__dot { box-shadow: none; }

/* styles.css 选区：accent 底改 ink 底 */
::selection { background: color-mix(in srgb, var(--ink) 24%, transparent); }

/* styles.css / inspector.css：accent 文字色改 ink */
color: var(--ink);
```

- [ ] **Step 2: M4 状态色改 ink**

- `styles.css:309` 错误横幅：`#ff9d8f` → `var(--ink)`，底色用 `color-mix(in srgb, var(--ink) 12%, transparent)`；文案前缀保留「出错了：」。
- `inspector.css:403` 完成态：`#9fe0b4` → `var(--ink)`；未完成态保持 `var(--ink-soft)`，用透明度区分。
- `detail.css:409` 关闭按钮 hover：`rgba(220,70,70,.35)` → `color-mix(in srgb, var(--ink) 12%, transparent)`。

- [ ] **Step 3: M5 / D4 / D7**

- `detail.css:43` 删除 `will-change: transform;`。
- `styles.css:1210` `55.00000000000001%` → `55%`。
- `detail.css` 的 reduced-motion 块补上 `.view--detail .view__track--next, .view--detail .view__track--prev { animation: none; }`（只关位移，保留淡入）。

- [ ] **Step 4: 护栏**

`wall_style_guard.mjs` 增加三条断言：
1. 源码不含 `will-change`。
2. 源码不含 `#ff9d8f` / `#9fe0b4` / `rgba(220,70,70`。
3. `var(--accent)` 只出现在白名单上下文：`outline`、`box-shadow: inset`、背景光晕（`radial-gradient`）、2px 进度线/状态点 `background`。

- [ ] **Step 5: 验证**

```bash
cd /d/Code/Kanalib/web && node scripts/wall_style_guard.mjs && pnpm run build && (pnpm exec vite preview --port 4273 &) && sleep 3 && node scripts/wall_probe_detail_nav.mjs && node scripts/wall_state_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/states
```
Expected: 护栏全绿；详情翻页动画正常；状态矩阵无红绿。

- [ ] **Step 6: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add src/styles.css src/components/detail.css src/components/inspector.css scripts/wall_style_guard.mjs && git commit -m "fix(style): confine accent to strokes, drop red/green state colors, remove will-change"
```

---

### Task 9: B3 + U5 隐没态不可聚焦

**Files:**
- Modify: `web/src/components/detail.css:345-356`
- Modify: `web/src/styles.css:176-201`
- Modify: `web/src/components/Detail.tsx`（确认 `is-chrome-idle` 在抽屉打开时不置位）
- Modify: `web/scripts/wall_a11y_check.mjs`

**Interfaces:**
- Produces: `is-chrome-idle` / `is-immersive` 下 chrome 与侧栏的可聚焦元素数为 0。

- [ ] **Step 1: chrome 隐没加 visibility**

```css
html.is-chrome-idle .view--detail .view__chrome,
.app.is-immersive .view--detail .view__chrome {
  opacity: 0;
  visibility: hidden;
  pointer-events: none;
  transition:
    opacity 420ms var(--ease),
    visibility 0s linear 420ms;
}
```

- [ ] **Step 2: 侧栏隐没加 visibility**

在 `styles.css` 的 `.app.is-immersive .seam.rail` 规则**之后**追加（保证同优先级下后写者胜）：

```css
html.is-chrome-idle .seam.rail {
  opacity: 0;
  visibility: hidden;
  pointer-events: none;
  transition:
    background-color 240ms var(--ease),
    opacity 220ms var(--ease),
    transform 220ms var(--ease),
    visibility 0s linear 220ms;
}
```

窄屏底栏（≤760 的 `.seam.rail` 变体）与 `.app.is-immersive .seam.rail` 已带 `visibility: hidden`，无需重复。

- [ ] **Step 3: 确认抽屉打开时不置 idle**

读 `Detail.tsx` 的 idle effect（`:496-521`）：若抽屉打开（`infoOpen`）时仍会置 `is-chrome-idle`，加条件 `if (infoOpen) return;`（规格：抽屉打开时 chrome 让位但不隐没）。

- [ ] **Step 4: 探针断言**

`wall_a11y_check.mjs`：加断言——在详情页等待 3.2s 使 `html.is-chrome-idle` 置位后，`document.querySelectorAll('.view__chrome button, .view__chrome [tabindex], .seam.rail button')` 中「可见（`visibility !== 'hidden'` 且 `opacity !== 0`）」的元素数为 0；按 `H` 进入沉浸后同样为 0；任意输入后恢复可聚焦。

- [ ] **Step 5: 验证**

```bash
cd /d/Code/Kanalib/web && pnpm run typecheck && pnpm run build && (pnpm exec vite preview --port 4273 &) && sleep 3 && node scripts/wall_a11y_check.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/a11y && node scripts/wall_ui_check.mjs http://127.0.0.1:4273/ web/screenshots/review-2026-12-06/fixed/ui-check
```
Expected: 全绿。

- [ ] **Step 6: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add src/styles.css src/components/detail.css src/components/Detail.tsx scripts/wall_a11y_check.mjs && git commit -m "fix(a11y): hide idle and immersive chrome from the focus order and the accessibility tree"
```

---

### Task 10: U2 详情与墙同一空间（相机推近 / 返回拉回）

**Files:**
- Modify: `web/src/App.tsx:1019-1036`（`handleOpen`）、`:1126-1128`（`handleBack`）、`:1379-1481`（`<main>` 结构）、`:1505-1548`（WallView props）
- Modify: `web/src/components/Wall.tsx:20-30`（`controlsRef` 类型）、`:878-884`（注册句柄）、新增 `pushIn` / `pullBack`
- Modify: `web/src/components/detail.css`（详情覆盖层定位确认）
- Modify: `web/scripts/wall_probe_detail_nav.mjs`、`web/scripts/wall_probe_recover.mjs`

**Interfaces:**
- Consumes: `controlsRef`（Wall 现有 `WallControls`）
- Produces: `WallControls` 新增 `pushIn(itemId: string): void` 与 `pullBack(): void`；`App` 在详情打开期间保持 `WallView` 挂载（冻结 props）。

- [ ] **Step 1: Wall 提供推近/拉回**

```ts
export interface WallControls {
  zoomBy: (factor: number) => void;
  zoomReset: () => void;
  goHome: () => void;
  pushIn: (itemId: string) => void;
  pullBack: () => void;
}
```

```ts
const pushedFrom = useRef<{ camera: Camera; origin: { x: number; y: number } } | null>(null);

/** 详情打开：相机推近到该卡，让墙与详情落在同一空间。 */
const pushIn = useCallback(
  (itemId: string) => {
    const tile = renderedTiles.find((entry) => entry.item.id === itemId);
    if (!tile) return;
    if (!pushedFrom.current) {
      pushedFrom.current = { camera: { ...cameraRef.current }, origin: { ...originRef.current } };
    }
    const hostWidth = viewportRef.current?.clientWidth || viewWidth;
    const zoom = Math.min(
      MAX_ZOOM,
      Math.max(cameraRef.current.zoom, Math.min(hostWidth / tile.rect.w, size.h / tile.rect.h)),
    );
    glideTo({
      zoom,
      x: (tile.rect.x + tile.rect.w / 2 - originRef.current.x) * zoom - hostWidth / 2,
      y: (tile.rect.y + tile.rect.h / 2 - originRef.current.y) * zoom - size.h / 2,
    });
  },
  [glideTo, renderedTiles, size.h, viewWidth],
);

/** 详情返回：相机拉回打开前的位置与缩放。 */
const pullBack = useCallback(() => {
  const from = pushedFrom.current;
  pushedFrom.current = null;
  if (!from) return;
  setOriginSync(from.origin);
  glideTo(from.camera);
}, [glideTo, setOriginSync]);
```

`renderedTiles` 用 `cellTiles`（无限）与 `layout.tiles`（有限）合并后的当前渲染列表；`MAX_ZOOM` 若无现成常量，按现有缩放上限取用（读 `zoomByFactor` 的夹取逻辑）。注册到 `controlsRef.current`。

- [ ] **Step 2: App 保持墙挂载**

把 `<WallView … />` 的 props 收成一个对象，并在非详情路由时写入 ref：

```ts
const wallPropsRef = useRef<React.ComponentProps<typeof WallView> | null>(null);
```

在墙分支里：`const wallProps = { …现有 props… }; wallPropsRef.current = wallProps;`

`<main>` 结构调整为：墙元素固定在第一个子节点位置（详情路由下用 `wallPropsRef.current` 渲染，包裹一层 `<div className="stage__wall" inert={Boolean(detailId)}>`），详情/总览/缺失页作为后续兄弟节点条件渲染。详情路由下不再走 `detailId ? <Detail/> : …` 的互斥分支，而是：

```tsx
{wallPropsRef.current ? (
  <div className="stage__wall" inert={Boolean(detailId)}>
    <WallView {...wallPropsRef.current} />
  </div>
) : null}
{detailId ? (detailItem ? <Detail … /> : …) : route.view === 'notfound' ? … : …}
```

要点：
- 墙元素在树中的位置与类型不变 → 详情打开时不卸载。
- 详情路由下 props 用 ref 里的冻结值，`resetKey` 不变 → 不触发重排。
- `inert` 让墙在详情期间退出焦点序与指针命中（Detail 覆盖层本身也挡住指针）。

- [ ] **Step 3: 详情覆盖层定位**

确认 `.view--detail` 覆盖整个 stage（`position: absolute; inset: 0` + 不透明底）。若当前依赖「墙被卸载」才不露底，补 `background: var(--bg)`；详情淡入期间墙会透出，这正是「同一空间」的过渡。

- [ ] **Step 4: 打开/返回接线**

```ts
const handleOpen = useCallback((item, _index, origin) => {
  setSummaryId(null);
  setDetailInfoHidden(true);
  setImmersive(false);
  returnFocusId.current = item.id;
  wallControls.current?.pushIn(item.id);
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  if (origin && !reduced) {
    const target = containRect(item.w, item.h, window.innerWidth, window.innerHeight);
    beginExpand();
    flyImage(tierUrl(wall.paths, 't512', item.id), origin, target);
  }
  navigate(detailHref(item.id));
}, [wall.paths]);

const handleBack = useCallback(() => {
  wallControls.current?.pullBack();
  navigate(listHref.current);
}, []);
```

详情内翻页（`handleDetail`）不动相机：目标图不一定在当前视野里，相机跟随会与 Detail 自身的滑动冲突。

- [ ] **Step 5: 探针断言**

`wall_probe_recover.mjs`：加断言——打开详情前记录相机（通过 `window.__kanalibCamera` 调试钩子或探针读取 `.world` 的 transform），返回后 transform 与打开前一致（误差 < 1px），且墙未卸载（`.tile` 数量与打开前相同）。

`wall_probe_detail_nav.mjs`：确认详情翻页与沉浸仍全绿。

- [ ] **Step 6: 验证**

```bash
cd /d/Code/Kanalib/web && pnpm run typecheck && pnpm run build && (pnpm exec vite preview --port 4273 &) && sleep 3 && node scripts/wall_probe_detail_nav.mjs && node scripts/wall_probe_detail_preload.mjs && node scripts/wall_probe_recover.mjs && node scripts/wall_probe_inspector_sheet.mjs && node scripts/wall_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/shots
```
Expected: 探针全绿；详情打开时墙在背后淡入、返回时相机拉回原位；返回后墙状态与打开前一致。

- [ ] **Step 7: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add src/App.tsx src/components/Wall.tsx src/components/detail.css scripts/wall_probe_recover.mjs && git commit -m "feat(detail): keep the wall mounted and push the camera in so detail shares the wall's space"
```

---

### Task 11: U6 方位感（回起点可见 + 随机跳一处）

**Files:**
- Modify: `web/src/components/Wall.tsx`（新增 `jumpRandom`，注册到 `controlsRef`）
- Modify: `web/src/components/Sidebar.tsx`（操作组与「更多」浮层加入口、`aria-keyshortcuts`）
- Modify: `web/src/components/Wall.tsx:1616-1623`（首屏提示文案）
- Modify: `web/scripts/wall_ui_check.mjs`

**Interfaces:**
- Consumes: `controlsRef`（Task 10 扩展后的 `WallControls`）
- Produces: `WallControls.jumpRandom(): void`；`R` 快捷键；提示文案含「Home 回起点」。

- [ ] **Step 1: Wall 实现随机跳一处**

```ts
/** 随机跳一处：跳到远处随机格子，起点仍是「回到起点」。 */
const jumpRandom = useCallback(() => {
  stopInertia();
  stopGlide();
  const cell = 6 + Math.floor(Math.random() * 10); // 6–15 格远，肉眼可辨的位移
  const signX = Math.random() < 0.5 ? -1 : 1;
  const signY = Math.random() < 0.5 ? -1 : 1;
  const cam = cameraRef.current;
  const worldX = originRef.current.x + (cam.x / cam.zoom) + signX * cell * cellWidth;
  const worldY = originRef.current.y + (cam.y / cam.zoom) + signY * cell * cellHeight;
  glideTo({
    zoom: cam.zoom,
    x: (worldX - originRef.current.x) * cam.zoom - viewWidth / 2,
    y: (worldY - originRef.current.y) * cam.zoom - size.h / 2,
  });
}, [cellHeight, cellWidth, glideTo, size.h, stopGlide, stopInertia, viewWidth]);
```

`R` 快捷键与 `Home` 同一套监听（输入框内不触发），注册 `controlsRef.current.jumpRandom`。

- [ ] **Step 2: 入口与可访问名**

`Sidebar.tsx`：在导航操作组（图标行）与 ≤560 的「更多」浮层各加一个「随机跳一处」按钮，`aria-label="随机跳一处"`、`title="随机跳一处（R）"`、`aria-keyshortcuts="R"`，点击调用 `canvasOps`/对应 controls（与「回起点」同一通道）。回起点按钮补 `aria-keyshortcuts="Home"`。

- [ ] **Step 3: 首屏提示**

`Wall.tsx` 的 `.canvas__hint` 桌面文案补「Home 回起点 · R 随机跳一处」；移动文案补「回起点」入口说明（底部条已有按钮，提示只提手势）。

- [ ] **Step 4: 探针断言**

`wall_ui_check.mjs`：加断言——按 `R` 后 `.world` 的 transform 发生变化且 200ms 内无空白带（`.tile` 数量 > 0）；按 `Home` 回到起点格。

- [ ] **Step 5: 验证**

```bash
cd /d/Code/Kanalib/web && pnpm run typecheck && pnpm run build && (pnpm exec vite preview --port 4273 &) && sleep 3 && node scripts/wall_ui_check.mjs http://127.0.0.1:4273/ web/screenshots/review-2026-12-06/fixed/ui-check && node scripts/wall_probe_edge.mjs
```
Expected: 全绿。

- [ ] **Step 6: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add src/components/Wall.tsx src/components/Sidebar.tsx scripts/wall_ui_check.mjs && git commit -m "feat(wall): add jump-to-random and surface the home action"
```

---

### Task 12: M6 强调色渐进取样

**Files:**
- Modify: `web/src/App.tsx:912-929`

**Interfaces:**
- Consumes: `accentOf(id, url)`、`blendAccents(colors)`（现有）
- Produces: 首页只要有 ≥1 张取样成功就更新 `--accent`，并在更多图加载后继续精修。

- [ ] **Step 1: 改为渐进取样**

```ts
useEffect(() => {
  if (route.view !== 'wall' || spotlightItem || focusItems.length === 0) return;
  let alive = true;
  void (async () => {
    const sampled: { hex: string; weight: number }[] = [];
    for (let index = 0; index < focusItems.length; index += 1) {
      const item = focusItems[index];
      const hex = await accentOf(item.id, tierUrl(wall.paths, 't256', item.id));
      if (!alive) return;
      if (!hex) continue;
      sampled.push({ hex, weight: focusItems.length - index });
      const blended = blendAccents(sampled);
      if (blended) document.documentElement.style.setProperty('--accent', blended);
    }
  })();
  return () => {
    alive = false;
  };
}, [focusItems, wall.paths, route.view, spotlightItem]);
```

要点：每次 await 后先查 `alive`；拿到第一张就写 `--accent`，不再等全部。

- [ ] **Step 2: 验证**

```bash
cd /d/Code/Kanalib/web && pnpm run typecheck && pnpm run build && (pnpm exec vite preview --port 4273 &) && sleep 3 && node scripts/wall_state_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/states && node scripts/wall_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/shots
```
Expected: 正常态 `--accent` 不等于回退灰 `#8f8f92`（探针或截图里的当前项描边带色）；弱网骨架态仍为回退灰。

- [ ] **Step 3: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add src/App.tsx && git commit -m "fix(accent): apply the sampled accent as soon as the first image resolves"
```

---

### Task 13: M7 邻居最小短边口径对齐

**Files:**
- Modify: `web/src/lib/world.ts:575-578`（`spotlightMinShort`）或 `docs/backlog/photo-wall-status.md` §3
- Modify: `web/scripts/wall_shots.mjs`（`minW` 统计口径）

**Interfaces:**
- Produces: 探针输出与文档数值一致，且文档写明统计口径。

- [ ] **Step 1: 判定口径**

读 `wall_shots.mjs` 里 `minW` 的计算：确认它统计的是「聚焦卡的邻居」还是「视野内所有卡」。

- [ ] **Step 2: 二选一（按 Step 1 的结论）**

- 若 `minW` 只统计邻居卡、实测 74 < 文档 104：修 `world.ts` 的 `spotlightMinShort`，让 1440 下邻居短边不低于 104（放不下就继续减邻图数量，这是该函数已有的策略），并把文档数值改为实测值。
- 若 `minW` 含非邻居卡：修探针只统计邻居卡，并把 `photo-wall-status.md` §3 的数值改为探针实测值。

两种情况都必须在 `photo-wall-status.md` §3 写明统计口径（邻居/全部、是否含缝隙）。

- [ ] **Step 3: 验证**

```bash
cd /d/Code/Kanalib/web && pnpm run build && (pnpm exec vite preview --port 4273 &) && sleep 3 && node scripts/wall_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/shots
```
Expected: `report.json` 的 `minW` 与 `photo-wall-status.md` §3 一致。

- [ ] **Step 4: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add src/lib/world.ts scripts/wall_shots.mjs && cd /d/Code/Kanalib && git add docs/backlog/photo-wall-status.md && git commit -m "fix(qa): align the neighbor short-side metric between probe and status doc"
```

> 子模块与主仓库是两个 git 仓库，需分别提交；主仓库的提交同样需用户确认。

---

### Task 14: D1 / D2 / D3 / D5 / D6 / D8 债务清理

**Files:**
- Modify: `web/src/styles.css:358-514`（D1 旧竖向 seam 死块）、`:1605-1731`（D2 重复 `.tags`/`.tagcard`）、`:root`（D3 未使用 token）、`:1200-1201`（D6 注释）
- Modify: `web/src/lib/layout.ts`（D5）
- Modify: 状态矩阵相关 CSS（D8）

**Interfaces:**
- Produces: 无 `writing-mode`、无重复标签规则、无死 token、无死函数；卡片/胶卷/面板 chip 有 `:active` 与 `:focus-visible`。

- [ ] **Step 1: D1 死块**

先证明无引用，再删：

```bash
cd /d/Code/Kanalib/web && grep -rn "seam--vertical\|seam__rail\|vertical-rl" src --include=*.tsx --include=*.ts | head
```
Expected: 无 JSX/TS 引用（只有 `styles.css` 自身）。确认后删除 `styles.css:358-514` 整块，并在 `wall_style_guard.mjs` 加断言「源码不含 `writing-mode`」。

- [ ] **Step 2: D2 重复规则**

以 `src/components/taggallery.css` 为唯一所有者，删除 `styles.css:1605-1731` 中重复的 `.tags` / `.tagcard` 规则。删除前逐条比对：若 `styles.css` 的某条规则在 `taggallery.css` 里没有等价物，先补进 `taggallery.css` 再删。

- [ ] **Step 3: D3 未使用 token**

```bash
cd /d/Code/Kanalib/web && for t in $(grep -o '^\s*--[a-z0-9-]*' src/styles.css | tr -d ' ' | sort -u); do n=$(grep -rc "var($t)" src --include=*.css --include=*.tsx | awk -F: '{s+=$2} END {print s}'); [ "$n" = "0" ] && echo "unused: $t"; done
```
Expected: 列出未被引用的 token。逐个判断：确实无人引用则删除；被 JS 写入（如 `--accent`、`--rail-w`）则保留并在注释里写明来源。

- [ ] **Step 4: D5 layout.ts**

删除 `readLayoutMetrics`（零调用）与重复的 208/60/300/900 常量；`INSPECTOR_WIDTH` 若仍被引用则保留，否则删除。删除后 `pnpm run typecheck` 必须通过（证明确实无引用）。

- [ ] **Step 5: D6 注释**

`styles.css` 的 `.canvas__hint` 注释「窄屏直接不出现」与实现不符（≤760 显示移动文案）——改为与实现一致。

- [ ] **Step 6: D8 交互态**

为卡片、胶卷项、面板 chip 补 `:active`（ink 12% 底）与 `:focus-visible`（`outline: 2px solid var(--accent); outline-offset: -2px`）；`wall_state_shots.mjs` 增补 hover / focus / active 三态截图。

- [ ] **Step 7: 验证**

```bash
cd /d/Code/Kanalib/web && node scripts/wall_style_guard.mjs && pnpm run typecheck && pnpm run test && pnpm run build && (pnpm exec vite preview --port 4273 &) && sleep 3 && node scripts/wall_state_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/states && node scripts/wall_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/shots
```
Expected: 护栏全绿；标签总览/标签墙截图与改动前一致（证明 D2 未丢规则）。

- [ ] **Step 8: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add src/styles.css src/lib/layout.ts src/components/taggallery.css scripts/wall_style_guard.mjs scripts/wall_state_shots.mjs && git commit -m "chore(debt): drop dead seam styles, duplicate tag rules, unused tokens and layout constants"
```

---

### Task 15: 全量验证、文档回写与清理

**Files:**
- Modify: `docs/backlog/photo-wall-v3.md`（缝隙/圆角口径、U2/U5/U6 状态机）
- Modify: `docs/backlog/photo-wall-status.md`（实测数值与已闭环项）
- Modify: `docs/backlog/pending/web-design-qa-2026-12-06.md`（状态回写）
- Modify: `docs/backlog/registry.md`、`docs/backlog/pending/overview.md`（F-093 状态）
- Delete: `web/.backup-2026-12-06/`（确认无需回滚后）

**Interfaces:**
- Consumes: Task 2–14 的全部改动
- Produces: 一份可复核的证据目录与回写后的文档。

- [ ] **Step 1: 全量探针**

```bash
cd /d/Code/Kanalib/web && pnpm run typecheck && pnpm run test && pnpm run build && (pnpm exec vite preview --port 4273 &) && sleep 3 \
 && node scripts/wall_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/shots \
 && node scripts/wall_ui_check.mjs http://127.0.0.1:4273/ web/screenshots/review-2026-12-06/fixed/ui-check \
 && node scripts/wall_state_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/states \
 && node scripts/wall_a11y_check.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/a11y \
 && node scripts/wall_contrast_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/contrast \
 && python scripts/check_wall_contrast.py web/screenshots/review-2026-12-06/fixed/contrast \
 && node scripts/wall_style_guard.mjs \
 && node scripts/wall_probe_tag_threshold.mjs && node scripts/wall_probe_tag360.mjs && node scripts/wall_probe_edge.mjs \
 && node scripts/wall_probe_detail_nav.mjs && node scripts/wall_probe_detail_preload.mjs && node scripts/wall_probe_recover.mjs \
 && node scripts/wall_probe_inspector_sheet.mjs \
 && python scripts/wall_manifest_check.py public/data
```
Expected: 全部 PASS。任何一条失败都回到对应任务修，不得跳过。

- [ ] **Step 2: 文档自检**

```bash
cd /d/Code/Kanalib && bash scripts/check_backlog_docs.sh
```
Expected: 无 ID 缺失、无状态互斥冲突。

- [ ] **Step 3: 规格回写**

`photo-wall-v3.md`：§2.3 缝隙由「6px 或 8px」改为「4px」；卡片圆角由 `--r-12` 改为 `--r-0`（面板圆角不变）；§2.6 补「详情与墙同一空间：打开时相机推近、返回时拉回，墙不卸载」；§1.1 补「随机跳一处已实现（`R`）」。

`photo-wall-status.md`：把 §3 的邻居最小短边改成 Task 13 对齐后的实测值与口径；把本轮已闭环项写进对应章节。

`web-design-qa-2026-12-06.md`：把每条 B/M/D/U 的状态从「待修」改为「已修复 + 证据路径」；未闭环项（DQ-12 真实设备）单独保留。

`registry.md` / `pending/overview.md`：F-093 状态改为「已实现」（若全部闭环）或保留「实现中」并写明剩余项。

- [ ] **Step 4: 清理备份**

确认无需回滚后删除 `web/.backup-2026-12-06/`（这是本轮自己创建的归档，可直接删）。

- [ ] **Step 5: 提交（需用户确认后执行）**

```bash
cd /d/Code/Kanalib/web && git add -A && git commit -m "test(qa): record the 2026-12-06 design QA fix evidence"
cd /d/Code/Kanalib && git add docs/backlog && git commit -m "docs(backlog): close F-093 design QA findings and update the wall spec"
```

> 两个仓库分别提交；主仓库若存在其他代理的未提交改动，只 `git add docs/backlog` 指定路径，不做全量 add。

---

## 自检记录

**规格覆盖**：B1→Task 2；B2/B7→Task 4；B3/U5→Task 9；B4/B5→Task 7；B6→Task 3；M1/U7→Task 5；M2→Task 6；M3/M4/M5/D4/D7→Task 8；M6→Task 12；M7→Task 13；D1/D2/D3/D5/D6/D8→Task 14；U2→Task 10；U6→Task 11；U3 明确不做（Global Constraints）。验收命令集中在 Task 15。

**类型一致性**：`rebaseCamera(camera, origin, cellWidth, cellHeight, zoom, limit)`（Task 3 定义、Task 3/10 使用）；`WallControls.pushIn/pullBack/jumpRandom`（Task 10 定义、Task 10/11 使用）；`isOpaqueName(base)`（Task 6 定义、Task 6 使用）；`onSpotlight(item, index, tile)`（Task 7 定义、Task 7 使用）；`setOriginSync` / `originRef`（Task 3 定义、Task 3/7/10/11 使用）。

**已知待定项**：Task 13 的二选一分支取决于 `wall_shots.mjs` 的 `minW` 统计口径，Step 1 已给出判定方法与两条收口路径；Task 10 的 `renderedTiles` 与 `MAX_ZOOM` 需在实现时对齐 `Wall.tsx` 现有命名（`cellTiles` / `layout.tiles` / `zoomByFactor` 的夹取常量）。

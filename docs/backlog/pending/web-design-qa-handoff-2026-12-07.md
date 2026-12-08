# 网页墙 F-093 交接：三项未闭环（2026-12-07）

> 上级索引：[overview.md](overview.md) · 本轮正文：[web-design-qa-2026-12-06.md](web-design-qa-2026-12-06.md)（F-093）· 前序：[web-design-qa-followup.md](web-design-qa-followup.md)（F-092）· 视觉规格：[../photo-wall-v3.md](../photo-wall-v3.md) · 现状：[../photo-wall-status.md](../photo-wall-status.md)
>
> 2026-12-07 交接。F-093 的 B1–B7 / M1–M7 / D1–D8 与 U1/U2/U4/U5/U6/U7 已全部落地并通过全量探针，**但全部改动尚未提交**。本文只登记三项**主动留出、未闭环**的工作，每项都写清现状、证据位置、难点与验收口径，接手人可直接对着改。
>
> 三项均**未获用户拍板**，不是遗漏，是明确停在「需另立条目 / 需实机 / 超出本轮范围」的位置。
>
> **2026-12-08 更正**：本文 §0.1 的「未提交」状态已过期——F-093 的前端与文档改动已入库（web 子模块 `8e99ada`；主仓 `docs/backlog/*` 已提交）。当前未提交的只有 U2 推近回归修复（`web/src/components/Wall.tsx` 冻结渲染集与缩放档位、`scripts/wall_probe_recover.mjs` 的 U2 空间断言、`scripts/check_backlog_docs.sh`）。另：§4 表里「`wall_probe_detail_preload` 基线同样失败」是错的，基线全过，那是 U2 引入的回归，已修复——详见 [web-design-qa-2026-12-06.md](web-design-qa-2026-12-06.md) §8.6。

## 0. 接手必读

### 0.1 提交状态

| 仓库 | 未提交内容 | 备注 |
|---|---|---|
| `web/`（子模块，分支 `main`，HEAD `d2f4f24`） | 15 个已改文件 + `src/lib/format.test.ts`、`src/lib/world.test.ts` 两个新文件 | 本轮全部前端改动 |
| 主仓 `scripts/` | `wall_shots` / `wall_ui_check` / `wall_state_shots` / `wall_a11y_check` / `wall_contrast_shots` / `wall_style_guard` / `wall_visual_probe` / `check_backlog_docs.sh` | 探针与自检 |
| 主仓 `docs/backlog/` | `photo-wall-v3.md`、`photo-wall-status.md`、`registry.md`、`pending/overview.md`、本文件 | 规格与状态回写 |

**主仓另有并发代理的未提交改动**（`crates/*`、`docs/architecture/*`、`crates/kanalib-web/src/migrate.rs`、`tests/schema_guard.rs`、`docs/superpowers/`），**不属于本轮，提交时必须剥离**——只 `git add docs/backlog scripts`，不做全量 add。

`.backup-2026-12-06/` 里本轮自建的 `web-src.tar.gz` / `scripts.tar.gz` 已永久删除；**保留的 `Cargo.toml.before-dev-cache-20261206-232902` 是并发代理的备份，不要删**。

### 0.2 探针环境的四个坑

| 坑 | 现象 | 解法 |
|---|---|---|
| 探针默认连 4281 | 不带 `--base` 时连基线端口，报 `Inspected target navigated or closed` | 跑当前构建一律显式 `--base http://127.0.0.1:4273/` |
| 构建被 shim 拦 | `pnpm run build` 被 `node-safe-delete-shim` 拦截，可能留下不完整 `dist`（`public/data` 是真实图片库，不能被清） | `pnpm exec vite build --emptyOutDir false`；重建前先停预览服务 |
| 缺 PIL | 默认 python 没有 PIL，`pip install` 在沙箱里被静默 SIGTERM | 用 `binaries/python/envs/default/Scripts/python.exe`（PIL 12.3.0）或 `C:\Program Files\Python314\python.exe` |
| Chrome 残留 | 探针跑完常残留上百个 Chrome 进程 + `Temp\kanalib-*` 临时 profile | 只杀命令行含 `user-data-dir=...Temp\kanalib-*` 的进程树，**先确认哪个是用户自己的浏览器**（本机 PID 49504 用 `Google\Chrome\User Data`） |

探针位置：计划文档写 `web/scripts/`，**实际在主仓 `scripts/`**。受限会话里 Chrome 必须 `--no-sandbox`，否则 CDP 立即断开。取样可复现：`wall_shots.mjs` / `wall_visual_probe.mjs` 支持 `--seed`，默认 `20261207`，`--seed random` 恢复随机。

---

## 1. 事项 A：墙卡按下反馈（`.tile:active` 不可用）

### 1.1 现状与根因

D8 要求给卡片补 `:active` 按下态。补完后实测发现**墙上的卡片永远不进入 `:active`**：

- `Wall.tsx:1141` 在 `onPointerDown` 里调 `host.setPointerCapture(event.pointerId)`，把指针捕获到画布。此后 `pointerup` 的 target 被重定向到画布，**激活状态被画布抢走**。
- 实测激活链只剩 `HTML`（CDP `Input.dispatchMouseEvent` 与真实输入同一路径）；对照 `.tagcard` / `.view__filmstrip-item` 的 `targetActive=true`。
- 因此 `.tile:active` 是**死规则**，已删除，并在原地留注释：`styles.css:948-949`。

本轮 D8 已补的是**其余**元素：`.tagcard`、`.view__filmstrip-item`、`.panel__chip`、`.inspector__chip` 的 `:active`（ink 12% 底），外加 `.inspector__chip:focus-visible`。状态截图因此从 18 项增到 20 项（含 `active 1440` / `active 390`），全部通过。

### 1.2 现有可复用的抓手

`PointerState` 已经记下了「按下时命中的卡片」：

| 位置 | 内容 |
|---|---|
| `Wall.tsx:161-162` | `downTile: HTMLElement \| null`，注释已写明「setPointerCapture 之后 pointerup 的 target 会被重定向到画布，必须提前记住」 |
| `Wall.tsx:1178` | `downTile: element?.closest<HTMLElement>('.tile') ?? null` |
| `Wall.tsx:1182-1184` | 长按判定用它 |
| `Wall.tsx:1300` | 点击/选卡判定用它 |

也就是说**按下瞬间的卡片 DOM 引用已经拿到**，不必新加采集逻辑。

### 1.3 难点（接手前先读这段）

1. **React 重渲染会冲掉手动加的类。** `WallCard.tsx:362` 的 `className` 是 React 拼的（`'tile' + enter + spotlight`）。用 `classList.add('tile--down')` 手动加类后，单击聚焦会触发重渲染并整体覆盖 `className`，手动类可能丢失——本轮踩过同型坑（预先打的 `data-*` 标记因单击聚焦重渲染丢失，探针里定位元素只能改用 `:active` 伪类）。
2. **按下态必须与拖拽解耦。** 卡片本身仍要能被拖（`Wall.tsx:1130-1133` 只跳过真正的交互控件，卡片走画布手势）。按下态要在「移动超过阈值 / 第二指落下（缩放）/ pointercancel」时立刻撤销，否则拖拽全程都显示按下态。
3. **双指缩放时不能误触发。** `Wall.tsx:1144-1161` 第二指落下会把单指平移标记为 `moved: true`，按下态也要随之清掉。

### 1.4 可选方案（未拍板）

| 方案 | 做法 | 风险 |
|---|---|---|
| A. DOM classList | `onPointerDown` 给 `downTile` 加 `tile--down`，`pointerup` / `pointercancel` / `moved` 时移除 | 最低成本；但与第 1 点冲突，需验证重渲染是否真会冲掉（React 只在 `className` 字符串变化时写 DOM，若按下瞬间不变化则可能保住） |
| B. React 状态 | 新增 `pressedTileId` state，`onPointerDown` 起、`pointerup` 止 | 重渲染可控、与现有 class 拼装一致；但按下瞬间多一次渲染，需确认不影响拖拽启动与 30s 拖拽不掉帧的口径 |
| C. 不做 | 卡片无按下态，靠 hover 微缩放 + 聚焦态表达 | 现状即此；与「卡片是 role=button」的可访问性预期略有落差 |

### 1.5 验收

- 真实鼠标按下卡片时可见 ink 12% 底（与 `.tagcard` 同口径）；拖拽开始即消失；双指缩放不误触发。
- `scripts/wall_state_shots.mjs` 增补墙卡 active 断言（当前只有 `active 1440/390` 覆盖非墙元素）。
- `scripts/wall_perf.mjs` 复跑，30s 拖拽掉帧约 0%、DOM 数与内存不爬坡（`photo-wall-status.md` §3）。
- `tsc` / `vitest` / `wall_style_guard` 保持全绿。

---

## 2. 事项 B：详情内翻页改相机平移 + 胶卷与墙同源

### 2.1 计划原口径：为什么本轮没做

U2 的落地口径原文是「翻页（←/→）改为相机在墙上平移，胶卷与墙同源」。本轮**只做了前半**（打开时相机推近、返回时拉回、墙不卸载），后半明确未做，依据是计划 Task 10 Step 4 的「详情内翻页不动相机」——避免与 Detail 自身的滑动冲突。要落地需另立条目。

### 2.2 当前实现（表格）

| 环节 | 现状 | 位置 |
|---|---|---|
| 详情 ←/→ | 键盘直接按 `items` 下标取相邻项调 `onOpenDetail` | `Detail.tsx:590-595` |
| 翻页门闩 | `if (slideRef.current) return;` 滑动进行中不响应按键 | `Detail.tsx:589` |
| 翻页动画 | `commitSlide` 在 `onAnimationEnd` 提交 | `Detail.tsx:541`、`:705` |
| 触摸横滑 | `onNavigate(dx < 0 ? 1 : -1)` | `Detail.tsx:316` |
| 胶卷数据 | `items.slice(routeIndex-3, routeIndex+4)`，`FILMSTRIP_RADIUS = 3` | `Detail.tsx:22`、`:636-645` |
| 详情浏览列表 | `detailBrowseItems`：优先 `shown`（当前可见列表次序），用 `detailNeighbors` 补 prev/next | `App.tsx:390-398` |
| 详情组件入参 | `items={detailBrowseItems}` | `App.tsx:1478-1486` |
| 放映循环 | 按 `detailBrowseItems` 下标 `(index + 1) % length` | `App.tsx:1079-1087` |

**关键结论：胶卷与翻页都是「线性列表下标相邻」，不是「墙上空间相邻」。** 这是与「胶卷与墙同源」的根本差异。

### 2.3 与墙的接口现状

| 项 | 现状 | 位置 |
|---|---|---|
| `pushedFrom` | 记录打开瞬间的相机与参考系 | `Wall.tsx:956` |
| `renderedRef` | `{ item, rect }[]`，**只含当前渲染（视野内）的卡** | `Wall.tsx:957`、`:1550`（`renderedRef.current = visible`） |
| `pushIn(itemId)` | 在 `renderedRef` 里找目标卡，按其 DOM 帧 rect 算 glide 目标；找不到就 `return` | `Wall.tsx:960-986` |
| `pullBack()` | 还原 `pushedFrom` 的相机与参考系 | `Wall.tsx:989-1000` |
| `programmaticGlide` | 程序化 glide 期间 `onTileFocus` 不介入（否则详情返回时焦点归位会掐断拉回） | `Wall.tsx:645`、`:681`、`:759`、`:789`、`:947`、`:978`、`:997` |

### 2.4 难点（这是三项里最重的）

1. **目标卡可能不在渲染集里。** 详情盖着墙时相机已推近，视野内只有少数卡，`renderedRef` 只含这些卡。`pushIn` 对不在渲染集里的 id 会直接 `return`。要做到「翻页 = 相机在墙上平移到下一张」，需要一个**世界坐标层面的反查**（给定当前卡的 cell 与格内位置 → 相邻格对应卡），这在 `world.ts` 现有接口里**没有现成函数**（`world.ts` 是按 cell 生成布局，探针与单测都按 cell 断言）。
2. **与 Detail 自身滑动冲突。** Detail 有 `slideRef` 门闩与 `commitSlide` 动画提交机制，相机平移若与它并行，会出现「详情滑动 + 相机移动」两套位移叠加。
3. **返回语义要重定义。** 现在返回 = 一次性 `pullBack()` 回到打开瞬间的相机。若翻页期间相机已平移到别处，返回时是回到「打开瞬间」还是「当前这张卡的位置」？`pushedFrom` 只存一份，语义需要重新拍板。
4. **有限墙与无界墙行为不同。** 无界墙按环带生成、需 rebase（B6 已改成相对相机 + 参考系 `origin`）；有限墙有边界回弹。相机平移在两种形态下的目标计算与边界处理不一样。
5. **胶卷同源会连带改放映与预取。** 胶卷换成「空间邻居」后，`detailBrowseItems` 的语义（`App.tsx:390`）、自动放映循环（`App.tsx:1079`）、详情预取窗口（`Detail.tsx:650-656`，`prefetchPreviewWindow(items, routeIndex, paths)`）都依赖线性下标，需要一并决定是否跟着换。

### 2.5 建议拆成两个子项（未拍板）

| 子项 | 内容 | 风险 | 依赖 |
|---|---|---|---|
| B-1 | **胶卷与墙同源**：胶卷取当前卡的墙上空间邻居（而非列表下标邻居），先只改显示，不动相机 | 低 | 需要 `world.ts` 提供「当前卡 → 空间邻居」查询 |
| B-2 | **详情内 ←/→ 改相机平移**：翻页时相机滑到相邻卡，详情内容随之替换 | 高 | 依赖 B-1 的邻居查询；需解决 2.4 的 2、3、4 三点 |

先做 B-1 单独验收（胶卷内容与墙上空间一致、`wall_probe_detail_nav` 不新增失败），再评估 B-2。

### 2.6 验收

- B-1：胶卷项与墙上当前卡的空间邻居一致；详情翻页、预取窗口、放映循环行为不回归。
- B-2：←/→ 翻页时相机平移到目标卡且无空白带；返回后相机回到预期位置（口径需先拍板）；`wall_probe_detail_nav` / `wall_probe_detail_preload` / `wall_probe_recover` 不新增失败。
- 无界墙 rebase 前后同一 cell 的屏幕坐标不变（`world.test.ts` 已有 rebase 断言）。

---

## 3. 事项 C：DQ-12 真实设备复验

### 3.1 原始定义（引自 [web-design-qa-followup.md](web-design-qa-followup.md) §1）

- **现状**：headless 合成滚轮/触控板探针仍有失败（`wall_shots` 的 `wheel.*` 三条），status 文档已说明真实手感需实机确认。
- **需要**：真实触控板 / 触屏 / 高分屏 DPR 各 1 轮，记录跟随误差、收敛时间、缩放锚点、底部条手势。
- **验收**：与 `photo-wall-status.md` §2.1 的历史数值对比，异常项单独登记。
- **阻塞原因**：本轮无人值守，无法接入真实输入设备。

### 3.2 必须实机判定真伪的三条 headless 失败

`wall_shots` 报这三条，**已与干净 HEAD（`d2f4f24`）基线逐字比对，确认非本轮回归**：

| 失败项 | 实测 |
|---|---|
| 输入活跃期失速 | 合成事件产物 |
| 触控板连续流不跟手 | 跟随误差 708px |
| 鼠标滚轮离散 glide 丢失 | 收敛 6ms |

这三条是**合成滚轮节奏**造成的，是否为真缺陷**只能由真实设备判定**——这正是 DQ-12 的核心价值。

### 3.3 对比基准（`photo-wall-status.md` §2.1 历史数值）

| 指标 | 改前 | 改后（合成事件实测） |
|---|---|---|
| 触控板连续平移跟随误差 | 72.7 px | 11.8 px |
| 快速滑动跟随误差 | 159.9 px | 23.7 px |
| 松手收敛时间 | 298 ms | 11 ms |
| 滚轮回滚帧数 | 12–36 帧 | 0 |
| 活跃期失速 | 0–12 ms | 0–12 ms |

回归闸门已写进 `wall_shots.mjs`（跟随误差 ≤24px、收敛 ≤80ms、鼠标 glide ≥60ms）。

### 3.4 需测清单

| 设备 | 必测项 |
|---|---|
| 真实触控板 | 连续平移跟随误差、松手收敛时间、双指缩放锚点、滚轮回滚 |
| 真实触屏（390） | 单指拖拽、长按概要、底部 tab 条手势拦截（缝区不拖拽/不缩放）、横向溢出 0 |
| 高分屏 DPR | 卡面文字对比度、概要遮罩边缘亮边（`wall_probe_mask_edge` 口径）、`backdrop-filter` 模糊半径 12px 下的帧率 |

### 3.5 环境注意

- headless 走 SwiftShader，帧率与 GPU 合成成本不代表真机。
- `wall_perf.mjs --seconds 30` 的「DOM 45–81 张、掉帧约 0%、长任务 0」也需在真机复测（常驻 `backdrop-filter` 每帧重采样底图，`photo-wall-v3.md` §2.4 要求按 §1.1 最后一条复测）。
- 若实机确认三条 headless 失败为真缺陷，需回到 `wall_shots.mjs` 的合成事件建模或手势实现，不在本文范围。

---

## 4. 共通验收命令

```bash
cd web && pnpm run typecheck && pnpm run test
pnpm exec vite build --emptyOutDir false     # 不要用 pnpm run build（safe-delete shim）
pnpm exec vite preview --port 4273           # 后台起服务

cd /d/Code/Kanalib
node scripts/wall_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/shots
node scripts/wall_ui_check.mjs http://127.0.0.1:4273/ web/screenshots/review-2026-12-06/fixed/ui-check
node scripts/wall_state_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/states
node scripts/wall_a11y_check.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/a11y
node scripts/wall_contrast_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/contrast
"/c/Users/Administrator/.workbuddy/binaries/python/envs/default/Scripts/python.exe" scripts/check_wall_contrast.py web/screenshots/review-2026-12-06/fixed/contrast
node scripts/wall_style_guard.mjs
node scripts/wall_probe_tag_threshold.mjs && node scripts/wall_probe_tag360.mjs && node scripts/wall_probe_edge.mjs
node scripts/wall_probe_detail_nav.mjs --base http://127.0.0.1:4273/
node scripts/wall_probe_recover.mjs --base http://127.0.0.1:4273/
node scripts/wall_perf.mjs --base http://127.0.0.1:4273/ --seconds 30
"/c/Users/Administrator/.workbuddy/binaries/python/envs/default/Scripts/python.exe" scripts/wall_manifest_check.py web/public/data
bash scripts/check_backlog_docs.sh
```

**已知会失败的探针**（基线同样失败，不是本轮回归，接手时不要误判为新问题）：

| 探针 | 失败项 | 定性依据 |
|---|---|---|
| `wall_shots` | 输入活跃期失速 / 触控板 708px / 离散 glide 6ms | 与基线逐字相同 |
| `wall_probe_detail_nav` | `arrowLeft` / `arrowRight` / `autoplay` / `sidebar` / `similar`（5 项） | 与基线失败集合完全一致 |
| `wall_probe_detail_preload` | ~~`open` / `rapid` / `weak`~~ | **已修复（2026-12-08）**：基线其实全过，失败是 U2 推近引入的回归，见 [web-design-qa-2026-12-06.md](web-design-qa-2026-12-06.md) §8.6 |
| `wall_probe_inspector_sheet` | 「检查器没有出现」 | 基线同样失败 |

## 5. 提交约定

- 提交前需**用户明确确认**；commit message 用 conventional 前缀 + 中文正文，**不加任何 AI 署名 trailer**（`Co-Authored-By` / `Signed-off-by` / `Generated-with` 一律不加）。
- 两个仓库分别提交：web 子模块一次；主仓只 `git add docs/backlog scripts`，避开并发代理的 `crates/*`、`docs/architecture/*`、`docs/superpowers/`。

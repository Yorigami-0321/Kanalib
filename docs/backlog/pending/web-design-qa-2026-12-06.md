# 网页墙 Design QA 与无界改造（F-093）

> 上级索引：[../../README.md](../../README.md) · 视觉规格：[../photo-wall-v3.md](../photo-wall-v3.md) · 现状：[../photo-wall-status.md](../photo-wall-status.md) · 前序：[web-design-qa-followup.md](web-design-qa-followup.md)（F-092）
>
> 2026-12-06 立项。来源：对 `web/` 子模块（分支 `main`，HEAD `d2f4f24`，工作区干净）的第二轮 Design QA。证据在 `web/screenshots/review-2026-12-06/`，探针为 `web/scripts/wall_*.mjs`（CDP，Chrome 需 `--no-sandbox`）。
>
> 口径：视觉契约仍以 `photo-wall-v3.md`（含 F-087 附录、§2.6 详情状态机）为唯一来源；本轮不改服务端 / schema / 发布器 / 部署。文档冲突以较新文档为准。
>
> 范围拍板（2026-12-06）：全部缺陷（B1–B7、M1–M7、D1–D8）+ 无界项 U2（详情与墙同一空间，相机推近）+ U7（弱化格子感）+ U1/U4/U5/U6 一并落地；**U3（四入口第二层统一无界）本轮不做**——`photo-wall-status.md` §1.1 已拍板只有「随机 + 无搜索 + ≥8 张」的标签墙无界，其余入口保留排序与搜索结果次序，统一无界会推翻该产品决定。

## 0. 判定汇总

| 级别 | 数量 | 条目 |
|---|---|---|
| 阻断（blocker） | 7 | B1–B7 |
| 主要（major） | 7 | M1–M7 |
| 债务（debt） | 8 | D1–D8 |
| 无界方向 | 6 做 / 1 不做 | U1、U2、U4、U5、U6、U7 做；U3 不做 |

Design QA 结论：**Fail**（7 条阻断未闭环）。关闭全部阻断与主要项后复跑探针与截图，目标是 Pass with warnings（剩余仅 DQ-12 真实设备复验）。

## 1. 阻断项

### B1 无限墙出现空白带（硬规则 11）

- 证据：`web/src/lib/world.ts:352`（`pickStrip` 在 `picked.length === 0` 时直接 return）、`:397`（`pickColumn` 在 `candidates.length === 0` 时直接 return）、`:435`（`layoutCell` 的 `used` 集合按 cell 新建）。
- 现象：池子在一个 cell 内被取尽后，后续条带/列返回空对象，cell 内留下整条空白；`wall_probe_tag_threshold.mjs` 在 8 张阈值边界 PASS，但视觉上阈值附近可见断带。硬规则 11 要求「任意方向拖 20000px 始终有新图、无空白带」。
- 根因：单 cell 需求大于池子容量时，分配器没有回绕。
- 修复口径：池子取尽时回绕复用（重置本 cell 的 `used`，但避开上一张，避免相邻重复），保证任何池子规模下 cell 都填满。`photo-wall-status.md` §1.1 已写明「8 张标签按 8 张循环，属阈值语义的预期观感」，回绕与该语义一致。
- 验收：`pnpm run test` 增补 world 单测（池子 < cell 需求时无空条带）；`node scripts/wall_probe_tag_threshold.mjs`、`node scripts/wall_probe_tag360.mjs` 全绿；1440 截图无空白带。

### B2 561–760px 底栏导航文字被吞（响应式反转）

- 证据：`web/src/styles.css:1998-2000`（`@media (max-width: 760px)` 内的 `.seam.rail .seam__nav .seam__label { display: none }`）在构建产物中位于 `web/src/components/sidebar.css:520`（`.app .seam.rail .seam__label { display: block; font-size: var(--fs-body) }`）之后，覆盖后者；≤560 时 `sidebar.css` 的五类选择器（`.app .seam.rail .seam__nav .seam__label`）优先级更高又恢复文字。
- 现象：760px 实测 12 个纯图标、无文字（`home-760.png`）；390px 反而有文字（`home-390.png`）。与 F-087「≤760 保留文字标签」相反，且窄屏比宽屏信息更少。
- 修复口径：删除 `styles.css` 的 ≤760 标签隐藏规则，标签可见性只由 `sidebar.css` 负责（≤760 13px、≤560 11px）。同步修 `wall_shots`/`wall_ui_check` 增加 561–760 档断言，防止回归。
- 验收：760 / 640 / 561 三档截图均有文字标签；≤560 仍为 5 个主入口 + 「更多」。

### B3 详情 chrome 与侧栏隐没后仍可聚焦

- 证据：`web/src/components/detail.css:351-355` 只做 `opacity: 0; pointer-events: none`，未设 `visibility`/`inert`；`web/src/components/Detail.tsx:415` 的 `inert` 只加在相邻失败窗格上。
- 现象：`is-chrome-idle`（3000ms 无操作）与 `is-immersive`（`H`）下，看不见的返回/翻页/胶卷/工具按钮与侧栏导航仍进 Tab 序、可被读屏朗读，键盘用户会掉进透明控件。
- 修复口径：隐没态同时加 `visibility: hidden`（淡出结束后生效，`transition: opacity 180ms, visibility 0s 180ms`），使元素退出焦点序与可访问树；唤回时同步恢复。沉浸态下侧栏同样处理（U5）。
- 验收：`node scripts/wall_a11y_check.mjs` 新增断言——`is-chrome-idle` / `is-immersive` 时 chrome 与侧栏的可聚焦元素数为 0；Tab 不会进入隐藏控件。

### B4 卡片 `role="button"` 内嵌 button（ARIA 违规）

- 证据：`web/src/components/WallCard.tsx:379` 根节点 `role="button"`；聚焦态渲染 `.tile__open` `<button>`（`:426-439`），摘要展开时渲染两个 `<button>`（`:448`、`:463`）。
- 现象：`role="button"` 不允许可聚焦后代，屏幕阅读器行为未定义；聚焦卡上「打开」与摘要条同时可聚焦。
- 修复口径：根节点 role 随状态切换——未聚焦/未展开摘要时 `role="button"`（此时确无可聚焦后代），出现内嵌按钮时改 `role="group"` 并保留 `aria-label`、`tabIndex` 与 Enter/Space 行为。键盘可达性由 B5 补齐。
- 验收：`wall_a11y_check` 增加断言——任意状态下 `role="button"` 元素内不含可聚焦后代。

### B5 键盘没有进入「原位聚焦」的路径

- 证据：`web/src/components/WallCard.tsx:369-377` 的 `onKeyDown` 只把 Enter 与 Space 都接到 `onOpen`；卡片聚焦态（名称 + 主标签 + 「打开」按钮）没有任何键盘入口。
- 现象：鼠标单击聚焦、双击打开；键盘只能直接进详情，无法看到卡面信息（硬规则 4 允许信息在 focus 时出现，但键盘拿不到）。
- 修复口径：Space = 原位聚焦（toggle），Enter = 打开详情；卡片加 `aria-keyshortcuts="Enter Space"`；`Wall.tsx` 提供与单击相同的聚焦回调。
- 验收：`wall_ui_check` 新增断言——Tab 到卡片后按 Space 出现 `.tile--spotlight` 且信息可见，按 Enter 进详情。

### B6 无限墙 rebase 方向错，画面跳变且相机不收敛

- 证据：`web/src/components/Wall.tsx:590-603` rebase 用加法（`camera.x + kx * cellWidth * zoom`）同时 `origin.x += kx * cellWidth`；`viewRect`（`:399-404`）只有 `camera.x / camera.zoom`，不含 `origin`；变换 `:1276` 为 `-camera.x + origin.x * camera.zoom`。
- 推导：当前实现里 `camera` 是绝对相机、`origin` 只压 DOM 坐标，`viewRect` 与之一致；一旦 rebase 触发，`camera` 变成约 2 倍、可见 cell 索引整体偏移，`viewRect` 又不含 `origin`，画面换图且 effect 反复触发，量级指数增长。
- 修复口径：把 `origin` 升级为「参考系偏移」——`viewRect` 计入 `origin`（`camera.x / zoom + origin.x`），变换改为 `-camera.x`（`camera` 变为相对相机的状态量），rebase 改为减法（`camera.x -= kx * cellW * zoom`、`origin.x += kx * cellW`），使绝对相机不变、画面不动、`|camera|` 收敛。纯数学抽成 `world.ts` 里的函数并写单测锁定「重定基前后同一 cell 的屏幕坐标不变」。
- 验收：`pnpm run test` 新增 rebase 单测（重定基前后屏幕坐标与可见 cell 集合一致）；`wall_probe_edge.mjs` 全绿；`wall_probe_tag360.mjs` 不回归。

### B7 搜索框没有可见焦点环

- 证据：`web/src/styles.css:662-670` 的 `.field input { outline: none }`，且没有 `.field:focus-within` 替代。
- 现象：键盘 Tab 到搜索框没有任何视觉反馈，违反 F-087 焦点规格与 WCAG 2.4.7。
- 修复口径：`.field:focus-within` 加 `outline: 2px solid var(--accent); outline-offset: -2px`（与导航 focus 口径一致），输入框自身保持无 outline。
- 验收：`wall_a11y_check` / `wall_state_shots` 增加搜索框聚焦态截图与断言（focus 时 outline 宽度 ≥ 2px）。

## 2. 主要项

### M1 卡面信息默认常驻（违反硬规则 4）

- 证据：`web/src/components/WallCard.tsx:218` 注释「标题常驻在左下角（不是 hover 才出现）」；`web/src/styles.css:1174-1188` 只把次级 `<small>` 做成条件显示，角标与标题始终可见；底部压暗 `.tile__shade` 也常驻。
- 现象：整屏每张卡都带文字与压暗，墙像文件管理器而不是图片本身，也放大了格子感。
- 修复口径：角标、标题、底部压暗默认 `opacity: 0`；在 `:hover`、`:focus-visible`、`[data-current]`、`.tile--spotlight`、摘要展开时显示。信息仍在可访问树内（`opacity` 不移除），`aria-label` / `title` / `img alt` 保持原样。
- 验收：1440 首页截图默认无卡面文字；hover/焦点/聚焦卡有文字；`check_wall_contrast.py` 复跑仍 ≥ 4.5:1；`wall_a11y_check` 可访问名不回归。

### M2 哈希文件名仍会变成标题（含 44px 详情标题）

- 证据：`web/src/components/WallCard.tsx:147-158` 的 `opaque` 判定只认「纯 10–13 位数字」与「纯 24+ 位 hex（可带 `-raw`）」；`web/src/lib/itemDetail.ts:65` 的 `heroTitleOf` 兜底直接 `displayTitle(item.n)`。
- 现象：带前缀的哈希名（如 `maomi_<40hex>`）与混入非 hex 字符的哈希名仍被当语义标题，卡面与详情 44px 大标题都显示无意义串。
- 修复口径：把「不透明文件名」判定抽成 `format.ts` 的 `isOpaqueName()`（含 ≥12 位 hex 连续段且段外字母 ≤10，或纯数字 ≥10 位，或纯 hex ≥16 位），卡面与 `heroTitleOf` 共用；`heroTitleOf` 在无角色/作品/画师且文件名为不透明时返回「未命名作品」，完整文件名留在检查器与 `title`/`aria-label`。
- 验收：`format.test.ts` 用真实样本文件名覆盖（前缀哈希 / 混入字符 / 纯数字 / 纯 hex / 语义名）；1440 详情截图标题不再是哈希。

### M3 强调色越界（违反 §2.1「只作状态出现」）

- 证据：`web/src/components/detail.css:151-159`（播放条 accent 渐变 + `0 0 12px` 外发光）、`:506-508`（胶卷当前项 accent 外环）、`web/src/styles.css:399`（`.seam__dot` `0 0 14px` 发光）、`:97`（`::selection` 用 accent 38% 底）、`web/src/components/inspector.css:384` 与 `web/src/styles.css:1489`（accent 直接当文字色）。
- 现象：强调色从「2px 内描边 + 少量状态点」扩散成发光、渐变、选区底与正文色，正是契约要防的装饰化。
- 修复口径：播放条改平涂 2px accent、无发光；胶卷当前项改 `inset 0 0 0 2px var(--accent)` 内描边；状态点去掉外发光；`::selection` 改 ink 底；accent 文字色改 `var(--ink)`。背景光晕（`styles.css:63`）是 §2.1 明写的例外，保留。
- 验收：`wall_style_guard.mjs` 增加断言——accent 只出现在 `outline`/`box-shadow: inset`/背景光晕/2px 进度线，白名单外报错。

### M4 非黑白状态色

- 证据：`web/src/styles.css:309`（`#ff9d8f` 错误横幅文字）、`web/src/components/inspector.css:403`（`#9fe0b4` 完成态）、`web/src/components/detail.css:409`（`rgba(220,70,70,.35)` 关闭按钮 hover）。
- 现象：界面出现红/绿语义色，违反「界面只用白/灰/黑」。
- 修复口径：状态靠文字与图标表达，颜色改 ink 透明度（错误横幅 = ink 文字 + ink 12% 底 + 「出错了：」前缀；完成态 = ink 100% vs 待办 ink 62%；hover = ink 12% 底）。
- 验收：`wall_style_guard.mjs` 断言源码不含 `#ff9d8f` / `#9fe0b4` / `rgba(220,70,70`；状态矩阵截图复看。

### M5 `will-change: transform`（违反 §2.5）

- 证据：`web/src/components/detail.css:43`。
- 修复口径：删除该声明；详情翻页仍靠 transform 过渡。
- 验收：`wall_probe_detail_nav.mjs` 全绿（翻页动画与状态不变）；`wall_style_guard.mjs` 断言无 `will-change`。

### M6 动态强调色长期停在回退灰

- 现象：本轮 1440 全套截图里 `pending=3`，首页与详情全程使用回退灰 `#8f8f92`，从未出现取样色。
- 根因方向：取样要求已加载的 t256 才更新，未就绪时保留旧值/回退灰；池子稀疏或加载慢时永远等不到。
- 修复口径：只要有 ≥1 张已加载就出强调色，并在更多图加载时重算；全部未加载时保持回退灰。
- 验收：`wall_state_shots` 弱网骨架态与正常态各出一张；正常态 `--accent` 不等于回退灰。

### M7 探针与文档的邻居最小短边数值不一致

- 现象：`photo-wall-status.md` §3 写「1440 下邻居最小短边 104px」，`wall_shots` 聚焦挤压指标实测 `minW=74`。
- 修复口径：先确认 `minW` 统计口径（是否含非邻居卡），再对齐——要么修 `world.ts` 的邻居短边下限，要么修文档与探针口径，二者只能留一个真值。
- 验收：探针输出与 `photo-wall-status.md` §3 数值一致，并在文档里写明统计口径。

## 3. 债务项

| ID | 问题 | 证据 | 修复口径 |
|---|---|---|---|
| D1 | 旧竖向 seam 死代码块，含 `writing-mode: vertical-rl` 三处（F-087 明令禁止） | `web/src/styles.css:358-514`（`:411`、`:450`、`:504`） | 确认 JSX 无引用后整块删除；`wall_style_guard.mjs` 断言无 `writing-mode` |
| D2 | `.tags` / `.tagcard` 规则与 `taggallery.css` 重复 | `web/src/styles.css:1605-1731` | 以 `taggallery.css` 为唯一所有者，删除 `styles.css` 重复段；标签总览/标签墙截图复看 |
| D3 | 定义了但无人引用的 token | `:root` 段（以 `wall_style_guard` 扫描为准） | 逐个核对引用；无人引用则删除，有人引用则改用 token |
| D4 | 浮点字面量 `55.00000000000001%` | `web/src/styles.css:1218` | 改回 `55%` |
| D5 | `layout.ts` 重复 CSS 常量、`readLayoutMetrics` 零调用 | `web/src/lib/layout.ts`（208/60/300/900 与 `INSPECTOR_WIDTH=300`） | 删除死代码与重复常量，`Wall.tsx` 继续以计算样式为准 |
| D6 | 注释漂移 | `styles.css` `.canvas__hint` 注释说窄屏不出现、实际 ≤760 显示移动文案；`WallCard.tsx:218` 注释与硬规则 4 冲突 | 注释改回与实现一致 |
| D7 | reduced-motion 缺口 | `web/src/components/detail.css:47-53`（`pane-next`/`pane-prev` 位移未关） | 只关位移、保留 180ms 淡入，与 DQ-07 口径一致 |
| D8 | 缺 `:active` / `:focus-visible` 态 | 卡片、胶卷项、面板 chip 等（以状态矩阵为准） | 补 ink 底 `:active` 与 2px accent `:focus-visible`；`wall_state_shots` 增补截图 |

## 4. 无界方向

| ID | 方向 | 本轮 | 落地口径 |
|---|---|---|---|
| U1 | 卡面默认只出图，信息靠 hover/焦点/聚焦/详情 | 做（= M1） | 见 M1 |
| U2 | 详情与墙同一空间：点开时相机推近到该图，墙不卸载，返回时拉回原位 | 做 | 详情作为画布上的放大态而非替换视图：打开时相机把该卡推到视口中心并放大，`Detail` 覆盖在画布上但墙保持挂载；返回时相机回到打开前的位置与缩放。翻页（←/→）改为相机在墙上平移，胶卷与墙同源。沉浸（`H`）只隐藏 chrome，墙仍在。验收：`wall_probe_detail_nav`、`wall_probe_detail_preload`、`wall_probe_recover` 全绿；返回后相机位置与打开前一致（探针新增断言） |
| U3 | 四入口第二层统一无界 | **不做** | 会推翻 `photo-wall-status.md` §1.1「只有随机+无搜索+≥8 张的标签墙无界」的已拍板决定 |
| U4 | 池子取尽不再留空白带 | 做（= B1） | 见 B1 |
| U5 | 详情/沉浸时导航整体退场 | 做 | `is-chrome-idle` / `is-immersive` 下侧栏与图上 chrome 一并淡出并 `visibility: hidden`（与 B3 同一套），唤回同步恢复；窄屏底栏同规则 |
| U6 | 方位感：回起点可见 + 随机跳一处 | 做 | `photo-wall-v3.md` §1.1 已把「回到起点 / 随机跳一处」升为必做。回起点补可见性（首屏提示加「Home 回起点」、按钮 `aria-keyshortcuts="Home"`）；新增「随机跳一处」动作与快捷键（`R`），在导航操作组与「更多」浮层同时提供，相机跳到远处随机 cell 并保持无空白带 |
| U7 | 弱化格子感：缝隙更小、圆角归零、压暗仅悬停 | 做 | 卡片缝隙 6/8px → 4px；卡片圆角 `--r-12` → `--r-0`（仅卡片，面板圆角不动）；底部压暗默认 `opacity: 0`，仅 hover/焦点/当前/聚焦卡显示；`web/index.html` 冷启动栅格同步对齐（缝 4px、圆角 0） |

## 5. 非目标

- 不做 U3（四入口第二层统一无界）。
- 不重开详情页方向（默认只出图 + 右侧 360px 覆盖抽屉）。
- 不引入第二套 UI 组件库 / WebGL / 新动画库 / Tailwind。
- 不做服务端、schema、发布器或部署改动；不改 `web/public/data` 契约。
- 不为「看起来更统一」扩大改版范围；每项只做可验证的最小面。
- DQ-12（真实设备复验）仍需实机，本轮不闭环。

## 6. 验收命令

```bash
cd web && pnpm run typecheck && pnpm run test && pnpm run build
pnpm exec vite preview --port 4273

# 视觉 / 交互全套（含 B1 空白带、B2 标签、M7 口径）
node scripts/wall_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/shots

# UI 细节与检查器可见性（含 B5 键盘聚焦、B7 焦点环）
node scripts/wall_ui_check.mjs http://127.0.0.1:4273/ web/screenshots/review-2026-12-06/fixed/ui-check

# 状态矩阵（空态 / 禁用 / 骨架 / 失败 / hover / focus / active）
node scripts/wall_state_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/states

# a11y 回归（含 B3 隐没不可聚焦、B4 嵌套可聚焦）
node scripts/wall_a11y_check.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/a11y

# 卡面文字对比度（先取样再算）
node scripts/wall_contrast_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/review-2026-12-06/fixed/contrast
python scripts/check_wall_contrast.py web/screenshots/review-2026-12-06/fixed/contrast

# 样式 token 护栏（含 M3 accent 白名单、M4 状态色、M5 will-change、D1 writing-mode）
node scripts/wall_style_guard.mjs

# 无界 / 详情专项
node scripts/wall_probe_tag_threshold.mjs
node scripts/wall_probe_tag360.mjs
node scripts/wall_probe_edge.mjs
node scripts/wall_probe_detail_nav.mjs
node scripts/wall_probe_detail_preload.mjs
node scripts/wall_probe_recover.mjs
node scripts/wall_probe_inspector_sheet.mjs

# 契约与文档自检
python scripts/wall_manifest_check.py web/public/data
bash scripts/check_backlog_docs.sh
```

> 本机注意：受限会话里 Chrome 必须以 `--no-sandbox` 启动，否则 CDP 连接会立即断开。

## 7. 证据与关联

- 本轮 Design QA 证据：`web/screenshots/review-2026-12-06/`
  - `desktop-1440/`（`v3f-home.png`、`v3f-focus.png`、`v3f-focus-switch.png`、`v3f-detail.png`、`v3f-tags.png`、`v3f-tag.png`、`v3f-summary.png`、`v3f-seam-hover.png`、`v3f-far.png`、`home-390.png`、`home-after.png`、`report.json`）
  - `desktop-1440/report.json` 含 `wheel.*` 三条 headless 断言失败（status §2/§2.1 已说明需实机确认）
- 副作用登记：本轮探针复跑覆盖了 `web/screenshots/tag360-verify/*` 的既有截图（`threshold-boundary-8.png` 等），需要保留旧证据时从版本库恢复。
- 规格：[photo-wall-v3.md](../photo-wall-v3.md)（含 F-087 附录与 §2.6 详情状态机）
- 契约：[photo-wall-contract.md](../photo-wall-contract.md)
- 关联条目：F-081（墙前端）、F-082（详情）、F-087（横向导航）、F-092（前序 QA）、F-093（本文件）

## 8. 实施进度（2026-12-07 收口）

执行方式：本会话内串行改（`styles.css` / `Wall.tsx` 被多条目共用，并行会互相覆盖）。计划逐条对应 [../../superpowers/plans/2026-12-06-web-design-qa-fixes.md](../../superpowers/plans/2026-12-06-web-design-qa-fixes.md) 的 Task 1–15。

提交状态：F-093 的前端与文档改动已入库（web 子模块 `8e99ada`；主仓 `docs/backlog/*` 已提交）。**当前未提交的只有本轮 U2 回归修复**：`web/src/components/Wall.tsx`（冻结渲染集与缩放档位）、`scripts/wall_probe_recover.mjs`（U2 空间断言）、`scripts/check_backlog_docs.sh`（把本文件加入 pending 详情文件清单），以及未跟踪的 [web-design-qa-handoff-2026-12-07.md](web-design-qa-handoff-2026-12-07.md)。提交仍需用户正文确认；主仓另有并发代理的 `crates/*`、`docs/architecture/*` 改动，提交时必须剥离。

### 8.1 已落地并通过验证

| ID | 落点 | 验证证据 |
|---|---|---|
| B1 / U4 | `web/src/lib/world.ts` `layoutCell` 池子取尽回绕 | `world.test.ts`；`fixed/shots/report.json` 无空白带失败 |
| B6 | `world.ts` 新增纯函数 `rebaseCamera`；`Wall.tsx` 改相对相机 + 参考系 `origin` | `world.test.ts`；`fixed/edge/edge-report.json` |
| B2 | 删除 `styles.css` 里 561–760 吞掉 `.seam__label` 的规则 | `fixed/ui-check/css-check.json` |
| B7 | 搜索框 `:focus-visible` 2px accent 描边 | `css-check.json` `searchFocus` |
| M1 / U1 | `.tile__shade` / `.tile__chip` / `.tile__copy strong` 默认 `opacity: 0`，只在 hover / 焦点 / 当前 / 聚焦卡淡入 | `fixed/states/state-report.json`、`fixed/contrast/contrast-report.json`（22 块最低 7.26:1） |
| U7 | 缝 `GAP = 4`；卡片 `border-radius: var(--r-0)`；`index.html` 冷启动栅格同步（gap 4 / radius 0） | `fixed/shots/`、`fixed/states/` |
| M2 | `format.ts` `displayTitle` / `isOpaqueName`；`WallCard.tsx`、`itemDetail.ts` 接入 | `format.test.ts` 4 例 |
| B4 | 聚焦 / 概要态卡片退成 `role="group"`，默认态 `role="button"` | `fixed/a11y/a11y-report.json` `nestedFocusable`（含聚焦态与 390） |
| B5 | 键盘 Space = 原位聚焦、Enter = 打开；`aria-keyshortcuts="Enter Space"`；卡内真按钮不被抢键 | `css-check.json` `keyboardSpotlight` / `keyboardEnter` |
| M3 | accent 只留在描边 / 内描边 / 细线与点的 background / 背景辉光 / token 定义 | `scripts/wall_style_guard.mjs` 白名单，0 违规 |
| M4 | 去掉 `#ff9d8f`、`#9fe0b4`、`rgba(220,70,70,…)`；状态改用 ink 透明度 + 文案（「✓ 已复制链接」「出错了：」） | 护栏 banned-colors，0 违规 |
| M5 | `detail.css` 与 `styles.css` 的 `will-change` 全部删除（含 `.world` 的 no-op `auto`） | 护栏，源码 0 处 |
| D4 | 浮点字面量取整。**范围从登记的 1 处扩到 9 处**（护栏按 `\d+\.\d{6,}%` 全量扫） | 护栏，0 违规 |
| D7 | reduced-motion 下翻页位移换成 `pane-fade 180ms`；`animationend` 不看动画名，`commitSlide` 机制不变 | `fixed/states/` |
| B3 / U5 | `is-chrome-idle` / `is-immersive` 下 chrome 与侧栏 `visibility: hidden`（延迟到淡出结束），唤回 / Esc 同步恢复 | a11y 4 条新断言：基线 idle 28 个、沉浸 10 个可聚焦元素仍可 Tab 到，修复后均为 0 |
| U2 | `Wall.tsx` `pushIn` / `pullBack` + `programmaticGlide` 标记（防详情返回后焦点恢复掐断 glide）；`App.tsx` `handleOpen` / 路由离开详情时调用；墙固定为 `<main>` 第一子节点 + `inert` | 相机逐位返回打开瞬间位置；`wall_probe_recover` 的 U2 六项断言（打开详情 / 详情期间墙仍挂载 / 相机推近 / Esc 关闭 / 相机回到原位 / 返回后墙恢复）全过 |
| U2 回归修复 | `Wall.tsx` 在 `suspended` 期间同时冻结渲染集（`frozenVisible`）与缩放档位（`frozenZoom` → `displayScale`） | 见 §8.6 |
| U6 | `Wall.tsx` `jumpRandom()`（视野中心按整格随机偏移 6–15 格）+ `R` / `Home` 共用全局监听 + `suspended` 详情期禁用；`Sidebar.tsx` 骰子入口、`CanvasOps.onRandom?`、移动端「更多」入口；`App.tsx` 传 `onRandom` 与活值 `suspended` | `css-check.json`：「随机跳一处」「R 随机跳一处」「Home 回起点」「详情期间 Home / R 不动背景墙相机」4 项 |
| M6 | `App.tsx` 改为每拿到一张 t256 就计算并写入一次（最终采样内容、顺序、权重不变） | 正常环境约 t=13s 出首版、t=30s 精修；弱网不再等全部 6 张 |
| M7 | `wall_shots.mjs` / `wall_visual_probe.mjs` 改只统计 `movedTile`，新增 `minShort` / `minShortTile` / `minScope: 'moved-only'`；文档 §4 #13 已同步 | 1440×900 / seed 20261207 实测 `minShort = 109px` |
| D1 | 删除 9 处 `writing-mode`、5 处 `text-orientation` 死声明；护栏新增断言并反向验证 | 护栏，源码 0 处 |
| D2 | `styles.css` 删除 19 条重复标签规则，`taggallery.css` 为唯一所有者（先补 `page-in` 动画与 `filter 300ms` 再删） | 标签总览 / 标签墙截图复看 |
| D3 | 删除 5 个零引用 token（32 → 27） | 护栏 token 检查通过 |
| D5 | `layout.ts` 仅保留 `NARROW_BREAKPOINT` | `tsc --noEmit` 0 错（证明确实无引用） |
| D6 | `.canvas__hint` 注释改回与实现一致（≤760 换触屏文案，不是「不出现」） | — |
| D8 | `.tagcard` / `.view__filmstrip-item` / `.panel__chip` / `.inspector__chip` 补 `:active`；补 inspector chip 焦点态；状态截图增至 20 项 | `fixed/states/state-report.json` 20 项 `failures: []` |
| Seed 入口 | `router.ts` `UiParams.seed?`（仅非负整数）；`App.tsx` 仅显式 seed 写 URL；两个探针支持 `--seed`，默认 `20261207`，`--seed random` 恢复随机 | 固定 seed 三次结果逐位一致；行为保全 6 项 |

### 8.2 全量验证结果（2026-12-08 复跑，含 U2 回归修复）

| 项 | 结果 |
|---|---|
| `tsc --noEmit` | 0 错 |
| `vitest run` | 7 文件 28 例全过 |
| `vite build` | 成功 |
| `wall_style_guard` | 扫描 17 个文件，token 检查通过 |
| `wall_shots` | 仍有 3 条合成滚轮失败，与基线逐字相同（见 §8.5） |
| `wall_ui_check` | 25 项 `failures: []` |
| `wall_state_shots` | 20 项 `failures: []` |
| `wall_a11y_check` | 22 项 `failures: []` |
| `wall_contrast_shots` + `check_wall_contrast.py` | 19 块全部达标（chip 最低 6.54:1、small 最低 7.41:1、title 9.08:1；阈值 4.5:1） |
| `wall_probe_tag_threshold` / `tag360` / `edge` | 全部 passed |
| `wall_probe_recover` | passed，含 U2 六项空间断言 |
| `wall_probe_detail_preload` | `--serve-dist web/dist`（生产缓存头）下 a1 / open / rapid / weak 全过、`duplicateNetwork` 为空；`--base` 预览口径下 open / weak 过，`rapid` 的 `duplicateNetwork` 是预览服务器 `no-cache` 的产物（见 §8.6） |
| `wall_probe_detail_nav` | 5 项失败，与基线集合一致（见 §8.5） |
| `wall_probe_inspector_sheet` | 「检查器没有出现」，与基线一致（见 §8.5） |
| `wall_perf --seconds 30` | 全部达标：DOM 卡片 47–83、掉帧 0.17%、长任务 0、JS 堆 +7.6% |
| `wall_manifest_check.py` | 契约 v1 校验通过 |
| `check_backlog_docs.sh` | 无缺口 |

### 8.3 未闭环

| ID | 内容 | 说明 |
|---|---|---|
| DQ-12 | 真实触控板 / 触屏 / 高分屏复验 | 需实机，本轮不闭环 |
| U2 后半 | 详情内 ←/→ 改为相机在墙上平移、胶卷与墙同源 | 计划 Task 10 Step 4 明确「详情内翻页不动相机」，避免与 Detail 自身滑动冲突；要落地需另立条目 |
| D8 补充 | 墙卡按下反馈 | `.tile:active` 因 `host.setPointerCapture` 实测永不生效，已删除该死规则并留注释；要真按下态需改用 JS 状态类，超出本轮 D8 范围 |
| U3 | 四入口第二层统一无界 | 用户 2026-12-06 明确不选，保留 `photo-wall-status.md` §1.1 已拍板决定 |

### 8.4 不做

U3（四入口第二层统一无界）：用户 2026-12-06 明确不选，保留 `photo-wall-status.md` §1.1「只有随机 + 无搜索 + ≥8 张的标签墙无界」的已拍板决定。

### 8.5 既有失败与副作用（非本轮回归）

2026-12-07 用干净 HEAD（`d2f4f24`）worktree 构建基线服务（4281）与当前构建（4273）**逐项比对**确认以下失败先于本轮存在：

- `fixed/shots/report.json` 的三条 headless 断言失败（「输入活跃期失速」「触控板连续流不跟手 708px」「鼠标滚轮离散 glide 丢失 6ms」）与基线**逐字相同**，属合成滚轮节奏的环境产物，status §2/§2.1 已登记需实机确认。
- `wall_probe_detail_nav.mjs` 失败集合两边完全一致（`arrowLeft` / `arrowRight` / `autoplay` / `sidebar` / `similar` 共 5 项），**无新增**。
- `wall_probe_inspector_sheet.mjs`（「检查器没有出现」）在基线 HEAD 上**同样失败**。
- `wall_probe_detail_preload.mjs` **不是既有失败**：基线 HEAD 上 a1 / open / rapid / weak 全过，`open` / `rapid` / `weak` 是 U2 推近引入的回归，已于 2026-12-08 修复（见 §8.6）。此前把这一条登记为「基线同样失败」是错的。
- 探针复跑覆盖了 `web/screenshots/tag360-verify/*` 与 `web/screenshots/round-a/*` 的既有截图（见 §7）。

### 8.6 U2 推近引入的图片请求回归（2026-12-08 修复）

**现象**：`wall_probe_detail_preload` 的 `open` / `rapid` / `weak` 在 U2 落地后失败——详情打开后墙仍在请求 t512，`openExtra` 18 个 id、`weakExtra` 21 个 id，全在详情 ±3 窗口之外。

**根因**（A/B 实测：把 `App.tsx` 的 `pushIn` 注释掉即转绿，说明与「墙保持挂载」无关，只与相机推近有关）：`WallCard` 的网格 `srcSet` 由 `displayScale = camera.zoom` 决定（[assetUrl.ts](../../web/src/lib/assetUrl.ts) `gridImageAttrs`：显示宽度 ≥240 才带 `t512 512w`）。推近把 zoom 从 1 拉到 1.6，已在屏的卡整批从 t256 升档到 t512；而这些图被不透明的详情盖住、返回时相机又拉回原位，永远看不到——纯浪费。先冻结渲染集（不新挂卡）无效，因为卡没换、只是 srcset 变了。

**修复**：`Wall.tsx` 在 `suspended`（详情盖住墙）期间同时冻结渲染集与缩放档位：

```ts
const frozenVisible = useRef<typeof visible | null>(null);
if (!suspended) frozenVisible.current = visible;
const rendered = suspended && frozenVisible.current ? frozenVisible.current : visible;
const frozenZoom = useRef(camera.zoom);
if (!suspended) frozenZoom.current = camera.zoom;
const displayScale = suspended ? frozenZoom.current : camera.zoom;
```

推近后的视野是打开前视野的子集（zoom 只增不减，且以视野内的卡为中心），`visibleSlice` 纵向 overscan 600 世界像素、横向整行，冻结集足以铺满推近后的视口。

**验证**：`openExtra` / `weakExtra` 归零，`open` / `weak` 转绿；`wall_probe_recover` 的 U2 六项断言仍全过（详情期间墙保持 66 张冻结集）。

**残留（口径说明，非缺陷）**：`--base` 预览口径下 `rapid` 仍报 3 个 `duplicateNetwork`。取证显示基线构建上同样的重复 `src` 赋值**更多**（锐利层重挂、胶卷 t256 + 预取、邻屏重挂），DOM 行为两版一致；差别在缓存层——`vite preview` 对所有资源回 `Cache-Control: no-cache`，重复请求被强制回源（127 字节的重新验证）。用探针自带的 `--serve-dist web/dist`（`/data/` 回 `public, max-age=3600, immutable`）复测，`duplicateNetwork` 为空、四项全过。生产静态站是后者的口径。
- 归档备份 `.backup-2026-12-06/` 已在 Task 15 收尾时永久删除；基线 worktree 与探针残留的临时 Chrome profile / 进程已清理。

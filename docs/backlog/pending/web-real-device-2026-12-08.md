# 网页墙实机反馈与修复（2026-12-08）

> 来源：用户 2026-12-08 在真机浏览器上的实机反馈（3 条新问题 + DQ-12 四问作答）。
> 上游：[pending/web-design-qa-2026-12-06.md](web-design-qa-2026-12-06.md)（F-093）、[pending/web-design-qa-handoff-2026-12-07.md](web-design-qa-handoff-2026-12-07.md)。
> 口径：代码是事实来源；本文只写取证结论、已改动、待复验与后续顺序。临时探针在 `D:\Temp\`（**不在仓库内**），需要长期保留的应移入 `scripts/`。

## 1. 结论一览

| # | 用户报告 | 定性 | 根因 | 处置 | 状态 |
|---|---|---|---|---|---|
| N1 | 「我的 360 度无界呢，怎么改成瀑布流了，左右上都是有界」 | **不是回归，是我给错了复现地址** | 我让用户打开 `#/t/solo?sort=name`，显式排序强制走有限墙 | 改用默认随机排序地址 | 已答复，待用户复看 |
| N2 | 「鼠标划到图片的一瞬间，图片下面会闪一条白线，边界处，很细」 | 真实缺陷 | `.tile:hover .tile__ring` 的 2px 纸色内描边，叠在底部压暗上 | 删除 hover 的描边规则 | 代码已改，**浏览器未复验** |
| N3 | 「有界墙…侧边栏都会把图片挡住」 | 真实缺陷（永久遮挡） | 有限墙相机夹取下限为 0，世界最左 208px 永远落在侧栏下 | 相机夹取认侧栏宽度，初始位置贴侧栏右缘 | 代码已改，探针已验证 |
| N4 | 「图片详情，侧边栏都会把图片挡住」 | 真实缺陷 | 详情图 `object-fit: contain` 居中于**整个视口**，侧栏占左 208px | **用户 2026-12-08 拍板：贴边唤出** | 已实现，探针通过（桌面 4 项 + 390 3 项），实机未复验 |
| N5 | DQ-12 实机四问 | 1 条真实缺陷，3 条正常，触屏/副屏未覆盖 | 见 §3.5 | 记入 `photo-wall-status.md` §2.1 | 待写文档 |

## 2. N1 无界墙消失 = 复现地址错误

- 无界条件（`web/src/App.tsx` 的 `infiniteWall`）：`!serverMode && (route.view === 'wall' || (route.view === 'tag' && (tagItemCount === null || tagItemCount >= INFINITE_MIN_TAG_ITEMS))) && !queryActive && sort === 'random'`。
- 默认排序是 `random`（`web/src/lib/router.ts`），所以 `#/t/solo` 本身就是无界墙。
- 我此前给的 `#/t/solo?sort=name` 触发显式排序 → 有限有序墙（外观即「瀑布流」）。
- **正确复现地址**：`http://127.0.0.1:4273/#/t/solo`（不要带 `?sort=`）。

## 3. 取证细节

### 3.1 N2 hover 白线

- 探针：`D:\Temp\probe_hover_layers.mjs`（1440×900、`#/t/solo?sort=name`；目标卡 `data-index=19` / `03ea22cb3961262aafb1e38df860cc98b20c81a0`，rect `{x:977.08, y:251.78, w:228.27, h:228.27}`）。
- 裁剪卡底上 14px / 下 8px、放大 4 倍，取中间 50% 宽度的逐行平均亮度；逐层关闭候选样式重拍：

| 变体 | 卡底最后 2 CSS px 的亮度 | 亮带 |
|---|---|---|
| v0 基线 | 44.2 → 41.1（其上是被压暗到 3.9 的图片，其下是卡底色 13.7） | 有 |
| v1 关 `.tile__ring` | 4.0 → 0.0 | **消失** |
| v2 关底部压暗 `box-shadow` | 44.2 → 41.1 | 有 |
| v3 关抬升 `translateY(-2px)` | 44.2 → 41.1 | 有 |
| v4 关 `filter` | 41.9 → 39.1 | 有 |
| v5 关图片 `scale(1.045)` | 44.1 → 41.1 | 有 |
| v6 关 `.tile__media` 的 `inset:-1px` | 44.2 → 41.1 | 有 |
| v7 只留抬升 | 3.2 → 0.0 | 无 |

- 计算样式：静止态 `.tile__ring` 的 `box-shadow: none`；hover 态 `color(srgb 0.968627 0.956863 0.933333 / 0.16) 0px 0px 0px 2px inset`，过渡 240ms。
- 结论：2px 纸色（`--ink` 16%）内描边叠在 `inset 0 -44px 60px rgba(0,0,0,.24)` 压出的近黑卡底上，读成一条细白线；240ms 淡入即用户说的「闪一下」。四边都有此环，只是上/左右两侧压在亮图上不显眼。
- 依据：[photo-wall-v3.md](../photo-wall-v3.md) §2.1 的 hover 只要求 `scale + saturate(1.08) brightness(1.05)`，不含描边；描边属于「当前项 / 聚焦卡 / 键盘焦点」。
- 处置：删除 `.tile:hover .tile__ring` 规则（`web/src/styles.css`），保留 `.tile--spotlight`（20% ink）、`[data-current]` / `:focus-visible`（accent）与摘要态的既有规则。

### 3.2 N3 有界墙被侧栏遮挡

- 探针：`D:\Temp\probe_rail_cover.mjs`（1440×900、`#/t/solo?sort=name`）。侧栏 `{x:0, w:208}`，底色 `rgba(12,12,12,0.76)` + `backdrop-filter: blur(10px) saturate(1.08)`。

| 位置 | 改前 | 改后 |
|---|---|---|
| 初始 | 62 张卡中 15 张在侧栏下，覆盖面积 11.2%，最左卡 x=-201.5 | **0 张在侧栏下**，最左卡 x=208 |
| 相机夹到最左 | 最左卡 x=0（世界最左 208px 全在侧栏下，**不可达**） | 最左卡 x=208，0 张在侧栏下 |
| 相机夹到最右 | 16 张 / 11.2% | 16 张 / 11.2%（内容滑过侧栏，既有全幅画布设计，内容可达） |

- 根因：`Wall.tsx` 的 `clampCamera` 把 x 夹在 `[0, worldWidth * zoom - viewWidth]`。世界左边缘只能落在屏幕 x=0，而 0..208 被侧栏盖住 → 那段内容永远看不到。窄屏侧栏变底栏（56px）时 y 同理：世界下边缘只能落在屏幕底边。
- 处置（`web/src/components/Wall.tsx`）：
  - `clampCamera` 读 `seamWidthRef` / `seamHeightRef`：x 夹在 `[-seamW, worldWidth * zoom - viewWidth]`；世界比可见区窄（缩放 < 1）时改为在可见区内居中；`maxY` 加 `seamH`。
  - 换筛选/换页的初始相机从「世界居中」改为「贴侧栏右边缘」（`x: -seamWidthRef.current`）。
- 残留：侧栏折叠（`html.rail-is-collapsed` → `--rail-w: 60px`）不触发 resize，`seamWidthRef` 不刷新，相机要到下一次手势才夹回。这与既有的输入拦截用的是同一个陈旧值，本轮未扩大范围去动它。
- 未复测：窄屏（≤900px，侧栏为底栏）下的 `maxY` 改动只在桌面 1440×900 复验过；改前 720×1200 实测为 5 张卡在底栏下（覆盖 1.8%）。

### 3.3 N4 详情被侧栏遮挡

- 同一探针，1440×900 打开横图 `4719be760e0f8241b4051bcd3337704677f4e433`（natural 512×288）。
- `.view--detail .view__img` 是 `position:absolute; inset:0; width:100%; height:100%; object-fit: contain`（`web/src/components/detail.css`），绘制框 = 整个视口：`{x:0, y:45, w:1440, h:810}`。
- 被侧栏盖 **208px（14.4%）**，绘制中心比可见区中心偏左 **104px**，右侧同时空出 208px。
- 侧栏在详情里由 `Detail.tsx` 的 chrome-idle 逻辑控制：任何 `pointermove` / `pointerdown` / `wheel` / `keydown` / `touchstart` 都会唤回，空闲 `CHROME_IDLE_MS` 后才加 `html.is-chrome-idle`（`opacity: 0` + `visibility: hidden`）。实测打开 1.2s 时侧栏 `opacity: 1`；静止 2.2s 后 `is-chrome-idle`（`opacity: 0`）。所以交互期间基本一直盖着。
- **用户 2026-12-08 拍板：贴边唤出**——详情里侧栏默认隐没，只有指针贴近左边缘（窄屏为底边缘）或键盘焦点进入侧栏时才浮出。实现与验收口径见 §6.2；**2026-12-08 已落地并通过 headless 探针**（桌面 + 390）。

### 3.4 N5 DQ-12 实机复验（用户 2026-12-08 口述）

| headless 已知失败 | 实机回答 | 定性 |
|---|---|---|
| 「输入活跃期失速」+「触控板连续流不跟手 708px」 | 触控板连续平移**会卡** | **真实缺陷**，不再是环境产物 |
| （惯性） | 快速一甩后松手：滑行然后平滑停 | 正常 |
| 「鼠标滚轮离散 glide 丢失 6ms」 | 鼠标滚轮**有过渡** | 正常；headless 该条属合成滚轮节奏产物 |
| （缩放中心） | 双指捏合缩放中心在鼠标位置 | 正常 |
| — | 触屏、副屏 | **未测** |

## 4. 本轮已改动（已提交：web `4404da6`、主仓 `e9144ab`）

| 文件 | 改动 |
|---|---|
| `web/src/styles.css` | 删除 `.tile:hover .tile__ring`；`.tile:hover` 的注释改为说明「hover 不挂描边」及原因 |
| `web/src/components/Wall.tsx` | `clampCamera` 认侧栏宽度/高度；换筛选/换页的初始相机贴侧栏右边缘 |
| `web/src/components/Wall.tsx`（本轮更早） | U2 回归修复：`suspended` 期间同时冻结渲染集（`frozenVisible`）与缩放档位（`frozenZoom` → `displayScale`） |
| `web/src/styles.css`（N4） | `.app.is-detail .seam.rail` 默认隐没（`opacity: 0` + `visibility: hidden`，退出焦点序）；`html.is-rail-peek` / `html.is-rail-focus` 时浮出；沉浸模式仍完全隐藏 |
| `web/src/components/Detail.tsx`（N4） | 详情内维护唤出状态：指针贴边（桌面左缘 / ≤760px 底缘，捕获阶段监听，避免被平移手势的 `stopPropagation` 吞掉）、触摸按下、Shift+Tab（keydown 同步浮出）、侧栏 `focusin` |
| `scripts/wall_probe_recover.mjs`（N4） | 桌面 4 项断言（默认隐没 / 贴左缘唤出 / 离开收回 / Shift+Tab 焦点进侧栏）+ 390 3 项断言（底缘唤出） |

已跑的验证：`pnpm run typecheck` 0 错；`pnpm exec vite build --emptyOutDir false` 通过；`probe_rail_cover` 复跑确认有界墙 0 遮挡。

## 5. 未验证 / 待复验

- **N2（hover 白线）改后未在浏览器复验**：复验时 4273 预览服务被停掉，需要重启后重跑一次卡底逐行亮度取证。
- **N4 未实机复验**：headless 已验桌面（左缘）与 390（底缘）两套口径；真机仍要看触摸实际手感、侧栏浮出层的层级是否与详情胶卷打架。
- **全量探针未重跑**：有界墙的初始相机变了，`wall_shots` / `wall_state_shots` / `wall_ui_check` / `wall_a11y_check` / `wall_perf` / `wall_probe_*` 需要跑一遍，确认没有新失败（有界墙截图与状态矩阵的基线可能变）。
- 窄屏底栏下的 `maxY` 改动未单独复测。

## 6. 后续计划（按顺序）

1. **复验与回归**：重启 4273 预览 → 复验 hover 白线已消失 + 窄屏底栏 → 跑全量探针，确认两处改动没有引入新失败。
2. ~~**N4 详情侧栏贴边唤出**~~（2026-12-08 已实现）：
   - `Detail.tsx` 的 chrome 逻辑区分「顶栏唤回」与「侧栏唤出」：侧栏只在指针贴近左缘（窄屏贴近底缘）或键盘焦点进入侧栏时浮出，其余时间保持隐没（`opacity: 0` + `visibility: hidden`，退出焦点序）。
   - CSS 侧加对应规则；沉浸模式与信息抽屉打开时的既有优先级不变。
   - 验收口径：详情静止 / 鼠标在图上移动 / 指针贴左缘 / 键盘 Tab 进侧栏四种状态，侧栏可见性与焦点序都要对；宽图在侧栏隐没时 0 遮挡。

   落地结果：见 §4 的三行 N4 改动；`wall_probe_recover` 新增 7 项断言全部通过，`wall_a11y_check`（22 项）、`wall_ui_check`（25 项）、`wall_state_shots`（20 项）无回归；宽图遮挡改为真机复核项。
3. **N5 触控板连续平移失速**（真实缺陷）：先读 `Wall.tsx` 的 wheel / glide / inertia 路径，定位「输入活跃期还在跑 glide 就掉帧」的点，再决定改 glide 调度还是改 wheel 合并；headless 合成事件测不出真实节奏，结论必须实机复验。
4. **回到原定顺序**：A（墙卡按下态：React 状态 `pressedTileId`，拖拽阈值 / 第二指落下 / `pointercancel` 时撤销，复跑 `wall_perf --seconds 30`）→ B-1（胶卷取墙上空间邻居）；B-2（详情翻页改相机平移）不做。
5. ~~**文档登记**~~（2026-12-08 已完成）：DQ-12 实机结论已写进 [photo-wall-status.md](../photo-wall-status.md) §2.1；F-094 已登记进 `registry.md` 与 `pending/overview.md`；本文件已加入 `scripts/check_backlog_docs.sh` 的 `detail_files`。

## 7. 待确认

- ~~是否现在提交~~（2026-12-08 已提交并推送，CI 全绿）。~~F-094 登记是否照 §6.5 做~~（已做）。
- `D:\Temp\` 下的四个临时探针（`probe_sidebar_edge` / `probe_hover_layers` / `probe_rail_cover` / 更早的 `probe_u2_loads` 等）是否要移入 `scripts/` 长期保留。
- N4 贴边唤出的实现方案与验收口径（§6.2）是否照原样落地。

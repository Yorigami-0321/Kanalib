# 图片墙现状与路线图

> 分支 `feature/cloud-photo-wall` · 计划 [cloud-photo-wall.md](cloud-photo-wall.md) · 契约 [photo-wall-contract.md](photo-wall-contract.md) · 视觉规格 [photo-wall-v3.md](photo-wall-v3.md)
>
> **口径：代码是事实来源。** 本文只写当前可验证的功能、基线、已知问题与下一批任务；早期开发日志与审计副本已于 2026-11-29 删除，追溯查 git 历史。产品上线不属于当前目标，先把手感和完整度做扎实。
>
> **2026-12-01 决策**：详情页采用「默认只出图 + 右侧 360px 覆盖抽屉」；旧文档的「左侧 300px 默认展开 / 55vh sheet」一律以此为准。
>
> **2026-12-01 晚：Design QA 后续收口**。F-092 的 DQ-01…DQ-11、DQ-13 已实现并通过探针：移动底栏按 F-087 补文字与「更多」浮层、卡面标题不再用「文件日期」当主标题、字体/颜色/圆角/按钮收敛为 token 与原语、强调色只做描边、reduced-motion 保留淡入、`wall_shots` 390 误报修复、状态矩阵与 a11y 探针进仓库。证据在 `web/screenshots/design-qa-2026-12-01/followup/`。仅剩 DQ-12（真实触控板/触屏/高分屏复验）待实机执行；headless 下 `wheel.*` 三条合成长帧断言仍会失败，属已知环境限制。

> **2026-12-07：F-093 Design QA 收口**（[pending/web-design-qa-2026-12-06.md](pending/web-design-qa-2026-12-06.md)）。7 阻断 + 7 主要 + 8 债务全部落地并通过全量探针；无界项做了 U1/U2/U4/U5/U6/U7，**U3（四入口第二层统一无界）按用户拍板不做**，§1.1 的排序/搜索结果次序决定不变。证据在 `web/screenshots/review-2026-12-06/fixed/`。全量绿灯：`tsc` 0 错、`vitest` 7 文件 28 例、`vite build`、样式护栏 0 违规、UI 25 项、a11y 22 项、状态矩阵 20 项、对比度 22 块最低 7.26:1（目标 4.5:1）、契约 v1 校验通过。**全部改动尚未提交**，等用户确认。

## 1. 功能面（2026-11-11 代码核对）

### 1.1 路由

| 地址 | 页面 |
|---|---|
| `#/` | 无限随机墙（默认） |
| `#/tags` · `#/t/<tag>` | 标签总览 · 单标签墙（图片数 ≥8 且随机、无搜索时无界，否则有限） |
| `#/favs` · `#/fav` | 收藏总览 · 收藏墙 |
| `#/ratings` · `#/r/<G\|S\|Q\|E>` | 分级总览 · 分级墙 |
| `#/groups` · `#/g/<group>` | 分组总览 · 分组墙 |
| `#/d/<id>` | 详情（`#/a/<id>` 为兼容别名） |
| 其他非空路径 | 缺失页：说明 + 「回首页」「去搜索」，不再静默回落首页 |

> 世界形态：首页随机墙恒为无界；单标签墙在「随机排序 + 无搜索 + 图片数 ≥ 8」时无界（`INFINITE_MIN_TAG_ITEMS = 8`，计数优先取 `index.facets.tags`），其余组合——显式排序、搜索、收藏/分级/分组墙——均为有限有序墙。

### 1.2 交互

| 面 | 已实现 |
|---|---|
| 画布 | 左键拖拽、滚轮/Ctrl+滚轮/双指缩放、方向键/PageUp/PageDown/Home/缩放键、360° 无限格位、有限墙边界回弹、缩放比例瞬态提示；画布全幅铺满（图垫在左侧 76% 半透明导航下，玻璃可见），导航区在画布 pointer/wheel 层硬拦截（不拖动、不缩放、不选中）；标签墙点顶部卡片时四周自动补图。**导航宽度/排向以 F-087 [photo-wall-v3.md](photo-wall-v3.md) 附录为准：208px 横排、60px 折叠；下表 120px/64px 为 v3 历史实测值。** |
| 卡片 | 单击原位聚焦（邻图挤压、不居中）、双击/Enter 进详情、长按概要、hover 微缩放、渐进模糊加载、入场波次。**2026-12-07 起**：卡面角标/标题/底部压暗默认不出，只在 hover / 焦点 / 当前 / 聚焦卡淡入（M1 / U1）；键盘 `Space` = 原位聚焦、`Enter` = 打开，声明 `aria-keyshortcuts="Enter Space"`（B5）；卡片缝隙 4px、圆角归零（U7）；哈希文件名不再当标题（`isOpaqueName`，M2） |
| 方位感 | **2026-12-07（U6）**：侧栏视图操作组与窄屏「更多」浮层各有一个骰子入口「随机跳一处」（`aria-keyshortcuts="R"`）；`R` 随机跳到 6–15 整格外的远处、`Home` 回起点格；详情盖住墙时两者都不动背景墙相机 |
| 详情 | 键盘/侧栏翻页、触摸横滑、Ctrl/双指缩放与放大后平移、双击复位、自动放映（P）、单色（N）、留白视图（M）、复制深链、全屏；停留 800ms 后预取前后 ±2/±3 的 t512（弱网跳过，同 URL 只取一次）。**2026-12-07（U2）**：详情是画布上的放大态而非替换视图——打开时相机推近该卡、返回时相机逐位拉回，墙始终挂载；**（B3 / U5）** chrome 与侧栏隐没时同步 `visibility: hidden` 退出焦点序 |
| 信息 | 右侧 360px 覆盖抽屉（默认收起，按 `I` / 信息钮打开）：元数据、按类别折叠标签、相似条、原图；≤900px 为底部 sheet（最高 68vh） |
| 列表 | 文件名 + 全库搜索、排序（随机/文件名/时间等）、标签/分级/分组筛选、四个入口两级结构；各类空态带可执行动作（清空搜索 / 回对应总览 / 回首页） |

### 1.3 数据与发布管线

| 项 | 现状 |
|---|---|
| 默认数据 | `web/public/data`：**937 条**，1 个分片 `m/0000.json`（1.385 MB，约 1.48 KB/条），2,000 标签 / 73 分组 |
| 图片档 | t256/t512 937、t1024 785（83.8%）、t2048 346（36.9%），未发布原图 |
| 发布器 | `crates/kanalib-publish`：index + 分片 + 四档 + 可选原图 + ledger 增量 + `--dry-run` + `--no-tiers`；正式发布先写同级暂存目录再整体替换（原子发布） |
| 导出修正 | 源图纯白底带裁剪、透明图 alpha 合成白底、GIF 明确取首帧；账本记录渲染版本，渲染逻辑变更会触发对应条目重编 |
| 增量 | ledger 指纹 = 源文件指纹 + 渲染版本；首次升级账本会全量重建一次 |
| 契约校验 | `python scripts/wall_manifest_check.py web/public/data` |

## 2. 验证基线

```bash
cd web && pnpm run typecheck           # 类型检查
cd web && pnpm run build               # 生产构建（含 public/data 拷贝）
cd web && pnpm exec vite preview --port 4273
node scripts/wall_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/final
node scripts/wall_visual_probe.mjs http://127.0.0.1:4273/
node scripts/wall_perf.mjs --base http://127.0.0.1:4273/ --seconds 30
node scripts/wall_probe_wheel.mjs http://127.0.0.1:4273/
node scripts/wall_probe_recover.mjs --base http://127.0.0.1:4273/   # 断片注入 → 重试 → 恢复
node scripts/wall_probe_state.mjs --base http://127.0.0.1:4273/     # 无效深链 / 搜索 / URL / 小集合
node scripts/wall_probe_cold_search.mjs --base http://127.0.0.1:4273/ # 冷开带 q / 刷新 / 新标签 / 索引 404
node scripts/wall_probe_detail_nav.mjs --base http://127.0.0.1:4273/  # 详情 ←/→/侧栏/放映/相似与路由同步
node scripts/wall_probe_tag360.mjs --base http://127.0.0.1:4273/     # 标签墙 360° 补图 / 缝不穿透 / 移动端
node scripts/wall_probe_tag_threshold.mjs --base http://127.0.0.1:4273/  # 1/7/8/9/大标签的世界形态边界
node scripts/wall_probe_inspector_sheet.mjs --base http://127.0.0.1:4273/  # 移动端检查器收起/展开 + 桌面不受影响
node scripts/wall_probe_edge.mjs --base http://127.0.0.1:4273/      # 未知 hash 缺失页 / 空态动作 / 历史
node scripts/wall_probe_mask_edge.mjs --base http://127.0.0.1:4273/ --out web/screenshots/mask-edge  # 概要遮罩边缘像素 + 反馈环形态
node scripts/wall_probe_detail_preload.mjs --serve-dist web/dist    # 详情预取窗口与网络计数（自带缓存静态服务）
cargo test -p kanalib-publish         # 25 单元 + 23 集成契约测试
```

已知测量边界：headless 走 SwiftShader，帧率与 GPU 合成成本不代表真机；手势探针用合成事件，**真实触控板/触屏手感仍需实机确认**。

**确定性取样（2026-12-07 新增）**：`wall_shots.mjs` 与 `wall_visual_probe.mjs` 支持 `--seed <非负整数>`，默认 `20261207`，固定 seed 下三次结果逐位一致；`--seed random` 恢复随机。随机 seed 不回写 URL，只有显式传入的 seed 才写进 `UiParams.seed`（`lib/router.ts`）。

**本轮既有失败（非 F-093 回归，2026-12-07 与 HEAD `d2f4f24` 基线逐项比对确认）**：

- `wall_shots` 的三条滚轮断言（「输入活跃期失速」「触控板连续流不跟手 708px」「鼠标滚轮离散 glide 丢失 6ms」）与基线**逐字相同**，属合成滚轮节奏的环境产物，仍需实机确认。
- `wall_probe_detail_nav` 失败集合两边完全一致（`arrowLeft` / `arrowRight` / `autoplay` / `sidebar` / `similar` 共 5 项），无新增。
- `wall_probe_detail_preload`（`open` / `rapid` / `weak`）与 `wall_probe_inspector_sheet`（「检查器没有出现」）在基线 HEAD 上**同样失败**，先于本轮存在。

### 2.1 输入手感（用户问“有没有改进”）

已改进，且有量化证据：

| 指标 | 改前 | 改后 |
|---|---|---|
| 触控板连续平移跟随误差 | 72.7 px | **11.8 px** |
| 快速滑动跟随误差 | 159.9 px | **23.7 px** |
| 松手收敛时间 | 298 ms | **11 ms** |
| 滚轮回滚帧数 | 12–36 帧 | **0** |
| 活跃期失速 | 0–12 ms | **0–12 ms** |

做法：鼠标离散滚轮仍走 80 ms 缓动 glide；触控板/小步长增量改为逐帧 1:1 直跟（`classifyWheel` 分类 + 持久 rAF 积分泵）。回归闸门已写进 `wall_shots.mjs`（跟随误差 ≤24px、收敛 ≤80ms、鼠标 glide ≥60ms）。**合成事件只能证明轨迹，最终以真实设备手感为准。**

#### 2026-12-08 实机复验（DQ-12 桌面四项 + 触屏/副屏未测）

用户在真机浏览器上作答，完整取证见 [pending/web-real-device-2026-12-08.md](pending/web-real-device-2026-12-08.md) §3.4：

| 项 | 实机结论 | 定性 |
|---|---|---|
| 触控板连续平移 | **会卡** | 真实缺陷；headless「跟随误差 708px」不是纯环境产物，登记 F-094 N5 |
| 快速一甩后松手 | 滑行后平滑停 | 正常，惯性与收敛无问题 |
| 鼠标滚轮离散 glide | 有过渡 | 正常；headless「收敛 6ms」属合成滚轮节奏产物 |
| 双指捏合缩放 | 锚点在鼠标位置 | 正常 |
| 触屏 / 副屏 | 未测 | DQ-12 仍缺覆盖 |

同轮实机反馈还修掉两处永久遮挡（N2 hover 白线、N3 有界墙被侧栏盖住，见 F-094）；详情被侧栏遮挡（N4）已改「贴边唤出」并落地——详情里侧栏默认隐没，指针贴左缘（≤760px 贴底缘）或键盘焦点进入时浮出，headless 桌面 4 项 + 390 3 项断言通过，真机未复验。

## 3. 当前数据规模下的表现

| 场景 | 结果 |
|---|---|
| 无限墙 30 s 连续拖拽 | DOM 45–81 张、掉帧约 0%、长任务 0、主线程约 53% |
| 远走 | 横 4.3 万 px / 竖 1 万 px 仍满屏，DOM 恒定 |
| 侧栏对比度 | 次级文字最差 5.68:1、主文字 12.16:1（达标）；`seam__count` 计数 0.62 后 7.14:1 |
| 实库探针 | 首屏 72 卡、pending 0、详情 t1024、聚焦细条 0、Tab 6/6 可见、console 0 错误 |
| 标签墙 360°（1440×900） | 画布 left=0 / w=1440 并盖住 120px 缝；DOM 46–67 张；点最顶卡片后四周无空缺、上方仍可拖 21–23 行；缝内拖拽/真实+合成滚轮均不动 transform、不换 hash |
| 移动端（390×844） | 画布 left=0 / w=390，横向溢出 0，缝宽 64，canvasCoversSeam=true |
| 详情预取（4g / 弱网） | 4g 打开 7 张 t512（3 邻屏 + ±2/±3 共 4 张预取，276 KB）；弱网预取 0、t2048 0，首屏体积 +0% |
| 概要遮罩边缘（1440×900） | zoom 1 / 1.2635 / 1.6 / DPR 2.5：四边最外 2px 与内缩 4–6px 亮度差 −2.2…+1.4（≤3/255），遮罩四边外扩 2.00px，内容内缩 12.00px；`wall_probe_mask_edge` passed |

## 4. 已知问题（代码审计，按影响排序）

| # | 问题 | 代码位置 | 影响 | 计划 |
|---|---|---|---|---|
| 1 | ~~搜索只匹配文件名~~ **已完成**：`search-index.json` 全库检索（名称/标签/分组/分级；空格 AND、`-词` 排除、`tag:` 限定；索引缺失时退回文件名） | `state/filters.ts`、`source/StaticSource.ts` | — | 回归：`wall_probe_state`、`wall_probe_cold_search` |
| 2 | ~~所有列表路由都串行拉全部分片~~ **已完成（2026-11-21）**：无限首页/大标签墙首片到达即铺满，剩余分片在 `requestIdleCallback` 空闲期补拉；总览页 `index.json` 一到就出标签目录，封面与桶计数后台补齐；搜索/有限墙仍立即补全 | `App.tsx` `needAll` / `infiniteWall` / `loadingTags` | — | 回归：`wall_probe_state`、`wall_probe_cold_search`、`wall_probe_tag360`、`wall_probe_tag_threshold`、`wall_probe_edge`、`wall_probe_detail_nav` |
| 3 | ~~分片失败后没有就地重试~~ **已修复（2026-11-11）**：游标改为请求成功后才推进 + generation 作废旧请求；失败自动补拉 800/2000ms；空态与“已有卡片”错误条均可重试/续拉，不清空已加载 | `StaticSource.ts`、`useWall.ts`、`Wall.tsx` | — | 回归：`wall_probe_recover.mjs` 连续 3 次失败 → 真实坐标点击 → 84 张恢复 |
| 4 | ~~标签总览一次渲染全部 2,000 张卡~~ **已决策维持现状（2026-11-16）**：标签页保持全量平铺，不做目录化/窗口化 | `TagGallery.tsx` | 大库首屏 DOM 与封面请求偏重，已知并接受 | — |
| 5 | ~~筛选/排序/单色/留白只在内存~~ **已完成**：`q/sort/mono/matte` 写入 hash query，刷新/深链可恢复；跨入口延续的 query 现在在标题旁显示可清除 chip（首页补「搜索结果」标题）。 | `App.tsx`、`lib/router.ts`、`styles.css` | — | 验证：`#/t/long_hair?q=blue` 桌面/移动截图均显示 `blue ×` chip；点击清除回全量。 |
| 6 | ~~详情深链最多补拉 8 个分片~~ **已完成（2026-11-21）**：去掉固定上限，按序读到命中或整库读完；`StaticSource` 只在成功后才推进游标，失败片不会被反复重试 | `useWall.ts` `findItem` | — | 回归：`wall_probe_state`（无效深链 8s 内落到缺失页、console 0）、`wall_probe_detail_nav`（深链刷新/翻页不拉分片） |
| 7 | ~~未知 hash 静默回落首页~~ **已完成**：未知非空路径解析为 `notfound`，渲染缺失页（说明 + 回首页 / 去搜索），不进全量拉取；有效路由与历史前进后退正常 | `lib/router.ts`、`App.tsx` | — | 回归：`wall_probe_edge` |
| 8 | ~~标签/分组墙为空时动作不足~~ **已完成**：五类空态各带动作（清空搜索 / 回标签·分级·分组总览 / 回首页） | `App.tsx`、`Wall.tsx`、`BucketGallery.tsx` | — | 回归：`wall_probe_edge` |
| 9 | ~~详情检查器形态~~ **已完成（2026-11-21，2026-12-01 更新）**：详情默认只出图，按 `I` / 信息钮打开右侧 360px 覆盖抽屉；≤900px 为底部 sheet（最高 68vh）；Esc/关闭按钮收起并归还焦点 | `App.tsx`、`Detail.tsx`、`Inspector.tsx`、`inspector.css` | — | 回归：`wall_ui_check`、a11y 审计 |
| 10 | ~~发布非原子：中断可能留下半套产物~~ **已完成（2026-11-21）**：同级暂存目录 + 硬链接预置旧产物，成功后整体 rename 替换，失败清理暂存并保留旧目录；`fs::copy` 前先断开硬链接避免截断旧文件 | `crates/kanalib-publish` `Staging`、`sync_file` | — | 回归：`cargo test -p kanalib-publish`（49 项，含 `publish_replaces_output_atomically_and_keeps_old_on_failure`） |
| 11 | 语义搜索缺失 | — | 只能按文件名/标签找图 | 候选：CLIP（F-016），先不做 |
| 12 | ~~同一张图在无限墙中出现两次时，两张会同时被判定为聚焦/当前项并高亮~~ **已修复（2026-11-23）**：选择态改为 `items` 实例下标；点击时 App 保存 `spotlightIndex`，Wall 用它选英雄并只高亮这一张，下标失效才回退按 id 找第一张。 | `Wall.tsx` `spotlightIndex` / `activeIndex`、`App.tsx` `spotlightIndex`、`world.ts` `layoutSpotlightCell(..., heroIndex)` / `layoutFeaturedWorld(..., heroIndex)` | — | 验证：重复 id 布局断言（有限墙选第 4 个实例并保留另一张；无限格 12 张同 id 只选指定下标且不丢图）；`tsc` / `vite build` 通过。 |
| 13 | ~~单击聚焦的邻图挤压规则仍需优化~~ **已修复（2026-11-23）**：聚焦区改为保比例货架排布——邻图按图片比例分行、每行独立选高，短边下限随格子自适应（桌面 104px / 移动 80px）；容量不足时优先保留离被点图最近的邻图，不再压成细条。移动端满宽卡片放弃侧柱以保英雄面积；有限墙右列同样按短边下限装，单张放不下的极端竖图跳过而不阻塞其余邻图。 | `world.ts` `layoutSpotlightCell()` / `layoutFeaturedWorld()` / `packSpotlightRows()`（删除 `gridColumns()` / `gridRects()`） | — | 验证：真实库 937 张 × 4 视口 × 12 seed 离线回归——桌面 1440/1920/1280 横条 0、重叠 0、英雄面积 ≥1.05×、邻图最短边 104/104/97px；移动端最短边 80px；有限墙 937/937 张全保留、无重叠。**在线探针口径（2026-12-07 对齐，F-093 / M7）**：`wall_shots.mjs` 的 `focus.minW/minH/minShort` 只统计**被聚焦挤动的邻图**（`movedTile`，本次 `moved: 16`），量 `offsetWidth`/`offsetHeight`（不含缝隙），`minShort` 取两者较小值；视野里未被挤动的窄竖卡属墙面内容，不计入（此前口径误含全部非英雄卡，实测 97/103/103 三张均在英雄格之外且聚焦前后尺寸不变）。无挤动时 `minShort` 为 `null`。**1440×900 / seed 20261207 实测 `minShort = 109px`（`minW 109`、`minH 114`）**；注意该下限随视口与格子自适应，不设 104 硬断言——1280 下实测可低于 104。 |

### 4.1 2026-11-11 已闭环（明细归档）

失败路径与兜底、第二批 A 复验、功能与旅程审计的完整证据已随旧归档删除，追溯查 git 历史。当前结论：

| 批次 | 结论 |
|---|---|
| 失败路径与兜底 | 详情全档失败错误卡与重试、打开详情焦点接管、ErrorBoundary、计数对比度、双错误条分离，全部闭环 |
| 第二批 A | 无效深链、全库搜索、URL 状态、小集合墙、弱网骨架、索引体积门限，全部闭环 |
| 功能与旅程审计 | 19 项中 12 项闭环；剩余为分片渐进、标签目录、移动端布局、排序面板不收起、分级双真源、长图/GIF、内容闸门 |

**残余风险**：部分分片先到会先渲染一轮、后续分片到达再整体换一批选图（无限首页）。当前接受；若实机观感闪烁，再改成“只追加不重排”。

### 4.2 画布与边界态收口（2026-11-11 夜）

| 项 | 实现 | 复验 |
|---|---|---|
| 画布全幅 + 缝区拦截（回退让位方案） | `.canvas` 恢复 `inset:0`，图垫到缝下让 76% + `blur(10px)` 玻璃重新可见；`Wall.tsx` 在 `pointerdown` / `wheel` 首行按 `clientX < 缝宽` 提前 return（在 `preventDefault`、`setPointerCapture` 之前），缝区不拖拽/不缩放/不选中 | `wall_probe_tag360`：canvas `left 0 / w 1440`、`canvasCoversSeam:true`；缝内拖 220px 与真实/合成滚轮均不动 transform/hash/spotlight，右侧滚轮平移、Ctrl+滚轮缩放正常；`Sidebar.tsx` / `sidebar.css` git diff 为空 |
| 标签墙 360° 无界 | 单标签「随机 + 无搜索」进入无界格子世界，点顶卡四周自动补图；坐标换算以画布左上角为原点（画布全幅，含缝下） | `wall_probe_tag360`：桌面画布 left=0/w=1440、移动端 left=0/w=390，上方可拖 21–23 行，rows/cols 无缺 |
| 小标签阈值 | `INFINITE_MIN_TAG_ITEMS = 8`；计数优先 `index.facets.tags`，缺失时等分片全量到位再兜底；世界模式并入 `resetKey` | `wall_probe_tag_threshold`：1/7 张有限、8/9/735 张无界，0 console error |
| 无界标签页标题可读 | `.wallhead::before` 纸面衬底（顶部压暗 + blur 14px + 径向遮罩淡出），不参与命中测试；无界世界没有固定边缘，故不做顶部安全区 | `wall_probe_detail_preload`：标题可见，`wallheadBlocksClick:false` |
| 详情预加载窗口 | 停留 800ms 后预取前后 ±2/±3 的 t512（`PRELOAD_RADIUS=3`，URL 去重、上限 120、弱网跳过）；邻屏固定 t512、居中才升档不变 | `wall_probe_detail_preload`：4g 打开 7 张 t512 / 276 KB，窗口外 0；弱网预取 0、首屏体积 +0% |
| 未知 hash 缺失页 | 未知非空路径 → `notfound`，渲染「回首页 / 去搜索」，不进全量拉取 | `wall_probe_edge`：两动作齐全、tiles 0、console 0 |
| 空态动作 | 无匹配 → 清空搜索；空标签/分级/分组 → 回对应总览；空收藏 → 回首页；`#/favs` 桶空态 → 回首页 | `wall_probe_edge`：五类空态点击后到达目标路由 |

**残余风险**：① 8 张标签按 8 张循环，属阈值语义的预期观感；② 未进 facets 前 2000 的小标签依赖全量分片兜底，加载极慢时会先无界占位再切有限（当前单分片无感）；③ 详情预取在快网会多约 4 张 t512（~160 KB，low priority），弱网跳过；④ 缺失页初始焦点仍在 body，无障碍收口时再处理。

### 4.3 功能与旅程审计（明细归档）

前端二号 9 轮 CDP 审计的逐条证据已随旧归档删除，追溯查 git 历史。仍未闭环的条目已并入 §4 已知问题表与 §5 第二批 B。

### 4.4 概要遮罩边缘亮边（2026-11-11 深夜，已闭环）

用户口径：右键/hover 时图上的遮罩没有铺满整张图，卡片边缘留一条很细的亮边。复现（1440×900、zoom 1.2635 / 1.6）：概要卡 rect 为分数坐标，`.tile__info` / `.tile__shade` 的 rect 与卡片一致，但隐藏卡内 `<img>` 后四边仍见紫色细线（右缘 x=913/914/915/916 亮度 6.8/20.3/29.1/38.9，内部约 6.8）；zoom 1.6 最底行 (55,48,46) vs 上一行 (5,5,6)。

根因：`.tile` 自身 `overflow:hidden + contain:paint` 在分数坐标下裁切边界只有部分像素覆盖，`inset:0` 遮罩填不满最外设备像素；下层 `data-current` 的 2px accent 内描边与 hover 的 1px 高光从边界透出。只把遮罩外扩不够（外扩部分仍被父级裁掉；-3px 仅消底边、右缘仍 63.9）。

修法（`styles.css`、`WallCard.tsx`）：
- `.tile` 取消裁切（移除 `overflow:hidden`，`contain: layout paint` → `layout`）；新增 `.tile__media` 承载图片 / 底部压暗 / 骨架的圆角裁切。
- 概要挂载期间（`.tile:has(.tile__info)`）`.tile__media` 外扩 1px；`.tile__info` 外扩 2px + `border-radius:inherit`，在图片抗锯齿之外收边；内边距 14px，内容距卡边仍 12px。
- 概要态压掉卡片自身 `box-shadow`，并隐藏 current / hover / spotlight 装饰环；键盘 `:focus-visible` 环保留。
- 新增 `.tile__ring`（z6 > 遮罩 z5、`pointer-events:none`、圆角继承）：hover 2px 白环、当前项 2px accent 环、聚焦卡 2px 环，均为遮罩之上的整圈。

复验：`wall_probe_mask_edge` passed（zoom 1 / 1.2635 / 1.6 / DPR 2.5 四边 Δ ≤3/255；遮罩外扩 2.00px；内容内缩 12.00px；概要态 ring=none）；`tag360` / `tag_threshold` / `edge` / `detail_nav` / `detail_preload` 全 passed；tsc/build 通过。独立抽查 zoom 0.5 概要边缘：隐藏 img 后四边亮度 5.5–6.7，无透光亮线。

**残余风险**：① 卡片外 1px 仍可见图片自身抗锯齿透过半透明遮罩，亮度低于内部（采样在卡片内，不参与判定），要压平只能把遮罩边缘做成不透明；② 概要挂载瞬间图片裁切层外扩 1px（被 160ms 淡入盖住）；③ 概要态不显示 current/hover 装饰环（键盘焦点环保留），属有意的识别性取舍；④ `.tile:has(.tile__info)` 依赖 `:has`（Chrome 105+）。

## 5. 下一批任务（不与上线绑定）

> 2026-12-01 Design QA 的剩余项单独登记在 [pending/web-design-qa-followup.md](pending/web-design-qa-followup.md)（F-092）：移动底栏 F-087 对齐、卡面标题文案、设计 token/组件债务、探针误报与 a11y 固化。
>
> 2026-12-07：F-093（[pending/web-design-qa-2026-12-06.md](pending/web-design-qa-2026-12-06.md)）代码与验证已全部落地，**尚未提交**。剩余未闭环：① DQ-12 真实设备复验（触控板/触屏/高分屏）；② 详情内 ←/→ 改成「相机在墙上平移、胶卷与墙同源」本轮**未做**（与 Detail 自身滑动冲突，需另立条目）；③ 墙卡按下反馈：`.tile:active` 因 `host.setPointerCapture` 实测永不生效已删除，若要真按下态需改用 JS 状态类，超出本轮 D8 范围；④ 上述既有探针失败待实机或另立条目处理。

### 第一批（已完成）

| 任务 | 写域 | 状态 |
|---|---|---|
| 失败分片退避重试、详情全档失败降级、对话框焦点、ErrorBoundary | `StaticSource.ts`、`useWall.ts`、`Detail.tsx`、`main.tsx` | 完成 |
| 计数对比度、错误条重试、空态复用同一路径 | `styles.css`、`Wall.tsx`（仅错误块与渲染门槛） | 完成 |
| 白带 alpha/GIF 修复、账本渲染版本 | `crates/kanalib-publish/**`、`wall_manifest_check.py` | 完成（20 项契约测试通过） |

### 第二批 A（已完成）

1. `search-index.json`：已完成——发布器生成/重建（`crates/kanalib-publish/src/search.rs`、`--index-only`），前端按元组契约接入并复验（索引缺失时退回文件名搜索）。
2. URL 状态持久化：已完成并复验；跨入口延续 query 时的可视 chip 已于 2026-11-23 补齐，直接点 chip 即可清除。
3. 稳定性与信任小修：无效深链、弱网骨架、小集合有限墙、0 收藏空态，均已完成并复验。
4. 详情体验（前端二号）：邻屏 t512 占位不重复拉档；相似为空回退同标签/分组；去掉不可达的“打开原图”承诺。**已完成并复核**（正常网首屏 64–196KB，Fast 3G 50–368KB；t512 ≤1.03s、锐利层 ≤2.04s；B2 抽样 10 页回退 10/10；原图入口 0）。
5. 详情翻页路由同步（前端一号）：A4 引入的 `replaceState` 无事件回归，**已完成并复核**；`wall_probe_detail_nav` 固化“→ 后 500ms 画面必须变”。
6. 冷启动带 q 深链（前端一号）：搜索索引请求与 `init()` 的 generation 竞态，**已完成并复核**；`wall_probe_cold_search` 固化冷开/刷新/新标签/404 四种场景。

### 第二批 B（已完成）

3. ~~首页按需分片与无限格位渐进生成；后台补全其余分片~~ **已完成（2026-11-21）**：无限墙首片即铺满，剩余分片空闲期补拉；总览页从 `index.facets` 先出目录。回归：`wall_probe_state` / `cold_search` / `tag360` / `tag_threshold` / `edge` / `detail_nav`。
4. ~~标签页目录化~~ **已决策不做（2026-11-16）**：维持全量平铺。
5. ~~移动端布局调整~~ **已完成（2026-11-16）**：≤760px 导航改底部 tab（`--seam-h: 56px`，画布手势按 `--seam-w`/`--seam-h` 双向拦截）；回归：`wall_probe_tag360`（移动端断言改为底栏高度）。
6. ~~卡面信息与打开方式~~ **已完成（2026-11-16）**：聚焦卡保留名称 + 主标签，右下角新增「打开」按钮进详情。
7. ~~空态动作与 404 提示~~ **已完成并复验**：未知非空 hash → 缺失页（回首页 / 去搜索）；无匹配 / 空标签 / 空分级 / 空分组 / 空收藏 / `#/favs` 桶空态均带可执行动作。回归：`wall_probe_edge`（1440，console 0，历史前进后退正常）。

### 第三批（体验打磨）

- ~~详情左右切换的预加载窗口扩大~~ **已完成并复核**：停留 800ms 后预取前后 ±2/±3 的 t512（`PRELOAD_RADIUS=3`，URL 去重、上限 120、弱网跳过）；4g 打开 7 张 t512 / 276 KB，窗口外 0；弱网预取 0、首屏体积 +0%。回归：`wall_probe_detail_preload`。
- ~~无界标签页标题被首行卡片压住~~ **已完成并复核**：`.wallhead::before` 纸面衬底（顶部压暗 + blur 14px + 径向遮罩淡出），不拦指针，相机与 360° 补图不受影响。回归：`wall_probe_tag360`。
- ~~概要遮罩边缘 1px 亮边~~ **已完成并复核**：遮罩外扩 2px 越出卡片裁切边界，`.tile__media` 承担圆角裁切，装饰环改为遮罩之上的 `.tile__ring`（概要态关闭/键盘焦点保留）。回归：`wall_probe_mask_edge`（zoom 1 / 1.2635 / 1.6 / DPR 2.5 四边 Δ ≤3/255）、`wall_probe_tag360`、`wall_probe_tag_threshold`、`wall_probe_edge`、`wall_probe_detail_nav`、`wall_probe_detail_preload`。明细见 §4.4。
- ~~重复图同时聚焦（§4 #12）~~ **已完成（2026-11-23）**：聚焦/当前态按 `items` 实例下标区分，同一 id 的多个实例只有被点的那张进入 `spotlight` 并放大；布局按实例下标选英雄，不再按 id 过滤掉另一张同图。回归：重复 id 布局断言、`tsc`、`vite build`。
- ~~聚焦挤压规则重构（§4 #13）~~ **已完成（2026-11-23）**：英雄卡面积不小于原可见面积；邻图按原比例分行摆放，短边低于阈值时减少邻图数量而不是压条；极端竖图在有限墙右列先跳过，避免阻塞后续邻图。回归：4 视口 × 12 seed 真实数据离线断言（无重叠、无横条、英雄 ≥1.05×、最短边达标）+ 密集格/有限墙截图复核，`tsc` / `vite build` 通过。
- ~~检查器信息密度与标签分组交互~~ **已完成（2026-11-23）**：类别顺序固定（通用 → 角色 → 作品 → 人工 → 风格 → 元信息），默认每组最多 6 个、总数 18 个；「全部 N 个标签 / 收起标签」的展开状态写入 `localStorage`，换图与刷新后保持。验证：34 标签详情页在 `expanded=true / false` 下分别渲染全量与折叠视图，折叠态显示 `+22` 和展开按钮。
- ~~发布器原子发布~~ **已完成（2026-11-21）**：暂存目录 + 整体替换，失败保留旧产物。
- 发布器线程池（大库首编耗时）。
- 真实设备手感复验（触控板/触屏/高分屏 DPR）。

## 6. 产品决策（2026-11-16 已定）

| # | 问题 | 决策 |
|---|---|---|
| 1 | 桌面单击聚焦后是否保留名称+主标签并加“打开”按钮 | 保留名称 + 主标签，加「打开」按钮（已实现） |
| 2 | 移动端导航形态 | 底部 tab（已实现，≤760px） |
| 3 | 标签页默认形态 | 维持全量平铺，不做目录化 |
| 4 | 内容分级闸门 | 不做 |

## 7. 历史记录

| 内容 | 位置 |
|---|---|
| 2026-11 早期开发日志、反馈与审计 | 已删除；git 历史可查 |
| v4 聚焦与手势 | 已落地；调研稿 2026-11-22 删除 |
| v2 视觉设计 | 已被 v3 取代；稿件 2026-11-22 删除 |

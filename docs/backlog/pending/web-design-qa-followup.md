# 网页墙 Design QA 后续（F-092）

> 上级索引：[../../README.md](../../README.md) · 视觉规格：[../photo-wall-v3.md](../photo-wall-v3.md) · 现状：[../photo-wall-status.md](../photo-wall-status.md)
>
> 2026-12-01 立项。来源：对 `web/` 当前工作区（含未提交访客版改动）的 Design QA：六档视口 1440/1280/1024/900/760/390，首页、标签总览、二级墙、详情（收起/信息/沉浸）、缺失页、折叠导航与 a11y 审计。证据在 `web/screenshots/design-qa-2026-12-01/`。
>
> 口径：**文档冲突以较新文档为准**；详情页「默认只出图 + 右侧 360px 覆盖抽屉」已于 2026-12-01 确认，旧文档的「左侧 300px 默认展开 / 55vh sheet」作废。
>
> 2026-12-01 晚：DQ-01…DQ-11、DQ-13 已实现并通过探针，证据在 `web/screenshots/design-qa-2026-12-01/followup/`。本文件现在只剩 **DQ-12（真实设备复验）** 未闭环。

## 0. 已闭环（不再重做）

| 项 | 结果 |
|---|---|
| 详情形态 | v3 / status / README 已写回「默认只出图 + 右侧 360px 覆盖抽屉」，Blocker 关闭 |
| 900px 断点 | ≤900 导航为 60px 纯图标；文字/分组/计数/字标隐藏 |
| F-087 token | 头部 52px、导航项 34px、图标 16px、hover 6% 且无内描边、去掉右侧发丝线 |
| 检查器 a11y | `role="dialog"` / `aria-modal`，打开聚焦关闭按钮，Tab 环回，关闭归还焦点 |
| 导航可访问名 | 19 个导航/操作按钮全部具备 `aria-label`，折叠后不再只靠 `title` |
| 验收探针 | `wall_ui_check` 改为先按 `I` 打开检查器，16/16 PASS |
| 标题行数 | v3 与 `WallCard` 注释统一为 2 行 |
| DQ-01 移动底栏 | 采方案 A：≤760 底部条保留文字（13px、图标 14px、条高 56px）；≤560 只留 5 个主入口（10px），工具/视图/计数/单色/关于进「更多」浮层。浮层键盘可开（Enter/Space）可关（Esc），Tab 在层内环回，关闭归还焦点，点击外部关闭，`aria-expanded`/`aria-controls` 完整，不推挤画布。详情页在 ≤560 仍保留详情操作组（返回/翻页/信息/放映/留白/沉浸），不一起收进「更多」。 |
| DQ-02 卡面标题 | 采方案 A：纯数字/哈希文件名不再把「文件日期 YYYY-MM-DD」当最大字号主标题，日期降级到次级 meta 行；语义文件名仍走 `displayTitle()`。`aria-label` / `title` / `img alt` 用 meta 兜底，保持有意义。 |
| DQ-03 字体层级 | `:root` 收为 `--fs-micro 11 / --fs-body 13 / --fs-lead 15 / --fs-title 20 / --fs-display clamp(22px,2vw,36px) / --fs-display-lg clamp(28px,3vw,44px)`；`--fs-nav-compact 10px` 仅给 ≤560 底栏。源码不再出现字面量 `font-size`，由 `scripts/wall_style_guard.mjs` 守住。 |
| DQ-04 颜色/圆角 token | 新增语义色 `--surface-raised` / `--state` / `--ink-mute` / `--ink-dim`；圆角收为 `--r-0 / --r-8 / --r-12 / --r-full`。裸 `rgba(247,244,238,…)` 全部改为 `color-mix(... var(--ink) …)`，裸 rgba 从 138 处降到 63 处；剩余为黑色遮罩、状态红等有意保留的值。 |
| DQ-05 按钮原语 | 新增 `.btn` / `.btn--primary` / `.btn--icon`（34px 高、`--r-8`、focus-visible 2px accent 描边、`disabled` 0.4、`[aria-busy=true]` loading）。`.ghost` / `.icon-btn` / `.tile__open` / `.panel__chip` / `.view__tool` / `.inspector__link` / `.inspector__primary` 共用同一套状态规则，不再各写多份。 |
| DQ-06 强调色用途 | 采「只描边」：移除排序列表 18% 选中底与检查器展开按钮 14%/22% 底，改用 ink 透明度底 + 2px 内描边；进度线、焦点环、状态点保留。v3 §2.1 口径不变。 |
| DQ-07 reduced-motion | 不再 `* { animation-duration:.01ms }` 一刀切；只关位移/缩放，保留 180ms 淡入（含卡片入场、面板、详情、更多浮层、首屏提示的纯淡出）。 |
| DQ-08 详情规格 | v3 新增 §2.6「详情态状态机与键盘」：chrome idle 触发/唤回/不启用条件、`H` 沉浸与退出按钮焦点、胶卷当前项、`heroTitleOf` 三处一致、`I/H/Esc/F/P/M/←/→` 路径表。代码同步：滚轮也会唤回 chrome。 |
| DQ-09 `wall_shots` 390 误报 | `coverage()` 与长按安全区改为按布局形态判断：≤760 用底部条高度算 `bottom`，左侧用 16px 边距；390 实测 `cover = 1`、`longPressSummary = true`、不再报空白带。`wall_ui_check` 同步修正。 |
| DQ-10 状态矩阵 | 新增 `scripts/wall_state_shots.mjs`：空标签/空收藏/空分组、单元素列表禁用上/下一张、hover、焦点、弱网骨架、分片失败、详情全档失败，各出 1440 + 390 两张，共 20 张；18/18 断言 PASS。 |
| DQ-11 卡面文字对比度 | 新增 `scripts/wall_contrast_shots.mjs`（取样）+ `scripts/check_wall_contrast.py`（WCAG 计算）。首页与二级墙抽样：角标最低 6.06:1、次级行最低 7.0:1、标题 13–15:1，全部 ≥ 4.5:1，无需再调压暗。 |
| DQ-13 a11y 探针 | 新增 `scripts/wall_a11y_check.mjs`：可访问名、`img alt`、标题层级、检查器 `role/aria-modal/焦点/Tab 环回/Esc 归还`、导航 `aria-label`，1440 与 390 双跑，15/15 PASS。 |

## 1. 仍待处理

### DQ-12 真实设备复验（唯一未闭环项）

- 现状：headless 合成滚轮/触控板探针在当前环境仍有失败（`wall_shots` 的 `wheel.*` 三条），status 文档已说明真实手感需实机确认。
- 需要：真实触控板 / 触屏 / 高分屏 DPR 各 1 轮，记录跟随误差、收敛时间、缩放锚点、底部条手势。
- 验收：与 `photo-wall-status.md` §2.1 的历史数值对比，异常项单独登记。
- 阻塞原因：本轮无人值守，无法接入真实输入设备。

## 2. 非目标

- 不重开详情页方向（默认只出图 + 右侧 360 覆盖抽屉）。
- 不引入第二套 UI 组件库 / WebGL / 新动画库。
- 不做服务端、schema、发布器或部署改动。
- 不为“看起来更统一”而扩大改版范围；每项只做可验证的最小面。

## 3. 验收命令

```bash
cd web && pnpm run build
pnpm exec vite preview --port 4273

# UI 细节与检查器可见性
node scripts/wall_ui_check.mjs http://127.0.0.1:4273/ web/screenshots/design-qa-2026-12-01/followup/ui-check

# 视觉 / 交互全套（390 误报已修）
node scripts/wall_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/design-qa-2026-12-01/followup/shots

# 状态矩阵（空态 / 禁用 / 骨架 / 失败 / hover / focus）
node scripts/wall_state_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/design-qa-2026-12-01/followup/states

# a11y 回归
node scripts/wall_a11y_check.mjs --base http://127.0.0.1:4273/ --out web/screenshots/design-qa-2026-12-01/followup/a11y

# 卡面文字对比度（先取样再算）
node scripts/wall_contrast_shots.mjs --base http://127.0.0.1:4273/ --out web/screenshots/design-qa-2026-12-01/followup/contrast
python scripts/check_wall_contrast.py web/screenshots/design-qa-2026-12-01/followup/contrast

# 样式 token 护栏
node scripts/wall_style_guard.mjs

# 契约与文档自检
python scripts/wall_manifest_check.py web/public/data
bash scripts/check_backlog_docs.sh
```

> 本机注意：受限会话里 Chrome 必须以 `--no-sandbox` 启动，否则 CDP 连接会立即断开；`wall_ui_check` / `wall_shots` / 新探针都已带上该参数。

## 4. 证据与关联

- 本轮 Design QA 证据：`web/screenshots/design-qa-2026-12-01/`
  - `desktop-1440/report.json`（1440 全套状态、rule 11、聚焦挤压）
  - `extra/metrics2.json`（六档视口、导航/详情计算样式）
  - `extra/a11y.json`（可访问名、图片 alt、检查器焦点）
  - `extra/home-900.png`、`extra/detail-1440-info.png`、`extra/detail-info-390.png`
- 本轮落地证据：`web/screenshots/design-qa-2026-12-01/followup/`（`shots/`、`states/`、`a11y/`、`contrast/`、`contrast-tag/`、`mobile/`、`ui-check/`）
- 规格：[photo-wall-v3.md](../photo-wall-v3.md)（含 F-087 附录与 §2.6 详情状态机）
- 契约：[photo-wall-contract.md](../photo-wall-contract.md)
- 关联条目：F-081（墙前端）、F-082（详情）、F-087（横向导航）、F-092（本文件）

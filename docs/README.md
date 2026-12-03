# Kanalib 文档索引

> 唯一文档入口。代码、测试与部署配置是事实来源；`backlog/registry.md` 只做状态索引。本页维护阅读顺序与文档职责，不在这里堆功能条目。

## 权威顺序

1. 代码、测试、部署配置。
2. `backlog/registry.md` + `backlog/implemented.md` + `backlog/pending/overview.md`。
3. `DEVELOPMENT-SPEC.md` 与 `TESTING-PROCESS.md`。
4. 专题设计、handoff 与调研资料。

**历史文档不再保留工作区副本。** 2026-11-29 已删除第一至七轮任务包、图片墙早期开发日志、旧反馈/审计与本地待办草稿；需要追溯时查 git 历史。归档不等于通过验收，现行口径只认代码与登记表。

## 核心规范

| 文档 | 作用 |
|---|---|
| [DEVELOPMENT-SPEC.md](DEVELOPMENT-SPEC.md) | 开发规范：角色与决策权、任务派发、写域、验证门禁、PowerShell 7、服务器/EasyTier、部署、box MCP、提交纪律 |
| [TESTING-PROCESS.md](TESTING-PROCESS.md) | 轻量测试流程：测试分层、风险定档、改动类型矩阵、门禁与反过度测试约束 |
| [PLAN.md](PLAN.md) | 项目总体调研与实施方案：模型事实、架构、数据模型、索引/缩略图/去重、sidecar、来源接入、阶段与基准 |
| [FFMPEG.md](FFMPEG.md) | FFmpeg 许可与进程模型（F-040）：LGPL/GPL 边界、二进制发现、进程池与冷导入基准 |
| [AUDIT.md](AUDIT.md) | 审计与修复台账：2026-11-25 三服务缺陷、2026-11-27 修复记录、2026-11-29 文档↔代码核对 |
| [architecture/](architecture/) | 当前架构模型：C4 上下文/容器、模块关系 DOT、信任边界与证据索引（2026-12-01） |

## 状态与登记

| 文档 | 作用 |
|---|---|
| [backlog/registry.md](backlog/registry.md) | 全量 F-xxx 登记表（状态/优先级/依据） |
| [backlog/implemented.md](backlog/implemented.md) | 已实现归档：关键约束 + 验证汇总 |
| [backlog/pending/overview.md](backlog/pending/overview.md) | 未完成项速览、候选/远期与已收口域 |
| [backlog/manual-acceptance.md](backlog/manual-acceptance.md) | 手动验收总清单：GUI/UIA/真实输入/长耗时项、夹具、证据 |
| [backlog/constraints.md](backlog/constraints.md) | 安全/性能/缓存/迁移/许可/本机脚本等全局约束 |

## 活跃专题

| 文档 | 作用 |
|---|---|
| [backlog/photo-wall-status.md](backlog/photo-wall-status.md) | 网页图片墙现状与路线图：功能面、验证基线、已知问题、下一批 |
| [backlog/cloud-photo-wall.md](backlog/cloud-photo-wall.md) | 云端图片墙计划与决策：产品边界、W1–W5、F-083 部署 |
| [backlog/photo-wall-contract.md](backlog/photo-wall-contract.md) | 静态导出契约 v1：目录布局、index.json、分片、item 字段、id 规则、不变量 |
| [backlog/photo-wall-v3.md](backlog/photo-wall-v3.md) | 视觉与交互规格、硬规则 1–11；附录含 F-087 横向导航规格 |
| [backlog/pixiv-integration.md](backlog/pixiv-integration.md) | Pixiv 归档能力合并总计划（F-084–F-086、F-089） |
| [backlog/ingest-service.md](backlog/ingest-service.md) | 入库过滤服务设计（F-089）：来源、下载、打标、黑名单、审核、HMAC 推送 |
| [backlog/web-dynamic-backend.md](backlog/web-dynamic-backend.md) | 网页后端、动态化（F-088）与 Web 体验 P0–P2 实施记录 |
| [backlog/easytier-connectivity.md](backlog/easytier-connectivity.md) | 三端互联与 EasyTier 方案（F-090） |
| [backlog/private-networking-options.md](backlog/private-networking-options.md) | 私网组网备选对比（F-091） |
| [backlog/execution-workstreams.md](backlog/execution-workstreams.md) | 并行执行工作流：车道、文件所有权、派发顺序与最低验收 |
| [backlog/ui-refactor.md](backlog/ui-refactor.md) | UI 重构调研与设计基线；附录含桌面图片墙改造路线 |
| [backlog/research.md](backlog/research.md) | 组件、外部参考与 P2 复用调研汇总 |

## 未完成详情

| 文档 | 范围 |
|---|---|
| [backlog/pending/browse.md](backlog/pending/browse.md) | 浏览与查看：F-003/004/005、F-069、F-070–F-074 |
| [backlog/pending/library-sources-formats.md](backlog/pending/library-sources-formats.md) | 图库/来源/格式：F-030–F-033、F-035–F-037、F-040 |
| [backlog/pending/search-organization.md](backlog/pending/search-organization.md) | 搜索与组织：F-012/013/014 |
| [backlog/pending/ops.md](backlog/pending/ops.md) | 性能/可靠性与交付：F-038/F-039、F-061–F-063 |
| [backlog/pending/ingest-i2-handoff.md](backlog/pending/ingest-i2-handoff.md) | F-089 I2 当前实现进度与剩余项 |
| [backlog/pending/tagger-easytier-handoff.md](backlog/pending/tagger-easytier-handoff.md) | box → 云端代理 → 本机 GPU 打标链路 |
| [backlog/pending/web-design-qa-followup.md](backlog/pending/web-design-qa-followup.md) | F-092 网页墙 Design QA 后续：移动底栏、标题文案、设计债务与探针 |

## 状态定义

| 状态 | 含义 |
|---|---|
| 待确认 | 需求已登记，方案或范围仍需确认 |
| 待实现 | 方案已确认，尚未动代码 |
| 实现中 | 已落地一部分，剩余阶段见详情 |
| 已实现 | 已合入并验证；只保留约束/回归要点 |
| 待移除 | 已实现但产品决定下线 |
| 候选 | 未进入推荐批次，等待评估 |
| 远期 | 依赖后续阶段或外部条件 |
| 搁置/不做 | 暂不推进或明确排除 |

优先级：高 = 影响主浏览路径或用户明确要求；中 = 有明确收益但不阻塞；低 = 锦上添花。

## 推荐顺序

> 只表达依赖与收益，不代表排期。UI 改版、ffmpeg 阶段 1、EasyTier 与三服务部署均已完成，除非回归不重开。

| 批次 | 目标 | 条目 |
|---|---|---|
| 当前优先 | 三服务收口 | F-089 I5 现场项、F-088 桌面 pull/回传、F-083 rclone 校验推送与自动回滚 |
| 验收入口 | 代码已完成、只差人工/真实环境 | F-030、F-036、F-069、F-070、F-071、F-072、F-075/F-076 |
| 第 1 批 | 格式与规模 | F-033、F-012、F-080 发布器线程池 |
| 第 2 批 | Web 体验与真机 | F-081/F-087 剩余 3 项与真实触控板/触屏手感 |
| 第 3 批 | 桌面证据补齐 | F-073/F-074 已冻结展示面/广色域样本 |
| 远期 | 低优先级 | F-016、F-026、F-048、F-065、F-066 |

## 使用约定

- **新需求**：先在 `backlog/registry.md` 加一行，再到 `backlog/pending/` 对应文件写需求/方案/验收/风险；调研补「来源/候选对比/复用结论」。
- **实现后**：从 `pending/` 移入 `implemented.md`，只保留关键约束与验证。
- **派发任务**：先看 `photo-wall-status.md` 的路线图与 `pending/overview.md`；UI 单一车道，schema/sidecar 单一负责人。
- **不新增索引文件**：入口只维护本页；不要再建 `FEATURE-BACKLOG.md`、`backlog/README.md` 或 `archive/README.md`。
- **验证**：按 `TESTING-PROCESS.md` 的改动类型矩阵与门禁执行；默认最小验证，不做过度测试。
- **文档自检**：`bash scripts/check_backlog_docs.sh` 校验 registry、implemented、overview 与 pending 详情不互相矛盾。

## 调研准则

1. **先检索**：找 2–5 个维护活跃、许可证明确的同类开源项目，记录仓库、最近提交、Issue 活跃度、许可证、平台与依赖；不要只看 README。
2. **再比较**：对比实现思路、依赖体积、许可兼容性、已知限制、维护成本与本项目适配点。
3. **后决策**：明确「直接复用」「借鉴设计后自研」「完全自研」，优先沿用已验证设计。
4. **复制边界**：不粘贴不兼容或来源不明的代码；借鉴时遵守许可证与署名要求。
5. **有数据再拍板**：性能/算法选型先用本项目真实数据做小基准，不因参照项目“用了”就照搬；结论与数字写回对应 F-xxx。
6. **留痕**：登记时补「调研来源 / 候选对比 / 复用结论」；没有合适项目时写明为什么自研。

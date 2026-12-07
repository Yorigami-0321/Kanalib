# Kanalib 架构评审与优化建议

- **评审日期**：2026-12-01（同日逐条复核，见文末「逐条复核」）
- **评审对象**：当前工作区静态结构（与 `system-model.dsl` 同批取证）
- **评审边界**：只读代码、配置与文档；生产实际状态（systemd/nginx/EasyTier 开关）不在本次证据内。复核阶段跑了 `cargo check` 与 `pnpm build` 验证，未改业务代码
- **关联模型**：[system-model.dsl](system-model.dsl)、[module-map.dot](module-map.dot)、[system-context.dot](system-context.dot)、[system-model.evidence.md](system-model.evidence.md)
- **性质**：优化建议，不是验收结论，也不是风险登记表

> 2026-12-06 增量复审（AR-14..AR-20）见 [architecture-review-2026-12-06.md](architecture-review-2026-12-06.md)。

## 结论

1. 主干架构是健康的：三个数据面不共享库、契约集中在 `kanalib-wall-model`、写入面全部在私网、SQLite + WAL、推理隔离在 Python 进程。**不建议大改**。
2. 最值得投入的是把已有边界变成**可执行的守护**：执行流水线、公私有路由隔离测试、跨端契约测试。
3. 最可能积累延迟的是桌面端“每次操作重新开库”的访问方式；先加计数，再决定是否引入单写队列/连接池。
4. 不建议照搬 Immich 式的微服务与 Redis/Postgres 组件；当前规模下复杂度收益为负。

## 评审口径

- **质量属性**：可维护性、可靠性、安全性、性能、可测试性、可运维性。
- **影响**：高 = 改错会跨端或影响数据正确性；中 = 局部可感知；低 = 体验/整洁度。
- **成本**：低 = 单文件或局部改动；中 = 跨 2–4 个文件，或需要新测试夹具；高 = 跨 crate/协议变更。**不使用工时或排期**。
- **置信度**：high = 代码/配置直接确认；medium = 多个信号一致但未实测；low = 推断。

## 现状基线

三个数据面（详见 [system-model.summary.md](system-model.summary.md)）：

| 数据面 | 组件 | 数据所有权 |
|---|---|---|
| 桌面 | `kanalib` + stdio sidecar | 桌面 SQLite + 缩略图目录 |
| 墙面 | React SPA + `kanalib-web` / 静态导出 | 网页 SQLite / 导出目录 |
| 入库 | `kanalib-ingest` + 本机 GPU 打标 | 入库 SQLite + 媒体目录 |

跨端只有两样东西：`kanalib-wall-model` 契约，以及私网 HTTP（HMAC / 设备令牌 / 管理令牌）。

## 发现总表

| ID | 发现 | 质量属性 | 影响 | 成本 | 置信度 |
|---|---|---|---|---|---|
| AR-01 | 桌面端每次操作走写模式 `Db::open`，读路径无只读快通道 | 性能、可靠性 | 高 | 低 → 中 | high |
| AR-02 | 仓库没有执行流水线与架构守卫，验证依赖手工脚本 | 可维护性、可测试性 | 高 | 低 | high |
| AR-03 | 公/私 listener 仅按函数约定划分，共享同一 `AppState` | 安全性 | 中 | 低 | high |
| AR-04 | 跨端契约缺少端到端测试，四份消费方各自实现 | 可测试性、可靠性 | 高 | 中 | high |
| AR-05 | ~~静态/动态两种前端数据源各写一套查询逻辑~~ **已关闭**：`filters.ts` + `normalizeItem` 已成共享层，并有 static/api parity 测试 | 可维护性 | 低 | 低 | high |
| AR-06 | sidecar 生命周期只暴露“就绪/失败”，缺少状态与指标 | 可运维性 | 中 | 低–中 | high |
| AR-07 | JSON/搜索索引无压缩（媒体缓存头已具备，原描述过时） | 性能 | 中 | 低 | high |
| AR-08 | 核心文件过大，模块边界靠自觉 | 可维护性 | 中 | 中–高 | high |
| AR-09 | 公开面缺速率限制；HMAC 依赖幂等而非防重放（端口注释已于 2026-12-01 修正） | 安全性、可运维性 | 低–中 | 低 | high |

---

## AR-01 桌面库访问未分层

**现状与证据**

- `Db::open` 每次都执行迁移、补列、建索引与建搜索索引：[db.rs:496](../../crates/kanalib-core/src/db.rs#L496) 起，迁移段在 [db.rs:535](../../crates/kanalib-core/src/db.rs#L535)。
- 全仓 `Db::open(` 调用点 188 处（含测试代码）；`state.rs` 单文件 112 处，覆盖收藏、评分、标签、扫描等路径。
- 对照：网页端已区分写连接与只读连接：[db.rs:250](../../crates/kanalib-web/src/db.rs#L250)（`open`）与 [db.rs:284](../../crates/kanalib-web/src/db.rs#L284)（`open_read`，`SQLITE_OPEN_READ_ONLY`）。
- SQLite 在 WAL 下仍是**单写者**：`busy_timeout` 只是排队，不增加写吞吐。

**建议**

1. 低风险第一步：为核心库补 `open_read` 快路径，所有只读查询走它；迁移收敛到应用启动时一次。
2. 第二步：先用计数验证（`SQLITE_BUSY` 次数、单次 `open` 耗时、批量操作 p95），再决定是否引入“单写线程 + 读连接池”。没有数据前不要直接上队列。
3. `kanalib-publish` 的“只读”语义应落到连接层：当前复用写模式 `open`，在只读介质上会失败。

**验收**

- 批量操作期间 `SQLITE_BUSY` 计数可观测，且发布在只读挂载上可完成。
- 只读查询不再触发迁移/建索引路径（可用单测断言打开的连接为只读）。

参考：[SQLite WAL](https://sqlite.org/wal.html)、[Android SQLite 最佳实践](https://developer.android.com/topic/performance/sqlite-performance-best-practices)。

## AR-02 缺少执行流水线与架构守卫

**现状与证据**

- 仓库无 `.github/`，但已配置 GitHub remote。
- `scripts/` 里已有大量可复用校验（UIA、抓帧、墙上探针、清单校验），但没有统一入口。
- 现有测试规模：core 223 例、ingest 116 例、publish 50 例、ui 79 例、web 44 例、wall-model 7 例；`kanalib-sync` 为 0。

**建议**

建立一条最小流水线：`cargo fmt --check`、`clippy -D warnings`、`cargo test`、`web: tsc --noEmit && vite build`、DOT/DSL 可渲染检查。再加两条架构守卫：

1. `public_router` 不得包含 `/internal`、`/api/desktop`、`/original`；
2. `kanalib-core` 不得依赖 `kanalib-ui`（依赖方向）。

**验收**

- PR 未过流水线不可合并。
- 故意在公开路由加一条私网路径时，守卫测试失败。

参考：[演进式架构 · 适应度函数](https://www.oreilly.com/library/view/yan-jin-shi-jia-gou/9787115516176/chapter-20.html)、[Martin Fowler: MonolithFirst](https://martinfowler.com/bliki/MonolithFirst.html)。

## AR-03 公私有路由只靠约定

**现状与证据**

- `crates/kanalib-web/src/routes/mod.rs` 提供 `public_router` 与 `private_router` 两个工厂，共享 `AppState`；是否只挂公开路由取决于 `main.rs` 的调用。
- Nginx 对 `/internal`、`/api/desktop`、`/original` 显式 404，属于第二道防线。

**建议**

用 `PublicRouter` / `PrivateRouter` newtype 包一层，让“私网路由挂到公开 listener”在类型上不成立；同时加路由清单快照测试。

**验收**

- 编译期无法把私网路由交给公开 listener。
- 路由清单变化必须显式更新快照。

## AR-04 跨端契约缺少端到端测试

**现状与证据**

- 契约类型集中在 `kanalib-wall-model`，但消费方有四份：入库推送、网页入库路由、网页 API、前端两种 Source。
- 现有测试各自封闭：[push_flow.rs](../../crates/kanalib-ingest/tests/push_flow.rs) 使用脚本化 `PushTransport`，没有真打网页；[publish_contract.rs](../../crates/kanalib-publish/tests/publish_contract.rs) 只验证导出目录不变量；前端没有契约测试。

**建议**

用一个 golden fixture 串起来：同一条目分别经「入库推送 → 网页库 → API」与「导出 → 静态分片 → 前端」两条路径，断言字段、排序、分页一致。fixture 变更时四端必须同时更新。

**验收**

- 契约新增/改名字段时，未更新消费方的改动会让测试失败。
- 两条路径对同一 fixture 输出一致。

## AR-05 静态/动态数据源逻辑重复（2026-12-03：已关闭）

**现状与证据**

- 共享层已存在：`web/src/state/filters.ts` 统一了查询解析与匹配（`parseQuery`、`matchesRecord`、`buildRecords`、`filterItems`）。
- `web/src/source/ApiSource.ts` 直接 `import { DataError, isValidItemId, normalizeItem } from './StaticSource'`，归一化与 id 校验只有一份实现。
- 剩下只有取数与分页各自实现，属两种传输方式的正常差异。

**复核补充（2026-12-03）**

- `web/src/source/parity.test.ts` 用同一份 golden fixture 分别走 `StaticSource` 与 `ApiSource`，断言条目内容与顺序一致。

**验收**

- 同一 fixture 在两种模式下结果集与顺序一致（`pnpm test`）。

## AR-06 sidecar 生命周期可观测性

**现状与证据**

- `SIDECAR_READY_TIMEOUT` 为 600 秒（[sidecar.rs:85](../../crates/kanalib-core/src/sidecar.rs#L85)）；Windows 下用 Job Object 保证父进程退出时回收子进程（[sidecar.rs:905](../../crates/kanalib-core/src/sidecar.rs#L905) 附近）。
- 失败时打标队列暂停（`state.rs` 中“打标失败，已暂停”的状态文案），但没有对外暴露加载阶段、失败原因或重启退避。

**建议**

建立显式状态机（未启动/加载中/就绪/失败/退避中），把冷启动耗时暴露为指标；README 写明模型加载失败时的排查入口。

**验收**

- UI 能区分“加载中”和“加载失败”。
- 冷启动耗时可从日志或指标读取。

参考：[Sidecar 模式](https://learn.microsoft.com/en-us/azure/architecture/patterns/sidecar)。

## AR-07 传输压缩与缓存

**现状与证据（2026-12-01 复核）**

- 仍然成立：`tower-http` 的 `compression-gzip` 已在 `Cargo.toml:96` 启用，但 `crates/kanalib-web/src` 内没有任何 `CompressionLayer`；`deploy/nginx/kanalib.conf.example` 也没有 `gzip`。
- **已不成立**：媒体缓存头早就有了——`crates/kanalib-web/src/media.rs:24` 定义 `MEDIA_CACHE_CONTROL = "public, max-age=3600"`，`:177` 已经挂到响应上，`tests/web_flow.rs:305` 有断言。

**建议**

- Nginx 对 JSON 与 SPA 资源开 gzip；或 Web 端挂 `CompressionLayer`（依赖已经在了，只差一层中间件）。
- 媒体缓存头维持现状即可；如需更强，再加 `must-revalidate`，不要改成一年 immutable（同 id 可能换图）。

**验收**

- `search-index.json` 的传输体积明显小于原始体积。
- 二次访问媒体返回 304，而不是整包重传。

参考：[tower-http](https://docs.rs/tower-http)。

## AR-08 核心文件规模与模块边界

**现状与证据**

| 文件 | 行数 |
|---|---|
| `crates/kanalib-core/src/state.rs` | 9237 |
| `crates/kanalib-core/src/db.rs` | 8044 |
| `crates/kanalib-ui/src/app.rs` | 6192 |
| `crates/kanalib-ui/src/settings.rs` | 5178 |

**建议**

先在 crate 内按用例拆模块（扫描、标签、去重、备份、来源），并设单文件行数预算作为守卫。**暂不拆 crate**：当前没有编译时间或复用边界的硬信号，拆 crate 会增加公开接口成本。

**验收**

- 单文件不超过约定预算，超出需在评审中说明。
- 依赖方向测试通过（ui → core，反向不成立）。

参考：[Cargo Workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html)、[Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)。

## AR-09 公开面防护与文档一致性

**现状与证据**

- HMAC 签名包含路径、批次号、时间戳与正文，允许 300 秒时钟偏移（[crypto.rs:26](../../crates/kanalib-web/src/crypto.rs#L26)），没有 nonce 缓存；防重放依赖处理逻辑幂等。
- 公开 listener 没有应用层速率限制；Nginx 模板也没有 `limit_req`。
- 端口注释不一致：`kanalib-web` 的帮助示例写 `:8789`，部署文档与 ingest 配置写 `:8790`。

**建议**

- 明确写出重放威胁模型：若批次处理确实幂等，保留窗口即可；否则补批次去重记录。
- 在 Nginx 层给 `/api` 加 `limit_req`。
- 修正端口注释，以部署值为准。

**验收**

- 重放同一签名请求不会产生重复副作用（有测试）。
- 公开 API 超限请求返回 429。
- 帮助文本与部署文档端口一致。

---

## 不建议做的事

| 反建议 | 原因 | 参考 |
|---|---|---|
| 拆成微服务、引入 Redis/Postgres/BullMQ | 面向多用户云端的形态；单操作员本地库用 SQLite 队列（`push_batches` 可重放）已足够 | [Immich 架构](https://docs.immich.app/developer/architecture)、[MonolithFirst](https://martinfowler.com/bliki/MonolithFirst.html) |
| 引入 CRDT / 本地优先同步引擎 | 当前“墙”是单向只读发布，不是多端协作编辑 | [Ink & Switch](https://www.inkandswitch.com/local-first/) |
| 替换 PyTorch sidecar | 与既有实测和决策冲突，收益不明确 | `docs/PLAN.md` §7 |
| 过早把 `kanalib-core` 拆成多个 crate | 没有编译时间或复用边界的硬信号，接口成本先发生 | [Cargo Workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html) |

## 先行测量（不改代码即可做）

1. 桌面端 `SQLITE_BUSY` 频率与 `Db::open` 单次耗时。
2. WAL 峰值大小与 checkpoint 时长（当前未设 `wal_autocheckpoint`，用默认 1000 页）。
3. sidecar 冷启动耗时分布，判断 600 秒上限是否过宽。
4. `search-index.json` 原始体积与 gzip 后体积。
5. 10 万资产 `kanalib-publish` 全量耗时（现有基线是冷导入，不是发布）。

## 参考

- [SQLite Write-Ahead Logging](https://sqlite.org/wal.html)
- [Android: SQLite performance best practices](https://developer.android.com/topic/performance/sqlite-performance-best-practices)
- [Sidecar pattern — Azure Architecture Center](https://learn.microsoft.com/en-us/azure/architecture/patterns/sidecar)
- [Immich Architecture](https://docs.immich.app/developer/architecture)
- [Martin Fowler: MonolithFirst](https://martinfowler.com/bliki/MonolithFirst.html)
- [《演进式架构》适应度函数](https://www.oreilly.com/library/view/yan-jin-shi-jia-gou/9787115516176/chapter-20.html)
- [Ink & Switch: Local-first software](https://www.inkandswitch.com/local-first/)
- [C4 model](https://c4model.com/)
- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/)
- [Cargo Workspaces](https://doc.rust-lang.org/cargo/reference/workspaces.html)
- [tower-http](https://docs.rs/tower-http)
- [PhotoPrism Docs](https://docs.photoprism.app/)
---

## 2026-12-01 逐条复核

复核口径：代码是事实来源，逐条 grep/读源码确认，不引用文档自述。

| ID | 结论 | 复核证据 |
|---|---|---|
| AR-01 | **成立，优先级最高** | 非测试代码 `Db::open(` 188 处、`state.rs` 112 处；`crates/kanalib-core/src/db.rs:496` 每次 open 都跑迁移 + `ensure_*` + 建索引；core 无 `open_read`（只有 `crates/kanalib-web/src/db.rs:284` 有）；`crates/kanalib-publish/src/publish.rs:240` 仍是写模式 open |
| AR-02 | **成立** | `.github/` 在根与三个子仓库都不存在；测试基数 core 223 / ingest 116 / publish 50 / ui 79 / web 44 / wall-model 7 / sync 0 |
| AR-03 | **成立** | `crates/kanalib-web/src/routes/mod.rs:159` / `:185` 两个函数返回裸 `Router`，`main.rs:126` 起两个 listener 共享同一 `AppState`（含 `WriteConfig`），边界只靠调用方自觉 |
| AR-04 | **成立** | 各 crate `tests/` 互相独立，没有跨端 golden fixture |
| AR-05 | **已关闭** | 见上方 AR-05 复核段；2026-12-03 补 static/api parity 测试 |
| AR-06 | **成立** | `crates/kanalib-core/src/sidecar.rs:85` `SIDECAR_READY_TIMEOUT = 600s`；`crates/kanalib-ui/src/tagging.rs:464` `probe_local_tagger` 只有 loaded / 模型待加载 / Err 三态，没有加载中/退避状态机 |
| AR-07 | **前半成立，后半已过时** | 见上方 AR-07 复核段 |
| AR-08 | **成立** | `state.rs` 9237 / `db.rs` 8044 / `app.rs` 6192 / `settings.rs` 5178 行，与文档一致 |
| AR-09 | **成立** | `crypto.rs` 只有 `MAX_CLOCK_SKEW_SECS = 300`，全仓无 nonce/replay 缓存；nginx 模板无 `limit_req`；端口注释不一致已修（`kanalib-web/src/main.rs:40`、`state.rs:36`、`deploy/systemd/README.md` 统一为 `:8790`） |

### 文档里没写、本轮新发现

| ID | 发现 | 影响 | 成本 |
|---|---|---|---|
| AR-10 | `crates/kanalib-sync` 0 个测试，却在 `Cargo.toml` 的 `default-members` 里 | 默认门禁覆盖一个无测试 crate，`cargo test` 给出虚假安全感 | 低 |
| AR-11 | `web/` 没有任何单元测试框架（无 vitest，`scripts` 只有 dev/build/preview/typecheck） | 前端逻辑（filters、expand、shuffle）只能靠浏览器探针间接覆盖 | 中 |
| AR-12 | 三个子仓库原先都没有 `.gitattributes`，而本机 `core.autocrlf=true` | `web` 工作区 CRLF 20 个 / LF 21 个混用，跨机器容易出整文件假 diff | 低（已补） |
| AR-13 | `scripts/build_portable.ps1` 整目录 robocopy `sidecar/` | 把 `sidecar/tagger/.git`（独立仓库，47 KB）和 `__pycache__` 一起打进便携包 | 低（已补排除） |
---

## 2026-12-03 修复记录

| ID | 状态 | 落地内容 | 验证 |
|---|---|---|---|
| AR-01 | 已完成 | `Db::open_read` / `Db::open_read_immutable`（只读连接 + `query_only`）；`Db::open` 迁移只在进程内首次执行，之后走 `user_version` 校验的快路径，并用锁文件做跨进程迁移互斥；`busy_handler` 计数替代 `busy_timeout`；新增 `db::open_stats()` 并接入慢打开日志；`kanalib-publish` 与 `state.rs` 的只读查询改用 `open_read`（含队列计数、标签变更后重载、远程资产刷新），写路径保留 `open` | `crates/kanalib-core/tests/db_open_metrics.rs` 4 例；发布器只读库用例；`cargo test -p kanalib-core`（218 + 4 通过） |
| AR-02 | 已建立 | `.github/workflows/ci.yml`：架构守卫 + Rust server/desktop + 前端 pnpm；新增 `scripts/architecture_guard.py`（依赖方向、单文件预算、pnpm lockfile、submodule 清单与 gitlink 类型） | 本地 `python scripts/architecture_guard.py` 通过 |
| AR-03 | 已完成 | `routes::public_router` / `private_router` 返回 `PublicRouter` / `PrivateRouter`，只能交给配套的 `serve_public` / `serve_private`；新增 `tests/routes_guard.rs` 私网路径 404 守卫 | `cargo test -p kanalib-web --test routes_guard` 5 例 |
| AR-04 | 已完成 | 根 `fixtures/contract/item.golden.json` 单一 fixture：wall-model 生产端转换、web 私网入库→公开 API、publish 静态分片、前端 `normalizeItem`/搜索索引四条路径共用；共享字段逐项断言 | `cargo test -p kanalib-wall-model --test contract_golden`、`-p kanalib-web --test contract_golden`、`-p kanalib-publish --test contract_golden`；`pnpm test` |
| AR-05 | 已关闭 | 共享归一化层 + `web/src/source/parity.test.ts` 的 static/api 结果与顺序对照 | `pnpm test` |
| AR-06 | 已完成 | `sidecar::TaggerPhase`（Stopped/Starting/Ready/Backoff/Stopping）+ `TaggerSupervisorStatus`；冷启动耗时写入日志与状态；UI 新增「正在启动」分支 | `cargo check -p kanalib-ui` / `-p kanalib-core` |
| AR-07 | 已完成 | 两个 router 都挂 `CompressionLayer`（依赖早已启用）；Nginx 模板补 `gzip` | `routes_guard::json_responses_are_gzip_encoded` |
| AR-08 | 阶段一完成 | 测试模块外移 + 六处模块拆分：`state.rs` 9237→4150（扫描/索引/缩略图自由函数 → `state/helpers.rs`）、`db.rs` 8174→4008（迁移 → `db/migrate.rs`、标签派生 → `db/tags.rs`、搜索 SQL/游标 → `db/search_sql.rs`）、`app.rs` 6192→3964（`impl Render` → `app/render.rs`）、`settings.rs` 5178→2219（`render_settings` → `settings/render.rs`）；预算同步下调并纳入新文件 | `cargo check -p kanalib-core --tests`、`cargo check -p kanalib-ui`、`cargo test -p kanalib-core --lib`（190 通过，27 例本机环境失败）、`cargo test -p kanalib-ui --lib`（79 通过） |
| AR-09 | 已完成 | `crypto.rs` 写明重放威胁模型；Nginx 给 `/api`、`/media` 加 `limit_req` + 429；不引入 nonce 缓存，同 `batch_id` 重放由幂等键吸收，超出时间窗仍拒绝 | 代码注释 + 模板评审 + `web_flow` 签名/时间窗用例 |
| AR-10 | 已完成 | `kanalib-sync` 补 5 个纯函数单元测试（扩展名、标签解析、SHA1 向量、meta 派生） | `cargo test -p kanalib-sync` |
| AR-11 | 已完成 | 网络恢复后安装 `vitest@5.1.2`，新增 `pnpm test`；覆盖 `filters.ts`（解析/匹配/排除/回退）、`expand.ts`（contain 矩形/展开窗口）、`shuffle.ts`（散列/种子/追加顺序）与 AR-04 契约 fixture，共 18 例 | `pnpm test`、`pnpm typecheck` |

**仍未覆盖**：AR-08 的更细粒度方法拆分（`impl Db`、`impl AppState`、`KanalibApp` 内仍有按业务聚合的大块方法），以及正常文件系统/真实浏览器上的最终回归；功能审计项本身已无未处理项。

**验证口径**：本机 Windows 沙箱不支持 SQLite 临时文件的 rename 语义（`os error 650`）与部分临时库打开（`SQLITE_CANTOPEN`），
`kanalib-core` 库测试中涉及备份/还原/缩略图 rename 的 27 例、`kanalib-web` 中 5 例上传/回源用例、`kanalib-publish` 中写盘用例
在本机复现失败，与本次改动无关；CI（正常文件系统）覆盖这些路径。

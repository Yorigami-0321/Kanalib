# Kanalib 架构复审（2026-12-06）

- **评审日期**：2026-12-06
- **评审对象**：`D:\Code\Kanalib` 主干静态结构（桌面 / 墙面 / 入库三个数据面）
- **评审边界**：只读代码、配置与文档；未连接生产机，未做浏览器、EasyTier、systemd 实机验证
- **关联文档**：[architecture-review.md](architecture-review.md)、[system-model.summary.md](system-model.summary.md)、[photo-wall-contract.md](../backlog/photo-wall-contract.md)、[web-dynamic-backend.md](../backlog/web-dynamic-backend.md)
- **性质**：增量复审。AR-01..AR-13 的既有结论仍然有效，本文只记录本轮新发现与修复状态
- **行号口径**：证据行号以 2026-12-06 修复前基线为准；修复后部分文件有局部位移

## 结论

1. 三个数据面的主干边界仍然成立：各自持有 SQLite，跨端只共享 `kanalib-wall-model` 契约与私网 HTTP。
2. 公开 listener 只读、私网 listener 才挂写路由，已由 `PublicRouter` / `PrivateRouter` 新类型和 `routes_guard` 测试锁住。
3. 本轮问题集中在**契约版本语义**、**网页库生命周期**、**本地发布 DTO 复制**、**推送时间戳**与**入库阻塞式图像处理**，不改主干架构。
4. 没有发现需要拆微服务、引入 Redis/Postgres 或重写数据面的证据。

## 发现总表

| ID | 发现 | 质量属性 | 影响 | 成本 | 置信度 | 状态 |
|---|---|---|---|---|---|---|
| AR-14 | `/api/index` 把数据库 schema 当成契约 schema 返回（2 而非 1） | 契约一致性、可测试性 | 高 | 低 | high | 已修复 |
| AR-15 | 网页库每次请求都执行建表/补列/写 `user_version`，且不拒绝更高版本库 | 可靠性、可运维性、回滚安全 | 高 | 中 | high | 已修复 |
| AR-16 | 本地发布 DTO 在 `kanalib-sync` 与 `kanalib-web` 各写一份，golden 测试只覆盖入库批量路径 | 可测试性、契约一致性 | 中 | 低 | high | 已修复 |
| AR-17 | 一次推送 flush 复用同一个时间戳，缩略图上传慢时批次签名可能超出 ±300s 时间窗 | 可靠性 | 中 | 低 | high | 已修复 |
| AR-18 | 入库解码/缩放/AVIF 编码在 Tokio worker 上同步执行，启动缩略图回填还挡在监听器之前 | 性能、可运维性 | 中 | 中 | high | 已修复 |
| AR-19 | `kanalib-ingest` 是子模块但依赖 workspace 继承，不能脱离父仓库单独构建 | 可维护性 | 低 | 低 | high | 记录，暂不修 |
| AR-20 | 文档漂移：`/api/health` 声称返回 `version` 但实际没有；发布器帮助文本仍说“打开会执行 core 迁移” | 可维护性 | 低 | 低 | high | 已修复 |

## AR-14 契约 schema 与数据库 schema 混用

**证据**

- 动态索引返回的是数据库版本：`crates/kanalib-web/src/routes/read.rs:280` 使用 `db::SCHEMA_VERSION`，该常量为 `2`（`crates/kanalib-web/src/db.rs:21`）。
- 契约明确规定动态也返回 `1`：`docs/backlog/web-dynamic-backend.md:312`、`:318`；`docs/backlog/photo-wall-contract.md:27`、`:40`。
- 静态发布器使用独立常量 `SCHEMA_VERSION = 1`：`crates/kanalib-publish/src/manifest.rs:11`。
- 测试把错误值固化：`crates/kanalib-web/tests/web_flow.rs:188` 断言 `schema == 2`；前端 parity 测试手写 `apiIndex.schema = 1`（`web/src/source/parity.test.ts:21`），没有真实 API 覆盖。

**后果**

前端按契约把 `schema` 当条目/目录契约版本；服务端返回 2 会让静态/动态切换和后续版本判定失去可比性。

**修复**

- 在 `kanalib-wall-model` 增加唯一的契约版本常量，`kanalib-web` 与 `kanalib-publish` 共用。
- 网页数据库版本更名为 `DB_SCHEMA_VERSION`，只用于 `PRAGMA user_version`。
- `contract_golden` 增加真实 `/api/index` 断言。

## AR-15 网页库生命周期与回滚守卫

**证据**

- `db::open` 在每次调用时执行 `SCHEMA_SQL`、`ensure_origin_column`，并无条件写 `user_version`：`crates/kanalib-web/src/db.rs:250-265`。
- 写路由在每个请求里调用 `db::open`：`routes/desktop.rs:345`、`:540`、`:619`、`:854`；`routes/ingest.rs:81`、`:141`。
- 启动只在库文件不存在时迁移：`crates/kanalib-web/src/main.rs:83-85`，已有旧库不会被升级。
- `deploy/README.md:133` 声称更高 `user_version` 时旧二进制会拒绝启动，网页端此前没有这个检查。
- 对照实现：core 有进程内/跨进程迁移锁（`crates/kanalib-core/src/db.rs:93`、`:97`、`:532`），ingest 有显式版本拒绝（`crates/kanalib-ingest/src/db.rs:302`）。

**修复**

- 新增网页库迁移模块：加锁、检查 `user_version`、只迁移一次、拒绝更高版本。
- 启动时无条件迁移；请求路径改用轻量 `open_write`（只配置 busy_timeout/WAL/foreign_keys/函数）。
- 新增测试覆盖“更高版本拒绝”和“`open_write` 不建表”。

## AR-16 本地发布 DTO 复制

**证据**

- `kanalib-sync` 自己定义 `ItemMeta` / `Tag`：`crates/kanalib-sync/src/main.rs:70-96`。
- 网页修复前也定义了一份 `LocalItemWire`：`crates/kanalib-web/src/routes/desktop.rs:138-172`（现已移除）。
- 跨端 golden fixture 只走 `/internal/ingest/batch`：`crates/kanalib-web/tests/contract_golden.rs:90`，没有覆盖 `/api/desktop/items`。

**修复**

- 把本地发布 DTO 移入 `kanalib-wall-model`，`kanalib-sync` 序列化、`kanalib-web` 反序列化共用同一结构。
- `contract_golden` 增加 sync 形状的 `/api/desktop/items` 写入与读取断言。

## AR-17 推送签名时间戳复用

**证据**

- `flush` 只接收一个 `now_ts`：`crates/kanalib-ingest/src/push.rs:394-400`。
- 该时间戳同时用于批次选择、缩略图上传和 `signed_request`：`push.rs:405`、`:417`。
- 网页允许 ±300 秒偏差：`crates/kanalib-web/src/crypto.rs:26`。
- 缩略图逐张上传（最多 4 并发）后才发批次；慢链路可能让批次签名过期，4xx 会按 `Reject` 处理并进入 1 小时冷却（`push.rs:604`、`:664-686`）。

**修复**

- `now_ts` 仍用于挑选待推送批次与计算重试排期；每个签名请求在发送前单独取当前时间。
- 增加可注入时钟的 `flush_with_clock`，测试断言缩略图与批次请求的时间戳不同。

## AR-18 入库图像处理阻塞 Tokio

**证据**

- `process_item` / `download_item` 在 async 函数中直接做 `std::fs` 读写与完整解码：`crates/kanalib-ingest/src/download.rs:449-475`。
- 缩略图 Lanczos 缩放、JPEG/AVIF 编码也在同一路径同步执行：`download.rs:517-560`。
- 启动时先跑完整 `backfill_thumbnails`，再启动 media/admin 监听器：`crates/kanalib-ingest/src/main.rs:139`、`:177`、`:183`。

**后果**

大图解码/编码会占住 Tokio worker，下载并发、管理 API 与推送轮询都可能被拖慢；启动回填期间外部健康检查不可用。

**修复**

- 解码与缩略图生成放进 `spawn_blocking`，数据库写入仍回到 async 路径。
- 缩略图回填移到 media/admin 监听器启动之后、同步循环开始之前，用阻塞线程池执行；
  健康检查不必等整库回填完成。

## AR-19 子模块独立构建边界

`crates/kanalib-ingest/Cargo.toml:4` 使用 `edition.workspace = true`，`:36` 使用 `kanalib-wall-model = { workspace = true }`，且没有自己的 `[workspace]`。`web/` 的 `vitest.config.ts:4` 也显式允许读取父目录 fixture。

这是**有意的父仓库内构建**，不是缺陷；代价是子模块不能单独 `cargo build`。如果未来要独立发布子模块，需要复制 workspace 配置或抽出独立 workspace，本轮不动。

## AR-20 文档漂移

- `docs/backlog/web-dynamic-backend.md:328` 写 `/api/health` 返回 `{ ok, db, media_root, version }`，实际响应只有前三项；`AppState.version` 已存在但未使用（`crates/kanalib-web/src/state.rs:9`、`:19`）。本轮把 `version` 补进响应。
- `crates/kanalib-publish/src/main.rs:20` 的帮助文本仍说“打开时会执行 core 迁移”，实际发布器使用只读连接并拒绝低版本库（`crates/kanalib-publish/src/publish.rs:238-244`）。本轮只修正帮助文本。

## 修复验证（2026-12-06）

| 检查 | 结果 |
|---|---|
| `cargo check -p kanalib-web -p kanalib-ingest -p kanalib-sync -p kanalib-publish -p kanalib-wall-model --tests` | 0 errors |
| `cargo test -p kanalib-web --test contract_golden` | 3 passed（含 `/api/index` schema 与本地发布） |
| `cargo test -p kanalib-web --test schema_guard` | 3 passed（迁移、版本拒绝、`open_write` 不建表） |
| `cargo test -p kanalib-web --test routes_guard` | 5 passed |
| `cargo test -p kanalib-web --test web_flow health_and_index` | 1 passed |
| `cargo test -p kanalib-ingest --test push_flow` | 17 passed（含逐请求时间戳） |
| `cargo test -p kanalib-wall-model --test contract_golden` / `-p kanalib-publish --test contract_golden` / `-p kanalib-sync` | 1 / 1 / 5 passed |
| `python scripts/architecture_guard.py` | `architecture guard: OK` |
| `pnpm test`（`web/`） | 5 files / 19 tests passed |

`cargo test -p kanalib-web --test web_flow` 全量执行时 31 passed、5 failed、4 ignored；5 例均为本机
Windows 沙箱的 `os error 650`（上传/缩略图/原图回源写盘），与本次改动无关。

## 已验证的健康项

- `scripts/architecture_guard.py` 通过。
- `cargo test -p kanalib-web --test routes_guard --test contract_golden` 通过。
- `cargo test -p kanalib-wall-model --test contract_golden`、`-p kanalib-publish --test contract_golden`、`-p kanalib-sync` 通过。
- `web/` 下 `pnpm test` 通过（5 个文件、19 例）。
- 公/私路由隔离、HMAC 批次、设备 bearer token、原图签名 URL 均已在代码与测试中确认。

## 未验证 / 不确定

- 生产环境的 systemd、Nginx、EasyTier 实际开关与端口暴露未核对。
- 大库（10 万条）下的回填耗时、WAL 峰值、AVIF 编码吞吐未实测。
- 早期工具输出里出现过疑似 `21eb322855` 的测试失败签名，已单独隔离重跑 `contract_golden::ingest_push_and_public_api_share_the_golden_item`，1 例通过，未复现；不作为发现记录。
- 本机 Windows 沙箱对 SQLite 临时文件 rename 的限制（`os error 650` / `SQLITE_CANTOPEN`）仍可能影响少数上传/备份用例，属于既有环境问题。

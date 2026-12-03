# Kanalib 当前架构 — 证据索引

- **取证日期**：2026-12-01
- **范围**：`D:\Code\Kanalib` 当前工作区（git `2a3c584` 之后、未提交改动前的静态结构）
- **场景技能**：`system-modeler`
- **格式技能**：`c4model`（`system-model.dsl`）、`graphviz`（`module-map.dot`、`boundaries.dot`）
- **置信度口径**：high = 代码/配置直接确认；medium = 多个部分信号一致；low = 命名/目录推断；unknown = 待验证
- **不含**：风险评级、技术债清单、修复建议（分别交给 `risk-quality-reviewer` / `evolution-planner`）

## 1. 人（Actors）

| ID | 元素 | 说明 | 置信度 | sourceRefs |
|---|---|---|---|---|
| `operator` | 库主人 / 私网设备 | 运行桌面端、CLI 与 box 服务；经 EasyTier 访问私网写入面 | high | `deploy/README.md:1-10`, `deploy/systemd/kanalib-web.service.example:14-24` |
| `visitor` | 公网访客 | 匿名只读浏览图片墙 | high | `deploy/nginx/kanalib.conf.example:1-50`, `web/README.md` |

## 2. 容器与数据存储（L2）

| ID | 元素 | 类型 | 关键事实 | 置信度 | sourceRefs |
|---|---|---|---|---|---|
| `desktop` | 桌面端 kanalib | container | GPUI 桌面应用；单实例；组合 `kanalib-ui` + `kanalib-core` | high | `src/main.rs:1-45`, `crates/kanalib-ui/src/app.rs:121-146`, `Cargo.toml:109-135` |
| `stdioTagger` | 桌面打标 sidecar | container | Rust 以 `runtime/python` 启动 `sidecar/tagger/server.py`；stdio JSONL；崩溃退避重启 | high | `crates/kanalib-core/src/sidecar.rs:105-160`, `crates/kanalib-core/src/sidecar.rs:870-905`, `docs/PLAN.md:206-229` |
| `publish` | kanalib-publish | container | 导出静态墙数据目录；只读语义；`--index-only` 可只重建搜索索引 | high | `crates/kanalib-publish/src/main.rs:1-40`, `crates/kanalib-publish/src/publish.rs:19-22` |
| `sync` | kanalib-sync | container | 两阶段：先元数据（hidden）再传原图；`/api/desktop/*` + 设备令牌 | high | `crates/kanalib-sync/src/main.rs:1-40` |
| `web` | kanalib-web | container | 双 listener：公开 `127.0.0.1:8787`、私网 `:8788`；只读自己的 SQLite | high | `crates/kanalib-web/src/main.rs:17-42`, `crates/kanalib-web/src/routes/mod.rs:52-95` |
| `ingest` | kanalib-ingest | container | 来源抓取→下载→打标→规则→审核→HMAC 推送；原图端点与管理面 | high | `crates/kanalib-ingest/src/main.rs:1-30`, `crates/kanalib-ingest/src/config.rs:16-24`, `deploy/ingest.toml.example:5-10` |
| `taggerHttp` | 本机 Tagger HTTP | container | `POST /tag`、`GET /health`；可选 token；并发上限；空闲退出 | high | `sidecar/tagger/http_server.py:1-40`, `deploy/ingest.toml.example:60-70` |
| `wall` | 图片墙前端 | container | React 19 + Vite；构建期 `VITE_WALL_SOURCE=static|api` | high | `web/package.json`, `web/src/source/config.ts:1-38`, `web/src/source/index.ts:1-20` |
| `desktopDb` | 桌面图库库 | database | SQLite（WAL）、单写线程；资产/标签/任务/来源/去重 | high | `crates/kanalib-core/src/db.rs`, `docs/PLAN.md:105-110` |
| `desktopThumb` | 桌面缩略图目录 | database(fs) | 512 档主缩略图 + 同名 `-t256.jpg` 网格小档 | high | `crates/kanalib-core/src/state.rs:6206-6227`, `crates/kanalib-core/src/model.rs:185` |
| `runtimeBundle` | 内置推理运行时 | container | `runtime/python` + `models/pixai-tagger-v1.0`（safetensors） | high | `runtime/`, `models/pixai-tagger-v1.0/`, `docs/PLAN.md:208-214` |
| `webDb` | 网页库 | database | 图片墙条目、设备令牌、上传状态、原图签名 | high | `crates/kanalib-web/src/db.rs`, `crates/kanalib-web/src/routes/desktop.rs` |
| `webMedia` | 网页缩略图树 | database(fs) | `t256/t512/t1024/t2048` 四档 | high | `crates/kanalib-web/src/media.rs:22`, `crates/kanalib-web/src/main.rs:18-20` |
| `ingestDb` | 入库库 | database | 条目、下载/打标状态、规则、推送批次、审核 | high | `crates/kanalib-ingest/src/db.rs`, `crates/kanalib-ingest/src/push.rs:190-200` |
| `ingestMedia` | 入库媒体目录 | database(fs) | 下载原件与打标缩略图 | high | `crates/kanalib-ingest/src/config.rs:29-31`, `deploy/ingest.toml.example:8-9` |
| `exportDir` | 静态导出目录 | database(fs) | `index.json`、分片、四档缩略图、`search-index.json` | high | `crates/kanalib-publish/src/manifest.rs`, `docs/backlog/photo-wall-contract.md` |

## 3. 外部系统

| ID | 元素 | 关键事实 | 置信度 | sourceRefs |
|---|---|---|---|---|
| `localFs` | 本地图库根目录 | 可写；扫描/监听只遍历本地 roots | high | `crates/kanalib-core/src/sources/mod.rs:1-12`, `crates/kanalib-core/src/state.rs:558-680` |
| `credMgr` | Windows 凭据管理器 | service 名 `Kanalib`；API key 只存这里 | high | `crates/kanalib-core/src/sources/mod.rs:38-42` |
| `immich` | Immich | 只读 REST；虚拟路径 `immich://<asset_id>` | high | `crates/kanalib-core/src/sources/immich.rs`, `sources/mod.rs:40-46` |
| `webdav` | WebDAV / OpenList | 只读 PROPFIND/GET；`webdav://<source_id>/<path>` | high | `crates/kanalib-core/src/sources/webdav.rs`, `sources/mod.rs:44-46` |
| `pixiv` | Pixiv | 收藏/公开排行；access token 或 refresh token 轮换写回 | high | `crates/kanalib-ingest/src/source/pixiv.rs`, `deploy/ingest.toml.example:13-31` |
| `ffmpeg` | ffmpeg / ffprobe | 外部二进制优先，程序内副本兜底；缺失时缩略图退回 image crate | high | `crates/kanalib-core/src/ffmpeg.rs:66-120`, `crates/kanalib-core/src/ffmpeg.rs:195-237` |
| `nginx` | Nginx + TLS | 443；托管 dist；只反代 `/api` `/media`；私网路径 404 | high | `deploy/nginx/kanalib.conf.example:1-50`, `deploy/README.md:1-20` |
| `cdn` | CDN / 静态托管 | `VITE_WALL_DATA` 可指向完整 URL；仓库内无部署配置 | low | `web/src/source/config.ts:1-12` |

## 4. 关键关系（Edges）

| ID | from → to | 类型 | 协议 | 置信度 | sourceRefs |
|---|---|---|---|---|---|
| `edge.visitor-nginx` | visitor → nginx | calls | HTTPS | high | `deploy/nginx/kanalib.conf.example:1-5` |
| `edge.nginx-web` | nginx → web | calls | HTTP 8787 | high | `deploy/nginx/kanalib.conf.example:34-46` |
| `edge.wall-web` | wall → web | calls | HTTPS/JSON | high | `web/src/source/ApiSource.ts`, `crates/kanalib-web/src/routes/read.rs` |
| `edge.wall-export` | wall → exportDir | reads | HTTP/static | high | `web/src/source/StaticSource.ts`, `web/src/source/config.ts` |
| `edge.desktop-local` | desktop → localFs | reads/writes | file | high | `crates/kanalib-core/src/state.rs:558-680` |
| `edge.desktop-immich` | desktop → immich | calls | HTTP REST | high | `crates/kanalib-core/src/sources/immich.rs` |
| `edge.desktop-webdav` | desktop → webdav | calls | HTTP PROPFIND | high | `crates/kanalib-core/src/sources/webdav.rs` |
| `edge.desktop-sidecar` | desktop → stdioTagger | calls | stdio JSONL | high | `crates/kanalib-core/src/sidecar.rs:870-905` |
| `edge.desktop-ffmpeg` | desktop → ffmpeg | calls | process | high | `crates/kanalib-core/src/ffmpeg.rs` |
| `edge.desktop-ingest-admin` | desktop → ingest | calls | HTTP 8792 + `x-admin-token` | high | `crates/kanalib-core/src/ingest_admin.rs:1-10`, `crates/kanalib-ingest/src/admin.rs:97-125` |
| `edge.publish-db` | publish → desktopDb | reads | SQLite | high | `crates/kanalib-publish/src/publish.rs:19-22` |
| `edge.publish-export` | publish → exportDir | writes | file | high | `crates/kanalib-publish/src/manifest.rs` |
| `edge.sync-web` | sync → web | writes | HTTP 8788 | high | `crates/kanalib-sync/src/main.rs:1-20`, `crates/kanalib-web/src/routes/mod.rs:80-93` |
| `edge.ingest-pixiv` | ingest → pixiv | calls | HTTPS/OAuth | high | `crates/kanalib-ingest/src/source/pixiv.rs` |
| `edge.ingest-tagger` | ingest → taggerHttp | calls | HTTP 8793 | high | `crates/kanalib-ingest/src/config.rs:143`, `deploy/ingest.toml.example:60-70` |
| `edge.ingest-web` | ingest → web | publishes | HTTP 8788 + HMAC | high | `crates/kanalib-ingest/src/push.rs:1-10,720-760`, `crates/kanalib-web/src/routes/ingest.rs` |
| `edge.web-box` | web → ingest | reads (302) | HTTP 8790 | medium | `crates/kanalib-web/src/routes/original.rs`, `deploy/README.md:107`（端口示例存在 8789/8790 不一致，见 §5） |
| `edge.web-thumbs` | web → webMedia | reads/writes | file | high | `crates/kanalib-web/src/media.rs`, `thumbs.rs` |

## 5. 未确认项与验证任务

| # | 未知项 | 现状证据 | 置信度 | 建议验证 |
|---|---|---|---|---|
| U1 | 桌面端是否直接访问 kanalib-web 私网（而非仅 `kanalib-sync`） | 代码中只见 `kanalib-sync` 使用 `/api/desktop/*`；`deploy/README.md:8` 笼统写“桌面 → 同私网” | unknown | grep 桌面侧 HTTP 客户端 / 实机抓包 |
| U2 | Immich / WebDAV 是否已真实联调 | 适配器代码完整；项目记忆中曾记录“mock、未联真实” | medium | 实机配置一个只读来源并跑同步报告 |
| U3 | tagger TCP 代理是否仍在生产使用 | `deploy/systemd/kanalib-tagger-proxy.service.example` 仍存在；`deploy/ingest.toml.example:63-64` 注明 2026-11-29 直连优先 | medium | 查 box 上 unit 是否启用 |
| U4 | CDN 是否实际启用 | 前端支持绝对 URL 数据根；仓库无 CDN 配置 | low | 查部署 DNS/构建变量 |
| U5 | 原图回源端口 | `kanalib-web --box-origin` 帮助示例 `:8789`；部署文档与 ingest 配置为 `:8790` | medium | 以实际启动参数为准，修正帮助文本 |
| U6 | 桌面端 ingest 管理 token 的存放位置 | 代码注释：便携数据目录或系统凭据库 | medium | 查 `ingest_admin` 初始化路径 |
| U7 | 桌面端与 `kanalib-web` 的“图片墙”功能是否仍启用 | 桌面 UI 有墙相关视图；路线图记录部分展示面冻结 | low | 查 `kanalib-ui` 入口与功能开关 |

## 6. 取证方法与边界

- 以 `Cargo.toml` / 各 crate `Cargo.toml` 的依赖关系为进程内依赖底稿，再用 `use` / 路由注册 / 配置字段交叉确认。
- `deploy/*.example` 只证明**支持的部署形态**，不证明生产实际状态；生产状态需 systemd / nginx / EasyTier 实机核对。
- 未把目录结构当运行架构：例如 `crates/kanalib-ingest` 是独立服务，不是桌面端模块；`sidecar/tagger` 是子进程/远程服务，不是 Python 库。
- 未把 UI 表单证据当后端行为：`web/` 的 `StaticSource`/`ApiSource` 只证明前端可消费两种数据形态，持久化与推送路径由后端路由证据确认。

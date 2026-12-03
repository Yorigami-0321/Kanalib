# Kanalib 当前架构 — 摘要

> 当前状态模型，不是目标架构，也不是评审报告。证据与置信度见 [system-model.evidence.md](system-model.evidence.md)。

## 这是什么系统

Kanalib 是一个**本地优先的图片库**，由三个数据面组成，彼此不共享数据库，只通过契约和私网 HTTP 连接：

1. **桌面面**：`kanalib`（Rust + GPUI）扫描本地目录、接入只读 Immich/WebDAV、打标、去重、标签与查看。数据落在桌面自己的 SQLite 与缩略图目录。
2. **图片墙面**：两种形态共用同一个 React SPA——静态形态由 `kanalib-publish` 导出数据目录，动态形态由 `kanalib-web` 提供只读 API。`kanalib-web` 只读自己的 SQLite。
3. **入库面**：`kanalib-ingest` 在 box 上抓取 Pixiv/公开来源，下载、打标、过规则与人工审核，再通过 HMAC 批次推送到 `kanalib-web` 私网 listener。打标跑在本机 GPU 的 HTTP 服务上。

三端共用 `kanalib-wall-model`（W0 条目契约），这是唯一的跨端类型共享点。

## 阅读顺序

| 视图 | 文件 | 回答的问题 |
|---|---|---|
| L1 上下文 | [system-model.dsl](system-model.dsl) `L1-SystemContext` | 谁在使用、系统边界外有什么 |
| L2 容器 | [system-model.dsl](system-model.dsl) `L2-Containers` | 有哪些可部署单元与数据存储 |
| L3 模块 | [module-map.dot](module-map.dot) | crate/module 之间谁依赖谁、跨进程协议在哪 |
| 信任/网络边界 | [system-context.dot](system-context.dot) | 公网、云主机、EasyTier 私网、本机 GPU 之间放行什么 |

## 结构上的关键事实

- **桌面端是唯一的“读远端来源”组件**。`kanalib-core::sources` 把 Local / Immich / WebDAV 统一成只读来源；远端资产用 `immich://`、`webdav://` 虚拟路径落库，本地扫描仍只遍历本地 roots（`crates/kanalib-core/src/sources/mod.rs:1-12`）。
- **推理被隔离在 Python 进程**。桌面用 stdio JSONL 拉起 `sidecar/tagger/server.py`；box 用 HTTP `/tag` 调用本机 GPU 的 `http_server.py`。模型只加载一次，Rust 侧只负责队列、重试与状态（`crates/kanalib-core/src/sidecar.rs`、`sidecar/tagger/http_server.py`）。
- **图片墙允许“无后端”**。SPA 在构建期选择 `StaticSource` 或 `ApiSource`；静态模式只依赖导出目录，动态模式走 `/api`（`web/src/source/index.ts`、`web/src/source/config.ts`）。
- **写入面全部在私网**。`kanalib-web` 双 listener：公开 8787 只有读路由，私网 8788 才有 ingest/desktop/原图；Nginx 对 `/internal`、`/api/desktop`、`/original` 直接 404（`crates/kanalib-web/src/routes/mod.rs`、`deploy/nginx/kanalib.conf.example`）。
- **跨服务契约是显式的**：入库 → 网页用 HMAC 批次；CLI → 网页用设备令牌；桌面 → box 管理面用 `x-admin-token`；原图由网页 302 回源到 box。
- **ffmpeg 是可选外部依赖**：系统级优先、程序内副本兜底，缺失时缩略图退回 `image` crate（`crates/kanalib-core/src/ffmpeg.rs:66-120`）。

## 证据强度

- L1/L2 的节点与主边均为 **high**：来自 Cargo 依赖、路由注册、配置字段、systemd/nginx 模板与 CLI 入口。
- **medium**：tagger 代理是否仍启用；`web → ingest` 原图回源的生产启动参数仍需实机核对（文档端口已统一为 8790）。
- **low**：CDN 是否实际存在（仅前端支持绝对 URL）。
- 未确认项集中在 [system-model.evidence.md §5](system-model.evidence.md)，共 7 条，均给了验证方法。

## 结构性缺口（不是缺陷清单）

- 桌面端与 `kanalib-web` 之间是否存在除 `kanalib-sync` 之外的直连，代码里没有闭环证据（U1）。
- Immich/WebDAV 适配器的真实联调状态无法从静态代码判断（U2）。
- 部署模板描述的是“支持的形态”，生产实际开关（代理、CDN、tagger 路线）需要实机核对（U3、U4）。

## 下一步

- 想看入库流水线的时序与失败路径 → `flow-visualizer`。
- 想评估某次改动的牵连面 → `dependency-impact-analyzer`。
- 想把“模板支持的部署形态”变成“生产实际拓扑” → `deployment-topology-analyzer`。

## 维护

模型随容器、端口、协议或数据存储变化更新；新增跨端契约时同时改 `system-model.dsl` 与 `module-map.dot`。渲染方法见 [README.md](README.md)。

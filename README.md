# Kanalib

本地优先的图片/媒体管理器：桌面端扫描本地目录、只读接入 Immich / WebDAV，
用 PixAI Tagger 自动打标与分类；云端图片墙只读浏览；入库服务在 box 上抓取、
打标、过滤后推送到网页后端。Windows 优先，Rust + GPUI。

> 本页只是仓库入口。唯一文档入口是 [docs/README.md](docs/README.md)，
> 现行状态以代码、`docs/backlog/registry.md` 与
> `docs/backlog/pending/overview.md` 为准。

## 仓库组成

| 仓库 | 位置 | 作用 |
|---|---|---|
| Kanalib（本仓） | — | 桌面应用（`kanalib-core` / `kanalib-ui`）、发布器 `kanalib-publish`、网页后端 `kanalib-web`、同步 CLI `kanalib-sync`、共享契约 `kanalib-wall-model`、部署模板与全部文档 |
| [Kanalib-Web](https://github.com/Yorigami-0321/Kanalib-Web) | `web/`（submodule） | 图片墙前端（Vite + React + TypeScript），静态导出与动态 API 两种数据源 |
| [Kanalib-Ingest](https://github.com/Yorigami-0321/Kanalib-Ingest) | `crates/kanalib-ingest/`（submodule） | box 入库过滤服务（Rust）：来源抓取、下载、打标、规则/审核、HMAC 推送 |
| [Kanalib-Tagger](https://github.com/Yorigami-0321/Kanalib-Tagger) | `sidecar/tagger/`（submodule） | PixAI Tagger 推理 sidecar（Python + PyTorch）：桌面走 stdio JSONL，box 走 HTTP `/tag` |

三端不共享数据库，只通过契约与私网 HTTP 连接；唯一的跨端类型共享点是
`kanalib-wall-model`。架构模型见 [docs/architecture/](docs/architecture/)。

## 快速开始

```bash
git clone --recurse-submodules https://github.com/Yorigami-0321/Kanalib.git
cd Kanalib

# 服务端 crate（跨平台）
cargo test -p kanalib-core -p kanalib-wall-model -p kanalib-publish \
  -p kanalib-web -p kanalib-ingest -p kanalib-sync

# 桌面应用（Windows 优先）
cargo build -p kanalib

# 图片墙前端
cd web && pnpm install && pnpm dev
```

开发规范、验证门禁与提交纪律见
[docs/DEVELOPMENT-SPEC.md](docs/DEVELOPMENT-SPEC.md) 与
[docs/TESTING-PROCESS.md](docs/TESTING-PROCESS.md)；部署见
[deploy/README.md](deploy/README.md)。

## 许可

MIT（见各 crate 的 `Cargo.toml` / `package.json` 声明）。

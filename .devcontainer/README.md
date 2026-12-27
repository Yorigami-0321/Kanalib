# Kanalib Codespaces 开发环境

在 GitHub 仓库页点 **Code → Codespaces → Create codespace** 即可，
环境会自动装好工具链并跑 `post-create.sh`。

## 装了什么

| 工具 | 版本 | 依据 |
| --- | --- | --- |
| Rust | stable（rustfmt + clippy） | `.github/workflows/ci.yml` 的 `dtolnay/rust-toolchain@stable`；`Cargo.toml` 为 edition 2024、rust-version 1.98 |
| Node.js | 22 | CI 的 `actions/setup-node` node-version 22 |
| pnpm | 11.22.0 | `web/package.json` 的 `packageManager`，corepack 激活 |
| Python | 3.11 | CI 的 `actions/setup-python` python-version 3.11 |
| GitHub CLI | 最新 | devcontainer feature |
| Codex CLI | 最新 | `npm install -g @openai/codex` |
| magpie | 最新终端版 | 官方 install.sh 带 `--tui`（避开桌面版与 sudo 系统包） |

`post-create.sh` 还会：初始化子模块（web / sidecar/tagger /
crates/kanalib-ingest）、`pnpm install --frozen-lockfile`（web）、
`cargo fetch --locked` 预取 Rust 依赖。

转发端口：5273（web dev）、4273（web preview），与
`web/vite.config.ts` 一致。

## 密钥怎么给

不要把任何 key 写进仓库。用 **Codespaces Secrets** 注入环境变量
（GitHub Settings → Codespaces → Secrets，可按仓库授权）：

- `OPENAI_API_KEY`：Codex 用（或在终端里跑 `codex login` 设备码登录）
- magpie 各服务商的 API key：按 magpie 文档在
  `~/.config/magpie/providers.json` 配置（文件只存在 codespace 里，
  codespace 删除即消失，注意备份）
- `KANALIB_TAGGER_TOKEN` 等项目运行所需 token

## 注意事项

- magpie 已关遥测（`DO_NOT_TRACK=1`）并禁用本机账号发现
  （`MAGPIE_NO_ACCOUNTS=1`、`MAGPIE_NO_KEYCHAIN=1`），只走 API key。
- 桌面 GPUI 只在 Windows CI 编译；Linux Codespace 定位 server crate
  （kanalib-core / publish / sync / web / ingest / wall-model）+ web + 脚本，
  桌面 UI 请在 Windows 本地开发。
- `.cargo/config.toml` 把 crates.io 换成了 rsproxy.cn 镜像，
  海外 Codespace 拉取依赖可能较慢，必要时临时改回官方源。
- 本配置未在真实 Codespace 实测；首次创建时请看 post-create 日志确认无报错。

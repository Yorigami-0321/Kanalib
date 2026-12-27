#!/usr/bin/env bash
# Kanalib Codespaces 初始化：子模块、pnpm、依赖预取、Codex + magpie。
# 工具链版本对齐 .github/workflows/ci.yml（Rust stable / Node 22 / Python 3.11），
# pnpm 版本取 web/package.json 的 packageManager（pnpm@11.22.0）。
set -euo pipefail

export DO_NOT_TRACK=1
export MAGPIE_NO_ACCOUNTS=1
export MAGPIE_NO_KEYCHAIN=1

echo "==> 初始化子模块（web / sidecar/tagger / crates/kanalib-ingest）"
git submodule update --init --recursive

echo "==> 激活 pnpm（corepack，版本由 web/package.json 的 packageManager 决定）"
corepack enable
corepack prepare pnpm@11.22.0 --activate

echo "==> 安装 web 依赖"
if [ -f web/pnpm-lock.yaml ]; then
  (cd web && pnpm install --frozen-lockfile)
else
  echo "web/pnpm-lock.yaml 不存在，跳过 pnpm install"
fi

echo "==> 预取 Rust 依赖（cargo fetch --locked）"
cargo fetch --locked

echo "==> 安装 Codex CLI"
npm install -g @openai/codex

echo "==> 安装 magpie（终端版，--tui 避开桌面版与 sudo 系统包）"
curl -fsSL https://usemagpie.ai/install.sh | DO_NOT_TRACK=1 sh -s -- --tui

echo "==> 完成。版本一览："
rustc --version || true
cargo --version || true
node --version || true
pnpm --version || true
python3 --version || true
codex --version || true
magpie --version || true

cat <<'EOF'

提示：
- 桌面 GPUI 只在 Windows CI 编译，Linux Codespace 定位 server crate + web + 脚本。
- 密钥不要写进仓库：用 Codespaces Secrets 注入 OPENAI_API_KEY、
  magpie 各服务商 key、KANALIB_TAGGER_TOKEN 等环境变量。
- .cargo/config.toml 指向 rsproxy.cn 镜像，海外 Codespace 拉取可能较慢。
EOF

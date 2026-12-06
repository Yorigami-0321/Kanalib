#!/usr/bin/env python3
"""架构守卫：依赖方向、单文件行数预算、pnpm lockfile、submodule 清单。

本地运行：python scripts/architecture_guard.py
CI 在仓库根执行同一入口。失败时返回非 0，并打印具体条目。
"""

from __future__ import annotations

import sys
import subprocess
import tomllib
from pathlib import Path

if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")

ROOT = Path(__file__).resolve().parent.parent

# 依赖方向：core 是底座，不允许反向依赖上层 crate。
FORBIDDEN_DEPS = {
    "crates/kanalib-core/Cargo.toml": [
        "kanalib-ui",
        "kanalib-web",
        "kanalib-publish",
        "kanalib-ingest",
        "kanalib-sync",
    ],
    "crates/kanalib-wall-model/Cargo.toml": [
        "kanalib-core",
        "kanalib-ui",
        "kanalib-web",
        "kanalib-publish",
        "kanalib-ingest",
        "kanalib-sync",
    ],
}

# 单文件行数预算：已知的大文件按当前行数冻结，只许变小；其余文件统一上限。
DEFAULT_LINE_BUDGET = 2000
LINE_BUDGET = {
    "crates/kanalib-core/src/state.rs": 4150,
    # 2026-12-06：路径校验补规范化/符号链接与 Windows 大小写比较。
    "crates/kanalib-core/src/state/helpers.rs": 2470,
    "crates/kanalib-core/src/state/tests.rs": 2745,
    # 2026-12-06：预迁移备份改用 SQLite Backup API，加进程内/跨进程迁移互斥，
    # 以及只读挂载用的 immutable 打开。
    "crates/kanalib-core/src/db.rs": 4120,
    "crates/kanalib-core/src/db/migrate.rs": 675,
    "crates/kanalib-core/src/db/tags.rs": 425,
    "crates/kanalib-core/src/db/search_sql.rs": 520,
    "crates/kanalib-core/src/db/tests.rs": 2660,
    "crates/kanalib-ui/src/app.rs": 3964,
    "crates/kanalib-ui/src/app/render.rs": 2195,
    "crates/kanalib-ui/src/settings.rs": 2219,
    "crates/kanalib-ui/src/settings/render.rs": 2815,
    "crates/kanalib-ui/src/dedup.rs": 4040,
    "crates/kanalib-ui/src/sidebar.rs": 2947,
    "crates/kanalib-core/src/model.rs": 2552,
    "crates/kanalib-web/tests/web_flow.rs": 2530,
    "crates/kanalib-core/src/dedup.rs": 2398,
    # 2026-12-06：入库批次的字段长度校验、同 revision 不复活删除项、批次保留期。
    "crates/kanalib-web/src/db.rs": 2275,
    "crates/kanalib-ui/src/tagging.rs": 2067,
}

REQUIRED_SUBMODULES = ["web", "sidecar/tagger", "crates/kanalib-ingest"]

failures: list[str] = []


def fail(message: str) -> None:
    failures.append(message)


def check_dependencies() -> None:
    for manifest, forbidden in FORBIDDEN_DEPS.items():
        path = ROOT / manifest
        if not path.is_file():
            fail(f"缺失清单：{manifest}")
            continue
        try:
            data = tomllib.loads(path.read_text(encoding="utf-8", errors="replace"))
        except tomllib.TOMLDecodeError as error:
            fail(f"无法解析清单：{manifest}（{error}）")
            continue
        dependencies: set[str] = set()
        for key in ("dependencies", "dev-dependencies", "build-dependencies"):
            dependencies.update(data.get(key, {}))
        for target in data.get("target", {}).values():
            for key in ("dependencies", "dev-dependencies", "build-dependencies"):
                dependencies.update(target.get(key, {}))
        for name in forbidden:
            if name in dependencies:
                fail(f"依赖方向违规：{manifest} 依赖了 {name}")


def check_line_budget() -> None:
    seen: set[str] = set()
    for path in sorted((ROOT / "crates").rglob("*.rs")):
        if "target" in path.parts or "node_modules" in path.parts:
            continue
        rel = path.relative_to(ROOT).as_posix()
        seen.add(rel)
        lines = len(path.read_text(encoding="utf-8", errors="replace").splitlines())
        budget = LINE_BUDGET.get(rel, DEFAULT_LINE_BUDGET)
        if lines > budget:
            fail(f"文件超预算：{rel} {lines} 行 > {budget}（拆模块或下调预算前需评审）")
    for rel, budget in LINE_BUDGET.items():
        if rel not in seen:
            fail(f"预算表过期：{rel} 已不存在，请从 LINE_BUDGET 移除")


def check_pnpm() -> None:
    web = ROOT / "web"
    for name in ("package-lock.json", "yarn.lock"):
        if (web / name).exists():
            fail(f"pnpm 统一被破坏：web/{name} 不应存在")
    if not (web / "pnpm-lock.yaml").is_file():
        fail("缺少 web/pnpm-lock.yaml")
    package = web / "package.json"
    if package.is_file() and "packageManager" not in package.read_text(
        encoding="utf-8", errors="replace"
    ):
        fail("web/package.json 缺少 packageManager 字段")


def check_submodules() -> None:
    gitmodules = ROOT / ".gitmodules"
    if not gitmodules.is_file():
        fail("缺少 .gitmodules")
        return
    text = gitmodules.read_text(encoding="utf-8", errors="replace")
    for path in REQUIRED_SUBMODULES:
        if f"path = {path}" not in text:
            fail(f".gitmodules 缺少 submodule：{path}")
            continue
        try:
            result = subprocess.run(
                ["git", "ls-files", "--stage", "--", path],
                cwd=ROOT,
                check=True,
                capture_output=True,
                text=True,
            )
        except (OSError, subprocess.CalledProcessError) as error:
            fail(f"无法检查 submodule gitlink：{path}（{error}）")
            continue
        entries = [line for line in result.stdout.splitlines() if line.strip()]
        if len(entries) != 1 or not entries[0].startswith("160000 "):
            fail(f"根仓库没有把 {path} 当作 submodule 跟踪（应为单个 160000 gitlink）")
            continue
        try:
            contains = subprocess.run(
                ["git", "-C", str(ROOT / path), "branch", "-r", "--contains", "HEAD"],
                check=True,
                capture_output=True,
                text=True,
            )
        except (OSError, subprocess.CalledProcessError) as error:
            fail(f"无法检查 submodule 远端可达性：{path}（{error}）")
            continue
        if "origin/" not in contains.stdout:
            fail(f"{path} 的 HEAD 未推送到远端；根仓库 pin 在 clone/CI 中不可达")


def main() -> int:
    check_dependencies()
    check_line_budget()
    check_pnpm()
    check_submodules()
    if failures:
        print("architecture guard: FAILED")
        for item in failures:
            print(f"  - {item}")
        return 1
    print("architecture guard: OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())

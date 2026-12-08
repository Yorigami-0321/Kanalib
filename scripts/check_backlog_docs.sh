#!/usr/bin/env bash
# Backlog 一致性校验：ID 完整性 + 状态互斥
# 用法：在仓库任意目录执行 `bash scripts/check_backlog_docs.sh`
set -u

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DOCS_DIR="$SCRIPT_DIR/../docs/backlog"
cd "$DOCS_DIR" || exit 1

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# 输出 "ID|规范化状态"；状态列只取首个括号前的主状态，避免说明文字破坏统计。
reg() {
  grep -E '^\| F-[0-9]{3} ' registry.md | awk -F'|' '{
    id=$2; st=$5;
    gsub(/^[ \t]+|[ \t]+$/, "", id);
    gsub(/^[ \t]+|[ \t]+$/, "", st);
    sub(/[（(].*$/, "", st);
    gsub(/[ \t]+$/, "", st);
    print id "|" st;
  }'
}

echo "== registry 条目数 / 去重数 =="
reg | cut -d'|' -f1 | sort > "$tmp/r1"
reg | cut -d'|' -f1 | sort -u > "$tmp/r2"
echo "rows=$(wc -l < "$tmp/r1") unique=$(wc -l < "$tmp/r2")"
echo

echo "== 状态分布（括号说明已剥离） =="
reg | cut -d'|' -f2 | sort | uniq -c | sort -rn
echo

echo "== registry 标 已实现，但 implemented.md 无归档行 =="
reg | awk -F'|' '$2=="已实现"{print $1}' | sort > "$tmp/impl_reg"
grep -E '^\| F-[0-9]{3} ' implemented.md | awk -F'|' '{
  id=$2; gsub(/^[ \t]+|[ \t]+$/, "", id); print id;
}' | sort -u > "$tmp/impl_doc"
comm -23 "$tmp/impl_reg" "$tmp/impl_doc"
echo

echo "== implemented.md 有行，但 registry 状态不是 已实现 =="
while read -r id; do
  st="$(reg | awk -F'|' -v id="$id" '$1==id{print $2; exit}')"
  [ -z "$st" ] && st="NOT-IN-REGISTRY"
  [ "$st" = "已实现" ] || echo "$id -> $st"
done < "$tmp/impl_doc"
echo

echo "== pending/overview 里的 ID 与 registry 状态 =="
awk -F'|' '/^## 候选与远期项/{exit} /^\| F-[0-9]{3} /{
  id=$2; gsub(/^[ \t]+|[ \t]+$/, "", id); print id;
}' pending/overview.md | sort -u > "$tmp/pend"
while read -r id; do
  st="$(reg | awk -F'|' -v id="$id" '$1==id{print $2; exit}')"
  echo "$id ${st:-NOT-IN-REGISTRY}"
done < "$tmp/pend"
echo

echo "== overview 未列出、但 registry 处于 待确认/实现中/待实现 的 ID =="
reg | awk -F'|' '$2=="待确认" || $2=="实现中" || $2=="待实现"{print $1}' | sort > "$tmp/undone"
comm -13 "$tmp/pend" "$tmp/undone"
echo

echo "== overview 仍列出、但 registry 已 已实现 的 ID =="
comm -12 "$tmp/pend" "$tmp/impl_reg"
echo

echo "== pending 详情文件是否覆盖 overview 的 ID =="
detail_files=(
  pending/browse.md
  pending/library-sources-formats.md
  pending/ops.md
  pending/search-organization.md
  pending/ingest-i2-handoff.md
  pending/tagger-easytier-handoff.md
  pending/web-design-qa-followup.md
  pending/web-design-qa-2026-12-06.md
  pending/web-design-qa-handoff-2026-12-07.md
  pending/web-real-device-2026-12-08.md
  cloud-photo-wall.md
  web-dynamic-backend.md
  easytier-connectivity.md
  private-networking-options.md
  pixiv-integration.md
  execution-workstreams.md
  ingest-service.md
)
for id in $(cat "$tmp/pend"); do
  if ! grep -q "$id" "${detail_files[@]}"; then
    echo "$id 没有出现在任何 pending 详情文件"
  fi
done
echo "== 校验结束 =="

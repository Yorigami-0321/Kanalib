#!/usr/bin/env bash
# box 侧链路保活：每分钟产生一次真实业务流量并检查云/本机/PC tagger。
# 云端私网连续不可达时重启 EasyTier；云端正常时只记录 PC 侧状态，
# 避免因 PC 防火墙或 tagger 暂停而反复重启整条隧道。
set -uo pipefail

PEER="${KANALIB_KEEPALIVE_PEER:-10.126.126.2}"
PEER_HEALTH="${KANALIB_KEEPALIVE_PEER_HEALTH:-http://10.126.126.2:8788/api/health}"
PEER_TIMEOUT="${KANALIB_KEEPALIVE_TIMEOUT:-3}"
LOCAL_HEALTH="${KANALIB_KEEPALIVE_LOCAL:-http://10.126.126.3:8792/admin/api/health}"
LOCAL_TOKEN_FILE="${KANALIB_KEEPALIVE_LOCAL_TOKEN:-/etc/kanalib/admin-token}"
PC_HEALTH="${KANALIB_KEEPALIVE_PC:-http://10.126.126.1:8793/health}"
PC_TOKEN_FILE="${KANALIB_KEEPALIVE_PC_TOKEN:-/etc/kanalib/tagger-token}"
STATE_DOWN="${KANALIB_KEEPALIVE_STATE:-/run/kanalib-keepalive.failures}"
STATE_DEGRADED="${KANALIB_KEEPALIVE_DEGRADED_STATE:-/run/kanalib-keepalive.degraded}"
THRESHOLD="${KANALIB_KEEPALIVE_THRESHOLD:-3}"
DEGRADED_THRESHOLD="${KANALIB_KEEPALIVE_DEGRADED_THRESHOLD:-5}"

read_token() {
    if [[ -r "$1" ]]; then
        tr -d '\r\n' <"$1"
    fi
}

read_count() {
    local count=0
    if [[ -f "$1" ]]; then
        count="$(cat "$1" 2>/dev/null || echo 0)"
    fi
    case "$count" in
        ''|*[!0-9]*) count=0 ;;
    esac
    printf '%s' "$count"
}

peer_http_ok=1
peer_icmp_ok=1
local_ok=1
pc_ok=1

# HTTP 健康检查代表真实业务路径；ICMP 单独记录。二者分开判断，
# 才能在「ping 通但 TCP 转发已断」时触发恢复，而不是误报健康。
curl -fsS --noproxy '*' --max-time $((PEER_TIMEOUT + 2)) "$PEER_HEALTH" 2>/dev/null \
    | grep -q '"ok":true' && peer_http_ok=0
ping -c 1 -W "$PEER_TIMEOUT" "$PEER" >/dev/null 2>&1 && peer_icmp_ok=0

local_token="$(read_token "$LOCAL_TOKEN_FILE")"
curl -fsS --noproxy '*' --max-time 5 \
    -H "x-admin-token: $local_token" "$LOCAL_HEALTH" 2>/dev/null \
    | grep -q '"ok":true' && local_ok=0

pc_token="$(read_token "$PC_TOKEN_FILE")"
if [[ -n "$pc_token" ]]; then
    curl -fsS --noproxy '*' --max-time 3 \
        -H "x-tagger-token: $pc_token" "$PC_HEALTH" 2>/dev/null \
        | grep -q '"ok":true' && pc_ok=0
fi

local_state=$([[ $local_ok == 0 ]] && echo up || echo down)
pc_state=$([[ $pc_ok == 0 ]] && echo up || echo down)

if (( peer_http_ok == 0 )); then
    # 云端 HTTP 可达：链路正常，之前累计的失败清零。
    rm -f "$STATE_DOWN" "$STATE_DEGRADED"
    echo "keepalive ok peer=http local=$local_state pc=$pc_state" >&2
    exit 0
fi

if (( peer_icmp_ok == 0 )); then
    # ICMP 通但云端 HTTP 不通：TCP 转发或云端服务异常，连续多次后重启隧道。
    count="$(read_count "$STATE_DEGRADED")"
    count=$((count + 1))
    printf '%s\n' "$count" > "$STATE_DEGRADED"
    echo "keepalive degraded peer=icmp-only local=$local_state pc=$pc_state failure=${count}/${DEGRADED_THRESHOLD}" >&2
    if (( count >= DEGRADED_THRESHOLD )); then
        echo "restarting kanalib-easytier after ${count} degraded probes" >&2
        systemctl restart kanalib-easytier || exit 1
        rm -f "$STATE_DEGRADED"
    fi
    exit 0
fi

echo "keepalive down peer=unreachable local=$local_state pc=$pc_state" >&2

if (( local_ok == 0 )); then
    # 本机 ingest 正常但云端不可达，按连续失败计数。
    count="$(read_count "$STATE_DOWN")"
    count=$((count + 1))
    printf '%s\n' "$count" > "$STATE_DOWN"
    echo "peer failure ${count}/${THRESHOLD}" >&2
    if (( count >= THRESHOLD )); then
        echo "restarting kanalib-easytier after ${count} peer failures" >&2
        systemctl restart kanalib-easytier || exit 1
        rm -f "$STATE_DOWN"
    fi
else
    # 本地 ingest 也不健康时无法区分是链路还是本机服务故障；
    # 不自作主张重启 EasyTier，交给 systemd 恢复本地服务。
    echo "local ingest unhealthy; leaving restart to systemd" >&2
fi

exit 0

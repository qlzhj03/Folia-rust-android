#!/usr/bin/env bash
# Connect adb to Waydroid, build an x86_64 debug APK and install it into Waydroid only.
# Usage: ./tools/dev-waydroid.sh [--launch] [--logcat] [-PextraGradleArgs...]
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

launch=0
follow_log=0
gradle_args=(-Pfolia.abi=x86_64)

while (($#)); do
    case "$1" in
        --launch|-l) launch=1 ;;
        --logcat) follow_log=1 ;;
        *) gradle_args+=("$1") ;;
    esac
    shift
done

if [[ "$(uname -m)" != "x86_64" ]]; then
    echo "error: this script expects an x86_64 Linux host (Waydroid native ABI)." >&2
    exit 1
fi
if ! command -v waydroid >/dev/null 2>&1; then
    echo "error: waydroid is not installed or not in PATH." >&2
    exit 1
fi

status="$(waydroid status 2>/dev/null || true)"
if ! grep -q "Session:[[:space:]]*RUNNING" <<<"$status" || ! grep -q "Container:[[:space:]]*RUNNING" <<<"$status"; then
    echo "error: Waydroid session/container is not running." >&2
    echo "Start Waydroid first (open the app or run: waydroid session start &)." >&2
    exit 1
fi

# Locate adb from PATH, ANDROID_HOME, or sdk.dir in local.properties.
adb_bin="$(command -v adb || true)"
if [[ -z "$adb_bin" ]]; then
    sdk_dir="${ANDROID_HOME:-}"
    if [[ -z "$sdk_dir" && -f local.properties ]]; then
        sdk_dir="$(sed -n 's/^sdk\.dir=//p' local.properties | tail -n 1 | tr -d '\r')"
    fi
    if [[ -n "$sdk_dir" && -x "$sdk_dir/platform-tools/adb" ]]; then
        adb_bin="$sdk_dir/platform-tools/adb"
    else
        echo "error: adb not found. Install android-tools or set ANDROID_HOME." >&2
        exit 1
    fi
fi

echo "==> Connecting adb to Waydroid"
serial=""
if waydroid adb -h >/dev/null 2>&1; then
    connect_out="$(timeout 20 waydroid adb connect 2>&1 || true)"
    [[ -n "$connect_out" ]] && echo "$connect_out"
    serial="$(sed -nE 's/.*(connected to ([^ ]+)).*/\2/p' <<<"$connect_out" | tail -n 1)"
fi

if [[ -z "$serial" ]]; then
    candidates=()
    status_ip="$(awk '/IP address:/ {print $3}' <<<"$status" | tail -n 1)"
    if [[ -n "$status_ip" && "$status_ip" != "UNKNOWN" ]]; then
        candidates+=("$status_ip")
    fi
    if command -v ip >/dev/null 2>&1; then
        while read -r ip_addr; do
            [[ -n "$ip_addr" ]] && candidates+=("$ip_addr")
        done < <(ip -4 neigh show dev waydroid0 2>/dev/null | awk '$NF != "FAILED" && $NF != "INCOMPLETE" {print $1}')
    fi
    candidates+=("192.168.240.112")

    for ip_addr in "${candidates[@]}"; do
        out="$("$adb_bin" connect "$ip_addr:5555" 2>&1 || true)"
        echo "$out"
        found="$(sed -nE 's/.*connected to ([^ ]+).*/\1/p' <<<"$out" | tail -n 1)"
        if [[ -n "$found" ]] && "$adb_bin" -s "$found" get-state >/dev/null 2>&1; then
            serial="$found"
            break
        fi
    done
fi

if [[ -z "$serial" ]]; then
    cat >&2 <<'EOF'
error: could not connect adb to Waydroid (container IP is missing or adbd TCP is disabled).
Waydroid currently reports no container IP; restart the session to restore its bridge network:
  waydroid session stop
  waydroid session start &   # or relaunch Waydroid from your desktop
Then run this script again. If your Waydroid build requires manual adbd TCP setup:
  sudo waydroid shell setprop service.adb.tcp.port 5555
  sudo waydroid shell setprop ctl.restart adbd
EOF
    exit 1
fi

device_abi="$("$adb_bin" -s "$serial" shell getprop ro.product.cpu.abi 2>/dev/null | tr -d '\r')"
if [[ "$device_abi" != "x86_64" ]]; then
    echo "error: connected device $serial reports ABI '$device_abi', expected x86_64 (native, not ARM translation)." >&2
    exit 1
fi

echo "==> Building x86_64 debug APK"
./gradlew assembleDebug "${gradle_args[@]}"

apk_path="app/build/outputs/apk/debug/app-debug.apk"
echo "==> Installing to Waydroid ($serial)"
"$adb_bin" -s "$serial" install -r "$apk_path"

if ((launch || follow_log)); then
    "$adb_bin" -s "$serial" shell am force-stop com.qlzhj03.folia
    echo "==> Starting com.qlzhj03.folia/.MainActivity"
    "$adb_bin" -s "$serial" shell am start -n com.qlzhj03.folia/.MainActivity
fi
if ((follow_log)); then
    echo "==> logcat (Ctrl-C to stop)"
    exec "$adb_bin" -s "$serial" logcat -v time
fi

#!/usr/bin/env bash
# Read-only capture of a connected Android device into a scrubbed fixture profile.
#
#   capture-device.sh <adb-serial-or-transport> <profile-name> [--leanback true|false|unknown] [--notes TEXT]
#
# Writes v2/crates/core/tests/fixtures/devices/<profile-name>/. Every device command below is a
# read: getprop, pm list, settings list, dumpsys, cmd package query/resolve, wm size/density
# (no argument), top, cmd role get-role-holders. Nothing here may change device state; keep it so.
#
# Extra strings to scrub (e.g. a person's name) can be passed as a newline-separated list in
# CAPTURE_EXTRA_REDACT; each is replaced case-insensitively with "REDACTED".
set -euo pipefail

# The app's own platform-tools; releases before 2.5 kept them under ShieldOptimizer.
if [[ -z "${ADB:-}" ]]; then
  ADB="$HOME/Library/Application Support/ATVOptimizer/platform-tools/adb"
  [[ -x "$ADB" ]] || ADB="$HOME/Library/Application Support/ShieldOptimizer/platform-tools/adb"
fi

usage() {
  echo "usage: $0 <adb-serial-or-transport> <profile-name> [--leanback true|false|unknown] [--notes TEXT]" >&2
  echo "          [--anonymize-third-party [--keep-package PKG]...]" >&2
  exit 2
}
[[ $# -ge 2 ]] || usage
# `--scrub-only <profile-dir>` scrubs an existing profile in place (one built
# from a recorded session by `e2e_server profile-from-session`) and runs the
# same leak checks, without touching any device.
scrub_only=0
if [[ "$1" == "--scrub-only" ]]; then
  scrub_only=1
  transport=""; name="$(basename "$2")"
  scrub_dir="$(cd "$2" && pwd)"; shift 2
else
  transport="$1"; name="$2"; shift 2
fi
leanback=null; notes=""; anonymize=0; keep_pkgs=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --leanback)
      case "${2:-}" in true) leanback=true ;; false) leanback=false ;; unknown) leanback=null ;; *) usage ;; esac
      shift 2 ;;
    --notes) notes="${2:-}"; shift 2 ;;
    --anonymize-third-party) anonymize=1; shift ;;
    --keep-package) [[ -n "${2:-}" ]] || usage; keep_pkgs+="$2"$'\n'; shift 2 ;;
    *) usage ;;
  esac
done
[[ "$name" =~ ^[A-Za-z0-9._-]+$ ]] || { echo "profile name must be [A-Za-z0-9._-]+" >&2; exit 2; }
[[ $scrub_only -eq 1 || -x "$ADB" ]] || { echo "adb not found at $ADB" >&2; exit 1; }

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out="$here/../crates/core/tests/fixtures/devices/$name"
raw="$(mktemp -d)"
trap 'rm -rf "$raw"' EXIT

if [[ $scrub_only -eq 1 ]]; then
  out="$scrub_dir"
  cp -R "$out/." "$raw/"
  rm -f "$raw/device.json"
  serial="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["serial"])' "$out/device.json")"
  model="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("model",""))' "$out/device.json")"
else
host_devices="$("$ADB" devices -l | tr -d '\r')"
state="$(awk -v t="$transport" '$1 == t { print $2 }' <<<"$host_devices")"
if [[ "$state" != "device" ]]; then
  echo "transport '$transport' is not listed as 'device' by adb devices -l (state: ${state:-absent}); not connecting, skipping" >&2
  exit 3
fi

# A command the device does not support still leaves its error text in the fixture, which is
# exactly what the simulator should replay, so a non-zero exit is not fatal here.
dev() { { "$ADB" -s "$transport" shell "$1" </dev/null 2>&1 || true; } | tr -d '\r'; }
[[ -n "${CAPTURE_TRACE:-}" ]] && set -x

dev 'getprop' >"$raw/getprop.txt"
dev 'pm list packages' >"$raw/pm-list-packages.txt"
for f in d e 3 s u; do dev "pm list packages -$f" >"$raw/pm-list-packages-$f.txt"; done
for ns in global secure system; do dev "settings list $ns" >"$raw/settings-$ns.txt"; done
dev 'dumpsys meminfo' >"$raw/dumpsys-meminfo.txt"
dev 'dumpsys diskstats' >"$raw/dumpsys-diskstats.txt"
dev 'dumpsys activity settings' >"$raw/dumpsys-activity-settings.txt"
dev 'cmd package query-activities -a android.intent.action.MAIN -c android.intent.category.HOME --user 0' >"$raw/home-query-activities.txt"
dev 'cmd package query-activities --components -a android.intent.action.MAIN -c android.intent.category.HOME' >"$raw/home-query-activities-components.txt"
dev 'cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME --user 0' >"$raw/home-resolve-activity.txt"
dev 'cmd role get-role-holders android.app.role.HOME' >"$raw/role-home.txt"
dev 'wm size' >"$raw/wm-size.txt"
dev 'wm density' >"$raw/wm-density.txt"
dev 'top -b -n 1' >"$raw/top.txt"

serial="$(sed -n 's/^\[ro\.serialno\]: \[\(.*\)\]$/\1/p' "$raw/getprop.txt")"
model="$(sed -n 's/^\[ro\.product\.model\]: \[\(.*\)\]$/\1/p' "$raw/getprop.txt")"
[[ -n "$serial" ]] || { echo "could not read ro.serialno" >&2; exit 1; }

mdns="$("$ADB" mdns services 2>&1 | tr -d '\r' || true)"
awk -v s="$serial" 'index($1, s) > 0' <<<"$mdns" >"$raw/mdns-services.txt"
mdns_addrs="$(awk '{ print $NF }' "$raw/mdns-services.txt")"
awk -v t="$transport" -v s="$serial" -v addrs="$mdns_addrs" '
  BEGIN { n = split(addrs, a, "\n"); for (i = 1; i <= n; i++) if (a[i] != "") want[a[i]] = 1 }
  NR > 1 && NF > 0 && ($1 == t || index($1, s) > 0 || ($1 in want))
' <<<"$host_devices" >"$raw/adb-devices.txt"

mkdir -p "$raw/dumpsys-package"
home_pkgs="$( { sed -n 's/.*packageName=\([A-Za-z0-9._]*\).*/\1/p' "$raw/home-query-activities.txt"
                grep -oE '^[A-Za-z0-9._]+/' "$raw/home-query-activities-components.txt" | tr -d '/' || true; } | sort -u)"
for pkg in $home_pkgs; do
  [[ "$pkg" =~ ^[A-Za-z0-9._]+$ ]] || continue
  dev "dumpsys package $pkg" | head -n 120 >"$raw/dumpsys-package/$pkg.txt" || true
done

rm -rf "$out"
mkdir -p "$out"
fi

CAPTURE_ANONYMIZE="$anonymize" CAPTURE_KEEP_PKGS="$keep_pkgs" python3 "$here/lib/scrub.py" "$raw" "$out" "$model"

[[ $scrub_only -eq 1 ]] || python3 - "$out/device.json" "$name" "$serial" "$model" "$(date +%Y-%m-%d)" "$leanback" "$notes" <<'PY'
import json, sys
path, name, serial, model, captured, leanback, notes = sys.argv[1:]
doc = {"name": name, "serial": serial, "model": model, "captured": captured,
       "leanback": {"true": True, "false": False}.get(leanback), "notes": notes}
with open(path, "w") as fh:
    json.dump(doc, fh, indent=2)
    fh.write("\n")
PY

fail=0
rfc1918='(^|[^0-9.])(10\.[0-9]{1,3}|172\.(1[6-9]|2[0-9]|3[01])|192\.168)\.[0-9]{1,3}\.[0-9]{1,3}([^0-9]|$)'
macs='(^|[^0-9A-Za-z:-])([0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}([^0-9A-Za-z:-]|$)'
emails='[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}'
if grep -rEn "$rfc1918" "$out"; then echo "FAIL: private IPv4 left in $out" >&2; fail=1; fi
if grep -rEn "$macs" "$out" | grep -viE '(00:00:00:00:00:00|ff:ff:ff:ff:ff:ff|02:00:00:00:00:[0-9a-f]{2})'; then
  echo "FAIL: MAC address left in $out" >&2; fail=1
fi
if grep -rEoh "$emails" "$out" | grep -vx 'user@example\.com'; then echo "FAIL: email left in $out" >&2; fail=1; fi
if [[ $fail -ne 0 ]]; then
  echo "scrub check failed; output kept at $out for inspection - do not commit it" >&2
  exit 1
fi

if [[ $scrub_only -eq 1 ]]; then echo "scrubbed $out ($model, $serial)"; else echo "captured $model ($serial) via $transport -> $out"; fi

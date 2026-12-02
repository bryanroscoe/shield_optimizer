#!/usr/bin/env bash
# Everything stored for one install, by the support ID a user quotes: the
# short form the app shows (7D0B-0B9E, dash optional) or the full UUID from a
# bug report or Send logs.
#
#   export ATVOPT_ADMIN_TOKEN="$(op read 'op://Bryan Code/ATV Optimizer telemetry ADMIN_TOKEN/credential' --account my.1password.com)"
#   scripts/support-lookup.sh 7D0B-0B9E              # readable report
#   scripts/support-lookup.sh 7D0B-0B9E --limit 200  # more recent events (max 200)
#   scripts/support-lookup.sh 7D0B-0B9E --json       # the raw JSON
#   scripts/support-lookup.sh --upload 12            # the text of one upload, note first
#   scripts/support-lookup.sh --bugs [2026-11-20]    # recent bug reports (JSON), optionally since a date
#   scripts/support-lookup.sh --bugs --limit 200     # more of them (default 50, max 200)
#   scripts/support-lookup.sh --apps DIR [2026-11-20] # save sent app reports to DIR for registry-triage
#
# ATV_TELEMETRY_URL overrides the production URL. The token goes to curl as a
# header on stdin, so it never shows up in a process list, and nothing here
# prints it. Needs curl and Node 22.18+.
set -euo pipefail

url="${ATV_TELEMETRY_URL:-https://atv-optimizer-telemetry.bryanroscoe.workers.dev}"
url="${url%/}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

usage() {
  sed -n '2,16p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//' >&2
  exit 2
}

if [ -z "${ATVOPT_ADMIN_TOKEN:-}" ]; then
  echo "Set ATVOPT_ADMIN_TOKEN first, for example:" >&2
  echo "  export ATVOPT_ADMIN_TOKEN=\"\$(op read 'op://Bryan Code/ATV Optimizer telemetry ADMIN_TOKEN/credential' --account my.1password.com)\"" >&2
  exit 2
fi

get() {
  printf 'Authorization: Bearer %s\n' "$ATVOPT_ADMIN_TOKEN" |
    curl --silent --show-error --fail-with-body --max-time 30 -H @- "$url$1"
}

id=""
json=0
limit=50
upload=""
bugs=0
apps=""
since=""
while [ $# -gt 0 ]; do
  case "$1" in
    --json) json=1 ;;
    --limit) shift; limit="${1:-}" ;;
    --upload) shift; upload="${1:-}" ;;
    --bugs) bugs=1; if [[ "${2:-}" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]; then since="$2"; shift; fi ;;
    --apps) shift; apps="${1:-}"; [ -n "$apps" ] || usage
            if [[ "${2:-}" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}$ ]]; then since="$2"; shift; fi ;;
    -h|--help) usage ;;
    -*) usage ;;
    *) id="$1" ;;
  esac
  shift
done

if [ -n "$upload" ]; then
  [[ "$upload" =~ ^[0-9]{1,12}$ ]] || { echo "--upload takes the upload number from the report." >&2; exit 2; }
  get "/v1/admin/uploads/$upload"
  echo
  exit 0
fi

valid_limit() {
  [[ "$limit" =~ ^[0-9]{1,3}$ ]] && [ "$limit" -ge 1 ] && [ "$limit" -le 200 ] ||
    { echo "--limit takes a number from 1 to 200." >&2; exit 2; }
}

if [ "$bugs" = 1 ]; then
  valid_limit
  get "/v1/admin/uploads?kind=bug&limit=$limit${since:+&since=$since}"
  echo
  exit 0
fi

# App reports (phone: More › Unreviewed system apps › Send), one file per
# report, in the shape tools/registry-triage reads. The newest 200.
if [ -n "$apps" ]; then
  mkdir -p "$apps"
  ids="$(get "/v1/admin/uploads?kind=apps&limit=200${since:+&since=$since}" |
    node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>{for(const u of JSON.parse(s).uploads)console.log(u.id)})')"
  n=0
  for upload_id in $ids; do
    get "/v1/admin/uploads/$upload_id" > "$apps/app-report-$upload_id.json"
    n=$((n + 1))
  done
  echo "Saved $n app reports to $apps. Next, from v2/: cargo run -p registry-triage -- $apps" >&2
  exit 0
fi

shopt -s nocasematch
if ! [[ "$id" =~ ^[0-9a-f]{4}-?[0-9a-f]{4}$ || "$id" =~ ^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$ ]]; then
  echo "Not a support ID: '$id'. Use the 8-character form (7D0B-0B9E) or the full UUID." >&2
  exit 2
fi
shopt -u nocasematch
valid_limit

if [ "$json" = 1 ]; then
  get "/v1/admin/support/$id?limit=$limit"
  echo
else
  get "/v1/admin/support/$id?limit=$limit" | node "$here/support-lookup.ts"
fi

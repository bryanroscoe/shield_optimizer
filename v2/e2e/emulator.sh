#!/usr/bin/env bash
# A disposable Google TV for live tests: the same adbd, package manager and settings provider as a
# real box, on this machine only. Every start wipes it.
#
#   emulator.sh install   download the emulator and the system image (about 1.2 GB, 9 GB on disk)
#   emulator.sh start     boot it and wait until it is ready; prints its adb address
#   emulator.sh stop
#
# TESTADB_SDK is the Android SDK to use; TESTADB_IMAGE another system image.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
sdk="${TESTADB_SDK:-${ANDROID_HOME:-$HOME/.cache/atvopt-testadb/sdk}}"
home="${TESTADB_HOME:-$HOME/.config/atvopt-testadb}"
image="${TESTADB_IMAGE:-system-images;android-34;google-tv;x86}"
state="$home/emulator"
console=5580
address="127.0.0.1:$((console + 1))"
container=atvopt-emulator
adb() { HOME="$state" ANDROID_ADB_SERVER_PORT=5599 "$sdk/platform-tools/adb" "$@"; }

install_sdk() {
  "$sdk/cmdline-tools/latest/bin/sdkmanager" --sdk_root="$sdk" --install emulator platform-tools "$image" </dev/null
  # sdkmanager can exit 0 after a failed download.
  [[ -x "$sdk/emulator/emulator" && -d "$sdk/${image//;//}" ]] || { echo "the SDK download did not finish; run it again" >&2; exit 1; }
}

create_avd() {
  mkdir -p "$state/avd" "$state/.android"
  echo no | ANDROID_AVD_HOME="$state/avd" ANDROID_HOME="$sdk" "$sdk/cmdline-tools/latest/bin/avdmanager" \
    create avd --force -n tv -k "$image" --device tv_1080p >/dev/null
  # The emulator authorizes the key in its home folder, so the test key needs no on-screen prompt.
  install -m 600 "$home/identity.pem" "$state/.android/adbkey"
  adb pubkey "$state/.android/adbkey" >"$state/.android/adbkey.pub"
}

launch() {
  local args=(-avd tv -ports "$console,$((console + 1))" -no-window -no-audio -no-boot-anim -no-snapshot
    -wipe-data -no-metrics -gpu swiftshader_indirect -memory 3072 -cores 4)
  if [[ -r /dev/kvm && -w /dev/kvm ]]; then
    HOME="$state" ANDROID_AVD_HOME="$state/avd" ANDROID_HOME="$sdk" \
      nohup "$sdk/emulator/emulator" "${args[@]}" >"$state/emulator.log" 2>&1 &
    echo $! >"$state/pid"
  else
    docker build -q -t "$container" "$here/emulator" >/dev/null
    docker run -d --rm --name "$container" --network host --device /dev/kvm \
      --user "$(id -u):$(id -g)" --group-add "$(stat -c %g /dev/kvm)" \
      -v "$sdk:$sdk:ro" -v "$state:$state" \
      -e HOME="$state" -e ANDROID_AVD_HOME="$state/avd" -e ANDROID_HOME="$sdk" \
      "$container" "$sdk/emulator/emulator" "${args[@]}" >/dev/null
  fi
}

wait_until_ready() {
  for _ in $(seq 1 120); do
    adb connect "$address" >/dev/null 2>&1 || true
    if [[ "$(adb -s "$address" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]]; then
      adb kill-server
      echo "$address"
      return
    fi
    sleep 2
  done
  echo "the emulator did not boot within 4 minutes" >&2
  docker logs --tail 30 "$container" >&2 2>/dev/null || tail -30 "$state/emulator.log" >&2
  exit 1
}

stop() {
  docker stop "$container" >/dev/null 2>&1 || true
  if [[ -f "$state/pid" ]]; then
    kill "$(cat "$state/pid")" 2>/dev/null || true
    rm -f "$state/pid"
  fi
}

case "${1:-}" in
  install) install_sdk ;;
  start)
    [[ -f "$home/identity.pem" ]] || { echo "no test key yet; use: npm run testadb -- emulator start" >&2; exit 1; }
    stop
    create_avd
    launch
    wait_until_ready
    ;;
  stop) stop ;;
  *) sed -n '2,10p' "$0" >&2; exit 2 ;;
esac

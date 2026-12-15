#!/usr/bin/env bash
set -euo pipefail

work=$(realpath "${1:?provide the external build directory}")
[[ $EUID != 0 ]]
cd "$work"
python check.py package
sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT
mkdir -m700 "$sandbox"/{home,config,cache,data,state,runtime,tmp}
cd "$sandbox"
env -i PATH=/usr/bin LANG=C.UTF-8 HOME="$sandbox/home" TMPDIR="$sandbox/tmp" \
  XDG_CONFIG_HOME="$sandbox/config" XDG_CACHE_HOME="$sandbox/cache" \
  XDG_DATA_HOME="$sandbox/data" XDG_STATE_HOME="$sandbox/state" \
  XDG_RUNTIME_DIR="$sandbox/runtime" GDK_BACKEND=x11 \
  unshare --user --map-current-user --net -- \
  timeout 90s xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
  dbus-run-session -- bash -eu -c '
    "$1/checked/cm-internal" &
    pid=$!
    trap "kill $pid 2>/dev/null || true" EXIT
    for attempt in {1..30}; do
      sleep 1
      kill -0 "$pid"
      magick import -window root "$1/startup.png"
      tesseract "$1/startup.png" startup 2>/dev/null
      if grep -qi "No verified installations found" startup.txt; then
        sleep 3
        kill -0 "$pid"
        echo "Empty setup rendered and process remained alive"
        exit 0
      fi
    done
    echo "Missing empty setup text, inspect startup.png" >&2
    exit 1
  ' smoke "$work"

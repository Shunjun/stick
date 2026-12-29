#!/usr/bin/env bash
# Run inside a private X display and D-Bus session, with no existing Stick profile.
set -euo pipefail
tmp=$(mktemp -d)
export HOME="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" XDG_CACHE_HOME="$tmp/cache"
export GDK_BACKEND=x11
"$1" &
pid=$!
cleanup() {
  kill "$pid" 2>/dev/null || true
  wait "$pid" || true
  rm -rf "$tmp"
}
trap cleanup EXIT

for _ in {1..30}; do
  kill -0 "$pid"
  if xwininfo -root -tree | grep -F '"Stick ' | grep -F '("stick" "Stick")'; then
    exit 0
  fi
  sleep 1
done
echo "Stick failed to show its settings window" >&2
exit 1

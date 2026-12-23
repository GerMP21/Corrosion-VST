#!/usr/bin/env bash
# Load the CLAP plugin in REAPER, render a note, save and reopen the project
# (`add-test-infrastructure`). Linux only, by hand or in a cloud session, never
# in CI. docs/REAPER_TESTING.md says how to get REAPER.
#
# Usage: tests/daw/reaper-smoke.sh [plugin]
#   plugin   the .clap file, or the shared library cargo builds
#            (default: the release library in the target directory)
#   REAPER   the reaper executable (default: `reaper` on PATH)
#   CORROSION_SMOKE_KEEP=1   keep the working directory
#
# Exit codes: 0 every check passed; 1 a step failed, and its name is printed;
# 77 skipped, REAPER or the plugin or a display is missing.
#
# REAPER runs with a temporary HOME, so your own configuration, plugins and
# projects are neither read nor written.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"

skip() { echo "SKIPPED: $1. Nothing was tested."; exit 77; }

reaper="${REAPER:-$(command -v reaper || true)}"
[ -n "$reaper" ] && [ -x "$reaper" ] || skip "REAPER isn't installed (set REAPER to its executable)"
plugin="${1:-${CARGO_TARGET_DIR:-$root/../corrosion-target}/x86_64-unknown-linux-gnu/release/libcorrosion.so}"
[ -f "$plugin" ] || skip "no plugin at $plugin"

work="$(mktemp -d)"
xvfb=
cleanup() {
  [ -z "$xvfb" ] || kill "$xvfb" 2>/dev/null || true
  if [ -n "${CORROSION_SMOKE_KEEP:-}" ]; then echo "Kept $work"; else rm -rf "$work"; fi
}
trap cleanup EXIT
fail() {
  echo "FAILED: $1"
  for log in result.txt reaper.log; do
    [ ! -s "$work/$log" ] || { echo "--- $log"; tail -20 "$work/$log"; }
  done
  exit 1
}

# The plugin's window is never opened, so any X display will do.
if [ -z "${DISPLAY:-}" ]; then
  command -v Xvfb >/dev/null || skip "no DISPLAY and no Xvfb"
  Xvfb -displayfd 3 -screen 0 1280x800x24 3>"$work/display" >/dev/null 2>&1 &
  xvfb=$!
  for _ in $(seq 50); do [ -s "$work/display" ] && break; sleep 0.1; done
  [ -s "$work/display" ] || fail "starting the virtual display"
  export DISPLAY=":$(cat "$work/display")"
fi

export HOME="$work/home" CORROSION_SMOKE_DIR="$work"
unset XDG_CONFIG_HOME CLAP_PATH
mkdir -p "$HOME/.clap" "$HOME/.config/REAPER/Scripts"
cp "$plugin" "$HOME/.clap/Corrosion.clap"
cp "$root/tests/daw/reaper-smoke.lua" "$HOME/.config/REAPER/Scripts/__startup.lua"

code=0
timeout --kill-after=5 "${CORROSION_SMOKE_TIMEOUT:-90}" "$reaper" -nosplash -new >"$work/reaper.log" 2>&1 || code=$?

value() { sed -n "s/^$1=//p" "$work/result.txt" 2>/dev/null | head -1; }
[ -n "$(value reaper)" ] || fail "starting REAPER (exit $code)"
echo "REAPER $(value reaper)"
[ -z "$(value error)" ] || fail "the startup script"
[ -n "$(value fx)" ] && [ "$(value fx)" -ge 0 ] || fail "loading the plugin"
[ "$(value rendered)" = true ] || fail "rendering"
[ "$(value saved)" = true ] || fail "saving the project"
[ "$(value "done")" = yes ] || fail "finishing (exit $code)"

# Finite, not silent, not clipped; then the test's own bounds: RMS over
# -60 dBFS and the peak at most the default Analog Ceiling.
levels="$(python3 "$root/scripts/check_wav.py" "$work/render.wav")" || { echo "$levels"; fail "the WAV check"; }
echo "$levels"
awk -F'[= ]' '{ exit !($2 <= 0.9662 && $4 > 0.001) }' <<<"$levels" || fail "the WAV check (level)"

python3 - "$(value before)" "$(value expected)" "$(value restored)" <<'PY' || fail "restoring the parameter"
import sys
before, expected, restored = map(float, sys.argv[1:])
print(f"parameter: default {before:.4f}, saved {expected:.4f}, restored {restored:.4f}")
sys.exit(abs(before - expected) < 0.05 or abs(restored - expected) > 1e-3)
PY
echo "PASSED: loaded, rendered, saved and restored"

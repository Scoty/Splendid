#!/usr/bin/env bash
# Runs the five desktop smoke scripts side by side, each on its own X display (they use their own
# files and ports). CI's runners have four cores; pnpm test:smoke runs them one after another.
set -u
cd "$(dirname "$0")/.."
mkdir -p .build
cargo build --locked --package splendid --profile "${SPLENDID_SMOKE_PROFILE:-dev}" || exit 1
export SPLENDID_SMOKE_PREBUILT=1
status=0
pids=()
tests=(smoke brands-smoke weather-smoke jellyfin-smoke translations-smoke)
for i in "${!tests[@]}"; do
  xvfb-run -n $((90 + i)) -s '-screen 0 1920x1080x24' node "tests/${tests[$i]}.mjs" \
    >".build/${tests[$i]}.log" 2>&1 &
  pids+=($!)
done
for i in "${!tests[@]}"; do
  if wait "${pids[$i]}"; then
    echo "passed: ${tests[$i]}"
  else
    status=1
    echo "FAILED: ${tests[$i]}"
    cat ".build/${tests[$i]}.log"
  fi
done
exit "$status"

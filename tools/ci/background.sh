#!/usr/bin/env bash
# Runs a slow CI setup command (a package install, an SDK download) while the job's next steps go
# on, so its time overlaps theirs instead of adding to it.
#
#   tools/ci/background.sh start NAME COMMAND [ARG...]   start COMMAND; its output goes to a log
#   tools/ci/background.sh wait NAME                     wait for it, print the log, exit as it did
#
# A process started in one step keeps running into the next ones (the runner stops leftovers only
# when the job ends). Its output goes to a file, never to the step's own output, which the runner
# would otherwise keep open and wait on.
set -euo pipefail
dir="${RUNNER_TEMP:-/tmp}/background"
mkdir -p "$dir"
action=${1-}
name=${2-}
[ -n "$name" ] || { echo "usage: $0 start NAME COMMAND [ARG...] | wait NAME" >&2; exit 2; }
case "$action" in
  start)
    shift 2
    [ $# -gt 0 ] || { echo "usage: $0 start NAME COMMAND [ARG...]" >&2; exit 2; }
    rm -f "$dir/$name.status" "$dir/$name.took"
    # The status file is written whole (via a rename) once the command has finished.
    nohup bash -c 'SECONDS=0; "$@" >"$0.log" 2>&1; status=$?; echo "$SECONDS" >"$0.took"
      echo "$status" >"$0.status.new"; mv "$0.status.new" "$0.status"' \
      "$dir/$name" "$@" </dev/null >/dev/null 2>&1 &
    echo "Started in the background ($name): $*"
    ;;
  wait)
    waited=0
    until [ -f "$dir/$name.status" ]; do
      if [ "$waited" -ge 1200 ]; then
        cat "$dir/$name.log" 2>/dev/null || true
        echo "::error::$name was still running after 20 minutes"
        exit 1
      fi
      sleep 1
      waited=$((waited + 1))
    done
    cat "$dir/$name.log"
    echo "$name took $(cat "$dir/$name.took")s in the background; this step waited ${waited}s for it."
    status=$(cat "$dir/$name.status")
    [ "$status" = 0 ] || echo "::error::$name failed with exit status $status"
    exit "$status"
    ;;
  *)
    echo "usage: $0 start NAME COMMAND [ARG...] | wait NAME" >&2
    exit 2
    ;;
esac

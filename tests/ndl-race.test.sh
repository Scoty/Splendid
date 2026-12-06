#!/bin/sh
# The hardware wallpaper shim must survive NDL callbacks that race a close.
set -eu
ROOT=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
CC=${CC:-cc}
if ! command -v "$CC" >/dev/null 2>&1; then
    echo "ndl-race: no C compiler, skipped"
    exit 0
fi
OUT=$(mktemp -d)
trap 'rm -rf "$OUT"' EXIT
"$CC" -O1 -g -fsanitize=address -Wall -Wextra -Werror \
    -I"$ROOT/tests/fixtures/ndl/libndl-media" \
    "$ROOT/native/smp/splendid_ndlplayer.c" "$ROOT/tests/fixtures/ndl/race.c" \
    -o "$OUT/race" -lpthread
"$OUT/race"
echo "ndl-race: ok"

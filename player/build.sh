#!/bin/sh
# Builds the Splendid Player .ipk from player/work/jellyrust (run fetch.sh first) with upstream's
# own Makefile. Needs what JellyRust needs: the webosbrew native toolchain (macOS or arm64 Linux
# host) and nightly Rust; see work/jellyrust/docs/building.md.
#
#   sh player/build.sh            release build, stable flavour (make ipk)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
work="$here/work/jellyrust"
[ -d "$work" ] || { echo "Run sh player/fetch.sh first" >&2; exit 1; }
make -C "$work" RELEASE=1 FLAVOR=stable ipk

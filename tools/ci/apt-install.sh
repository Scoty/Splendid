#!/usr/bin/env bash
# Installs Ubuntu packages on a GitHub-hosted runner without the slow parts:
#   - the .debs are kept in ~/.cache/apt-debs, which the workflow restores with actions/cache, so
#     a warm run downloads nothing (the mirror's speed is what varies most);
#   - the runner image's own package lists are used first, and `apt-get update` runs only when
#     they are too old for the mirror;
#   - every network step is bounded by `timeout`, and Recommends are never installed.
#
#   tools/ci/apt-install.sh PACKAGE...             install them
#   tools/ci/apt-install.sh --outputs PACKAGE...   print step outputs: the package list, and the
#                                                  key for caching their .debs on this runner image
set -euo pipefail
usage="usage: $0 [--outputs] PACKAGE..."
if [ "${1-}" = --outputs ]; then
  shift
  [ $# -gt 0 ] || { echo "$usage" >&2; exit 2; }
  echo "packages=$*"
  # A new runner image (weekly) has new package lists, so it starts a new cache.
  (IFS=+; echo "cache-key=apt-${ImageOS:-unknown}-$(dpkg --print-architecture)-${ImageVersion:-unknown}-$*")
  exit 0
fi
[ $# -gt 0 ] || { echo "$usage" >&2; exit 2; }
cache="$HOME/.cache/apt-debs"
archives=/var/cache/apt/archives
network=(-o Acquire::Retries=3 -o Acquire::http::Timeout=30 -o Acquire::https::Timeout=30)
# dpkg's fsync after every file is for machines that must survive a power cut, not a runner.
options=(-y --no-install-recommends -o APT::Keep-Downloaded-Packages=true -o Dpkg::Options::=--force-unsafe-io)
# No prompts, and no service restarts after the install (needrestart).
apt=(sudo DEBIAN_FRONTEND=noninteractive NEEDRESTART_SUSPEND=1 apt-get)

phase() { echo "apt-install: $1 (${SECONDS}s)"; }

mkdir -p "$cache"
find "$cache" -maxdepth 1 -name '*.deb' -exec sudo cp -n -t "$archives" {} +
if ! timeout 300 "${apt[@]}" "${network[@]}" "${options[@]}" install --download-only "$@"; then
  phase "the runner image's package lists are out of date; refreshing them"
  timeout 300 "${apt[@]}" "${network[@]}" update
  timeout 300 "${apt[@]}" "${network[@]}" "${options[@]}" install --download-only "$@"
fi
phase "downloaded"
# Hand what was downloaded to the cache, which actions/cache saves when the job ends. (Before the
# install: some images delete the .debs once dpkg has run.)
find "$archives" -maxdepth 1 -name '*.deb' -exec cp -n -t "$cache" {} +
"${apt[@]}" "${options[@]}" install "$@"
phase "installed"

#!/bin/sh
# Splendid Player's source: upstream JellyRust at the pinned commit (upstream.env) plus Splendid's
# patch series (patches/*.patch, in order). Writes the tree to player/work/jellyrust (ignored by
# git). Run it again after changing a patch; it starts from a clean checkout each time.
#
#   sh player/fetch.sh            fetch and apply
#   sh player/fetch.sh --check    also fail when a patch no longer applies cleanly (CI)
set -eu
here=$(cd "$(dirname "$0")" && pwd)
. "$here/upstream.env"
work="$here/work/jellyrust"

if [ ! -d "$work/.git" ]; then
  mkdir -p "$here/work"
  git init -q "$work"
  git -C "$work" remote add origin "$UPSTREAM_URL"
fi
git -C "$work" fetch -q --depth 1 origin "$UPSTREAM_COMMIT"
git -C "$work" am --abort >/dev/null 2>&1 || true
git -C "$work" checkout -q --detach "$UPSTREAM_COMMIT"
git -C "$work" reset -q --hard "$UPSTREAM_COMMIT"
git -C "$work" clean -qfdx
git -C "$work" checkout -q -B splendid
for patch in "$here"/patches/*.patch; do
  [ -e "$patch" ] || continue
  git -C "$work" -c user.name=Splendid -c user.email=splendid@users.noreply.github.com \
    am -q --keep-cr --whitespace=nowarn "$patch"
done
echo "Splendid Player source ready in $work ($(git -C "$work" rev-list --count "$UPSTREAM_COMMIT..HEAD") patches on JellyRust ${UPSTREAM_COMMIT%"${UPSTREAM_COMMIT#????????????}"})"

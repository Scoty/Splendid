#!/bin/sh
# Tests for the pure-shell safety net (tv/boot.sh, tv/splendidctl) against a fake TV root.
# Run with BusyBox ash like the TV does: busybox sh tests/safety-net.test.sh
set -u
HERE=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
PASS=0
FAIL=0
check() {
  if eval "$2"; then PASS=$((PASS + 1)); else FAIL=$((FAIL + 1)); echo "FAIL: $1"; fi
}
APP=media/developer/apps/usr/palm/applications/uk.scoty.splendid

setup() {
  T=$(mktemp -d)
  mkdir -p "$T/var/lib/splendid/bin" "$T/var/lib/webosbrew/init.d" "$T/var/run" "$T/$APP" "$T/proc/self" "$T/bin"
  echo '{"id":"uk.scoty.splendid","version":"0.1.0"}' >"$T/$APP/appinfo.json"
  : >"$T/proc/self/mountinfo"
  cp "$HERE/tv/boot.sh" "$T/var/lib/splendid/bin/boot.sh"
  ln -s /var/lib/splendid/bin/boot.sh "$T/var/lib/webosbrew/init.d/50-splendid"
  # Fake luna-send: logs every call, answers success.
  cat >"$T/bin/luna-send" <<'SH'
#!/bin/sh
echo "$*" >>"$SPLENDID_ROOT/luna.log"
echo '{"returnValue":true}'
SH
  # Fake helper: records how the hook started it.
  cat >"$T/var/lib/splendid/bin/splendid-helper" <<'SH'
#!/bin/sh
echo "$*" >"$SPLENDID_ROOT/helper.args"
SH
  cat >"$T/bin/kill" <<'SH'
#!/bin/sh
echo "kill $*" >>"$SPLENDID_ROOT/kill.log"
SH
  cat >"$T/bin/umount" <<'SH'
#!/bin/sh
echo "umount $*" >>"$SPLENDID_ROOT/umount.log"
SH
  chmod 755 "$T/bin/"* "$T/var/lib/splendid/bin/"*
  export SPLENDID_ROOT="$T" SPLENDID_LUNA="$T/bin/luna-send" SPLENDID_KILL="$T/bin/kill" SPLENDID_UMOUNT="$T/bin/umount"
}
boot() {
  sh "$T/var/lib/splendid/bin/boot.sh"
  i=0
  while [ ! -f "$T/helper.args" ] && [ $i -lt 50 ]; do sleep 0.1; i=$((i + 1)); done
}
teardown() { rm -rf "$T"; }

# 1. Enabled, healthy: supervisor starts with takeover, the counter goes up, stale blocks are released.
setup
touch "$T/var/lib/splendid/enabled"
boot
check "takeover requested" 'grep -qx "supervise --boot" "$T/helper.args"'
check "boot counted" '[ "$(cat "$T/var/lib/splendid/boot-attempts")" = 1 ]'
check "stale block released first" 'head -1 "$T/luna.log" | grep -q releaseBlockSystemApp'
check "run dir is root's alone" 'ls -ld "$T/var/run/splendid" | grep -q "^drwxr-xr-x"'
check "the launcher's inbox is world-writable sticky" 'ls -ld "$T/var/run/splendid/inbox" | grep -q "^drwxrwxrwt"'
check "log written" 'grep -q "supervisor started (takeover=1)" "$T/var/lib/webosbrew/splendid-boot.log"'
teardown

# 2. Two unconfirmed boots: safe mode, no takeover, a toast.
setup
touch "$T/var/lib/splendid/enabled"
echo 2 >"$T/var/lib/splendid/boot-attempts"
boot
check "safe mode entered" 'grep -q "unconfirmed boots" "$T/var/lib/splendid/safe-mode"'
check "no takeover" 'grep -qx "supervise --boot --no-takeover" "$T/helper.args"'
check "toast shown" 'grep -q createToast "$T/luna.log"'
teardown

# 2b. A restart asked for in Splendid: not a failed start, and the supervisor is told.
setup
touch "$T/var/lib/splendid/enabled" "$T/var/lib/splendid/restarted"
echo 1 >"$T/var/lib/splendid/boot-attempts"
boot
check "a restart is no failed start" '[ "$(cat "$T/var/lib/splendid/boot-attempts")" = 1 ]'
check "no safe mode after a restart" '[ ! -f "$T/var/lib/splendid/safe-mode" ]'
check "takeover after a restart" 'grep -qx "supervise --boot" "$T/helper.args"'
check "the mark is taken" '[ ! -f "$T/var/lib/splendid/restarted" ]'
check "the supervisor is told" '[ -f "$T/var/run/splendid/restarted" ]'
check "restart logged" 'grep -q "restart asked for in Splendid" "$T/var/lib/webosbrew/splendid-boot.log"'
rm -f "$T/helper.args" "$T/var/run/splendid/restarted"
# The boot after it counts as usual.
boot
check "the next boot counts again" '[ "$(cat "$T/var/lib/splendid/boot-attempts")" = 2 ]'
check "the next boot is an ordinary one" '[ ! -f "$T/var/run/splendid/restarted" ]'
teardown

# 2c. A restart in safe mode: LG Home stays, the mark goes, the counter is not touched.
setup
touch "$T/var/lib/splendid/enabled" "$T/var/lib/splendid/restarted"
echo '{"reason":"test"}' >"$T/var/lib/splendid/safe-mode"
boot
check "safe mode kept after a restart" 'grep -qx "supervise --boot --no-takeover" "$T/helper.args"'
check "the mark goes in safe mode too" '[ ! -f "$T/var/lib/splendid/restarted" ]'
check "the supervisor is not told in safe mode" '[ ! -f "$T/var/run/splendid/restarted" ]'
teardown

# 3. Safe mode and the USB escape keep LG Home without touching the counter.
setup
touch "$T/var/lib/splendid/enabled"
echo '{"reason":"test"}' >"$T/var/lib/splendid/safe-mode"
boot
check "safe mode honoured" 'grep -qx "supervise --boot --no-takeover" "$T/helper.args"'
check "counter untouched in safe mode" '[ ! -f "$T/var/lib/splendid/boot-attempts" ]'
teardown
setup
touch "$T/var/lib/splendid/enabled"
mkdir -p "$T/tmp/usb/sda/sda1"
touch "$T/tmp/usb/sda/sda1/SPLENDID_SAFE"
boot
check "USB safe file honoured" 'grep -qx "supervise --boot --no-takeover" "$T/helper.args"'
check "USB escape is not persistent" '[ ! -f "$T/var/lib/splendid/safe-mode" ]'
teardown

# 4. Takeover not enabled (remote agent only): supervisor without takeover.
setup
boot
check "agent-only boot" 'grep -qx "supervise --boot --no-takeover" "$T/helper.args"'
teardown

# 5. Package removed while the TV was off: every trace goes, nothing starts.
setup
touch "$T/var/lib/splendid/enabled"
mkdir -p "$T/media/developer/splendid/lkg"
printf 'uk.scoty.splendid.player\ncom.example.not.ours\n' >"$T/var/lib/splendid/packages-installed"
rm -rf "$T/$APP"
SPLENDID_REMOVE_DELAY=0 sh "$T/var/lib/webosbrew/init.d/../../splendid/bin/boot.sh" 2>/dev/null || SPLENDID_REMOVE_DELAY=0 sh "$HERE/tv/boot.sh"
i=0
while ! grep -q dev/remove "$T/luna.log" 2>/dev/null && [ $i -lt 50 ]; do sleep 0.1; i=$((i + 1)); done
check "hook removed" '[ ! -e "$T/var/lib/webosbrew/init.d/50-splendid" ] && [ ! -L "$T/var/lib/webosbrew/init.d/50-splendid" ]'
check "the player Splendid installed is removed" 'grep -q "dev/remove {\"id\":\"uk.scoty.splendid.player\"}" "$T/luna.log"'
check "nothing else is removed" '[ "$(grep -c dev/remove "$T/luna.log")" = 1 ]'
check "state removed" '[ ! -d "$T/var/lib/splendid" ]'
check "snapshot removed" '[ ! -d "$T/media/developer/splendid" ]'
check "nothing started" '[ ! -f "$T/helper.args" ]'
teardown

# 6. A broken helper: the hook still exits 0 and keeps LG Home.
setup
touch "$T/var/lib/splendid/enabled"
rm "$T/var/lib/splendid/bin/splendid-helper"
sh "$T/var/lib/splendid/bin/boot.sh"
check "hook survives a missing helper" '[ $? -eq 0 ] && grep -q "helper missing" "$T/var/lib/webosbrew/splendid-boot.log"'
teardown

# 7. splendidctl emergency works with no helper at all.
setup
rm "$T/var/lib/splendid/bin/splendid-helper"
echo 4242 >"$T/var/run/supervisor.pid.unused"
mkdir -p "$T/var/run/splendid" "$T/proc/31337" "$T/proc/31338"
echo 777 >"$T/var/run/splendid/supervisor.pid"
mkdir -p "$T/proc/777"
printf '/var/lib/splendid/bin/splendid-helper\0supervise\0' >"$T/proc/777/cmdline"
ln -s "/$APP/splendid" "$T/proc/31337/exe"
ln -s "/usr/bin/com.webos.app.home" "$T/proc/31338/exe"
echo "1 0 0:1 /var/lib/splendid/stage /usr/palm/applications/com.webos.app.home rw - ext4 /dev/x rw" >"$T/proc/self/mountinfo"
# The ad blocker's table is what /etc/hosts shows (a hard link stands in for the bind mount).
mkdir -p "$T/etc"
echo "0.0.0.0 ad.example" >"$T/var/lib/splendid/hosts"
ln "$T/var/lib/splendid/hosts" "$T/etc/hosts"
sh "$HERE/tv/splendidctl" emergency >/dev/null
check "safe mode written" 'grep -q emergency "$T/var/lib/splendid/safe-mode"'
check "supervisor stopped" 'grep -qx "kill 777" "$T/kill.log"'
check "only the helper's own pid is signalled" '! grep -q "kill 1$" "$T/kill.log"'
check "only the launcher is killed" 'grep -qx "kill -9 31337" "$T/kill.log" && ! grep -q 31338 "$T/kill.log"'
check "takeover unmounted" 'grep -q "umount .*/usr/palm/applications/com.webos.app.home" "$T/umount.log"'
check "ad blocker unmounted" 'grep -q "umount .*/etc/hosts" "$T/umount.log"'
check "SAM re-read: block then release" 'grep -n blockSystemApp "$T/luna.log" | head -1 | grep -q "^1:.*/blockSystemApp" && grep -q releaseBlockSystemApp "$T/luna.log"'
check "LG Home launched" 'tail -1 "$T/luna.log" | grep -q "launch {\"id\":\"com.webos.app.home\"}"'
teardown

# 7b. emergency leaves a hosts file that isn't Splendid's alone.
setup
rm "$T/var/lib/splendid/bin/splendid-helper"
mkdir -p "$T/etc"
echo "127.0.0.1 localhost" >"$T/etc/hosts"
echo "0.0.0.0 ad.example" >"$T/var/lib/splendid/hosts"
sh "$HERE/tv/splendidctl" emergency >/dev/null
check "another hosts file is not unmounted" '! grep -q "/etc/hosts" "$T/umount.log" 2>/dev/null'
teardown

# 8. splendidctl delegates to the recovery helper when present.
setup
sh "$HERE/tv/splendidctl" status
check "delegates to the helper" 'grep -qx status "$T/helper.args"'
teardown

echo "safety-net shell tests: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]

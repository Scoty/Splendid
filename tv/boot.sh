#!/bin/sh
# Splendid boot hook, run once per boot by the Homebrew Channel (run-parts of
# /var/lib/webosbrew/init.d, where 50-splendid is a symlink to this copy in
# /var/lib/splendid/bin). Pure POSIX shell on purpose: it must work when every
# Splendid binary is broken.
#
# Rules: never block boot (slow work is detached), never loop, log to a file
# (hook output is not kept anywhere else), and make "stock LG Home" the result
# of every failure. The Home takeover itself is a bind mount the supervisor
# applies after this hook; a reboot always starts from stock.
#
# Escape hatches handled here, none of which need SSH:
#   - a file named SPLENDID_SAFE on any USB stick: LG Home for this boot;
#   - two boots in a row without a confirmed healthy start: safe mode (a boot
#     that left the TV off, as when it restarts itself in standby, is taken
#     out of the count again by the supervisor);
#   - the Homebrew Channel's own failsafe skips every hook after a boot that
#     died during them.
#
# A restart asked for in Splendid (Settings › TV › Power › Restart TV, the
# remote page's Reboot) leaves $S/restarted: that boot is no failed start,
# and the supervisor brings Splendid's Home to the front once it takes over.
R="${SPLENDID_ROOT:-}"
S="$R/var/lib/splendid"
RUN="$R/var/run/splendid"
LOG="$R/var/lib/webosbrew/splendid-boot.log"
HOOK="$R/var/lib/webosbrew/init.d/50-splendid"
APP_ID=uk.scoty.splendid
LUNA="${SPLENDID_LUNA:-/usr/bin/luna-send}"

[ -d "$S" ] || exit 0
if [ -f "$LOG" ] && [ "$(wc -c <"$LOG")" -gt 32768 ]; then
  mv -f "$LOG" "$LOG.old"
fi
exec >>"$LOG" 2>&1 </dev/null
echo "$(date '+%F %T') boot hook (uptime $(cut -d' ' -f1 /proc/uptime 2>/dev/null))"

luna() {
  "$LUNA" -n 1 -w 4000 "$1" "$2" 2>/dev/null
}

app_dir() {
  for root in /media/developer/apps /media/cryptofs/apps ""; do
    dir="$R$root/usr/palm/applications/$APP_ID"
    if [ -f "$dir/appinfo.json" ]; then
      echo "$dir"
      return 0
    fi
  done
  return 1
}

# A block of LG's Home left by an interrupted run survives reboots on webOS 10+.
# Releasing is harmless when nothing is blocked.
luna luna://com.webos.applicationManager/releaseBlockSystemApp '{"id":"com.webos.app.home"}' >/dev/null

# The package was removed while the TV was off: remove every trace and stop.
if ! app_dir >/dev/null; then
  echo "Splendid is no longer installed: removing its traces"
  players=$(cat "$S/packages-installed" 2>/dev/null)
  rm -f "$HOOK"
  rm -rf "$S" "$R/media/developer/splendid" "$RUN"
  # The players Splendid installed go too, once the app installer is up (detached: never block boot).
  if [ -n "$players" ]; then
    (
      sleep "${SPLENDID_REMOVE_DELAY:-90}"
      for id in $players; do
        case "$id" in
          uk.scoty.splendid.player | uk.scoty.splendid.webplayer)
            echo "removing $id"
            luna luna://com.webos.appInstallService/dev/remove "{\"id\":\"$id\"}" >/dev/null
            ;;
        esac
      done
    ) &
  fi
  exit 0
fi

mkdir -p "$RUN/inbox" && chmod 0755 "$RUN" && chmod 1777 "$RUN/inbox"

# Taken once, whatever happens next: a mark left behind must never keep the
# boot-loop guard from counting.
RESTARTED=0
if [ -f "$S/restarted" ]; then
  rm -f "$S/restarted"
  RESTARTED=1
  echo "restart asked for in Splendid"
fi

TAKEOVER=1
[ -f "$S/enabled" ] || TAKEOVER=0
if [ -f "$S/safe-mode" ]; then
  echo "safe mode: LG Home kept ($(cat "$S/safe-mode" 2>/dev/null))"
  TAKEOVER=0
fi
for safe in "$R"/tmp/usb/*/*/SPLENDID_SAFE "$R"/media/usb*/SPLENDID_SAFE "$R"/tmp/usb/*/SPLENDID_SAFE; do
  if [ -e "$safe" ]; then
    echo "found $safe: LG Home kept for this boot"
    TAKEOVER=0
  fi
done

if [ "$TAKEOVER" = 1 ]; then
  attempts=$(cat "$S/boot-attempts" 2>/dev/null)
  case "$attempts" in '' | *[!0-9]*) attempts=0 ;; esac
  # The boot before ended in a restart Splendid was asked for: it was running.
  [ "$RESTARTED" = 1 ] && attempts=0
  if [ "$attempts" -ge 2 ]; then
    echo "boot-loop guard: $attempts unconfirmed boots, entering safe mode"
    printf '{"reason":"%s unconfirmed boots in a row","at":"boot hook"}\n' "$attempts" >"$S/safe-mode"
    sync
    luna luna://com.webos.notification/createToast \
      '{"sourceId":"uk.scoty.splendid","message":"Splendid is paused after repeated failed starts. LG Home is active."}' >/dev/null
    TAKEOVER=0
  else
    # Reset to 0 by the supervisor once it has been up two minutes and Splendid ran healthily;
    # this boot is taken out again if the TV is still off by then.
    echo $((attempts + 1)) >"$S/boot-attempts.new" && mv -f "$S/boot-attempts.new" "$S/boot-attempts"
    sync
  fi
fi

HELPER="$S/bin/splendid-helper"
if [ ! -x "$HELPER" ]; then
  echo "recovery helper missing: LG Home kept"
  exit 0
fi
if [ "$TAKEOVER" = 1 ]; then
  [ "$RESTARTED" = 1 ] && true >"$RUN/restarted"
  set -- supervise --boot
else
  set -- supervise --boot --no-takeover
fi
# Hooks run inside an LG service's cgroup and die with it: give the daemon its own scope.
if [ -z "$R" ] && command -v systemd-run >/dev/null 2>&1; then
  (systemd-run --scope --unit="splendid-boot-$$" -- "$HELPER" "$@" </dev/null >/dev/null 2>&1 &)
else
  ("$HELPER" "$@" </dev/null >/dev/null 2>&1 &)
fi
echo "supervisor started (takeover=$TAKEOVER)"
exit 0

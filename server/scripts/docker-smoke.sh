#!/bin/sh
# Runs a built splendid-server image the way server/compose.yaml does and checks the basics:
# it starts as non-root on a read-only filesystem, stays healthy, prints a pairing link, keeps the
# token in /data, and refuses unpaired browsers, foreign host names and unknown TVs.
# Usage: server/scripts/docker-smoke.sh IMAGE [PORT]
set -eu
image=${1:?image}
port=${2:-5299}
name=splendid-smoke-$$
volume=$name-data
base=http://127.0.0.1:$port

cleanup() {
  docker logs "$name" 2>&1 | sed 's/token=[A-Za-z0-9._~-]*/token=<hidden>/' || true
  docker rm -f "$name" >/dev/null 2>&1 || true
  docker volume rm "$volume" >/dev/null 2>&1 || true
}
trap cleanup EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }
status() { curl -s -o /dev/null -w '%{http_code}' "$@"; }

docker run -d --name "$name" --network host --read-only --cap-drop ALL \
  --security-opt no-new-privileges:true -v "$volume:/data" \
  -e SPLENDID_PORT="$port" -e SPLENDID_PUBLIC_URL="http://splendid.test:$port" "$image" >/dev/null

for _ in $(seq 30); do
  [ "$(status "$base/healthz")" = 200 ] && break
  sleep 1
done
[ "$(status "$base/healthz")" = 200 ] || fail "not healthy"
[ "$(docker exec "$name" /splendid-server healthcheck >/dev/null 2>&1; echo $?)" = 0 ] || fail "healthcheck command"
[ "$(docker inspect -f '{{.Config.User}}' "$name")" = "10001:10001" ] || fail "runs as root"

token=$(docker logs "$name" 2>&1 | sed -n 's/.*#\/pair?token=\([A-Za-z0-9._~-]*\).*/\1/p' | head -n 1)
[ -n "$token" ] || fail "no pairing link in the log"

[ "$(status "$base/")" = 200 ] || fail "page"
[ "$(status "$base/api/devices")" = 401 ] || fail "unpaired browser allowed"
[ "$(status -H "Authorization: Bearer $token" "$base/api/devices")" = 200 ] || fail "paired browser refused"
[ "$(status -H "Host: evil.example" -H "Authorization: Bearer $token" "$base/api/devices")" = 421 ] || fail "foreign host name allowed"
[ "$(status -H "Host: splendid.test:$port" -H "Authorization: Bearer $token" "$base/api/devices")" = 200 ] || fail "configured host name refused"
[ "$(status -X POST -H "Origin: http://evil.example" -H "Content-Type: application/json" \
  -H "Authorization: Bearer $token" -d '{"name":"x"}' "$base/api/devices")" = 403 ] || fail "cross-origin change allowed"
[ "$(status -H "Connection: Upgrade" -H "Upgrade: websocket" -H "Sec-WebSocket-Version: 13" \
  -H "Sec-WebSocket-Key: c3BsZW5kaWQtc21va2UtMQ==" -H "Authorization: Bearer not-a-device-token" \
  "$base/api/agent")" = 401 ] || fail "unknown TV allowed"

added=$(curl -sf -X POST -H "Content-Type: application/json" -H "Authorization: Bearer $token" \
  -d '{"name":"Smoke"}' "$base/api/devices") || fail "add a TV"
echo "$added" | grep -q '"token"' || fail "no device token"
echo "$added" | grep -Eq '"key":"[0-9a-f]{64}"' || fail "no server key to pin"

# The token survives a restart (kept in the volume, not regenerated).
docker restart "$name" >/dev/null
for _ in $(seq 30); do
  [ "$(status "$base/healthz")" = 200 ] && break
  sleep 1
done
[ "$(status -H "Authorization: Bearer $token" "$base/api/devices")" = 200 ] || fail "token lost on restart"
echo "docker smoke test passed"

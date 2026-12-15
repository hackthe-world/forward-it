#!/usr/bin/env bash
set -euo pipefail
payload="$(realpath "${1:?Pass the extracted Linux package}")"
installer="$(realpath "${2:?Pass the headless installer}")"
fixture="$(mktemp -d)"
trap 'rm -rf "$fixture"' EXIT
mkdir -p "$fixture"/{bin,opt,varlib,units,client}
cp "$installer" "$fixture/client/install-agent.sh"
# A plain source script uses sibling binaries; a release installer extracts its own.
if ! grep -q '^__FORWARD_IT_HEADLESS_PAYLOAD__$' "$installer"; then
  cp "$payload/forwarditd" "$payload/frpc" "$payload/LICENSE-frp" "$fixture/client/"
fi
cp "$payload/forwarditd" "$fixture/forwarditd"
cp /etc/passwd "$fixture/passwd"
cp /etc/group "$fixture/group"
printf 'forward-it-agent:x:0:0:Fixture:/nonexistent:/bin/false\n' >> "$fixture/passwd"
printf 'forward-it-agent:x:0:\n' >> "$fixture/group"
cat > "$fixture/bin/systemctl" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
stop_client() {
  if [[ -f "$FORWARD_IT_TEST_PID" ]]; then
    pid="$(cat "$FORWARD_IT_TEST_PID")"
    kill "$pid" 2>/dev/null || true
    for attempt in {1..50}; do
      status="$(ps -p "$pid" -o stat= 2>/dev/null || true)"
      [[ -n "$status" && "$status" != Z* ]] || break
      sleep 0.1
    done
    rm -f "$FORWARD_IT_TEST_PID"
  fi
}
case "$1" in
  show-environment|daemon-reload|enable) ;;
  is-active) [[ -f "$FORWARD_IT_TEST_PID" ]] && kill -0 "$(cat "$FORWARD_IT_TEST_PID")" 2>/dev/null ;;
  stop) stop_client ;;
  disable) stop_client ;;
  restart)
    stop_client
    if [[ -f "$FORWARD_IT_TEST_FAIL" ]]; then rm "$FORWARD_IT_TEST_FAIL"; exit 1; fi
    nohup /opt/forward-it-agent/forwarditd agent run --dir /var/lib/forward-it-agent/agent > "$FORWARD_IT_TEST_LOG" 2>&1 &
    echo "$!" > "$FORWARD_IT_TEST_PID"
    ;;
  *) exit 1 ;;
esac
MOCK
chmod +x "$fixture/bin/systemctl"
unshare -Urnm bash -s -- "$fixture" <<'TEST'
set -euo pipefail
fixture="$1"
mount --make-rprivate /
mount --bind "$fixture/passwd" /etc/passwd
mount --bind "$fixture/group" /etc/group
mount --bind "$fixture/opt" /opt
mount --bind "$fixture/varlib" /var/lib
mount --bind "$fixture/units" /etc/systemd/system
if [[ -d /run/nscd ]]; then mkdir "$fixture/nscd"; mount --bind "$fixture/nscd" /run/nscd; fi
ip link set lo up
export PATH="$fixture/bin:$PATH"
export FORWARD_IT_TEST_PID="$fixture/pid"
export FORWARD_IT_TEST_FAIL="$fixture/fail"
export FORWARD_IT_TEST_LOG="$fixture/service.log"
cleanup() {
  result=$?
  systemctl stop forward-it-agent || true
  if (( result != 0 )); then tail -30 "$FORWARD_IT_TEST_LOG" 2>/dev/null || true; fi
}
trap cleanup EXIT
"$fixture/forwarditd" relay init --dir "$fixture/relay" --host 127.0.0.1 --ports 20000-20100
script="$fixture/client/install-agent.sh"
bash "$script" --pairing "$fixture/relay/pairing.json" --name 'Home "game" server' \
  --both '20000=127.0.0.1:7777' --udp '20001=[::1]:2456'
state=/var/lib/forward-it-agent/agent
unit=/etc/systemd/system/forward-it-agent.service
grep -q '^User=forward-it-agent$' "$unit"
test -f /etc/systemd/system/forward-it-agent-update.service
test -f /etc/systemd/system/forward-it-agent-update.timer
test "$(stat -c %a "$state")" = 700
test "$(stat -c %a "$state/agent.json")" = 600
status() {
  /opt/forward-it-agent/forwarditd desktop request --dir "$state" --method status <<< '{}'
}
status > "$fixture/status.json"
python3 - "$fixture/status.json" <<'PY'
import json,sys
s=json.load(open(sys.argv[1]))
assert len(s['rules'])==3
assert {r['type'] for r in s['rules']}=={'tcp','udp'}
assert any(r['localIP']=='::1' for r in s['rules'])
assert all(r['annotations']['forward-it/application-name']=='Home "game" server' for r in s['rules'])
PY
before="$(sha256sum "$state/forwards.json")"
pid="$(cat "$FORWARD_IT_TEST_PID")"
if bash "$script" --tcp 9000=127.0.0.1:8080; then echo 'Accepted an invalid relay port' >&2; exit 1; fi
test "$before" = "$(sha256sum "$state/forwards.json")"
test "$pid" = "$(cat "$FORWARD_IT_TEST_PID")"
bash "$script"
test "$before" = "$(sha256sum "$state/forwards.json")"
touch "$FORWARD_IT_TEST_FAIL"
if bash "$script" --tcp 20002=127.0.0.1:8080; then echo 'Expected restart failure' >&2; exit 1; fi
test "$before" = "$(sha256sum "$state/forwards.json")"
for attempt in {1..30}; do if status > /dev/null 2>&1; then break; fi; sleep 0.2; done
status >/dev/null
bash "$script" --uninstall
test ! -e "$unit"
test ! -e /etc/systemd/system/forward-it-agent-update.service
test ! -e /etc/systemd/system/forward-it-agent-update.timer
test ! -e /opt/forward-it-agent/forwarditd
test -f "$state/agent.json"
echo 'PASS: headless install, real daemon, mixed protocols, IPv6 target, validation, update, rollback and uninstall preserving state'
TEST

#!/usr/bin/env bash
set -euo pipefail
payload="$(realpath "${1:?Pass the extracted Linux archive directory or standalone Forward-It-Relay.sh}")"
fixture="$(mktemp -d /run/forward-it-test.XXXXXXXX)"
trap 'rm -rf "$fixture"' EXIT
mkdir -p "$fixture"/{bin,opt,varlib,units}
# The user namespace must not traverse runner-owned private parent directories.
if [[ -d "$payload" ]]; then
  cp -a --no-preserve=ownership "$payload" "$fixture/payload"
  installer="$fixture/payload/install-relay.sh"
elif [[ -f "$payload" ]]; then
  install -m 0755 "$payload" "$fixture/Forward-It-Relay.sh"
  installer="$fixture/Forward-It-Relay.sh"
else
  echo "Relay installer input not found: $payload" >&2
  exit 1
fi
cat /etc/passwd > "$fixture/passwd"
cat /etc/group > "$fixture/group"
if ! grep -q '^forward-it:' "$fixture/passwd"; then
  printf 'forward-it:x:0:0:Forward It:/nonexistent:/bin/false\n' >> "$fixture/passwd"
fi
if ! grep -q '^forward-it:' "$fixture/group"; then
  printf 'forward-it:x:0:\n' >> "$fixture/group"
fi
cat > "$fixture/bin/systemctl" <<'MOCK'
#!/usr/bin/env bash
unit="${!#}"
enabled="$FORWARD_IT_TEST_FAIL.$unit.enabled"
timer="$FORWARD_IT_TEST_FAIL.timer"
case "$1" in
  is-enabled) test -f "$enabled"; exit $? ;;
  enable)
    touch "$enabled"
    if [[ "$unit" == *.timer ]]; then touch "$timer"; fi
    exit 0 ;;
  disable)
    rm -f "$enabled"
    if [[ "$unit" == *.timer ]]; then rm -f "$timer"; exit 0; fi
    if [[ "$2" != --now ]]; then exit 0; fi ;;
  is-active)
    if [[ "$unit" == *.timer ]]; then test -f "$timer"; exit $?; fi ;;
  stop)
    touch "$FORWARD_IT_TEST_FAIL.stopped"
    if [[ "$unit" == *.timer ]]; then rm -f "$timer"; exit 0; fi ;;
esac
case "$1" in
  show) echo 123 ;;
  show-environment|daemon-reload) exit 0 ;;
  is-active) test -f "$FORWARD_IT_TEST_ACTIVE" ;;
  stop) rm -f "$FORWARD_IT_TEST_ACTIVE" ;;
  restart)
    if test -f "$FORWARD_IT_TEST_FAIL"; then
      rm -f "$FORWARD_IT_TEST_FAIL"
      exit 1
    fi
    touch "$FORWARD_IT_TEST_ACTIVE" ;;
  *) exit 1 ;;
esac
MOCK
chmod +x "$fixture/bin/systemctl"
cat > "$fixture/bin/ss" <<'MOCK'
#!/usr/bin/env bash
[[ -z "${NO_LISTENER:-}" ]] || exit 0
echo 'LISTEN 0 128 *:7000 *:* users:(("frps",pid=456,fd=3)) v6only:0'
MOCK
printf '#!/bin/sh\necho 456\n' > "$fixture/bin/ps"
chmod +x "$fixture/bin/ss" "$fixture/bin/ps"

for tool in install cp; do
  cat > "$fixture/bin/$tool" <<'MOCK'
#!/usr/bin/env bash
tool="${0##*/}"
if [[ "$tool" == "${FAIL_TOOL:-}" && "$*" == *"/$FAIL_PATH"* ]]; then
  touch "$FORWARD_IT_TEST_FAIL.injected"
  exit 1
fi
exec "/usr/bin/$tool" "$@"
MOCK
  chmod +x "$fixture/bin/$tool"
done
printf '#!/bin/sh\ntouch "$FORWARD_IT_TEST_FAIL.journal"\n' > "$fixture/bin/journalctl"
chmod +x "$fixture/bin/journalctl"
unshare -Urnm bash -s -- "$fixture" "$installer" <<'TEST'
set -euo pipefail
fixture="$1"
installer="$2"
mount --make-rprivate /
ip link set lo up
if [[ -d /run/nscd ]]; then
  mkdir -p "$fixture/nscd"
  mount --bind "$fixture/nscd" /run/nscd
fi
mount --bind "$fixture/passwd" /etc/passwd
mount --bind "$fixture/group" /etc/group
mount --bind "$fixture/opt" /opt
mount --bind "$fixture/varlib" /var/lib
mount --bind "$fixture/units" /etc/systemd/system
export PATH="$fixture/bin:$PATH"
export FORWARD_IT_TEST_ACTIVE="$fixture/active"
export FORWARD_IT_TEST_FAIL="$fixture/fail"
touch "$FORWARD_IT_TEST_FAIL"
if bash "$installer" --auto-update --host 127.0.0.1; then echo 'Expected first restart failure' >&2; exit 1; fi
test ! -f "$FORWARD_IT_TEST_FAIL"
test ! -f "$FORWARD_IT_TEST_FAIL.timer"
test -z "$(find "$fixture/units" "$fixture/opt" "$fixture/varlib" ! -type d -print)"
test -z "$(find "$fixture" -maxdepth 1 -name '*.enabled' -print)"
bash "$installer" --host 127.0.0.1
/opt/forward-it/forwarditd relay check --dir /var/lib/forward-it/relay
test -f /etc/systemd/system/forward-it-relay.service
test ! -e /etc/systemd/system/forward-it-relay-update.timer
test ! -e /opt/forward-it/update-settings.json
bash "$installer" --upgrade --auto-update
test -f /etc/systemd/system/forward-it-relay-update.service
test -f /etc/systemd/system/forward-it-relay-update.timer
test "$(stat -c %a /var/lib/forward-it/relay/relay.key)" = 600
test -f "$FORWARD_IT_TEST_ACTIVE"
previous="$(sha256sum /var/lib/forward-it/relay/frps.json)"
previous_key="$(sha256sum /var/lib/forward-it/relay/relay.key)"
for injection in install:relay.stage. cp:.backup.; do
  rm -f "$FORWARD_IT_TEST_FAIL.stopped" "$FORWARD_IT_TEST_FAIL.injected"
  if FAIL_TOOL="${injection%:*}" FAIL_PATH="${injection#*:}" bash "$installer" --config /var/lib/forward-it/relay; then exit 1; fi
  test -f "$FORWARD_IT_TEST_FAIL.injected"
  test ! -f "$FORWARD_IT_TEST_FAIL.stopped"
  test -f "$FORWARD_IT_TEST_ACTIVE"
done
echo '# old timer' >> /etc/systemd/system/forward-it-relay-update.timer
if NO_LISTENER=1 bash "$installer" --upgrade --auto-update; then exit 1; fi
test -f "$FORWARD_IT_TEST_FAIL.journal"
test -f "$FORWARD_IT_TEST_ACTIVE"
grep -q 'old timer' /etc/systemd/system/forward-it-relay-update.timer
systemctl is-enabled forward-it-relay-update.timer
systemctl is-active forward-it-relay-update.timer
touch "$FORWARD_IT_TEST_FAIL"
if bash "$installer" --auto-update --host 127.0.0.1 --tunnel-port 7001; then
  echo 'Expected a failed service restart' >&2
  exit 1
fi
test "$previous" = "$(sha256sum /var/lib/forward-it/relay/frps.json)"
test "$previous_key" = "$(sha256sum /var/lib/forward-it/relay/relay.key)"
test -f "$FORWARD_IT_TEST_ACTIVE"
bash "$installer" --config /var/lib/forward-it/relay
test "$previous" = "$(sha256sum /var/lib/forward-it/relay/frps.json)"
bash "$installer" --upgrade
test "$previous" = "$(sha256sum /var/lib/forward-it/relay/frps.json)"
test "$previous_key" = "$(sha256sum /var/lib/forward-it/relay/relay.key)"
echo 'PASS: relay script installation, private permissions, existing-config import, in-place upgrade, auto-update timer, and rollback'
TEST

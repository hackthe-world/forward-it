#!/usr/bin/env bash
set -euo pipefail
payload="$(realpath "${1:?Pass the extracted Linux archive directory or standalone Forward-It-Relay-Linux.sh}")"
fixture="$(mktemp -d)"
trap 'rm -rf "$fixture"' EXIT
mkdir -p "$fixture"/{bin,opt,varlib,units}
# The user namespace must not traverse runner-owned private parent directories.
if [[ -d "$payload" ]]; then
  cp -a "$payload" "$fixture/payload"
  installer="$fixture/payload/install-relay.sh"
elif [[ -f "$payload" ]]; then
  install -m 0755 "$payload" "$fixture/Forward-It-Relay-Linux.sh"
  installer="$fixture/Forward-It-Relay-Linux.sh"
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
case "$1" in
  show-environment|daemon-reload|enable) exit 0 ;;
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
bash "$installer" --host 127.0.0.1
/opt/forward-it/forwarditd relay check --dir /var/lib/forward-it/relay
test -f /etc/systemd/system/forward-it-relay.service
test -f /etc/systemd/system/forward-it-relay-update.service
test -f /etc/systemd/system/forward-it-relay-update.timer
test "$(stat -c %a /var/lib/forward-it/relay/relay.key)" = 600
test -f "$FORWARD_IT_TEST_ACTIVE"
previous="$(sha256sum /var/lib/forward-it/relay/frps.json)"
previous_key="$(sha256sum /var/lib/forward-it/relay/relay.key)"
touch "$FORWARD_IT_TEST_FAIL"
if bash "$installer" --host 127.0.0.1 --tunnel-port 7001; then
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

#!/usr/bin/env bash
# Actual OpenSSH transport, isolated filesystem/network, fixture service manager.
set -euo pipefail
payload="$(realpath "${1:?Pass the extracted Linux package}")"
test_binary="$(realpath "${2:?Pass the Rust unit-test executable}")"
fixture="$(mktemp -d)"
trap 'rm -rf "$fixture"' EXIT
mkdir -p "$fixture"/{bin,opt,varlib,units,home/.ssh,state,sshd-run}
cp -a "$payload/relay-payload" "$fixture/relay-payload"
cp "$payload/forwarditd" "$fixture/forwarditd"
cp "$test_binary" "$fixture/ssh-test"
# The fixture key-only root account must not inherit the runner's locked password.
awk -F: -v fixture_home="$fixture/home" 'BEGIN { OFS=":" } $1 == "root" { $2=""; $6=fixture_home } { print }' /etc/passwd > "$fixture/passwd"
cp /etc/group "$fixture/group"
awk -F: 'BEGIN { OFS=":" } $1 == "root" { $2="NP" } { print }' /etc/shadow > "$fixture/shadow"
chmod 600 "$fixture/shadow"
printf 'forward-it:x:0:0:Test relay:/nonexistent:/bin/false\n' >> "$fixture/passwd"
printf 'forward-it:x:0:\n' >> "$fixture/group"
ssh-keygen -q -t ed25519 -N '' -f "$fixture/identity"
ssh-keygen -q -t ed25519 -N '' -f "$fixture/host-key"
cat > "$fixture/bin/systemctl" <<'MOCK'
#!/usr/bin/env bash
case "$1" in
  show) echo 123 ;;
  show-environment|daemon-reload|enable|restart) exit 0 ;;
  is-active) test -f /var/lib/forward-it/relay/frps.json ;;
  stop) exit 0 ;;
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

sshd="$(command -v sshd || echo /usr/sbin/sshd)"
unshare -mn bash -s -- "$fixture" "$sshd" <<'TEST'
set -euo pipefail
fixture="$1"
sshd="$2"
mount --make-rprivate /
# Cover the real binary too because login shells can reset PATH.
mount --bind "$fixture/bin/systemctl" "$(readlink -f "$(command -v systemctl)")"
for tool in ss ps; do
  mount --bind "$fixture/bin/$tool" "$(readlink -f "$(command -v "$tool")")"
done
mount --bind "$fixture/opt" /opt
mount --bind "$fixture/varlib" /var/lib
mount --bind "$fixture/units" /etc/systemd/system
mount --bind "$fixture/passwd" /etc/passwd
mount --bind "$fixture/group" /etc/group
mount --bind "$fixture/shadow" /etc/shadow
if [[ -d /run/nscd ]]; then
  mkdir "$fixture/nscd"
  mount --bind "$fixture/nscd" /run/nscd
fi
mkdir -p /run/sshd
mount --bind "$fixture/sshd-run" /run/sshd
ip link set lo up
port=22991
cat > "$fixture/sshd.conf" <<CONFIG
Port $port
ListenAddress 127.0.0.1
HostKey $fixture/host-key
PidFile $fixture/sshd.pid
AuthorizedKeysFile $fixture/identity.pub
StrictModes no
PermitRootLogin prohibit-password
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
SetEnv PATH=$fixture/bin:$PATH
CONFIG
"$sshd" -D -e -f "$fixture/sshd.conf" > "$fixture/sshd.log" 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null || true; wait "$server" 2>/dev/null || true' EXIT
for attempt in {1..30}; do
  if ssh-keyscan -T 1 -p "$port" 127.0.0.1 > "$fixture/home/.ssh/known hosts" 2>/dev/null; then break; fi
  sleep 0.1
done
cat > "$fixture/home/.ssh/config" <<CONFIG
Host forward-it-fixture
  HostName 127.0.0.1
  User root
  Port $port
  IdentityFile $fixture/identity
  IdentitiesOnly yes
  UserKnownHostsFile "$fixture/home/.ssh/known hosts"
CONFIG
export HOME="$fixture/home" XDG_STATE_HOME="$fixture/state"
export FORWARD_IT_TEST_HOST=forward-it-fixture
export FORWARD_IT_TEST_DAEMON="$fixture/forwarditd"
export FORWARD_IT_TEST_PAYLOAD="$fixture/relay-payload"
if ! "$fixture/ssh-test" --ignored --exact ssh::tests::provisions_relay_over_real_ssh --nocapture; then
  cat "$fixture/sshd.log"
  exit 1
fi
echo 'PASS: real SSH checks, bundled payload upload, relay script install, private pairing and replacement guard'
TEST

#!/usr/bin/env bash
set -euo pipefail
payload="$(realpath "${1:?Pass the extracted Linux archive directory}")"
fixture="$(mktemp -d)"
trap 'rm -rf "$fixture"' EXIT
export XDG_DATA_HOME="$fixture/data with spaces%"
export XDG_CONFIG_HOME="$fixture/config with spaces%"
export XDG_STATE_HOME="$fixture/state"
export FORWARD_IT_TEST_LOG="$fixture/systemctl.log"
mkdir -p "$fixture/bin"
cat > "$fixture/bin/systemctl" <<'MOCK'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$FORWARD_IT_TEST_LOG"
MOCK
chmod +x "$fixture/bin/systemctl"
export PATH="$fixture/bin:$PATH"
bash "$payload/install.sh"
test -f "$XDG_DATA_HOME/forward-it/app/relay-payload/amd64/frps"
test -f "$XDG_DATA_HOME/forward-it/app/relay-payload/arm64/forwarditd"
cmp "$payload/forward-it" "$XDG_DATA_HOME/forward-it/app/forward-it"
test -f "$XDG_DATA_HOME/applications/space.inds.ForwardIt.desktop"
unit="$XDG_CONFIG_HOME/systemd/user/forward-it-agent.service"
update_timer="$XDG_CONFIG_HOME/systemd/user/forward-it-desktop-update.timer"
update_service="$XDG_CONFIG_HOME/systemd/user/forward-it-desktop-update.service"
test -f "$unit"
test ! -e "$update_timer"
test ! -e "$update_service"
grep -q 'spaces%%' "$unit"
if grep -q 'enable --now forward-it-desktop-update.timer' "$FORWARD_IT_TEST_LOG"; then
  echo 'Default install enabled automatic updates.' >&2
  exit 1
fi
bash "$payload/install.sh" --auto-update
test -f "$update_timer"
test -f "$update_service"
grep -q 'enable --now forward-it-desktop-update.timer' "$FORWARD_IT_TEST_LOG"
mkdir -p "$XDG_STATE_HOME/forward-it/agent"
printf '{}\n' > "$XDG_STATE_HOME/forward-it/agent/agent.json"
bash "$payload/install.sh"
grep -q 'restart forward-it-agent.service' "$FORWARD_IT_TEST_LOG"
bash "$XDG_DATA_HOME/forward-it/app/uninstall.sh"
test ! -e "$unit"
test ! -e "$update_timer"
test ! -e "$update_service"
test ! -e "$XDG_DATA_HOME/forward-it/app"
test -f "$XDG_STATE_HOME/forward-it/agent/agent.json"
echo 'PASS: Linux script install, paths with spaces, update, service registration, and uninstall preserving state'

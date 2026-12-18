#!/usr/bin/env bash
set -euo pipefail
installer="$(realpath "${1:?Pass the Forward-It-Linux.sh installer}")"
fixture="$(mktemp -d)"
trap 'rm -rf "$fixture"' EXIT
export XDG_DATA_HOME="$fixture/data with spaces%"
export XDG_CONFIG_HOME="$fixture/config with spaces%"
export XDG_STATE_HOME="$fixture/state"
export FORWARD_IT_TEST_LOG="$fixture/systemctl.log"
mkdir -p "$fixture/bin" "$fixture/client"
install -m 0755 "$installer" "$fixture/client/Forward-It-Linux.sh"
cat > "$fixture/bin/systemctl" <<'MOCK'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$FORWARD_IT_TEST_LOG"
if [[ "$1" == get-default ]]; then
  printf '%s\n' "${FORWARD_IT_TEST_DEFAULT:-multi-user.target}"
  exit 0
fi
if [[ "$1" == is-enabled || "$1" == is-active ]]; then
  exit 1
fi
exit 0
MOCK
chmod +x "$fixture/bin/systemctl"
export PATH="$fixture/bin:$PATH"
script="$fixture/client/Forward-It-Linux.sh"
# Automatic mode with a graphical default selects the desktop user installer.
FORWARD_IT_TEST_DEFAULT=graphical.target env -u DISPLAY -u WAYLAND_DISPLAY bash "$script"
test -f "$XDG_DATA_HOME/forward-it/app/relay-payload/amd64/frps"
test -f "$XDG_DATA_HOME/forward-it/app/relay-payload/arm64/forwarditd"
test -f "$XDG_DATA_HOME/applications/space.inds.ForwardIt.desktop"
unit="$XDG_CONFIG_HOME/systemd/user/forward-it-agent.service"
update_timer="$XDG_CONFIG_HOME/systemd/user/forward-it-desktop-update.timer"
update_service="$XDG_CONFIG_HOME/systemd/user/forward-it-desktop-update.service"
test -f "$unit"
test ! -e "$update_timer"
test ! -e "$update_service"
test ! -e "$XDG_STATE_HOME/forward-it/update-settings.json"
bash "$script" --desktop --user --auto-update
test -f "$update_timer"
test -f "$update_service"
grep -q 'spaces%%' "$unit"
grep -q 'enable --now forward-it-desktop-update.timer' "$FORWARD_IT_TEST_LOG"
mkdir -p "$XDG_STATE_HOME/forward-it/agent"
printf '{}\n' > "$XDG_STATE_HOME/forward-it/agent/agent.json"
bash "$script" --desktop --user
grep -q 'restart forward-it-agent.service' "$FORWARD_IT_TEST_LOG"
bash "$script" --desktop --user --uninstall
test ! -e "$unit"
test ! -e "$update_timer"
test ! -e "$update_service"
test ! -e "$XDG_DATA_HOME/forward-it/app"
test -f "$XDG_STATE_HOME/forward-it/agent/agent.json"
# Automatic mode without a display manager selects the headless installer, which rejects non-root.
if FORWARD_IT_TEST_DEFAULT=multi-user.target env -u DISPLAY -u WAYLAND_DISPLAY bash "$script" 2> "$fixture/headless.err"; then
  echo 'Expected headless auto mode to require root' >&2
  exit 1
fi
grep -qi 'root' "$fixture/headless.err"
echo 'PASS: unified installer display-manager detection, desktop user install, update, and uninstall preserving state'

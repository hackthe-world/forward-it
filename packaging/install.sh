#!/usr/bin/env bash
set -euo pipefail

auto_update=false
for option in "$@"; do
  case "$option" in
    --auto-update) auto_update=true ;;
    --no-auto-update) auto_update=false ;;
    *) echo "Unknown option: $option" >&2; exit 1 ;;
  esac
done

payload="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
data_root="${XDG_DATA_HOME:-$HOME/.local/share}"
config_root="${XDG_CONFIG_HOME:-$HOME/.config}"
state_root="${XDG_STATE_HOME:-$HOME/.local/state}"
install_root="$data_root/forward-it/app"
launcher="$data_root/applications/space.inds.ForwardIt.desktop"
unit="$config_root/systemd/user/forward-it-agent.service"
update_service="$config_root/systemd/user/forward-it-desktop-update.service"
update_timer="$config_root/systemd/user/forward-it-desktop-update.timer"

if [[ "$(uname -s)" != Linux ]]; then
  echo 'This installer runs on Linux.' >&2
  exit 1
fi
for tool in systemctl getconf install od; do
  if ! command -v "$tool" >/dev/null; then
    echo "Install the required tool: $tool" >&2
    exit 1
  fi
done
for executable in forward-it forwarditd frpc; do
  if [[ ! -x "$payload/$executable" ]]; then
    echo "Missing $executable. Run install.sh from the Forward-It-Linux.sh installer payload." >&2
    exit 1
  fi
done
machine="$(uname -m)"
binary_machine="$(od -An -tu2 -j18 -N2 "$payload/forward-it" | tr -d ' ')"
case "$machine/$binary_machine" in
  x86_64/62|aarch64/183) ;;
  *) echo "The bundled desktop app does not match this machine's CPU ($machine)." >&2; exit 1 ;;
esac
libc="$(getconf GNU_LIBC_VERSION 2>/dev/null || true)"
version="${libc#glibc }"
if [[ "$libc" != glibc\ * || ! "$version" =~ ^([0-9]+)\.([0-9]+) ]] ||
   (( BASH_REMATCH[1] < 2 || (BASH_REMATCH[1] == 2 && BASH_REMATCH[2] < 39) )); then
  echo 'This build requires glibc 2.39 or later.' >&2
  exit 1
fi
systemctl --user show-environment >/dev/null
for path in "$install_root" "$state_root" "$unit"; do
  if [[ "$path" == *$'\n'* || "$path" == *$'\r'* ]]; then
    echo 'Installation paths must not contain line breaks.' >&2
    exit 1
  fi
done

systemd_quote() {
  local value="$1"
  value="${value//\\/\\\\}"
  value="${value//\"/\\\"}"
  value="${value//%/%%}"
  value="${value//\$/\$\$}"
  printf '"%s"' "$value"
}
desktop_quote() {
  local value="$1"
  value="${value//\\/\\\\\\\\}"
  value="${value//\"/\\\"}"
  value="${value//\$/\\\$}"
  value="${value//\`/\\\`}"
  value="${value//%/%%}"
  printf '"%s"' "$value"
}

install -d "$install_root" "$(dirname "$launcher")" "$(dirname "$unit")"
for executable in forward-it forwarditd frpc; do
  install -m 0755 "$payload/$executable" "$install_root/$executable.new"
  mv -f "$install_root/$executable.new" "$install_root/$executable"
done
if [[ ! -d "$payload/relay-payload" ]]; then
  echo 'Missing relay-payload. Run the complete Forward-It-Linux.sh installer.' >&2
  exit 1
fi
rm -rf "$install_root/relay-payload.new"
cp -R "$payload/relay-payload" "$install_root/relay-payload.new"
rm -rf "$install_root/relay-payload"
mv "$install_root/relay-payload.new" "$install_root/relay-payload"
install -m 0755 "$payload/uninstall.sh" "$install_root/uninstall.sh"
install -m 0644 "$payload/LICENSE-frp" "$payload/README.md" "$install_root/"
cat > "$launcher.new" <<DESKTOP
[Desktop Entry]
Name=Forward It
Comment=Manage TCP and UDP forwards through your VPS
Exec=$(desktop_quote "$install_root/forward-it")
Icon=network-server
Terminal=false
Type=Application
Categories=Network;
StartupWMClass=space.inds.ForwardIt
DESKTOP
mv -f "$launcher.new" "$launcher"
cat > "$unit.new" <<UNIT
[Unit]
Description=Forward It agent

[Service]
ExecStart=$(systemd_quote "$install_root/forwarditd") agent run --dir $(systemd_quote "$state_root/forward-it/agent")
Restart=on-failure
RestartSec=3s
NoNewPrivileges=yes

[Install]
WantedBy=default.target
UNIT
mv -f "$unit.new" "$unit"
if [[ "$auto_update" == true ]]; then
  mkdir -p "$state_root/forward-it"
  printf '%s\n' '{"autoUpdate":true}' > "$state_root/forward-it/update-settings.json"
  cat > "$update_service.new" <<UNIT
[Unit]
Description=Update Forward It desktop installation
Wants=network-online.target
After=network-online.target

[Service]
Type=oneshot
ExecStart=$(systemd_quote "$install_root/forwarditd") update apply --scheduled --component desktop --dir $(systemd_quote "$state_root/forward-it/agent")
TimeoutStartSec=5min
UNIT
  mv -f "$update_service.new" "$update_service"
  cat > "$update_timer.new" <<'UNIT'
[Unit]
Description=Check for Forward It desktop updates

[Timer]
OnStartupSec=5min
OnUnitActiveSec=6h
RandomizedDelaySec=15min
Persistent=true

[Install]
WantedBy=timers.target
UNIT
  mv -f "$update_timer.new" "$update_timer"
fi
systemctl --user daemon-reload
if [[ "$auto_update" == true ]]; then
  systemctl --user enable --now forward-it-desktop-update.timer
fi
if [[ -f "$state_root/forward-it/agent/agent.json" ]]; then
  systemctl --user enable forward-it-agent.service
  systemctl --user restart forward-it-agent.service
fi
if command -v update-desktop-database >/dev/null; then
  update-desktop-database "$data_root/applications"
fi
printf 'Installed Forward It in %s\nOpen Forward It from your application menu to pair a relay.\n' "$install_root"

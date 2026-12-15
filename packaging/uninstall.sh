#!/usr/bin/env bash
set -euo pipefail

data_root="${XDG_DATA_HOME:-$HOME/.local/share}"
config_root="${XDG_CONFIG_HOME:-$HOME/.config}"
install_root="$data_root/forward-it/app"
launcher="$data_root/applications/space.inds.ForwardIt.desktop"
unit="$config_root/systemd/user/forward-it-agent.service"
update_service="$config_root/systemd/user/forward-it-desktop-update.service"
update_timer="$config_root/systemd/user/forward-it-desktop-update.timer"
if [[ ! -f "$install_root/forwarditd" ]]; then
  echo 'No user installation was found.' >&2
  exit 1
fi
if [[ -f "$update_timer" ]]; then
  systemctl --user disable --now forward-it-desktop-update.timer || true
  rm -f "$update_timer" "$update_service"
fi
if [[ -f "$unit" ]]; then
  systemctl --user disable --now forward-it-agent.service
  rm -f "$unit"
  systemctl --user daemon-reload
fi
rm -f "$launcher"
for file in forward-it forwarditd frpc README.md LICENSE-frp uninstall.sh; do
  rm -f "$install_root/$file"
done
rm -rf "$install_root/relay-payload"
rmdir "$install_root"
if command -v update-desktop-database >/dev/null; then
  update-desktop-database "$data_root/applications"
fi
echo 'Removed the user installation. Saved relay settings and forwards remain in your state directory.'

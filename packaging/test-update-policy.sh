#!/usr/bin/env bash
# Exercise installer option parsing and unit generation without root or systemd.
set -euo pipefail
cd "$(dirname "$0")"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

for script in install.sh install-agent.sh install-relay.sh; do
  for flag in '' --no-auto-update --auto-update; do
    (
      scratch="$(mktemp -d "$tmp/case.XXXXXXXX")"
      state_root="$scratch"
      binaries="$scratch"
      timer=test.timer
      install_root="$scratch"
      update_service="$scratch/generated.service"
      update_timer="$scratch/generated.timer"
      systemd_quote() { printf '"%s"' "$1"; }
      systemctl() { echo "$*" >> "$scratch/systemctl"; }
      # Stop before the platform checks and isolate the two timer blocks.
      sed -n '1,/^done$/p' "$script" > "$scratch/parser"
      sed -n '/^if \[\[ "$auto_update" == true \]\]; then$/,/^fi$/p' "$script" |
        sed "s|/opt/forward-it-agent|$scratch|g; s|/opt/forward-it|$scratch|g; s|/etc/systemd/system|$scratch|g" > "$scratch/units"
      set -- ${flag:+"$flag"}
      source "$scratch/parser"
      source "$scratch/units"
      if [[ "$flag" == --auto-update ]]; then
        grep -q 'update apply --scheduled' "$scratch"/*.service
        grep -q 'OnUnitActiveSec=' "$scratch"/*.timer
        grep -q 'enable --now .*update.timer' "$scratch/systemctl"
        grep -q '"autoUpdate":true' "$(find "$scratch" -name update-settings.json)"
      else
        [[ ! -e "$scratch/systemctl" ]]
        [[ -z "$(find "$scratch" -name '*.timer' -o -name update-settings.json)" ]]
      fi
    )
  done
done

# A release check can report availability, but only a click may queue a download.
if sed -n '/Ok(Change::UpdateChecked { check, silent }) =>/,/Ok(Change::UpdateDownloaded(download)) =>/p' ../desktop/src/main.rs |
  grep -Eq 'start_update_download|Job::(DownloadUpdate|LaunchApplyUpdate|InstallDebUpdate)'; then
  exit 1
fi
[[ "$(grep -c 'self.start_update_download(' ../desktop/src/views.rs)" == 2 ]]

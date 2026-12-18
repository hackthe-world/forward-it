#!/usr/bin/env bash
# Forward It relay server installer. The standalone release .sh includes both Linux CPU payloads.
# frps: frp 0.72.0 with mandatory hybrid ML-KEM TLS; see bundled LICENSE-frp.
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
payload="$script_dir"
configuration=""
relay_host=""
tunnel=7000
ports=20000-20100
upgrade=false
auto_update=false
usage() {
  echo 'Usage: sudo bash Forward-It-Relay.sh --host relay.example.com [--tunnel-port 7000] [--ports 20000-20100] [--auto-update | --no-auto-update]'
  echo '   or: sudo bash Forward-It-Relay.sh --config /path/to/export [--auto-update | --no-auto-update]'
  echo '   or: sudo bash Forward-It-Relay.sh --upgrade [--auto-update | --no-auto-update]'
}
while (( $# )); do
  case "$1" in
    --help|-h) usage; exit 0 ;;
    --upgrade) upgrade=true; shift ;;
    --auto-update) auto_update=true; shift ;;
    --no-auto-update) auto_update=false; shift ;;
    --config|--host|--tunnel-port|--ports)
      if (( $# < 2 )); then usage >&2; exit 1; fi
      case "$1" in
        --config) configuration="$2" ;;
        --host) relay_host="$2" ;;
        --tunnel-port) tunnel="$2" ;;
        --ports) ports="$2" ;;
      esac
      shift 2 ;;
    *) usage >&2; exit 1 ;;
  esac
done
if (( EUID != 0 )); then
  echo 'Run the relay installer as root, for example with sudo bash install-relay.sh.' >&2
  exit 1
fi
modes=0
[[ -n "$configuration" ]] && (( modes += 1 ))
[[ -n "$relay_host" ]] && (( modes += 1 ))
[[ "$upgrade" == true ]] && (( modes += 1 ))
if (( modes != 1 )); then
  usage >&2
  exit 1
fi
for tool in systemctl install getent useradd mktemp stat grep jq ss ps; do
  command -v "$tool" >/dev/null || { echo "Missing required tool: $tool" >&2; exit 1; }
done
# Keep executable staging separate from the service-owned StateDirectory.
update_root=/var/lib/forward-it-update
if [[ ! -e "$update_root" ]]; then mkdir -m 0700 "$update_root"; fi
if [[ ! -d "$update_root" || -L "$update_root" || "$(stat -c "%u:%a" "$update_root")" != 0:700 ]]; then
  echo "Unsafe update directory: $update_root must be root-owned with mode 0700." >&2
  exit 1
fi
scratch="$(mktemp -d "$update_root/install.XXXXXX")"
trap 'rm -rf "$scratch"' EXIT
if grep -qx "__FORWARD_IT_RELAY_PAYLOAD__" "${BASH_SOURCE[0]}"; then
  for tool in tail base64 tar; do
    command -v "$tool" >/dev/null || { echo "Missing required tool: $tool" >&2; exit 1; }
  done
  case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64|arm64) arch=arm64 ;;
    *) echo 'Supported CPUs: x86_64 and ARM64.' >&2; exit 1 ;;
  esac
  line=0
  found=false
  while IFS= read -r text; do
    (( line += 1 ))
    if [[ "$text" == '__FORWARD_IT_RELAY_PAYLOAD__' ]]; then found=true; break; fi
  done < "${BASH_SOURCE[0]}"
  [[ "$found" == true ]] || { echo 'Run the standalone Forward-It-Relay.sh release script, or run install-relay.sh from a staged Linux payload.' >&2; exit 1; }
  tail -n "+$((line + 1))" -- "${BASH_SOURCE[0]}" | base64 --decode | tar --no-same-owner -xz -C "$scratch"
  payload="$scratch/$arch"
fi
require_root_path() {
  local path="$1" mode
  mode="$(stat -c %a -- "$path")"
  if [[ -L "$path" || "$(stat -c %u -- "$path")" != 0 ]] || (( 8#$mode & 0022 )); then
    echo "Unsafe relay payload or installation path: $path" >&2
    exit 1
  fi
}
dir="$payload"
while [[ "$dir" != / ]]; do
  require_root_path "$dir"
  dir="$(dirname -- "$dir")"
done
for file in forwarditd frps forward-it-relay.service; do
  require_root_path "$payload/$file"
done
for binary in forwarditd frps; do
  [[ -x "$payload/$binary" ]] || { echo "Missing $binary in relay payload." >&2; exit 1; }
done
[[ -f "$payload/forward-it-relay.service" ]] || { echo 'Missing relay service unit.' >&2; exit 1; }
systemctl show-environment >/dev/null
if [[ "$upgrade" == true ]]; then
  [[ -f /var/lib/forward-it/relay/frps.json ]] || { echo 'No existing relay configuration found in /var/lib/forward-it/relay.' >&2; exit 1; }
  "$payload/forwarditd" relay check --dir /var/lib/forward-it/relay
else
  if [[ -n "$relay_host" ]]; then
    "$payload/forwarditd" relay init --dir "$scratch/relay" --host "$relay_host" \
      --tunnel-port "$tunnel" --ports "$ports"
    configuration="$scratch/relay"
  else
    configuration="$(cd -- "$configuration" && pwd)"
  fi
  "$payload/forwarditd" relay check --dir "$configuration"
fi
config_dir="$configuration"
if $upgrade; then config_dir=/var/lib/forward-it/relay; fi
tunnel="$(jq -er '.bindPort | numbers' "$config_dir/frps.json")"
if ! getent passwd forward-it >/dev/null; then
  useradd --system --user-group --no-create-home forward-it
fi
require_root_path /opt
if [[ -e /opt/forward-it || -L /opt/forward-it ]]; then require_root_path /opt/forward-it; fi
install -d -o root -g root -m 0755 /opt/forward-it
install -d -o forward-it -g forward-it -m 0700 /var/lib/forward-it
state=/var/lib/forward-it/relay
binaries=/opt/forward-it
unit=/etc/systemd/system/forward-it-relay.service
update_service=/etc/systemd/system/forward-it-relay-update.service
update_timer=/etc/systemd/system/forward-it-relay-update.timer
service=forward-it-relay
timer="$service-update.timer"
files=("$binaries/forwarditd" "$binaries/frps" "$unit")
was_running=false
was_enabled=false
timer_running=false
timer_enabled=false
if systemctl is-active --quiet "$service"; then was_running=true; fi
if systemctl is-enabled --quiet "$service"; then was_enabled=true; fi
if [[ "$auto_update" == true ]]; then
  files+=("$update_service" "$update_timer" "$binaries/update-settings.json")
  if systemctl is-active --quiet "$timer"; then timer_running=true; fi
  if systemctl is-enabled --quiet "$timer"; then timer_enabled=true; fi
fi
staged=""
previous=""
backup_bins=""
swapped=false
files_touched=false
service_touched=false
enable_attempted=false
timer_attempted=false
cleanup() {
  local result=$? file saved
  # Continue recovery even if one rollback command fails.
  set +e
  if (( result != 0 )); then
    if $timer_attempted; then
      if ! $timer_running; then systemctl stop "$timer"; fi
      if ! $timer_enabled; then systemctl disable "$timer"; fi
    fi
    if $enable_attempted && ! $was_enabled; then systemctl disable "$service"; fi
    if $service_touched; then systemctl stop "$service"; fi
    if $swapped; then
      rm -rf "$state"
      if [[ -n "$previous" ]]; then mv "$previous" "$state"; fi
    fi
    if $files_touched; then
      for file in "${files[@]}"; do
        saved="$backup_bins/${file##*/}"
        if [[ -e "$saved" || -L "$saved" ]]; then
          mv -fT "$saved" "$file" || { echo "Recovery failed for $file. Backups in $backup_bins" >&2; keep_backup=true; }
        else
          rm -f "$file"
        fi
      done
      systemctl daemon-reload
    fi
    if $service_touched && $was_running; then systemctl restart "$service"; fi
    echo 'Relay installation failed. Check the error above and the service logs.' >&2
  elif [[ -n "$previous" ]]; then
    rm -rf "$previous"
  fi
  if ! $keep_backup; then rm -rf "$backup_bins"; fi
  rm -rf "$staged" "$scratch"
}
keep_backup=false
trap cleanup EXIT
if [[ "$upgrade" != true ]]; then
  staged="$(mktemp -d /var/lib/forward-it/relay.stage.XXXXXX)"
  for file in frps.json relay.pem relay.key; do
    install -o forward-it -g forward-it -m 0600 "$configuration/$file" "$staged/$file"
  done
  if [[ -f "$configuration/pairing.json" ]]; then
    install -o forward-it -g forward-it -m 0600 "$configuration/pairing.json" "$staged/pairing.json"
  fi
  if [[ -f /var/lib/forward-it/relay/update-token ]]; then
    install -o forward-it -g forward-it -m 0600 /var/lib/forward-it/relay/update-token "$staged/update-token"
  fi
  chown forward-it:forward-it "$staged"
fi
backup_bins="$(mktemp -d "$binaries/.backup.XXXXXX")"
for file in "${files[@]}"; do
  if [[ -e "$file" || -L "$file" ]]; then cp -a "$file" "$backup_bins/"; fi
done
for binary in forwarditd frps; do
  install -m 0755 "$payload/$binary" "$backup_bins/$binary.new"
done
if $was_running; then
  service_touched=true
  systemctl stop "$service"
fi
files_touched=true
for binary in forwarditd frps; do
  mv -f "$backup_bins/$binary.new" "$binaries/$binary"
done
install -m 0644 "$payload/forward-it-relay.service" /etc/systemd/system/forward-it-relay.service
if [[ "$upgrade" != true ]]; then
  if [[ -d /var/lib/forward-it/relay ]]; then
    previous="$(mktemp -d /var/lib/forward-it/relay.previous.XXXXXX)"
    rmdir "$previous"
    mv /var/lib/forward-it/relay "$previous"
  fi
  swapped=true
  mv "$staged" /var/lib/forward-it/relay
fi
if [[ "$auto_update" == true ]]; then
  printf '%s\n' '{"autoUpdate":true}' > /opt/forward-it/update-settings.json
  cat > "$scratch/relay-update.service" <<'UNIT'
[Unit]
Description=Update Forward It relay
Wants=network-online.target
After=network-online.target

[Service]
Type=oneshot
ExecStart=/opt/forward-it/forwarditd update apply --scheduled --component relay
TimeoutStartSec=5min
PrivateTmp=yes
UNIT
  cat > "$scratch/relay-update.timer" <<'UNIT'
[Unit]
Description=Check for Forward It relay updates daily

[Timer]
OnBootSec=15min
OnUnitActiveSec=24h
RandomizedDelaySec=1h
Persistent=true

[Install]
WantedBy=timers.target
UNIT
  install -m 0644 "$scratch/relay-update.service" /etc/systemd/system/forward-it-relay-update.service
  install -m 0644 "$scratch/relay-update.timer" /etc/systemd/system/forward-it-relay-update.timer
fi
systemctl daemon-reload
enable_attempted=true
systemctl enable forward-it-relay
if [[ "$auto_update" == true ]]; then
  timer_attempted=true
  systemctl enable --now forward-it-relay-update.timer
fi
service_touched=true
# frps owns one dual-stack tunnel socket. Public ports open on demand.
relay_ready() {
  local main sockets child socket
  systemctl is-active --quiet "$service" || return 1
  main="$(systemctl show -p MainPID --value "$service")" || return 1
  [[ "$main" =~ ^[1-9][0-9]*$ ]] || return 1
  sockets="$(ss -H -6 -ltnpe "sport = :$tunnel")" || return 1
  while read -r child; do
    [[ "$child" =~ ^[0-9]+$ ]] || continue
    while IFS= read -r socket; do
      if [[ "$socket" == *"pid=$child,"* && "$socket" == *v6only:0* ]]; then return 0; fi
    done <<< "$sockets"
  done < <(ps --ppid "$main" -o pid=)
  return 1
}
ready=false
if systemctl restart --no-block "$service"; then
  for attempt in {1..30}; do
    if relay_ready; then ready=true; break; fi
    sleep 0.5
  done
fi
if ! $ready; then
  echo "Relay did not start listening on dual-stack TCP port $tunnel." >&2
  journalctl -u "$service" -n 30 --no-pager >&2 || true
  exit 1
fi
if [[ "$upgrade" == true ]]; then
  echo 'Upgraded and restarted forward-it-relay (existing keys and pairing preserved).'
else
  echo 'Installed and started forward-it-relay.'
  echo 'Open the configured tunnel TCP port and public forwarding ports in the VPS and provider firewalls.'
  if [[ -f /var/lib/forward-it/relay/pairing.json ]]; then
    echo 'Private pairing file: /var/lib/forward-it/relay/pairing.json'
  fi
fi
exit 0

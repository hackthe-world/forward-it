#!/usr/bin/env bash
# Forward It headless client, invoked through Forward-It-Linux.sh --headless.
# frpc: frp 0.72.0 with mandatory hybrid ML-KEM TLS; see installed LICENSE-frp.
set -euo pipefail

pairing=""
forwards=""
application="Home server"
uninstall=false
auto_update=false
protocols=()
mappings=()
usage() {
  cat <<'HELP'
Usage: sudo bash Forward-It-Linux.sh --headless --pairing pairing.json [options]

  --name NAME                  Application name (default: Home server)
  --tcp PUBLIC=IP:PORT        Add a TCP port mapping; repeat for more ports
  --udp PUBLIC=IP:PORT        Add a UDP port mapping; repeat for more ports
  --both PUBLIC=IP:PORT       Forward the same public port over TCP and UDP
  --forwards FILE             Import a complete forwards.json instead
  --auto-update               Enable the daily update timer
  --no-auto-update            Keep manual updates (default)
  --uninstall                 Remove the service and binaries; preserve settings

Examples:
  --tcp 20000=127.0.0.1:8080 --udp 20001=192.168.1.20:2456
  --both '20002=[::1]:7777'

Mappings use the IP of the service as seen from this headless server. The relay
must allow their public ports. Supplying mappings or --forwards replaces this
client's saved mappings. Omit both during an update to preserve existing rules.
A first installation requires --pairing. Updates can reuse the saved pairing.
Public connections use the VPS's IPv4/IPv6 addresses. No inbound home-router
ports are required; the home server connects out to the VPS. The VPS operator
can still see the home server's connection source address.
HELP
}
while (( $# )); do
  case "$1" in
    --help|-h) usage; exit 0 ;;
    --uninstall) uninstall=true; shift ;;
    --auto-update) auto_update=true; shift ;;
    --no-auto-update) auto_update=false; shift ;;
    --pairing|--forwards|--name|--tcp|--udp|--both)
      (( $# >= 2 )) || { usage >&2; exit 1; }
      case "$1" in
        --pairing) pairing="$2" ;;
        --forwards) forwards="$2" ;;
        --name) application="$2" ;;
        --tcp|--udp|--both) protocols+=("${1#--}"); mappings+=("$2") ;;
      esac
      shift 2 ;;
    *) echo "Unknown argument: $1" >&2; usage >&2; exit 1 ;;
  esac
done
[[ "$(uname -s)" == Linux ]] || { echo 'This client requires Linux.' >&2; exit 1; }
(( EUID == 0 )) || { echo 'Run the installer with sudo or as root.' >&2; exit 1; }
for tool in systemctl install getent useradd mktemp; do
  command -v "$tool" >/dev/null || { echo "Missing required tool: $tool" >&2; exit 1; }
done
root=/var/lib/forward-it-agent
state="$root/agent"
binaries=/opt/forward-it-agent
unit=/etc/systemd/system/forward-it-agent.service
update_service=/etc/systemd/system/forward-it-agent-update.service
update_timer=/etc/systemd/system/forward-it-agent-update.timer
if [[ "$uninstall" == true ]]; then
  [[ -f "$unit" ]] || { echo 'No headless Forward It service was found.' >&2; exit 1; }
  if [[ -f "$update_timer" ]]; then
    systemctl disable --now forward-it-agent-update.timer || true
  fi
  systemctl disable --now forward-it-agent
  rm -f "$unit" "$update_service" "$update_timer" "$binaries/forwarditd" "$binaries/frpc" "$binaries/LICENSE-frp" "$binaries/update-settings.json"
  rmdir "$binaries"
  systemctl daemon-reload
  echo "Removed the headless client. Private settings remain in $state."
  exit 0
fi
[[ -z "$forwards" || ${#mappings[@]} == 0 ]] || { echo 'Use either --forwards or port mapping options.' >&2; exit 1; }
if [[ -z "$pairing" && -f "$state/pairing.json" ]]; then pairing="$state/pairing.json"; fi
[[ -f "$pairing" ]] || { echo 'Provide the private pairing.json from your relay with --pairing.' >&2; exit 1; }
if [[ -n "$forwards" && ! -f "$forwards" ]]; then echo 'The forwarding configuration file was not found.' >&2; exit 1; fi
systemctl show-environment >/dev/null
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
payload="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
if [[ ! -x "$payload/forwarditd" || ! -x "$payload/frpc" ]]; then
  echo 'Run the installer through Forward-It-Linux.sh --headless.' >&2
  exit 1
fi
[[ -f "$payload/LICENSE-frp" ]] || { echo 'Missing bundled frp license. Download the complete Forward-It-Linux.sh installer.' >&2; exit 1; }
"$payload/forwarditd" agent init --dir "$scratch/agent" --pairing "$pairing"
install -m 0600 "$pairing" "$scratch/agent/pairing.json"
if [[ -f "$state/update-token" ]]; then
  install -m 0600 "$state/update-token" "$scratch/agent/update-token"
fi
if [[ -n "$forwards" ]]; then
  install -m 0600 "$forwards" "$scratch/agent/forwards.json"
elif (( ${#mappings[@]} )); then
  command -v od >/dev/null || { echo 'Missing required tool: od' >&2; exit 1; }
  id="app-$(od -An -N8 -tx1 /dev/urandom | tr -d ' \n')"
  json_string() {
    local value="$1"
    value="${value//\\/\\\\}"; value="${value//\"/\\\"}"
    value="${value//$'\n'/\\n}"; value="${value//$'\r'/\\r}"; value="${value//$'\t'/\\t}"
    printf '"%s"' "$value"
  }
  {
    printf '{"proxies":['
    count=0
    for index in "${!mappings[@]}"; do
      value="${mappings[$index]}"
      [[ "$value" == *=* ]] || { echo 'Mappings must use PUBLIC=IP:PORT.' >&2; exit 1; }
      public="${value%%=*}"; target="${value#*=}"; local_port="${target##*:}"; ip="${target%:*}"
      [[ "$public" =~ ^[0-9]{1,5}$ && "$local_port" =~ ^[0-9]{1,5}$ && "$target" == *:* ]] || { echo 'Enter numeric public and target ports.' >&2; exit 1; }
      if [[ "$ip" == \[*\] ]]; then ip="${ip:1:${#ip}-2}"; elif [[ "$ip" == *:* ]]; then echo 'Put IPv6 targets in brackets, for example 20000=[::1]:8080.' >&2; exit 1; fi
      [[ "$ip" =~ ^[0-9a-fA-F:.]+$ ]] || { echo 'Targets must be IPv4 or IPv6 addresses.' >&2; exit 1; }
      choices=("${protocols[$index]}")
      if [[ "${protocols[$index]}" == both ]]; then choices=(tcp udp); fi
      for protocol in "${choices[@]}"; do
        (( count == 0 )) || printf ','
        (( count += 1 ))
        (( count <= 64 )) || { echo 'Use at most 64 protocol/port mappings.' >&2; exit 1; }
        printf '{"name":"%s-%s","type":"%s","localIP":"%s","localPort":%d,"remotePort":%d,"annotations":{"forward-it/application-id":"%s","forward-it/application-name":' \
          "$id" "$count" "$protocol" "$ip" "$((10#$local_port))" "$((10#$public))" "$id"
        json_string "$application"
        printf '}}'
      done
    done
    printf ']}\n'
  } > "$scratch/agent/forwards.json"
elif [[ -f "$state/forwards.json" ]]; then
  install -m 0600 "$state/forwards.json" "$scratch/agent/forwards.json"
fi
# The daemon validates the complete configuration before changing the running client.
"$payload/forwarditd" agent init --dir "$scratch/agent" --pairing "$scratch/agent/pairing.json"
if ! getent passwd forward-it-agent >/dev/null; then
  useradd --system --user-group --no-create-home --home-dir /nonexistent forward-it-agent
fi
install -d -o root -g root -m 0755 "$root" "$binaries"
service=forward-it-agent
timer="$service-update.timer"
files=("$binaries/forwarditd" "$binaries/frpc" "$binaries/LICENSE-frp" "$unit")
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
    echo 'Headless installation failed. Check the error above and the service logs.' >&2
  elif [[ -n "$previous" ]]; then
    rm -rf "$previous"
  fi
  if ! $keep_backup; then rm -rf "$backup_bins"; fi
  rm -rf "$staged" "$scratch"
}
keep_backup=false
trap cleanup EXIT
staged="$(mktemp -d "$root/agent.stage.XXXXXXXX")"
cp -a "$scratch/agent/." "$staged/"
chown -R forward-it-agent:forward-it-agent "$staged"
chmod 0700 "$staged"
backup_bins="$(mktemp -d "$binaries/.backup.XXXXXX")"
for file in "${files[@]}"; do
  if [[ -e "$file" || -L "$file" ]]; then cp -a "$file" "$backup_bins/"; fi
done
for binary in forwarditd frpc; do
  install -m 0755 "$payload/$binary" "$backup_bins/$binary.new"
done
if $was_running; then
  service_touched=true
  systemctl stop "$service"
fi
files_touched=true
for binary in forwarditd frpc; do
  mv -f "$backup_bins/$binary.new" "$binaries/$binary"
done
install -m 0644 "$payload/LICENSE-frp" "$binaries/LICENSE-frp"
cat > "$scratch/unit" <<'UNIT'
[Unit]
Description=Forward It headless client
Wants=network-online.target
After=network-online.target

[Service]
User=forward-it-agent
Group=forward-it-agent
ExecStart=/opt/forward-it-agent/forwarditd agent run --dir /var/lib/forward-it-agent/agent
Restart=on-failure
RestartSec=3s
TimeoutStopSec=15s
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
ReadWritePaths=/var/lib/forward-it-agent/agent

[Install]
WantedBy=multi-user.target
UNIT
install -m 0644 "$scratch/unit" "$unit"
if [[ "$auto_update" == true ]]; then
  printf '%s\n' '{"autoUpdate":true}' > /opt/forward-it-agent/update-settings.json
  cat > "$scratch/update.service" <<'UNIT'
[Unit]
Description=Update Forward It headless client
Wants=network-online.target
After=network-online.target

[Service]
Type=oneshot
ExecStart=/opt/forward-it-agent/forwarditd update apply --scheduled --component headless
TimeoutStartSec=5min
PrivateTmp=yes
UNIT
  cat > "$scratch/update.timer" <<'UNIT'
[Unit]
Description=Check for Forward It headless client updates daily

[Timer]
OnBootSec=15min
OnUnitActiveSec=24h
RandomizedDelaySec=1h
Persistent=true

[Install]
WantedBy=timers.target
UNIT
  install -m 0644 "$scratch/update.service" "$update_service"
  install -m 0644 "$scratch/update.timer" "$update_timer"
fi
if [[ -d "$state" ]]; then
  previous="$(mktemp -d "$root/agent.previous.XXXXXXXX")"; rmdir "$previous"; mv "$state" "$previous"
fi
swapped=true
mv "$staged" "$state"
systemctl daemon-reload
enable_attempted=true
systemctl enable forward-it-agent
if [[ "$auto_update" == true ]]; then
  timer_attempted=true
  systemctl enable --now forward-it-agent-update.timer
fi
service_touched=true
systemctl restart forward-it-agent
ready=false
for attempt in {1..20}; do
  if "$binaries/forwarditd" desktop request --dir "$state" --method status <<< '{}' >/dev/null 2>&1; then ready=true; break; fi
  sleep 0.5
done
[[ "$ready" == true ]] || { echo 'The client did not start. See journalctl -u forward-it-agent.' >&2; exit 1; }
systemctl is-active --quiet forward-it-agent
echo 'Installed and started the headless Forward It client.'
echo 'The home server connects out to the relay. Share the VPS endpoint, not the home IP.'
echo "Private configuration: $state"
echo 'Use journalctl -u forward-it-agent to inspect connection and forwarding errors.'
exit 0

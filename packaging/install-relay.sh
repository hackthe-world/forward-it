#!/usr/bin/env bash
set -euo pipefail

payload="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
configuration=""
relay_host=""
tunnel=7000
ports=20000-20100
bind_address="::"
usage() {
  echo 'Usage: sudo bash install-relay.sh --config /path/to/export'
  echo '   or: sudo bash install-relay.sh --host relay.example.com [--tunnel-port 7000] [--ports 20000-20100] [--bind ::]'
}
while (( $# )); do
  case "$1" in
    --help|-h) usage; exit 0 ;;
    --config|--host|--tunnel-port|--ports|--bind)
      if (( $# < 2 )); then usage >&2; exit 1; fi
      case "$1" in
        --config) configuration="$2" ;;
        --host) relay_host="$2" ;;
        --tunnel-port) tunnel="$2" ;;
        --ports) ports="$2" ;;
        --bind) bind_address="$2" ;;
      esac
      shift 2 ;;
    *) usage >&2; exit 1 ;;
  esac
done
if (( EUID != 0 )); then
  echo 'Run the relay installer as root, for example with sudo bash install-relay.sh.' >&2
  exit 1
fi
if [[ -z "$configuration" && -z "$relay_host" || -n "$configuration" && -n "$relay_host" ]]; then
  usage >&2
  exit 1
fi
for tool in systemctl install getent useradd; do
  command -v "$tool" >/dev/null || { echo "Missing required tool: $tool" >&2; exit 1; }
done
for binary in forwarditd frps; do
  [[ -x "$payload/$binary" ]] || { echo "Run this script from the extracted Linux archive. Missing $binary." >&2; exit 1; }
done
[[ -f "$payload/forward-it-relay.service" ]] || { echo 'Missing relay service unit.' >&2; exit 1; }
systemctl show-environment >/dev/null
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
if [[ -n "$relay_host" ]]; then
  "$payload/forwarditd" relay init --dir "$scratch/relay" --host "$relay_host" \
    --tunnel-port "$tunnel" --ports "$ports" --bind "$bind_address"
  configuration="$scratch/relay"
else
  configuration="$(cd -- "$configuration" && pwd)"
fi
"$payload/forwarditd" relay check --dir "$configuration"
if ! getent passwd forward-it >/dev/null; then
  useradd --system --user-group --no-create-home forward-it
fi
install -d -m 0755 /opt/forward-it
install -d -o forward-it -g forward-it -m 0700 /var/lib/forward-it
staged="$(mktemp -d /var/lib/forward-it/relay.stage.XXXXXX)"
previous=""
was_running=false
swapped=false
cleanup() {
  local result=$?
  if (( result != 0 )); then
    if [[ "$swapped" == true ]]; then
      rm -rf /var/lib/forward-it/relay
      if [[ -n "$previous" ]]; then mv "$previous" /var/lib/forward-it/relay; fi
    fi
    if [[ "$was_running" == true ]]; then systemctl restart forward-it-relay || true; fi
    echo 'Relay installation failed. Check the error above and the service logs.' >&2
  elif [[ -n "$previous" ]]; then
    rm -rf "$previous"
  fi
  rm -rf "$staged" "$scratch"
}
trap cleanup EXIT
for file in frps.json relay.pem relay.key; do
  install -o forward-it -g forward-it -m 0600 "$configuration/$file" "$staged/$file"
done
if [[ -f "$configuration/pairing.json" ]]; then
  install -o forward-it -g forward-it -m 0600 "$configuration/pairing.json" "$staged/pairing.json"
fi
chown forward-it:forward-it "$staged"
if systemctl is-active --quiet forward-it-relay; then
  was_running=true
  systemctl stop forward-it-relay
fi
for binary in forwarditd frps; do
  install -m 0755 "$payload/$binary" "/opt/forward-it/$binary.new"
  mv -f "/opt/forward-it/$binary.new" "/opt/forward-it/$binary"
done
install -m 0644 "$payload/forward-it-relay.service" /etc/systemd/system/forward-it-relay.service
if [[ -d /var/lib/forward-it/relay ]]; then
  previous="$(mktemp -d /var/lib/forward-it/relay.previous.XXXXXX)"
  rmdir "$previous"
  mv /var/lib/forward-it/relay "$previous"
fi
swapped=true
mv "$staged" /var/lib/forward-it/relay
systemctl daemon-reload
systemctl enable forward-it-relay
systemctl restart forward-it-relay
systemctl is-active --quiet forward-it-relay
echo 'Installed and started forward-it-relay.'
echo 'Open the configured tunnel TCP port and public forwarding ports in the VPS and provider firewalls.'
if [[ -f /var/lib/forward-it/relay/pairing.json ]]; then
  echo 'Private pairing file: /var/lib/forward-it/relay/pairing.json'
fi

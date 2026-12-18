#!/usr/bin/env bash
# Forward It universal Linux installer. Detects the CPU and whether a display
# manager is present, then installs the desktop app or the headless client.
set -euo pipefail

mode=""
uninstall=false
user_install=false
headless_only_option=false
headless_args=()
update_args=()

usage() {
  cat <<'HELP'
Usage: bash Forward-It-Linux.sh [options]

Installs the Forward It desktop app when a display manager is present, or the
headless client when none is detected. Linux x86_64 and ARM64 are bundled.

Modes:
  --desktop                    Install the desktop app
  --headless                   Install the headless client (systemd service)
  --user                       Install the desktop app for the current user only

Headless options:
  --pairing FILE               Private pairing.json from your relay
  --forwards FILE              Import a complete forwards.json instead of mappings
  --name NAME                  Application name (default: Home server)
  --tcp PUBLIC=IP:PORT         Add a TCP port mapping; repeat for more ports
  --udp PUBLIC=IP:PORT         Add a UDP port mapping; repeat for more ports
  --both PUBLIC=IP:PORT        Forward the same public port over TCP and UDP

Other:
  --auto-update                Enable automatic updates (headless or per-user)
  --no-auto-update             Keep manual updates (default)
  --uninstall                  Remove the installed client while preserving settings
  --help, -h                   Show this help

Automatic mode selects headless when headless options are supplied and desktop
when --user is supplied. Otherwise it checks for a graphical display manager.
As root on Debian/Ubuntu, desktop installs use apt with the bundled .deb.
Otherwise, run as your desktop user or pass --user for a per-user install.
HELP
}

while (( $# )); do
  case "$1" in
    --help|-h) usage; exit 0 ;;
    --desktop)
      [[ -z "$mode" || "$mode" == desktop ]] || { echo 'Use either --desktop or --headless, not both.' >&2; exit 1; }
      mode=desktop; shift ;;
    --headless)
      [[ -z "$mode" || "$mode" == headless ]] || { echo 'Use either --desktop or --headless, not both.' >&2; exit 1; }
      mode=headless; shift ;;
    --user) user_install=true; shift ;;
    --uninstall) uninstall=true; headless_args+=(--uninstall); shift ;;
    --auto-update|--no-auto-update) update_args+=("$1"); headless_args+=("$1"); shift ;;
    --pairing|--forwards|--name|--tcp|--udp|--both)
      (( $# >= 2 )) || { usage >&2; exit 1; }
      headless_only_option=true
      headless_args+=("$1" "$2")
      shift 2 ;;
    *) echo "Unknown argument: $1" >&2; usage >&2; exit 1 ;;
  esac
done

[[ "$(uname -s)" == Linux ]] || { echo 'This installer requires Linux.' >&2; exit 1; }
if [[ -n "$mode" && "$mode" == desktop && "$headless_only_option" == true ]]; then
  echo 'Headless options cannot be combined with --desktop.' >&2; exit 1
fi
if [[ "$mode" == headless && "$user_install" == true ]]; then
  echo '--user applies only to the desktop app and cannot be combined with --headless.' >&2; exit 1
fi

case "$(uname -m)" in
  x86_64|amd64) arch=amd64 ;;
  aarch64|arm64) arch=arm64 ;;
  *) echo 'Supported CPUs: x86_64 and ARM64.' >&2; exit 1 ;;
esac

has_display_manager() {
  if [[ -n "${DISPLAY:-}" || -n "${WAYLAND_DISPLAY:-}" ]]; then
    return 0
  fi
  command -v systemctl >/dev/null 2>&1 || return 1
  local default
  default="$(systemctl get-default 2>/dev/null || true)"
  if [[ "$default" == graphical.target ]]; then
    return 0
  fi
  local unit
  for unit in display-manager.service gdm.service gdm3.service lightdm.service sddm.service xdm.service lxdm.service ly.service greetd.service; do
    if systemctl is-enabled --quiet "$unit" 2>/dev/null || systemctl is-active --quiet "$unit" 2>/dev/null; then
      return 0
    fi
  done
  return 1
}

if [[ -z "$mode" ]]; then
  if [[ "$headless_only_option" == true ]]; then
    mode=headless
  elif [[ "$user_install" == true ]]; then
    mode=desktop
  elif has_display_manager; then
    mode=desktop
  else
    mode=headless
  fi
fi

if [[ "$mode" == headless ]]; then
  (( EUID == 0 )) || { echo 'The headless client requires root. Run the installer with sudo or as root.' >&2; exit 1; }
fi

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
payload=""
line=0
found=false
while IFS= read -r text; do
  (( line += 1 ))
  text="${text%$'\r'}"
  if [[ "$text" == '__FORWARD_IT_LINUX_PAYLOAD__' ]]; then found=true; break; fi
done < "${BASH_SOURCE[0]}"
if [[ "$found" == true ]]; then
  for tool in tail base64 tar; do command -v "$tool" >/dev/null || { echo "Missing required tool: $tool" >&2; exit 1; }; done
  tail -n "+$((line + 1))" -- "${BASH_SOURCE[0]}" | base64 --decode | tar --no-same-owner -xz -C "$scratch" "$arch"
  payload="$scratch/$arch"
elif [[ -f "$script_dir/$arch/install.sh" ]]; then
  payload="$script_dir/$arch"
elif [[ -f "$script_dir/install.sh" && -f "$script_dir/forward-it" ]]; then
  payload="$script_dir"
else
  echo 'Run the release Forward-It-Linux.sh installer.' >&2; exit 1
fi
[[ -f "$payload/VERSION" ]] || { echo 'The installer payload is incomplete.' >&2; exit 1; }

is_debian_family() {
  if [[ -f /etc/debian_version ]]; then
    return 0
  fi
  if [[ -f /etc/os-release ]]; then
    local id="" like=""
    while IFS='=' read -r key value; do
      value="${value%\"}"; value="${value#\"}"
      case "$key" in
        ID) id="$value" ;;
        ID_LIKE) like="$value" ;;
      esac
    done < /etc/os-release
    [[ " $id $like " == *" debian "* || " $id $like " == *" ubuntu "* ]]
    return
  fi
  return 1
}

install_desktop() {
  if [[ "$uninstall" == true ]]; then
    if [[ "$user_install" != true && EUID == 0 ]] && command -v dpkg >/dev/null 2>&1 && dpkg -s forward-it >/dev/null 2>&1; then
      command -v apt-get >/dev/null || { echo 'Missing required tool: apt-get' >&2; exit 1; }
      apt-get remove -y forward-it
      echo 'Removed the Forward It desktop package. Saved relay settings and forwards remain.'
      return 0
    fi
    if [[ -x "$payload/uninstall.sh" || -f "$payload/uninstall.sh" ]]; then
      bash "$payload/uninstall.sh"
      return 0
    fi
    echo 'No desktop uninstaller was found in this payload.' >&2
    exit 1
  fi

  if [[ "$user_install" == true ]]; then
    bash "$payload/install.sh" "${update_args[@]}"
    return 0
  fi

  if (( EUID == 0 )) && is_debian_family && command -v apt-get >/dev/null 2>&1 && command -v dpkg-deb >/dev/null 2>&1; then
    deb="$scratch/Forward-It-Linux-$arch.deb"
    bash "$payload/build-deb.sh" "$payload" "$deb" "$arch"
    DEBIAN_FRONTEND=noninteractive apt-get install -y --allow-downgrades "$deb"
    return 0
  fi
  if (( EUID == 0 )); then
    echo 'System desktop installation is supported on Debian/Ubuntu with apt. Run as your desktop user with --user to install per-user.' >&2
    exit 1
  fi
  bash "$payload/install.sh" "${update_args[@]}"
}

if [[ "$mode" == desktop ]]; then
  install_desktop
else
  [[ -f "$payload/install-agent.sh" ]] || { echo 'Missing headless installer in payload.' >&2; exit 1; }
  bash "$payload/install-agent.sh" "${headless_args[@]}"
fi
exit 0

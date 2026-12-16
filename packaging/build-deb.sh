#!/usr/bin/env bash
# Build the Forward It desktop .deb from a staged Linux desktop payload.
set -euo pipefail

payload="${1:?Pass the desktop payload directory}"
output="${2:?Pass the output .deb path}"
arch="${3:?Pass the Debian architecture (amd64 or arm64)}"
case "$arch" in
  amd64|arm64) ;;
  *) echo "Unsupported Debian architecture: $arch" >&2; exit 1 ;;
esac
command -v dpkg-deb >/dev/null || { echo 'Missing required tool: dpkg-deb' >&2; exit 1; }
[[ -f "$payload/space.inds.ForwardIt.desktop" ]] || { echo 'Missing desktop entry file.' >&2; exit 1; }
[[ -f "$payload/VERSION" ]] || { echo 'Missing payload VERSION file.' >&2; exit 1; }
version="$(tr -d ' \t\r\n' < "$payload/VERSION")"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Invalid payload version: $version" >&2; exit 1; }

scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
deb="$scratch/deb"
install -d "$deb/DEBIAN" "$deb/opt/forward-it" "$deb/usr/share/applications"
cp -a "$payload/." "$deb/opt/forward-it/"
for helper in frps forward-it-relay.service install-relay.sh install-agent.sh build-deb.sh space.inds.ForwardIt.desktop VERSION; do
  rm -f "$deb/opt/forward-it/$helper"
done
install -m 0644 "$payload/space.inds.ForwardIt.desktop" "$deb/usr/share/applications/"
cat > "$deb/DEBIAN/control" <<CONTROL
Package: forward-it
Version: $version
Section: net
Priority: optional
Architecture: $arch
Maintainer: Forward It <forward-it@users.noreply.github.com>
Depends: libc6 (>= 2.39), libgl1, libegl1, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, xdg-utils, xdg-desktop-portal, openssh-client
Description: Desktop TCP and UDP forwarding via a self-hosted relay
CONTROL
mkdir -p "$(dirname -- "$output")"
rm -f -- "$output"
dpkg-deb --root-owner-group --build "$deb" "$output"

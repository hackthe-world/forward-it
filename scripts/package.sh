#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
case "$(uname -s)/$(uname -m)" in
  Linux/x86_64) arch=amd64; frp_sha=1d9875210972a5d1a62b2dc4c48df45ab0af05d3ca1b5e494a014428259df803 ;;
  Linux/aarch64) arch=arm64; frp_sha=8edf590b0c396fa42f9c147121a76af83cfc2002b08f5aef0ea1008c43482019 ;;
  *) echo "Build on Linux x86_64 or ARM64." >&2; exit 1 ;;
esac
frp_version=0.71.1
name="forward-it-linux-$arch"
frp="frp_${frp_version}_linux_$arch"
scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
mkdir -p "$scratch/$name" dist
curl --fail --silent --show-error --location --retry 2 \
  "https://github.com/fatedier/frp/releases/download/v${frp_version}/${frp}.tar.gz" \
  --output "$scratch/$frp.tar.gz"
printf '%s  %s\n' "$frp_sha" "$scratch/$frp.tar.gz" | sha256sum -c -
tar -xzf "$scratch/$frp.tar.gz" -C "$scratch"

target="$(rustc -vV | sed -n 's/^host: //p')"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/desktop/target}"
cargo build --locked --release --manifest-path desktop/Cargo.toml --target "$target"
CGO_ENABLED=0 go build -trimpath -o "$scratch/$name/forwarditd" ./cmd/forwarditd
install -m 0755 "$CARGO_TARGET_DIR/$target/release/forward-it" "$scratch/$frp/frpc" "$scratch/$frp/frps" "$scratch/$name/"
install -m 0644 "$scratch/$frp/LICENSE" "$scratch/$name/LICENSE-frp"
install -m 0644 README.md packaging/forward-it-relay.service "$scratch/$name/"
tar -czf "dist/$name.tar.gz.new" -C "$scratch" "$name"
mv -f "dist/$name.tar.gz.new" "dist/$name.tar.gz"

if command -v dpkg-deb >/dev/null; then
  deb="$scratch/deb"
  install -d "$deb/DEBIAN" "$deb/opt/forward-it" "$deb/usr/share/applications"
  cp -a "$scratch/$name/." "$deb/opt/forward-it/"
  install -m 0644 packaging/space.inds.ForwardIt.desktop "$deb/usr/share/applications/"
  cat > "$deb/DEBIAN/control" <<CONTROL
Package: forward-it
Version: 0.3.1
Section: net
Priority: optional
Architecture: $arch
Maintainer: Forward It <forward-it@users.noreply.github.com>
Depends: libc6 (>= 2.39), libgl1, libegl1, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, xdg-utils, xdg-desktop-portal
Description: Desktop TCP and UDP forwarding via a self-hosted relay
CONTROL
  dpkg-deb --root-owner-group --build "$deb" "dist/forward-it_0.3.1_$arch.deb"
fi

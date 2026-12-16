#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
case "$(uname -s)/$(uname -m)" in
  Linux/x86_64) arch=amd64 ;;
  Linux/aarch64) arch=arm64 ;;
  *) echo "Build on Linux x86_64 or ARM64." >&2; exit 1 ;;
esac
name="forward-it-linux-$arch"
scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
mkdir -p "$scratch/$name" dist
scripts/build-frp.sh "$scratch/$name"

target="$(rustc -vV | sed -n 's/^host: //p')"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/desktop/target}"
cargo build --locked --release --manifest-path desktop/Cargo.toml --target "$target"
CGO_ENABLED=0 go build -trimpath -o "$scratch/$name/forwarditd" ./cmd/forwarditd
for server_arch in amd64 arm64; do
  CGO_ENABLED=0 GOOS=linux GOARCH="$server_arch" go build -trimpath \
    -o "$scratch/$name/relay-payload/$server_arch/forwarditd" ./cmd/forwarditd
done
install -m 0755 "$CARGO_TARGET_DIR/$target/release/forward-it" "$scratch/$name/"
install -m 0755 packaging/install.sh packaging/uninstall.sh packaging/install-relay.sh "$scratch/$name/"
install -m 0644 README.md packaging/forward-it-relay.service "$scratch/$name/"
tar -czf "dist/$name.tar.gz.new" -C "$scratch" "$name"
mv -f "dist/$name.tar.gz.new" "dist/$name.tar.gz"

if command -v dpkg-deb >/dev/null; then
  deb="$scratch/deb"
  install -d "$deb/DEBIAN" "$deb/opt/forward-it" "$deb/usr/share/applications"
  cp -a "$scratch/$name/." "$deb/opt/forward-it/"
  rm "$deb/opt/forward-it/frps" "$deb/opt/forward-it/forward-it-relay.service" "$deb/opt/forward-it/install-relay.sh"
  install -m 0644 packaging/space.inds.ForwardIt.desktop "$deb/usr/share/applications/"
  cat > "$deb/DEBIAN/control" <<CONTROL
Package: forward-it
Version: 0.5.2
Section: net
Priority: optional
Architecture: $arch
Maintainer: Forward It <forward-it@users.noreply.github.com>
Depends: libc6 (>= 2.39), libgl1, libegl1, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, xdg-utils, xdg-desktop-portal, openssh-client
Description: Desktop TCP and UDP forwarding via a self-hosted relay
CONTROL
  dpkg-deb --root-owner-group --build "$deb" "dist/forward-it_0.5.2_$arch.deb"
fi

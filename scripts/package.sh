#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
case "$(uname -s)/$(uname -m)" in
  Linux/x86_64) arch=amd64 ;;
  Linux/aarch64) arch=arm64 ;;
  *) echo "Build on Linux x86_64 or ARM64." >&2; exit 1 ;;
esac
version="$(sed -n 's/^version = "\(.*\)"/\1/p' desktop/Cargo.toml | head -1)"
[[ -n "$version" ]] || { echo 'Could not read the desktop app version.' >&2; exit 1; }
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
install -m 0755 packaging/install.sh packaging/uninstall.sh packaging/install-relay.sh \
  packaging/install-agent.sh packaging/build-deb.sh "$scratch/$name/"
install -m 0644 README.md packaging/forward-it-relay.service \
  packaging/space.inds.ForwardIt.desktop "$scratch/$name/"
printf '%s\n' "$version" > "$scratch/$name/VERSION"
tar -czf "dist/$name.tar.gz.new" -C "$scratch" "$name"
mv -f "dist/$name.tar.gz.new" "dist/$name.tar.gz"

bash packaging/build-deb.sh "$scratch/$name" "dist/Forward-It-Linux-$arch.deb" "$arch"

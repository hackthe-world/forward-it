#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
if [[ "$(uname -s)" != Linux ]]; then
  echo "Build on a Linux host." >&2
  exit 1
fi

case "$(uname -m)" in
  x86_64)
    arch=amd64
    frp_sha=1d9875210972a5d1a62b2dc4c48df45ab0af05d3ca1b5e494a014428259df803
    ;;
  aarch64)
    arch=arm64
    frp_sha=8edf590b0c396fa42f9c147121a76af83cfc2002b08f5aef0ea1008c43482019
    ;;
  *)
    echo "Forward It supports Linux x86_64 and ARM64." >&2
    exit 1
    ;;
esac

frp_version=0.71.1
frp_package="frp_${frp_version}_linux_${arch}"
name="forward-it-linux-${arch}"
scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
mkdir -p "$scratch/$name" dist

curl --fail --silent --show-error --location --retry 2 \
  "https://github.com/fatedier/frp/releases/download/v${frp_version}/${frp_package}.tar.gz" \
  --output "$scratch/$frp_package.tar.gz"
printf '%s  %s\n' "$frp_sha" "$scratch/$frp_package.tar.gz" | sha256sum -c -
tar -xzf "$scratch/$frp_package.tar.gz" -C "$scratch"

target="${FORWARD_IT_RUST_TARGET:-$(rustc -vV | sed -n 's/^host: //p')}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/cli/target}"
cargo build --locked --release --manifest-path cli/Cargo.toml --target "$target"
CGO_ENABLED=0 go build -trimpath -o "$scratch/$name/forwarditd" ./cmd/forwarditd
install -m 0755 "$CARGO_TARGET_DIR/$target/release/forward-it" \
  "$scratch/$frp_package/frpc" "$scratch/$frp_package/frps" "$scratch/$name/"
install -m 0644 "$scratch/$frp_package/LICENSE" "$scratch/$name/LICENSE-frp"
cp README.md "$scratch/$name/"
cp -r packaging "$scratch/$name/systemd"
tar -czf "dist/$name.tar.gz.new" -C "$scratch" "$name"
mv -f "dist/$name.tar.gz.new" "dist/$name.tar.gz"
printf 'Package: dist/%s.tar.gz\n' "$name"

#!/usr/bin/env bash
set -euo pipefail

repo="$(cd "$(dirname "$0")/.." && pwd)"
output="$(realpath -m "${1:?Pass an output directory}")"
scratch="$(mktemp -d)"
trap 'rm -rf -- "$scratch"' EXIT
curl --fail --silent --show-error --location --retry 2 \
  https://codeload.github.com/fatedier/frp/tar.gz/refs/tags/v0.72.0 \
  --output "$scratch/frp.tar.gz"
printf '%s  %s\n' 20e2249c2b17cb7624317b0a9a0baed06c80c547d27568d18a32c78e46d79230 "$scratch/frp.tar.gz" | sha256sum -c -
tar -xzf "$scratch/frp.tar.gz" -C "$scratch"
cd "$scratch/frp-0.72.0"
git apply "$repo/packaging/frp-pq.patch"
cp "$repo/tests/frp-pq_test.go" pkg/transport/forward_it_pq_test.go
export GOTOOLCHAIN=go1.27.5 CGO_ENABLED=0
go test -tags forwardit_frp_test ./pkg/transport
mkdir -p "$output"
go build -trimpath -tags noweb -ldflags '-s -w' -o "$output/frpc" ./cmd/frpc
go build -trimpath -tags noweb -ldflags '-s -w' -o "$output/frps" ./cmd/frps
# Ship both server CPU payloads with every desktop package.
for arch in amd64 arm64; do
  mkdir -p "$output/relay-payload/$arch"
  GOOS=linux GOARCH="$arch" go build -trimpath -tags noweb -ldflags '-s -w' \
    -o "$output/relay-payload/$arch/frps" ./cmd/frps
done
cp LICENSE "$output/LICENSE-frp"

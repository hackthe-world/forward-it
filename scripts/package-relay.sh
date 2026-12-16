#!/usr/bin/env bash
# Bundle checked static Linux relay binaries (amd64 + arm64) into a standalone .sh installer.
set -euo pipefail

archives=""
output=""
while (( $# )); do
  case "$1" in
    --archives) archives="$2"; shift 2 ;;
    --output) output="$2"; shift 2 ;;
    *) echo "Usage: $0 --archives DIR --output FILE" >&2; exit 1 ;;
  esac
done
[[ -n "$archives" && -n "$output" ]] || { echo "Usage: $0 --archives DIR --output FILE" >&2; exit 1; }

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT

verify_elf() {
  local file="$1" expected="$2"
  local magic endian machine
  magic="$(od -An -tx1 -N4 "$file" | tr -d ' \n')"
  endian="$(od -An -tu1 -j5 -N1 "$file" | tr -d ' \n')"
  machine="$(od -An -tu2 -j18 -N2 "$file" | tr -d ' \n')"
  if [[ "$magic" != "7f454c46" || "$endian" != "1" || "$machine" != "$expected" ]]; then
    echo "Wrong Linux binary architecture ($machine != $expected): $file" >&2
    exit 1
  fi
}

stage="$scratch/payload"
for pair in amd64:62 arm64:183; do
  arch="${pair%%:*}"
  machine="${pair#*:}"
  archive="$archives/forward-it-linux-$arch.tar.gz"
  [[ -f "$archive" ]] || { echo "Missing archive: $archive" >&2; exit 1; }
  extract="$scratch/extract-$arch"
  mkdir -p "$extract" "$stage/$arch"
  tar -xzf "$archive" -C "$extract" \
    "forward-it-linux-$arch/forwarditd" \
    "forward-it-linux-$arch/frps" \
    "forward-it-linux-$arch/forward-it-relay.service" \
    "forward-it-linux-$arch/LICENSE-frp"
  src="$extract/forward-it-linux-$arch"
  verify_elf "$src/forwarditd" "$machine"
  verify_elf "$src/frps" "$machine"
  install -m 0755 "$src/forwarditd" "$src/frps" "$stage/$arch/"
  install -m 0644 "$src/forward-it-relay.service" "$src/LICENSE-frp" "$stage/$arch/"
done

mkdir -p "$(dirname -- "$output")"
{
  cat "$root/packaging/install-relay.sh"
  printf '\n__FORWARD_IT_RELAY_PAYLOAD__\n'
  tar --owner=0 --group=0 --numeric-owner -C "$stage" -cf - amd64 arm64 | gzip -n | base64
} > "$output.new"
chmod 0755 "$output.new"
mv -f "$output.new" "$output"
echo "Created $(basename -- "$output"): Linux x86_64 + ARM64, relay (frps + forwarditd) only"

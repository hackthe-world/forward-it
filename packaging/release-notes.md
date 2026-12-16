Forward It 0.5.2 separates **Client** and **Server (Relay)** downloads on GitHub Releases and on [forward-it.hackthe.world/download](https://forward-it.hackthe.world/download/), shipping a dedicated standalone `Forward-It-Relay-Linux.sh` server installer for Linux x86_64 and ARM64.

### Client downloads

Install on the Windows or Linux machine (or headless home server) running the service you want to forward.

| System | File | Notes |
| --- | --- | --- |
| Windows 10 / 11 (x64) | [`Forward-It-Windows-x64.exe`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/Forward-It-Windows-x64.exe) | Per-user installer (no admin required), auto-updates from GitHub Releases |
| Headless Linux (x86_64 + ARM64) | [`Forward-It-Headless-Linux.sh`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/Forward-It-Headless-Linux.sh) | Standalone static client for home/private servers, no GUI |
| Linux Desktop (x86_64) | [`forward-it_0.5.2_amd64.deb`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/forward-it_0.5.2_amd64.deb) · [`forward-it-linux-amd64.tar.gz`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/forward-it-linux-amd64.tar.gz) | Debian/Ubuntu `.deb` or user-account `bash install.sh` archive |
| Linux Desktop (ARM64) | [`forward-it_0.5.2_arm64.deb`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/forward-it_0.5.2_arm64.deb) · [`forward-it-linux-arm64.tar.gz`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/forward-it-linux-arm64.tar.gz) | Debian/Ubuntu `.deb` or user-account `bash install.sh` archive |

### Server (Relay) downloads

Install on a dual-stack (IPv4 + IPv6) Linux VPS with systemd. You can also install the relay directly from the desktop app’s **Relay setup** tab over SSH.

| System | File | Install |
| --- | --- | --- |
| Linux VPS Relay (x86_64 + ARM64) | [`Forward-It-Relay-Linux.sh`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/Forward-It-Relay-Linux.sh) | `sudo bash Forward-It-Relay-Linux.sh --host relay.example.com --tunnel-port 7000 --ports 20000-20100` |

Pass `--config /path/to/forward-it-relay` to install exported relay files, or `--upgrade` to update `/opt/forward-it` binaries in place while keeping existing certificates and paired clients.

### Verification

Check any download against [`SHA256SUMS`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/SHA256SUMS).

### What’s new in 0.5.2
- **Dedicated server release installer**: `Forward-It-Relay-Linux.sh` bundles static x86_64 and ARM64 relay binaries (`frps`, `forwarditd`, and systemd unit) into one standalone `.sh` script without desktop binaries.
- **Relay auto-updater**: `forwarditd update apply --component relay` now fetches `Forward-It-Relay-Linux.sh` directly while keeping `forward-it-linux-*.tar.gz` backwards-compatible for `v0.5.0`/`v0.5.1` relays.
- **Shorter terminal SSH command**: Desktop **Relay setup**’s copyable `ssh -t` command now downloads and runs `Forward-It-Relay-Linux.sh` directly.

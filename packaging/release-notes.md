Forward It 0.5.2 separates **Client** and **Server (Relay)** downloads on GitHub Releases and on [forward-it.hackthe.world/download](https://forward-it.hackthe.world/download/), shipping one universal Linux installer, desktop `.deb` packages, and a standalone Linux relay installer.

### Client downloads

Install on the Windows or Linux machine (or headless home server) running the service you want to forward.

| System | File | Notes |
| --- | --- | --- |
| Windows 10 / 11 (x64) | [`Forward-It-Windows-x64.exe`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/Forward-It-Windows-x64.exe) | Per-user installer (no admin required), manual updates from GitHub Releases |
| Linux Installer Script (x86_64 + ARM64) | [`Forward-It-Linux.sh`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/Forward-It-Linux.sh) | Detects the distribution, CPU and display manager. Installs the desktop app when a display manager is present (`.deb` through apt on Debian/Ubuntu as root, or a per-user install elsewhere) and the headless system service when none is detected. Supports `--desktop`, `--headless`, `--user`, `--uninstall` and headless pairing/mapping options |
| Linux Desktop App (x86_64) | [`Forward-It-Linux-amd64.deb`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/Forward-It-Linux-amd64.deb) | Debian/Ubuntu desktop package; requires glibc 2.39+ |
| Linux Desktop App (ARM64) | [`Forward-It-Linux-arm64.deb`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/Forward-It-Linux-arm64.deb) | Debian/Ubuntu desktop package; requires glibc 2.39+ |

### Server (Relay) downloads

Install on a dual-stack (IPv4 + IPv6) Linux VPS with systemd. You can also install the relay directly from the desktop app’s **Relay setup** tab over SSH.

| System | File | Install |
| --- | --- | --- |
| Linux VPS Relay (x86_64 + ARM64) | [`Forward-It-Relay.sh`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/Forward-It-Relay.sh) | `sudo bash Forward-It-Relay.sh --host relay.example.com --tunnel-port 7000 --ports 20000-20100` |

Pass `--config /path/to/forward-it-relay` to install exported relay files, or `--upgrade` to update `/opt/forward-it` binaries in place while keeping existing certificates and paired clients.

### Verification

Check any download against [`SHA256SUMS`](https://github.com/hackthe-world/forward-it/releases/download/v0.5.2/SHA256SUMS).

### What’s new in 0.5.2
- **Universal Linux installer**: `Forward-It-Linux.sh` bundles the x86_64 and ARM64 desktop and headless payloads in one script, detects the distribution and display manager, and installs the matching client. Updates reuse the same script.
- **Desktop `.deb` assets**: `Forward-It-Linux-amd64.deb` and `Forward-It-Linux-arm64.deb` are published directly for Linux Desktop App downloads.
- **Dedicated relay installer**: `Forward-It-Relay.sh` bundles the x86_64 and ARM64 relay payloads in one script, and Desktop **Relay setup**’s copyable SSH command uses it directly.
- **Lean release assets**: releases publish exactly the Windows installer, universal Linux installer, both desktop `.deb` packages, the relay installer, and `SHA256SUMS`, with no `.tar.gz` downloads.
- **Tunnel compatibility** requires updating the relay and its agents together. The tunnel and desktop control channel require TLS 1.3 with ML-KEM-1024. Relays with classical certificates need fresh relay setup to generate an ML-DSA-65 certificate, followed by re-pairing each agent.
- **Updates** are manual by default. Desktop checks only report available releases. Review the version and target in **Overview** before downloading and installing, or run `forwarditd update apply`. Automatic updates are opt-in with `--auto-update` for Linux per-user, headless and relay installations. Existing timers require saved consent.

# Forward It

Forward It exposes a TCP or UDP service through a VPS you control. Your machine keeps an outbound tunnel open, and remote clients connect to the VPS's hostname and port. The desktop app is built in Rust and manages a Go background service that uses [frp](https://github.com/fatedier/frp) for the tunnel.

## Desktop app

Get the package for your system from the [latest release](https://github.com/hackthe-world/forward-it/releases/latest). Linux builds support x86_64 and ARM64 and require glibc 2.39+, a graphical session, and a systemd user manager. Install a .deb on compatible distributions, or extract the archive and run `bash install.sh` for a user installation on other distributions. The bundled `uninstall.sh` removes that user installation while preserving relay settings and forwards. The Windows installer targets x64.

1. Open **Forward It** from the application menu. It works locally without an account.
2. To provision a relay, open **Relay setup**, enter the VPS's public hostname and allowed ports, and export the relay files.
3. On the machine running the local service, open **Overview** and import the relay's `pairing.json`. The app starts the background service. Windows prompts for administrator approval when registering it.
4. Add a TCP or UDP forward or start from a service preset, then copy its public address. A **Listening** forward has registered with the relay. The target service must be listening on the configured local address.

In **Port forwards**, edit an existing rule, pause it to stop accepting public traffic, or resume it later. **Overview** shows service uptime, tunnel-engine readiness, and which ports the relay allows. Management runs locally in the desktop app. The [setup guide](https://forward-it.hackthe.world/#setup) fills in every command for your relay hostname, ports and service.

On Linux the background service is enabled for the user's systemd session. On Windows it starts at boot under the Windows Service Control Manager. Closing the desktop app leaves forwards running. The operating-system account that owns the private state directory controls its saved configuration.

## Linux relay

Extract the Linux archive on the VPS and run `sudo bash install-relay.sh --host YOUR_VPS_HOST --tunnel-port 7000 --ports 20000-20100`. The script creates the service account, installs the binaries and systemd unit, validates the configuration, and starts the relay. Retrieve the private `/var/lib/forward-it/relay/pairing.json` to pair the desktop.

If you exported relay settings from the desktop, transfer the export folder and run `sudo bash install-relay.sh --config /path/to/forward-it-relay` instead. On a configuration update, the installer stages files and restores the previous relay configuration if startup fails.

Configure the hostname's DNS A and AAAA records and permit the agent tunnel port plus the public forwarding ports at the VPS firewall. Enable the relay with `systemctl enable --now forward-it-relay`. If you run a service with its own authentication, continue to use it on the public endpoint.

## Build

The GitHub Actions workflow builds the native packages. On Linux, use Go 1.27.5+, Rust 1.95+, curl and archive tools, then run `scripts/package.sh`. On Windows use Go, Rust, PowerShell 7, and NSIS, then run `scripts/package-windows.ps1`.

To publish a release, set the version in `desktop/Cargo.toml` and `scripts/package.sh`, then push a matching tag such as `v0.4.0`. The workflow builds every package, runs the Windows service test and attaches the files and `SHA256SUMS` to a GitHub Release.

The desktop controls the agent through a loopback-only HTTPS API with a pinned certificate and a fresh 256-bit control token on each service start. Both live in the private agent state directory. Requests with browser origins, incorrect Host headers or missing credentials are rejected. Previous account-linked configurations migrate on service startup, preserving the relay and all forwarding rules while dropping retired account fields.

The tunnel binaries are built from checksum-pinned frp v0.72.0 source with `packaging/frp-pq.patch`. Both ends require TLS 1.3 and X25519MLKEM768 hybrid key exchange. Classical-only peers fail the handshake. Go 1.27.5 is pinned for tunnel builds. New relay exports use ML-DSA-65 certificates for post-quantum authentication. Existing Ed25519 relay certificates remain usable with enforced hybrid key exchange. Export and deploy a new relay configuration, then re-pair the agents, to replace an existing certificate.

Upgrade both the VPS package and the desktop to 0.4.0. The app exports relay configuration, certificate, private key and pairing data locally. The operator transfers the relay files to the VPS, installs the systemd service, and opens the VPS firewall as described at https://forward-it.hackthe.world/setup/. Run the bundled `install-relay.sh` on the VPS to install the server.

## Website

The [website](https://forward-it.hackthe.world) is static: the product page at `/`, the setup guide at `/setup/`, downloads at `/download/` and troubleshooting at `/help/`. It's deployed from `web/` as a Cloudflare Worker that serves the files. There is no hosted service or cloud dashboard. The retired `dash.` hostnames redirect to the matching page, and links from older app builds to `/#setup`, `/#downloads` and `/#faq` are forwarded by `legacy.js`.

The home page is built on the [taste-skill](https://github.com/Leonxlnx/taste-skill) page kit in `web/public/assets/`; don't edit those files, write page CSS in `home.css` or `docs.css`. Outfit and DM Mono are self-hosted in `web/public/fonts/` under the SIL Open Font License.

To build and test it, run `bun install --frozen-lockfile`, `bun run build` and `bun test` from `web/`. `bun run deploy` publishes it.

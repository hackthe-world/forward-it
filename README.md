# Forward It

Forward It exposes a TCP or UDP service through a VPS you control. Your machine keeps an outbound tunnel open, and remote clients connect to the VPS's hostname and port. The desktop app is built in Rust and manages a Go background service that uses [frp](https://github.com/fatedier/frp) for the tunnel.

## Desktop app

Get the package for your system from the [latest release](https://github.com/hackthe-world/forward-it/releases/latest). Linux builds support x86_64 and ARM64 and require a graphical session with a systemd user manager. The Windows installer targets x64.

1. Open **Forward It** from the application menu and select **Sign in with Clerk**. The app opens the system browser to complete sign-in.
2. To provision a relay, open **Relay setup**, enter the VPS's public hostname and allowed ports, and export the relay files.
3. On the machine running the local service, open **Forwards**, import the relay's `pairing.json`, and start the background service. Windows prompts for administrator approval when registering the service.
4. Add a TCP or UDP forward or start from a service preset, then copy its public address. A **Listening** forward has registered with the relay. The target service must be listening on the configured local address.

In **Port forwards**, edit an existing rule, pause it to stop accepting public traffic, or resume it later. **Overview** shows service uptime, tunnel-engine readiness, and which ports the relay allows. Management runs locally in the desktop app. The [setup guide](https://forward-it.hackthe.world/#setup) fills in every command for your relay hostname, ports and service.

On Linux the background service is enabled for the user's systemd session. On Windows it starts at boot under the Windows Service Control Manager. Closing the desktop app leaves forwards running. The first Clerk account to pair the agent controls its saved configuration.

## Linux relay

Install the relay archive's `forwarditd` and `frps` together under `/opt/forward-it` on the VPS. Create a system account named `forward-it` and install `forward-it-relay.service` under `/etc/systemd/system/`. Copy the exported relay files into `/var/lib/forward-it/relay` and set ownership to that account. Keep the directory private. The relay key stays on the VPS and the agent only needs the pairing file.

Configure the hostname's DNS A and AAAA records and permit the agent tunnel port plus the public forwarding ports at the VPS firewall. Enable the relay with `systemctl enable --now forward-it-relay`. If you run a service with its own authentication, continue to use it on the public endpoint.

## Build

The GitHub Actions workflow builds the native packages. On Linux, use Go 1.26+, Rust 1.95+, curl and archive tools, then run `scripts/package.sh`. On Windows use Go, Rust, PowerShell 7, and NSIS, then run `scripts/package-windows.ps1`.

To publish a release, set the version in `desktop/Cargo.toml` and `scripts/package.sh`, then push a matching tag such as `v0.3.1`. The workflow builds every package, runs the Windows service test and attaches the files and `SHA256SUMS` to a GitHub Release.

The desktop uses a public Clerk OAuth application with only the `openid` scope. Its exact browser callback is `http://127.0.0.1:48734/callback`. The shipped default is the Forward It development instance. A self-hosted operator can enter another public OAuth Client ID and Discovery URL before pairing. Enable PKCE and register that callback in Clerk. The desktop verifies the ID token before pairing and the Go service verifies the enrolled Clerk subject for every management request.

## Website

The [website](https://forward-it.hackthe.world) is static: the product page at `/`, the setup guide at `/setup/`, downloads at `/download/` and troubleshooting at `/help/`. It's deployed from `web/` as a Cloudflare Worker that serves the files. There is no hosted service or cloud dashboard. The retired `dash.` hostnames redirect to the matching page, and links from older app builds to `/#setup`, `/#downloads` and `/#faq` are forwarded by `legacy.js`.

The home page is built on the [taste-skill](https://github.com/Leonxlnx/taste-skill) page kit in `web/public/assets/`; don't edit those files, write page CSS in `home.css` or `docs.css`. Outfit and DM Mono are self-hosted in `web/public/fonts/` under the SIL Open Font License.

To build and test it, run `bun install --frozen-lockfile`, `bun run build` and `bun test` from `web/`. `bun run deploy` publishes it.

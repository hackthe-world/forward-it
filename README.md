# Forward It

Forward It exposes a TCP or UDP service through a VPS you control. Your machine keeps an outbound tunnel open, and remote clients connect to the VPS's hostname and port. The desktop app is built in Rust and manages a Go background service that uses [frp](https://github.com/fatedier/frp) for the tunnel.

## Desktop app

Get the package for your system from the [latest release](https://github.com/hackthe-world/forward-it/releases/latest). Linux builds support x86_64 and ARM64 and require glibc 2.39+, a graphical session, and a systemd user manager. Install `Forward-It-Linux-<arch>.deb` on compatible Debian/Ubuntu distributions, or run `Forward-It-Linux.sh`, which detects the system and installs the desktop app for the current user on other distributions (or with `--user`). The bundled uninstaller removes that user installation while preserving relay settings and forwards. The Windows x64 installer uses the current user’s LocalAppData folder. For a previous all-users installation, remove that version in Windows Settings first. This one-time removal requires admin approval and preserves the user’s pairing and forwards. After upgrading, select **Start service** in Overview.

1. Open **Forward It** from the application menu. It works locally without an account.
2. Open **Relay setup** and choose **Discover SSH hosts**, or enter `user@hostname`. Check the connection, set the public hostname and ports, review the changes, and select **Install relay and connect this desktop**. Setup installs the relay over SSH and pairs this desktop automatically. Manual file export remains available.
3. If you already have a relay, open **Overview** and import its private `pairing.json` instead. Pairing starts the background agent for your user.
4. Open **Applications**, add an application, then add each required port mapping. Each mapping supports TCP, UDP, or both, with an IPv4 or IPv6 local target. The Valheim preset adds UDP ports 2456–2458 together. Copy the public address for each mapping. A **Listening** forward has registered with the relay. The target service must be listening on the configured local address.

In **Applications**, edit all mappings together, pause or resume the entire application, or remove it. Group changes are validated and saved atomically, so an invalid or conflicting port leaves the previous application untouched. Older single-port forwards appear as individual applications and can be expanded. **Overview** shows service uptime, tunnel-engine readiness, and which ports the relay allows. Management runs locally in the desktop app. The [setup guide](https://forward-it.hackthe.world/#setup) fills in every command for your relay hostname, ports and service.

On Linux the background service is enabled for the user's systemd session. On Windows it starts at sign-in under your own account and stops at sign-out. You can manage its sign-in entry in Windows Startup Apps. Closing the desktop app leaves forwards running. The operating-system account that owns the private state directory controls its saved configuration.

## Headless home servers and server-to-server forwarding

Use a public VPS as the relay and install the headless client on the private/home server. The home server makes an outbound connection, so CGNAT and closed router ports do not require publishing the home IP. Other people connect to the VPS's public IPv4/IPv6 endpoints. The VPS operator still sees the tunnel's source address.

Download the universal `Forward-It-Linux.sh` installer from the release. It detects the distribution, CPU and display manager, installing the desktop app when a display manager is present and the headless client when none is detected. The installer bundles the payloads for x86_64 and ARM64. Headless installs require Linux, Bash, systemd and standard system tools, with no GUI or graphical libraries. Copy the relay's private `pairing.json` to the home server, then run:

```sh
sudo bash Forward-It-Linux.sh --headless --pairing ./pairing.json \
  --name "Home services" \
  --tcp 20000=127.0.0.1:8080 \
  --udp 20001=192.168.1.20:2456 \
  --both '20002=[::1]:7777'
```

Repeat `--tcp`, `--udp` or `--both` for each mapping. Public ports must be in the relay's allowed range. A target can be this server's loopback address or another reachable LAN machine. The installer validates the full configuration before changing the service. Supplying mappings replaces this client's saved mappings; `--forwards ./forwards.json` imports a complete configuration instead. Re-running the installer without either preserves the saved mappings and pairing.

The system service runs as `forward-it-agent` and starts at boot. Private state is under `/var/lib/forward-it-agent/agent`, with binaries in `/opt/forward-it-agent`. Use `journalctl -u forward-it-agent` to check relay connectivity and forwarding errors. Run the same installer with `--headless --uninstall` to remove the service and binaries while preserving private settings.

The relay and headless client are separate roles. On the VPS use `Forward-It-Relay.sh`; on the private server use `Forward-It-Linux.sh --headless`. Keep application authentication enabled on the service you expose, and test through the public endpoint before sharing it.

## Automatic relay setup over SSH

The native Windows and Linux apps read explicit aliases from OpenSSH configuration and `Include` files. Discovery does not scan the network or connect to every host. Select a host or enter `user@hostname` to check its architecture, systemd, and installation access. OpenSSH uses your configured keys, agent, identity files, ports, and jump hosts. Install OpenSSH Client first if it is missing. Password entry is not supported by this version; use key or agent authentication and root or passwordless sudo.

Host-key verification stays enabled. For a new directly reachable host, the app can show an Ed25519 SHA256 fingerprint. Compare it with a trusted provider console before approving it. A changed known key is rejected and must be investigated in OpenSSH. Hosts behind a jump server may need their first host-key verification through OpenSSH.

Every desktop package includes Linux x86_64 and ARM64 relay payloads. Setup uploads the matching binaries and three private server configuration files through SSH, invokes the bundled `install-relay.sh`, and removes the remote staging directory. No GitHub download or account token is needed on the server. The pairing file remains on the desktop. A private recovery export is retained under the Forward It state directory if remote setup or local pairing needs retrying.

The review shows an existing relay and requires separate approval before replacing its certificate, token, and configuration. Other machines then need re-pairing. Automatic setup leaves VPS and provider firewalls under the operator's control. It does not reboot the server or change SSH configuration.

## Linux relay

Download `Forward-It-Relay.sh` on the VPS and run `sudo bash Forward-It-Relay.sh --host YOUR_VPS_HOST --tunnel-port 7000 --ports 20000-20100`. This single installer contains the x86_64 and ARM64 relay binaries, creates the service account, installs the binaries and systemd unit, validates the configuration, and starts the relay. Retrieve the private `/var/lib/forward-it/relay/pairing.json` to pair the desktop.

If you exported relay settings from the desktop, transfer the export folder and run `sudo bash Forward-It-Relay.sh --config /path/to/forward-it-relay` instead. On a configuration update, the installer stages files and restores the previous relay configuration if startup fails.

The relay requires working IPv4 and IPv6 sockets. The tunnel and public TCP/UDP listeners always bind to `::`; IPv4-only configurations are rejected. Installation and startup probe both families and stop if either fails. Configure the hostname's DNS A and AAAA records and permit the agent tunnel port plus the public forwarding ports at the VPS firewall. Enable the relay with `systemctl enable --now forward-it-relay`. If you run a service with its own authentication, continue to use it on the public endpoint.

## Automatic updates

Forward It checks public GitHub Releases (`hackthe-world/forward-it`) and verifies every download against `SHA256SUMS` before applying an update.

- **Desktop app**: Checks on launch and every 30 minutes (plus a manual **Check for updates** button in **Overview**). When automatic updates are enabled (on by default), Windows per-user and Linux user installations download, verify, apply, and relaunch into the newer version automatically. Linux user installs also enable a user timer (`forward-it-desktop-update.timer`). System `.deb` installs verify the package and prompt for `apt` installation.
- **Headless Linux client**: `Forward-It-Linux.sh --headless` enables a daily randomized `forward-it-agent-update.timer` running `/opt/forward-it-agent/forwarditd update apply --component headless`. Existing pairing and port mappings are preserved, and binaries plus configuration roll back automatically if startup fails. Pass `--no-auto-update` to skip the timer.
- **Relay server**: `Forward-It-Relay.sh` enables a daily randomized `forward-it-relay-update.timer` running `/opt/forward-it/forwarditd update apply --component relay` (`Forward-It-Relay.sh --upgrade`). TLS certificates, tokens, and client pairings are preserved, with automatic binary rollback if restart fails. You can also upgrade an existing relay’s binaries in place over SSH from **Relay setup** in the desktop app.
- **Manual CLI**: Run `forwarditd version`, `forwarditd update check`, or `forwarditd update apply --component desktop|headless|relay`.

## Build

The GitHub Actions workflow builds the native packages. On Linux, use Go 1.27.5+, Rust 1.95+, curl and archive tools, then run `scripts/package.sh`. On Windows use Go, Rust, PowerShell 7, and NSIS, then run `scripts/package-windows.ps1`.

For a full release, update the version in the Rust manifest and lockfile and the NSIS installer. Push to main and wait for Desktop packages to pass. Run the Release Linux installers workflow with that run ID to test the universal installer and standalone relay installer on both architectures and publish all packages with SHA256SUMS.

The desktop controls the agent through a loopback-only HTTPS API with a pinned certificate and a fresh 256-bit control token on each service start. Both live in the private agent state directory. Requests with browser origins, incorrect Host headers or missing credentials are rejected. Previous account-linked configurations migrate on service startup, preserving the relay and all forwarding rules while dropping retired account fields.

The tunnel binaries are built from checksum-pinned frp v0.72.0 source with `packaging/frp-pq.patch`. Both ends require TLS 1.3 and X25519MLKEM768 hybrid key exchange. Classical-only peers fail the handshake. Go 1.27.5 is pinned for tunnel builds. New relay exports use ML-DSA-65 certificates for post-quantum authentication. Existing Ed25519 relay certificates remain usable with enforced hybrid key exchange. Export and deploy a new relay configuration, then re-pair the agents, to replace an existing certificate.

Keep the relay and desktop up to date. Use the app’s SSH setup or run `Forward-It-Relay.sh` on the VPS. The app creates the certificate, token, configuration and private pairing data locally, and can install the server and pair this machine in one guided flow. Configure the VPS and provider firewalls as described at https://forward-it.hackthe.world/setup/.

## Website

The [website](https://forward-it.hackthe.world) has four public pages, the product page at `/`, the setup guide at `/setup/`, downloads at `/download/` and troubleshooting at `/help/`. It's deployed from `web/` as a Cloudflare Worker that serves the files. There is no hosted relay or cloud dashboard. The retired `dash.` hostnames redirect to the matching page, and links from older app builds to `/#setup`, `/#downloads` and `/#faq` are forwarded by `legacy.js`.

The home page is built on the [taste-skill](https://github.com/Leonxlnx/taste-skill) page kit in `web/public/assets/`; don't edit those files, write page CSS in `home.css` or `docs.css`. Outfit and DM Mono are self-hosted in `web/public/fonts/` under the SIL Open Font License.

To build and test it, run `bun install --frozen-lockfile`, `bun run build` and `bun test` from `web/`. After `wrangler login`, run `cd web && bun run deploy` from the repository root. Whenever a release asset is renamed, update the download links and redeploy the site.

The build derives Markdown, the sitemap, the search index and the discovery catalogs from the public docs. Each canonical page accepts `Accept: text/markdown` and has an explicit `index.md` URL. Start at [llms.txt](https://forward-it.hackthe.world/llms.txt) or [the agent guide](https://forward-it.hackthe.world/agents.md). Search, WebMCP and the stateless MCP endpoint at `/mcp` are read-only. They cannot access the desktop, pairing files or a relay. Keep search queries free of secrets.

The crawl policy allows search and answering questions and opts out of model training. DNS discovery records under `_agents.forward-it.hackthe.world` are managed separately from the Worker.

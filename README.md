# Forward It

Expose a TCP or UDP service on a Linux machine through a VPS you control. The agent maintains an outbound, encrypted connection to the relay. Players or other remote clients connect to the VPS's public hostname and port. The Linux agent and relay support x86_64 and ARM64.

Forward It uses a Rust CLI and Go services. The services manage [frp](https://github.com/fatedier/frp), the Go reverse proxy that carries the forwarded traffic. Each release archive bundles both frp executables at a pinned version.

## Build

Run `./scripts/package.sh` on Linux with Go 1.24+, Rust 1.95+, curl, and the usual command-line archive tools. The script builds for the host architecture and writes an archive in `dist/`. Keep the four bundled executables together. To build the Rust CLI against musl, install the Rust musl target and its linker, and set `FORWARD_IT_RUST_TARGET` to that target.

To test an extracted package with IPv4 and IPv6 loopback isolated from the host, run `unshare -Urn sh -c 'ip link set lo up && python3 scripts/smoke.py "$1"' smoke /path/to/package`. This requires Linux user namespaces, `ip`, and Python 3.

## Set up the relay

Point a hostname at your VPS using A and AAAA DNS records for dual-stack access. Assign both public address families at the provider and allow the tunnel port and configured forwarding ports through the provider and host firewalls. Open TCP for the tunnel and TCP or UDP for each public service. The default dual-stack bind is `::`. Use `--bind 0.0.0.0` for an IPv4-only VPS.

From the extracted release directory on the VPS:

```sh
./forward-it relay init --host relay.example.com --ports 25565-25566
./forward-it relay run
```

Copy `relay-data/pairing.json` to the machine running the agent over a trusted channel. The pairing file contains the relay token and the certificate the agent will trust. Keep it private and leave `relay.key` on the VPS.

## Pair the agent and add a forward

From the extracted release directory on the Linux machine running the service:

```sh
./forward-it agent init --pairing /path/to/pairing.json
./forward-it agent run
```

Open `http://127.0.0.1:7440` on that machine and sign in as `forward-it`. Get the local password with `./forward-it agent password`. Use `--ui-port` at agent initialization to pick a different loopback port.

You can also manage forwards from another terminal while the agent runs:

```sh
./forward-it agent add minecraft --protocol tcp --local-port 25565 --public-port 25565
./forward-it agent add bedrock --protocol udp --local-port 19132 --public-port 25566
./forward-it agent list
./forward-it agent remove bedrock
```

Forwards default to a destination on `127.0.0.1`. Use `--local-ip` if a service listens on another address. The CLI and UI show relay registration status. The public service still needs to be running, and any player or application authentication belongs to that service. Forward It encrypts the agent-to-relay leg.

## Run with systemd

The archive includes a VPS system unit and a user-level agent unit. For the VPS, place the binaries in `/opt/forward-it` and install the relay unit in `/etc/systemd/system/`. Create a system account named `forward-it`, then initialize the relay as that account and enable the service:

```sh
sudo install -d -m 0700 -o forward-it /var/lib/forward-it
sudo -u forward-it /opt/forward-it/forward-it relay init \
  --dir /var/lib/forward-it/relay --host relay.example.com --ports 25565-25566
sudo systemctl daemon-reload
sudo systemctl enable --now forward-it-relay
```

For the agent, place the binaries in `~/.local/lib/forward-it` and install the agent unit in `~/.config/systemd/user/`. Initialize with `--dir "${XDG_STATE_HOME:-$HOME/.local/state}/forward-it/agent"`, then run `systemctl --user enable --now forward-it-agent`. A user systemd manager must be running for the agent to start, including at boot for headless setups.

Forward It 0.4.1 adds guided relay installation over SSH and multi-port applications to the native Windows and Linux apps.

- **New headless client:** `Forward-It-Headless-Linux.sh` bundles the static agent for Linux x86_64 and ARM64. Install it on a home server with `--pairing` and repeated `--tcp`, `--udp`, or `--both` mappings. It runs as a dedicated system service without a desktop session, supports LAN and IPv6 targets, and preserves settings on uninstall.
- Discover saved OpenSSH aliases or enter a host, check access, review the installation, and install the relay through `install-relay.sh`. The desktop pairs itself after the remote installation succeeds.
- Both Linux server architectures are bundled with every desktop package. Setup uploads the matching payload instead of requiring a GitHub download on the server.
- An application can own multiple TCP, UDP, or TCP + UDP port mappings. Changes, pause/resume, and removal apply to the application together. Existing forwards remain available as individual applications.
- IPv4 and IPv6 are required for tunnel and public forwarding listeners. Installation and startup verify TCP and UDP socket support for both families and reject single-stack configurations.
- Clerk and account sign-in have been removed. Existing account-linked state migrates to local control authentication while preserving forwarding rules.
- The tunnel engine is built from frp 0.72.0 with Go 1.27.5. Both peers require TLS 1.3 and X25519MLKEM768 hybrid key exchange. Classical-only connections are rejected. New relay exports use ML-DSA-65 certificate signatures.
- Linux desktop installation supports `.deb` packages and `bash install.sh` from the extracted archive. Linux relay installation uses `sudo bash install-relay.sh`.

Upgrade the desktop and relay together. Existing Ed25519 certificates retain their original authentication algorithm until a new relay configuration is exported, deployed, and its pairing file imported. Replacing a relay certificate or token requires re-pairing the other connected machines.

Automatic SSH installation requires OpenSSH key/agent authentication, root or passwordless sudo, and a Linux server with systemd and both IP families enabled. Compare a new SSH host fingerprint with a trusted source before accepting it. Configure public IPv4/IPv6 addresses, DNS, and VPS/provider firewalls separately.

Linux desktop packages require glibc 2.39+, a graphical session, and a systemd user manager. Windows targets x64. Checksums for every package are in `SHA256SUMS`.

Validation includes native Rust and Go tests, real SSH provisioning in an isolated environment, Linux script install/update/rollback, installed Windows service checks, and packaged TCP/UDP traffic over IPv4 and IPv6 with IPv6 targets and multi-port application operations.

For server-to-server forwarding, install the relay on a public VPS and the headless client on the home/private server. Traffic arrives at the VPS and travels through the outbound tunnel to the private service. No home router port forwarding or publishing the home IP is required. The VPS operator still sees the connection source address.

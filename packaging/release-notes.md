Forward It 0.4.2 installs for the current Windows user. Installing, pairing, starting, stopping, updating and uninstalling the new app no longer require administrator privileges.

- On a fresh Windows install, open Forward It from Start. Set up a relay over SSH or import an existing pairing file. The background agent starts when you sign in and keeps forwarding after you close the window. Signing out or shutting down stops forwarding.
- Upgrading from the previous all-users Windows installer requires removing that version in Windows Settings first. Windows needs administrator approval for this one-time step. Your relay pairing and forwards stay in your user profile. Open Overview and select Start service after installing the new version.
- The Windows and Linux desktops share the same setup and application editor. The VPS still needs Linux, systemd, IPv4 and IPv6, and root or passwordless sudo for remote installation.
- For forwarding before login, use the standalone Linux headless client on the private server. It starts at boot. Install the relay on your public VPS separately.

Windows x64, Linux x86_64 and ARM64 packages and the universal headless installer are included. Check downloads against SHA256SUMS.

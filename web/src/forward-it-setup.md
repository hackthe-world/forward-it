---
name: forward-it-setup
description: Plan or troubleshoot a self-hosted Forward It relay, desktop client or headless Linux client. Covers dual-stack networking, pairing and multi-port TCP and UDP mappings.
---

# Set up Forward It

1. Identify the public relay and the machine that can reach the local service. Ask for the OS, CPU, target port, transport and desired public port for each mapping. Use placeholders for private addresses. Never request a pairing file, token, SSH key or relay private key in chat or in a search query.
2. Check the [download list](https://forward-it.hackthe.world/download/index.md) for the matching package and checksum instructions. For an existing relay, use its pairing file locally. Replacing a relay can invalidate every existing pairing.
3. Follow the [setup guide](https://forward-it.hackthe.world/setup/index.md). A new relay requires a Linux VPS with systemd, public IPv4 and IPv6 and matching firewall rules. Use the desktop SSH flow or the Linux relay installer. Verify the host fingerprint through a trusted channel. Confirm the intended machine and changes with the operator before installation or replacement.
4. Choose the desktop app or the headless Linux client on the private side. The headless installer replaces saved mappings when mappings are supplied. List every mapping before changing it. The public port must be in the relay range. Keep application authentication enabled. Tunnel encryption ends at the VPS.
5. Verify the target locally, then test the relay from a separate network over both IP families. Use a protocol-aware client for UDP. A listening status alone does not prove the target answers. Consult [troubleshooting](https://forward-it.hackthe.world/help/index.md) with redacted symptoms.

The public documentation tools can only read pages. They cannot install software, inspect a machine or change a relay.

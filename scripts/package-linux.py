#!/usr/bin/env python3
"""Bundle both checked Linux desktop payloads into one universal installer."""
import argparse
import base64
import gzip
import io
from pathlib import Path
import tarfile

parser = argparse.ArgumentParser()
parser.add_argument("--archives", type=Path, required=True)
parser.add_argument("--output", type=Path, required=True)
args = parser.parse_args()
root = Path(__file__).resolve().parent.parent

required = [
    "forward-it",
    "forwarditd",
    "frpc",
    "LICENSE-frp",
    "install.sh",
    "uninstall.sh",
    "README.md",
    "install-agent.sh",
    "build-deb.sh",
    "space.inds.ForwardIt.desktop",
    "VERSION",
    "relay-payload/amd64/forwarditd",
    "relay-payload/amd64/frps",
    "relay-payload/arm64/forwarditd",
    "relay-payload/arm64/frps",
]
executables = {
    "forward-it",
    "forwarditd",
    "frpc",
    "install.sh",
    "uninstall.sh",
    "install-agent.sh",
    "build-deb.sh",
    "relay-payload/amd64/forwarditd",
    "relay-payload/amd64/frps",
    "relay-payload/arm64/forwarditd",
    "relay-payload/arm64/frps",
}
elf_files = {
    "forward-it",
    "forwarditd",
    "frpc",
    "relay-payload/amd64/forwarditd",
    "relay-payload/amd64/frps",
    "relay-payload/arm64/forwarditd",
    "relay-payload/arm64/frps",
}


def expected_machine(name, arch_machine):
    if name.startswith("relay-payload/"):
        return 62 if name.startswith("relay-payload/amd64/") else 183
    return arch_machine

payload = io.BytesIO()
with gzip.GzipFile(fileobj=payload, mode="wb", mtime=0) as compressed:
    with tarfile.open(fileobj=compressed, mode="w|") as output:
        for arch, machine in (("amd64", 62), ("arm64", 183)):
            with tarfile.open(args.archives / f"forward-it-linux-{arch}.tar.gz", "r:gz") as source:
                for name in required:
                    member = source.getmember(f"forward-it-linux-{arch}/{name}")
                    if not member.isfile() or member.size > 192 << 20:
                        raise ValueError(f"Unexpected payload file: {member.name}")
                    data = source.extractfile(member).read()
                    if name in elf_files and (
                        data[:4] != b"\x7fELF"
                        or data[5] != 1
                        or int.from_bytes(data[18:20], "little") != expected_machine(name, machine)
                    ):
                        raise ValueError(f"Wrong Linux binary architecture: {member.name}")
                    if name == "VERSION" and data.decode("utf-8").strip().count(".") != 2:
                        raise ValueError("Invalid VERSION file in payload")
                    entry = tarfile.TarInfo(f"{arch}/{name}")
                    entry.size = len(data)
                    entry.mode = 0o755 if name in executables else 0o644
                    output.addfile(entry, io.BytesIO(data))

args.output.parent.mkdir(parents=True, exist_ok=True)
with args.output.open("wb") as output:
    script = (root / "packaging/install-linux.sh").read_bytes()
    output.write(script)
    if not script.endswith(b"\n"):
        output.write(b"\n")
    output.write(b"__FORWARD_IT_LINUX_PAYLOAD__\n")
    payload.seek(0)
    base64.encode(payload, output)
args.output.chmod(0o755)
print(f"Created {args.output.name}: Linux x86_64 + ARM64 universal desktop/headless installer")

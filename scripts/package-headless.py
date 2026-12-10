#!/usr/bin/env python3
"""Bundle only the checked static Linux agent binaries into a standalone installer."""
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
payload = io.BytesIO()
with gzip.GzipFile(fileobj=payload, mode="wb", mtime=0) as compressed:
    with tarfile.open(fileobj=compressed, mode="w|") as output:
        for arch, machine in (("amd64", 62), ("arm64", 183)):
            with tarfile.open(args.archives / f"forward-it-linux-{arch}.tar.gz", "r:gz") as source:
                for name in ("forwarditd", "frpc", "LICENSE-frp"):
                    member = source.getmember(f"forward-it-linux-{arch}/{name}")
                    if not member.isfile() or member.size > 128 << 20:
                        raise ValueError(f"Unexpected binary: {member.name}")
                    data = source.extractfile(member).read()
                    if name != "LICENSE-frp" and (data[:4] != b"\x7fELF" or data[5] != 1 or int.from_bytes(data[18:20], "little") != machine):
                        raise ValueError(f"Wrong Linux binary architecture: {member.name}")
                    entry = tarfile.TarInfo(f"{arch}/{name}")
                    entry.size = len(data)
                    entry.mode = 0o644 if name == "LICENSE-frp" else 0o755
                    output.addfile(entry, io.BytesIO(data))
args.output.parent.mkdir(parents=True, exist_ok=True)
with args.output.open("wb") as output:
    output.write((root / "packaging/install-agent.sh").read_bytes())
    output.write(b"\n__FORWARD_IT_HEADLESS_PAYLOAD__\n")
    payload.seek(0)
    base64.encode(payload, output)
args.output.chmod(0o755)
print(f"Created {args.output.name}: Linux x86_64 + ARM64, agent and frpc only")

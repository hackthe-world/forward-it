#!/usr/bin/env python3
"""Exercise a packaged Forward It build inside an isolated Linux network namespace."""

import base64
import http.client
import json
import socket
import socketserver
import subprocess
import sys
import tempfile
import threading
import time
from contextlib import ExitStack
from pathlib import Path


class TCPEcho(socketserver.BaseRequestHandler):
    def handle(self):
        while data := self.request.recv(4096):
            self.request.sendall(data)


class UDPEcho(socketserver.BaseRequestHandler):
    def handle(self):
        data, server = self.request
        server.sendto(data, self.client_address)


def free_port():
    with socket.socket(socket.AF_INET6, socket.SOCK_STREAM) as tcp:
        tcp.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
        tcp.bind(("::", 0))
        return tcp.getsockname()[1]


def wait_for(check, description, timeout=30):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        try:
            if check():
                return
        except OSError:
            pass
        time.sleep(0.15)
    raise AssertionError(f"Timed out waiting for {description}")


def echo(host, port, kind):
    message = b"forward-it-test"
    if kind == "tcp":
        with socket.create_connection((host, port), timeout=1) as conn:
            conn.sendall(message)
            with conn.makefile("rb") as reader:
                return reader.read(len(message)) == message
    family = socket.AF_INET6 if ":" in host else socket.AF_INET
    with socket.socket(family, socket.SOCK_DGRAM) as conn:
        conn.settimeout(1)
        conn.connect((host, port))
        conn.send(message)
        return conn.recv(4096) == message


def shutdown(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=6)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def main(package):
    cli = str(package.resolve() / "forward-it")

    def command(*args, check=True):
        return subprocess.run(
            [cli, *map(str, args)],
            text=True,
            capture_output=True,
            check=check,
            timeout=10,
        )

    with tempfile.TemporaryDirectory(prefix="forward-it-smoke-") as temp, ExitStack() as stack:
        root = Path(temp)
        relay, agent = root / "relay", root / "agent"
        tunnel, public, ui_port = free_port(), free_port(), free_port()
        while len({tunnel, public, ui_port}) != 3:
            public, ui_port = free_port(), free_port()

        tcp = stack.enter_context(socketserver.ThreadingTCPServer(("127.0.0.1", 0), TCPEcho))
        udp = stack.enter_context(socketserver.UDPServer(("127.0.0.1", 0), UDPEcho))
        for server in (tcp, udp):
            threading.Thread(target=server.serve_forever, daemon=True).start()
            stack.callback(server.shutdown)

        logs = {}
        def service(role, path):
            log = stack.enter_context(open(root / f"{role}-{len(logs)}.log", "w+"))
            args = [cli, role, "run", "--dir", str(path)]
            process = subprocess.Popen(args, stdout=log, stderr=subprocess.STDOUT)
            logs[log.name] = log
            stack.callback(shutdown, process)
            return process

        def api(path, method="GET", body=None, **headers):
            conn = http.client.HTTPConnection("127.0.0.1", ui_port, timeout=3)
            try:
                conn.request(method, path, body=body, headers=headers)
                response = conn.getresponse()
                return response.status, response.read()
            finally:
                conn.close()

        def all_running():
            code, body = api("/api/status", Authorization=auth)
            rules = json.loads(body)["rules"] if code == 200 else []
            return len(rules) == 2 and all(rule["status"] == "running" for rule in rules)

        try:
            command("relay", "init", "--dir", relay, "--host", "127.0.0.1",
                    "--tunnel-port", tunnel, "--ports", public)
            command("agent", "init", "--dir", agent, "--pairing", relay / "pairing.json", "--ui-port", ui_port)
            password = command("agent", "password", "--dir", agent).stdout.strip()
            auth = "Basic " + base64.b64encode(f"forward-it:{password}".encode()).decode()
            client = service("agent", agent)
            wait_for(lambda: api("/")[0] == 401, "authenticated UI")
            assert api("/", Authorization=auth, Host="other.example")[0] == 403
            assert b"Forward It" in api("/", Authorization=auth)[1]
            assert api("/api/forwards", "POST", b"{}", Authorization=auth)[0] == 403

            command("agent", "add", "--dir", agent, "tcp-echo", "--protocol", "tcp",
                    "--local-port", tcp.server_address[1], "--public-port", public)
            alternate = command("agent", "add", "--dir", agent, "out-of-range", "--protocol", "tcp",
                                "--local-port", tcp.server_address[1], "--public-port", public - 1, check=False)
            assert alternate.returncode == 1 and "public port must be" in alternate.stderr
            spec = json.dumps({"name": "udp-echo", "type": "udp", "localIP": "127.0.0.1",
                               "localPort": udp.server_address[1], "remotePort": public})
            code, body = api("/api/forwards", "POST", spec, **{
                "Authorization": auth, "Content-Type": "application/json", "X-Forward-It": "1"
            })
            assert code == 201, (code, body)
            relay_process = service("relay", relay)
            wait_for(all_running, "TCP and UDP forwards registered after offline edits")
            assert f"127.0.0.1:{public}" in command("agent", "list", "--dir", agent).stdout

            def verify_traffic():
                for host in ("127.0.0.1", "::1"):
                    for kind in ("tcp", "udp"):
                        wait_for(lambda: echo(host, public, kind), f"{kind} forwarding at {host}")

            verify_traffic()
            shutdown(client)
            client = service("agent", agent)
            wait_for(all_running, "agent restart")
            verify_traffic()

            shutdown(relay_process)
            relay_process = service("relay", relay)
            wait_for(all_running, "relay restart")
            verify_traffic()

            command("agent", "remove", "--dir", agent, "tcp-echo")
            def tcp_closed():
                try:
                    with socket.create_connection(("127.0.0.1", public), timeout=1):
                        return False
                except ConnectionRefusedError:
                    return True

            wait_for(tcp_closed, "removed TCP port to close")
            assert echo("::1", public, "udp")
        except Exception:
            for name, log in logs.items():
                log.seek(0)
                print(f"=== {Path(name).name} ===\n{log.read()}", file=sys.stderr)
            raise

    print("PASS: Rust CLI, UI API, dual-stack TCP/UDP, offline edits, restarts, and port removal")


if __name__ == "__main__":
    main(Path(sys.argv[1]))

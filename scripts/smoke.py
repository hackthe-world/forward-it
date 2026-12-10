#!/usr/bin/env python3
"""Run a packaged backend with dual-stack loopback in a disposable Linux network."""

import json
import socket
import socketserver
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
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


def wait_for(check, description):
    end = time.monotonic() + 30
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
    daemon = str(package.resolve() / "forwarditd")
    with tempfile.TemporaryDirectory(prefix="forward-it-smoke-") as temp, ExitStack() as stack:
        root = Path(temp)
        relay, agent = root / "relay", root / "agent"
        tunnel, public = free_port(), free_port()
        while tunnel == public:
            public = free_port()

        tcp = stack.enter_context(socketserver.ThreadingTCPServer(("127.0.0.1", 0), TCPEcho))
        udp = stack.enter_context(socketserver.UDPServer(("127.0.0.1", 0), UDPEcho))
        for server in (tcp, udp):
            threading.Thread(target=server.serve_forever, daemon=True).start()
            stack.callback(server.shutdown)

        subprocess.run([daemon, "relay", "init", "--dir", str(relay), "--host", "127.0.0.1",
                        "--tunnel-port", str(tunnel), "--ports", str(public)], check=True, timeout=10)
        # Load state from the pre-desktop version to check that existing forwards still run.
        agent.mkdir(mode=0o700)
        pairing = json.loads((relay / "pairing.json").read_text())
        (agent / "agent.json").write_text(json.dumps({"relay": pairing, "uiPort": 7440, "password": "legacy", "clerk": {"discoveryUrl":"https://retired.invalid", "clientId":"retired", "subject":"retired"}}))
        (agent / "relay.pem").write_text(pairing["certificate"])
        rules = [
            {"name": proto, "type": proto, "localIP": "127.0.0.1",
             "localPort": server.server_address[1], "remotePort": public}
            for proto, server in (("tcp", tcp), ("udp", udp))
        ]
        (agent / "forwards.json").write_text(json.dumps({"proxies": rules}))
        logs = []

        def start(role, path):
            log = stack.enter_context(open(root / f"{role}-{len(logs)}.log", "w+"))
            process = subprocess.Popen([daemon, role, "run", "--dir", str(path)], stdout=log,
                                       stderr=subprocess.STDOUT)
            logs.append(log)
            stack.callback(shutdown, process)
            return process

        def verify_traffic():
            for address in ("127.0.0.1", "::1"):
                for protocol in ("tcp", "udp"):
                    wait_for(lambda: echo(address, public, protocol), f"{protocol} forwarding at {address}")

        try:
            relay_process = start("relay", relay)
            client = start("agent", agent)
            verify_traffic()
            control = json.loads((agent / "control.json").read_text())
            tls = ssl.create_default_context(cadata=control["certificate"])
            request = urllib.request.Request(
                f"https://{control['address']}/api/status",
                headers={},
            )
            try:
                urllib.request.urlopen(request, context=tls, timeout=5).close()
            except urllib.error.HTTPError as error:
                assert error.code == 401
            else:
                raise AssertionError("Management accepted a request without its local control token")
            request.add_header("X-Forward-It-Token", control["token"])
            with urllib.request.urlopen(request, context=tls, timeout=5) as response:
                assert json.load(response)["relay"]
            migrated = json.loads((agent / "agent.json").read_text())
            assert "clerk" not in migrated and "password" not in migrated and "uiPort" not in migrated
            previous_token = control["token"]
            shutdown(client)
            client = start("agent", agent)
            verify_traffic()
            assert json.loads((agent / "control.json").read_text())["token"] != previous_token
            shutdown(client)
            rules[0]["enabled"] = False
            (agent / "forwards.json").write_text(json.dumps({"proxies": rules}))
            client = start("agent", agent)
            wait_for(lambda: echo("::1", public, "udp"), "UDP forwarding alongside a paused TCP forward")
            try:
                with socket.create_connection(("127.0.0.1", public), timeout=1):
                    raise AssertionError("Paused TCP forward was still accepting connections")
            except ConnectionRefusedError:
                pass
            shutdown(client)
            rules[0]["enabled"] = True
            (agent / "forwards.json").write_text(json.dumps({"proxies": rules}))
            client = start("agent", agent)
            verify_traffic()
            shutdown(relay_process)
            relay_process = start("relay", relay)
            verify_traffic()
            # One application can own several TCP/UDP mappings, including IPv6 targets.
            class TCPv6(socketserver.ThreadingTCPServer):
                address_family = socket.AF_INET6
            class UDPv6(socketserver.UDPServer):
                address_family = socket.AF_INET6
            target_tcp6 = stack.enter_context(TCPv6(("::1", 0), TCPEcho))
            target_udp6 = stack.enter_context(UDPv6(("::1", 0), UDPEcho))
            for server in (target_tcp6, target_udp6):
                threading.Thread(target=server.serve_forever, daemon=True).start()
                stack.callback(server.shutdown)
            # Allow another public port and require an IPv6 tunnel connection after re-pairing.
            shutdown(client)
            shutdown(relay_process)
            public6 = free_port()
            while public6 in (public, tunnel) or min(public, public6) <= tunnel <= max(public, public6):
                public6 = free_port()
            relay6 = root / "relay6"
            subprocess.run([daemon, "relay", "init", "--dir", str(relay6), "--host", "::1",
                            "--tunnel-port", str(tunnel), "--ports", f"{min(public,public6)}-{max(public,public6)}"], check=True)
            subprocess.run([daemon, "agent", "init", "--dir", str(agent), "--pairing", str(relay6 / "pairing.json")], check=True)
            relay_process = start("relay", relay6)
            client = start("agent", agent)
            verify_traffic()
            app = {"name":"Mixed-stack game", "ports":[
                {"type":proto,"localIP":"::1","localPort":server.server_address[1],"remotePort":public6}
                for proto, server in (("tcp",target_tcp6),("udp",target_udp6))
            ]}
            def desktop(method, payload):
                result = subprocess.run([daemon,"desktop","request","--dir",str(agent),"--method",method],
                                        input=json.dumps(payload),text=True,capture_output=True,check=True)
                return json.loads(result.stdout)
            desktop("save-application", {"application":app})
            for address in ("127.0.0.1","::1"):
                for proto in ("tcp","udp"):
                    wait_for(lambda: echo(address,public6,proto), f"application {proto} at {address} to IPv6 target")
            grouped = [rule for rule in desktop("status",{})["rules"] if rule.get("annotations",{}).get("forward-it/application-name")==app["name"]]
            assert len(grouped)==2
            app_id = grouped[0]["annotations"]["forward-it/application-id"]
            desktop("enable-application", {"name":app_id,"enabled":False})
            assert all(rule["enabled"] is False for rule in desktop("status",{})["rules"] if rule.get("annotations",{}).get("forward-it/application-id")==app_id)
            desktop("enable-application", {"name":app_id,"enabled":True})
            for proto in ("tcp","udp"):
                wait_for(lambda: echo("::1",public6,proto), f"resumed application {proto}")
            desktop("remove-application", {"name":app_id})
            assert all(rule.get("annotations",{}).get("forward-it/application-id")!=app_id for rule in desktop("status",{})["rules"])
        except Exception:
            for log in logs:
                log.seek(0)
                print(log.read(), file=sys.stderr)
            raise
    print("PASS: IPv4/IPv6 TCP/UDP listeners, IPv6 tunnel and targets, multi-port applications, restarts, legacy forwards, pause/resume, local authentication, migration and token rotation")


if __name__ == "__main__":
    main(Path(sys.argv[1]))

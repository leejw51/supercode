"""Configure a private Tailscale Serve endpoint without changing system trust."""

import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import tempfile

target = "https+insecure://127.0.0.1:8743"
home = Path.home() / ".supercode"


def status(*args):
    return json.loads(subprocess.check_output(["tailscale", *args, "--json"]))


def serve_port(path):
    if path.is_file():
        for line in path.read_text().splitlines():
            match = re.match(
                r"^\s*(?:export\s+)?SUPERCODE_TAILSCALE_PORT\s*=(.*)$", line
            )
            if match:
                parts = shlex.split(match[1], comments=True)
                if len(parts) == 1 and re.fullmatch(r"[1-9][0-9]{0,4}", parts[0]):
                    if 1024 <= int(parts[0]) <= 65535:
                        return parts[0]
                raise SystemExit(
                    "SUPERCODE_TAILSCALE_PORT must be between 1024 and 65535."
                )
    return "9443"


def check_port(config, host, port="9443"):
    endpoint = f"{host}:{port}"
    for section in config.get("Foreground", {}).values():
        if port in section.get("TCP", {}):
            raise SystemExit(
                f"Port {port} is already used by a foreground Serve session."
            )
    if config.get("AllowFunnel", {}).get(endpoint):
        raise SystemExit("Refusing to expose SUPERCODE through Funnel.")
    if port not in config.get("TCP", {}):
        return False
    handlers = config.get("Web", {}).get(endpoint, {}).get("Handlers", {})
    if handlers != {"/": {"Proxy": target}} or not config["TCP"][port].get("HTTPS"):
        raise SystemExit(f"Tailscale port {port} belongs to another service.")
    return True


def main():
    data = status("status")
    host = data["Self"]["DNSName"].rstrip(".")
    if data["BackendState"] != "Running" or not re.fullmatch(
        r"[a-z0-9-]+\.[a-z0-9-]+\.ts\.net", host
    ):
        raise SystemExit("Connect Tailscale and enable MagicDNS first.")
    if host not in (data.get("CertDomains") or []):
        raise SystemExit("Enable HTTPS certificates in your tailnet first.")
    port = serve_port(Path(__file__).resolve().parents[2] / ".env")
    present = check_port(status("serve", "status"), host, port)
    origin = f"https://{host}:{port}"
    if not present:
        subprocess.run(
            ["tailscale", "serve", "--bg", f"--https={port}", target], check=True
        )
    if not check_port(status("serve", "status"), host, port):
        raise SystemExit("No active Serve endpoint found.")
    home.mkdir(mode=0o700, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=home, mode="w", delete=False) as f:
        print(json.dumps({"origin": origin}), file=f)
    os.replace(f.name, home / "tailscale.jsonl")
    print(f"Tailnet only: {origin}/  (restart SUPERCODE to apply)")


if __name__ == "__main__":
    main()

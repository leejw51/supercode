"""Configure a private Tailscale Serve endpoint without changing system trust."""

import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

target = "https+insecure://127.0.0.1:8743"
home = Path.home() / ".supercode"


def status(*args):
    return json.loads(subprocess.check_output(["tailscale", *args, "--json"]))


def check_port(config, host):
    for section in config.get("Foreground", {}).values():
        if "443" in section.get("TCP", {}):
            raise SystemExit("Port 443 is already used by a foreground Serve session.")
    if config.get("AllowFunnel", {}).get(host + ":443"):
        raise SystemExit("Refusing to expose SUPERCODE through Funnel.")
    if "443" not in config.get("TCP", {}):
        return False
    handlers = config.get("Web", {}).get(host + ":443", {}).get("Handlers", {})
    if handlers != {"/": {"Proxy": target}} or not config["TCP"]["443"].get("HTTPS"):
        raise SystemExit("Tailscale port 443 belongs to another service.")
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
    present = check_port(status("serve", "status"), host)
    origin = "https://" + host
    home.mkdir(mode=0o700, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=home, mode="w", delete=False) as f:
        print(json.dumps({"origin": origin}), file=f)
    os.replace(f.name, home / "tailscale.jsonl")
    if not present:
        subprocess.run(
            ["tailscale", "serve", "--bg", "--https=443", target], check=True
        )
    if not check_port(status("serve", "status"), host):
        raise SystemExit("No active Serve endpoint found.")
    print(f"Tailnet only: {origin}/  (restart SUPERCODE to apply)")


if __name__ == "__main__":
    main()

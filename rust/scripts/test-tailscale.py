"""Exercise Serve checks without touching a tailnet or a keychain."""

from pathlib import Path
import runpy
import unittest
import tempfile

cert = runpy.run_path(str(Path(__file__).with_name("tailscale-cert.py")))
check = cert["check_port"]
host = "host.example.ts.net"


class Serve(unittest.TestCase):
    def test_private_port(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / ".env"
            self.assertEqual(cert["serve_port"](path), "9443")
            path.write_text('export SUPERCODE_TAILSCALE_PORT="10443" # private')
            self.assertEqual(cert["serve_port"](path), "10443")
            for bad in ("443", "65536", "bad"):
                path.write_text("SUPERCODE_TAILSCALE_PORT=" + bad)
                with self.assertRaises(SystemExit):
                    cert["serve_port"](path)

    def test_available(self):
        self.assertFalse(check({"TCP": {"8443": {"HTTPS": True}}}, host))

    def test_existing(self):
        config = {
            "TCP": {"9443": {"HTTPS": True}},
            "Web": {host + ":9443": {"Handlers": {"/": {"Proxy": cert["target"]}}}},
        }
        self.assertTrue(check(config, host))
        config["Web"][host + ":9443"]["Handlers"]["/"]["Proxy"] = (
            "http://127.0.0.1:9090"
        )
        with self.assertRaises(SystemExit):
            check(config, host)

    def test_conflicts(self):
        for config in (
            {"Foreground": {"active": {"TCP": {"9443": {}}}}},
            {"AllowFunnel": {host + ":9443": True}},
            {"TCP": {"9443": {"TCPForward": "127.0.0.1:1234"}}},
        ):
            with self.assertRaises(SystemExit):
                check(config, host)


if __name__ == "__main__":
    unittest.main()

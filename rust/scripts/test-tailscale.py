"""Exercise Serve checks without touching a tailnet or a keychain."""

from pathlib import Path
import runpy
import unittest

cert = runpy.run_path(str(Path(__file__).with_name("tailscale-cert.py")))
check = cert["check_port"]
host = "host.example.ts.net"


class Serve(unittest.TestCase):
    def test_available(self):
        self.assertFalse(check({"TCP": {"8443": {"HTTPS": True}}}, host))

    def test_existing(self):
        config = {
            "TCP": {"443": {"HTTPS": True}},
            "Web": {host + ":443": {"Handlers": {"/": {"Proxy": cert["target"]}}}},
        }
        self.assertTrue(check(config, host))
        config["Web"][host + ":443"]["Handlers"]["/"]["Proxy"] = "http://127.0.0.1:9090"
        with self.assertRaises(SystemExit):
            check(config, host)

    def test_conflicts(self):
        for config in (
            {"Foreground": {"active": {"TCP": {"443": {}}}}},
            {"AllowFunnel": {host + ":443": True}},
            {"TCP": {"443": {"TCPForward": "127.0.0.1:1234"}}},
        ):
            with self.assertRaises(SystemExit):
                check(config, host)


if __name__ == "__main__":
    unittest.main()

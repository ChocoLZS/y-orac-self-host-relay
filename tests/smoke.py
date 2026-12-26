"""Exercise a built server on an isolated loopback port. Python 3.11+."""
import http.client
import json
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
import tomllib

binary = Path(sys.argv[1]).resolve()
version = tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
owner, key, device = (secrets.token_hex(32) for _ in range(3))
host = "/v1/hosts/test_host_1234567890"
phone = host + "/phones/device_01"


def request(method, path, status, token="", payload=None):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        headers = {"Content-Type": "application/json", "Authorization": "Bearer " + token}
        conn.request(method, path, json.dumps(payload) if payload else None, headers)
        response = conn.getresponse()
        assert response.status == status, (path, response.status, status)
        return json.loads(response.read())
    finally:
        conn.close()


with tempfile.TemporaryDirectory() as folder:
    config = Path(folder) / "relay.toml"
    config.write_text(f'listen="127.0.0.1:0"\nstate="state.json"\nowner_tokens=["{owner}"]\n')
    for restart in (False, True):
        with subprocess.Popen([binary, config], stdout=subprocess.PIPE, text=True) as server:
            try:
                port = int(server.stdout.readline().strip().rsplit(":", 1)[1])
                health = request("GET", "/health", 200)
                assert health["ok"] and health["protocol"] == 3 and health["serverVersion"] == version
                if not restart:
                    request("POST", host + "/register", 403, key, {"key": key})
                    request("POST", host + "/register", 200, owner, {"key": key})
                    request("PUT", phone, 200, key, {"secret": device})
                    state = (config.parent / "state.json").read_text()
                    assert all(secret not in state for secret in (owner, key, device))
                else:
                    request("GET", host + "/phones", 401, owner)
                    devices = request("GET", host + "/phones", 200, key)["phones"]
                    assert [d["id"] for d in devices] == ["device_01"]
                    request("DELETE", phone, 200, key)
                    assert not request("GET", host + "/phones", 200, key)["phones"]
            finally:
                server.kill()
print("Server smoke tests passed", version)
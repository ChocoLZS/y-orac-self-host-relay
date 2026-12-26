"""Run against a built binary with Python 3.10+, using only loopback sockets."""
import base64
import contextlib
import http.client
import json
from pathlib import Path
import secrets
import socket
import subprocess
import sys
import tempfile
import time

binary = Path(sys.argv[1]).resolve()
owner, key, device = (secrets.token_hex(32) for _ in range(3))
host = "/v1/hosts/test_host_1234567890"
endpoint = "/v1/c/test_host_1234567890/device_01." + device


def request(method, path, token, body, expected=200):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        conn.request(method, path, json.dumps(body), {
            "Content-Type": "application/json", "Authorization": "Bearer " + token,
        })
        response = conn.getresponse()
        assert response.status == expected, (method, response.status, expected)
        return json.loads(response.read())
    finally:
        conn.close()


def upgrade(path, status=101, token=""):
    s = stack.enter_context(socket.create_connection(("127.0.0.1", port), timeout=4))
    headers = [
        "GET " + path + " HTTP/1.1", "Host: 127.0.0.1", "Connection: Upgrade",
        "Upgrade: websocket", "Sec-WebSocket-Version: 13",
        "Sec-WebSocket-Key: " + base64.b64encode(secrets.token_bytes(16)).decode(),
    ]
    if token:
        headers.append("Authorization: Bearer " + token)
    s.sendall(("\r\n".join(headers) + "\r\n\r\n").encode())
    with s.makefile("rb") as stream:
        result = int(stream.readline().split()[1])
        assert result == status, (result, status)
    return s


cases = [
    ("", 21, None),
    ("max_websockets=3", 1, 503),
    ("max_websockets=0\nmax_connections_per_host=2", 2, 503),
    ("max_connections_per_ip=1", 1, 429),
    ("max_attempts_per_minute=2", 2, 429),
    ("max_hosts=1\nmax_devices_per_host=1", 1, None),
]
for limits, allowed, rejected in cases:
    with tempfile.TemporaryDirectory() as tmp, contextlib.ExitStack() as stack:
        cfg = Path(tmp) / "test.toml"
        cfg.write_text('listen="127.0.0.1:0"\nstate="state.json"\n'
                       f'owner_tokens=["{owner}"]\n' + ("[limits]\n" + limits if limits else ""))
        proc = stack.enter_context(subprocess.Popen([binary, cfg], stdout=subprocess.PIPE, text=True))
        stack.callback(proc.kill)
        port = int(proc.stdout.readline().strip().rsplit(":", 1)[1])
        request("POST", host + "/register", owner, {"key": key})
        request("PUT", host + "/phones/device_01", key, {"secret": device})
        if "max_hosts" in limits:
            request("POST", host + "_2/register", owner, {"key": key}, 409)
            request("PUT", host + "/phones/device_02", key, {"secret": device}, 409)
        upgrade(host + "/control", token=key)
        time.sleep(0.05)
        upgrade(endpoint + "x", 403)
        for _ in range(allowed):
            upgrade(endpoint)
        if rejected:
            upgrade(endpoint, rejected)
        if limits == "max_websockets=3":
            request("DELETE", host + "/phones/device_01", key, {})
            request("PUT", host + "/phones/device_01", key, {"secret": device})
            time.sleep(0.1)
            upgrade(endpoint)
        print("PASS", limits.replace("\n", ", ") or "default 21 sessions")

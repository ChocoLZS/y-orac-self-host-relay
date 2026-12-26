# Yet Another Self Host Relay · Server

[English](README.md) · [Simplified Chinese](README.zh-CN.md)

> **Y Self Host Relay** is a Rust server that connects Orca Mobile and Orca Desktop through a relay you host yourself.

Install [Y Self Host Relay](https://orca.dev/plugins/chocolzs/y-orac-self-host-relay-plugin) on each desktop you want to reach. Clients use the stock Orca app. Both sides dial out over WSS, with no VPN, Cloudflare account, workerd or local tunnel executable.

## How it works at a glance

![Client and desktop connect outbound to the HTTP server on your VPS](assets/architecture.svg)

1. The TypeScript worker registers its host, keeps the key in Orca secrets and opens an outbound control socket.
2. The host generates a separate device key for each invitation. The local Orca CLI issues a mobile or runtime link containing the WSS endpoint.
3. When a client connects, the VPS checks its relay key and asks the host for a dedicated data connection.
4. The bridge checks for a direct v2 hello before connecting to Orca on loopback. Orca authenticates and encrypts the session. The HTTP server sees the device token in the request path. Disable URL logging.

## Status and scope

The plugin supports mobile pairing and two-way **Orca Runtime** access. Two-way access requires two independent grants. No desktop automation grant is requested. A runtime client can still open terminals. The relay implements the relevant protocol 3 routes of the Cloudflare Relay plugin. It provides neither Orca Cloud login nor push delivery.

Two Windows runtimes paired in both directions over a loopback relay. A Windows plugin also registered and kept a WSS control connection to a Linux VPS through an HTTPS reverse proxy. Physical phone pairing, end-to-end sessions over public WSS and Linux desktop installation still need testing.

## Quick install on Linux (recommended)

For x86_64 or ARM64 hosts running systemd 249+ such as Ubuntu 22.04 and 24.04. Requires curl, tar, gzip, sha256sum and flock. Review the [installer](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/install.sh) before executing it as root. Omit sudo if already root.

~~~sh
curl -fsSL https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/install.sh | sudo bash
~~~

The installer detects the CPU, downloads the latest release, checks the archive against SHA256SUMS and generates a random registration token on first install. It starts the relay under a dynamic systemd user, enables startup on boot and checks loopback health. It leaves firewall and proxy configuration untouched.

~~~sh
sudo systemctl status y-orac-self-host-relay
sudo cat /etc/y-orac-self-host-relay/relay.toml
curl -fsS http://127.0.0.1:17689/health
~~~

Read the configuration privately. Use a token from owner_tokens in the [desktop plugin](https://github.com/ChocoLZS/y-orac-self-host-relay-plugin). Configure an [HTTPS reverse proxy](deploy/openresty.conf.example) with WebSocket support to 127.0.0.1:17689 and disable URL logging. Continue to [pairing](#3-pair).

- **Upgrade** by running the same command. It restarts the service while preserving configuration and /var/lib/y-orac-self-host-relay/. Back up both first. Use `sudo bash -s -- v1.0.1` at the end of the pipeline to pin a version. If startup fails the installer attempts to restore the previous program and unit.
- **Maintain** the absolute state path in the generated configuration. Run `sudo systemctl restart y-orac-self-host-relay` after edits. If you change the port, use `sudo env RELAY_HEALTH_PORT=YOUR_PORT bash` for subsequent installs. Check logs with `sudo journalctl -u y-orac-self-host-relay -n 50`.
- **Disable** with `sudo systemctl disable --now y-orac-self-host-relay` to retain the configuration and data.

### Servers without access to GitHub

Download [install.sh](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/install.sh), the Linux archive for your CPU and SHA256SUMS from the same release as the archive. Transfer them by SSH into one administrator-controlled directory without renaming them. Run the following command there to verify the archive, install it and start the service.

~~~sh
sudo bash install.sh --offline .
~~~

## Manual binary installation

Choose the build for the VPS. Each archive includes relay.example.toml. Install the [Orca desktop plugin](https://github.com/ChocoLZS/y-orac-self-host-relay-plugin) on each host.

| Platform | x86_64 | ARM64 |
| --- | --- | --- |
| Linux (musl) | [tar.gz](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/y-orac-self-host-relay-linux-x86_64.tar.gz) | [tar.gz](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/y-orac-self-host-relay-linux-arm64.tar.gz) |
| Windows | [ZIP](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/y-orac-self-host-relay-windows-x86_64.zip) | — |
| macOS | [tar.gz](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/y-orac-self-host-relay-macos-x86_64.tar.gz) | [tar.gz](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/y-orac-self-host-relay-macos-arm64.tar.gz) |

[SHA256SUMS](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/SHA256SUMS) · [All releases](https://github.com/ChocoLZS/y-orac-self-host-relay/releases)

### 1. Download and verify on Linux

Run in a dedicated directory. These commands select the CPU architecture and verify the archive before extraction.

~~~sh
set -eu
case "$(uname -m)" in
  x86_64) arch=x86_64 ;;
  aarch64|arm64) arch=arm64 ;;
  *) exit 1 ;;
esac
base=https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download
file=y-orac-self-host-relay-linux-$arch.tar.gz
curl -fLO "$base/$file"
curl -fLO "$base/SHA256SUMS"
grep -F "  $file" SHA256SUMS | sha256sum -c -
tar -xzf "$file"
~~~

### 2. Configure and start

In the extracted directory, create `relay.toml` from [relay.example.toml](relay.example.toml). Use one random 32-byte value encoded as hex per desktop, for example from `openssl rand -hex 32`. An empty array denies registration.

~~~toml
listen = "127.0.0.1:17689"
state = "data/hosts.json"
owner_tokens = []
~~~

**Connection limits** (source builds after v1.0.1)

The optional section below shows the defaults. Omit it on v1.0.1 and earlier. Existing configurations work without changes on the new server. Restart the service after editing.

~~~toml
[limits]
max_websockets = 50000
max_connections_per_host = 0
max_connections_per_ip = 0
max_attempts_per_minute = 0
max_hosts = 0
max_devices_per_host = 0
~~~

Zero disables an individual limit. The global WebSocket budget follows [Paseo's default](https://github.com/getpaseo/paseo-relay/blob/74de39d0498525436fababc49868ddebac6f8d2e/lib/paseo_relay/config.ex#L115-L119). A host control connection uses one slot. Each client reserves two slots for its socket and the matching host data socket. Set a positive budget of at least three. Actual capacity depends on available memory, file descriptors and proxy settings.

Host and IP connection limits count simultaneous client sessions. IP and attempt limits apply separately to each host and source IP. Attempts count authenticated client handshakes over a rolling 60 seconds. The last two options cap registered hosts and device keys per host. Lowering a limit does not delete stored credentials.

~~~sh
chmod 600 relay.toml
./y-orac-self-host-relay ./relay.toml
~~~

On Windows, run `.\y-orac-self-host-relay.exe .\relay.toml`. From another terminal, check `curl http://127.0.0.1:17689/health`. The serverVersion field identifies this release. The version field is for upstream compatibility.

**Build from source or use Docker**

Clone this repository first. Run `cargo build --locked --release` from its root to build the executable in target/release.

Alternatively, on a Linux Docker host use the [Compose file](compose.yaml). It uses host networking and binds only loopback with the example config. The container reads the config as UID 10001 and uses a named volume for state.

~~~sh
sudo chown 10001:10001 relay.toml
sudo chmod 600 relay.toml
docker compose up -d --build
curl -fsS http://127.0.0.1:17689/health
~~~

Use an HTTP server supporting TLS and WebSocket upgrades. Adapt the optional [OpenResty example](deploy/openresty.conf.example) to your hostname and certificate paths. Test the configuration before reloading. The public address must support HTTPS and WebSocket upgrades. Expose TCP 443 only. Never log request paths under /v1/c/, including at upstream proxies.

### 3. Pair

In the desktop plugin, enter the relay HTTPS origin and choose **Connect**. If prompted, supply a token from `owner_tokens` and select **Register and connect**. The plugin discovers the local Orca listener automatically.

| Client | Generate on the host | Connect on the client |
| --- | --- | --- |
| Phone | Phone → Create QR code and link | In Orca Mobile → Pair, scan or paste the copied link. |
| Desktop | Desktop → Create desktop link | In Settings → Remote Orca Servers → Add Server, paste the access link. |

For mutual access, repeat in the opposite direction using the other host's own runtime link. Keep links private. The panel hides them after five minutes. Hiding does not revoke access. Orca may enable LAN listening on first pairing. Keep the firewall closed to unsolicited inbound connections.

## Operations

- One plugin has one active origin at a time. Saving another origin switches the bridge. Generate a new invitation for the new server.
- The plugin stores the host key in Orca secrets. Keep the TOML private. The server stores hashes and timestamps in its state file, relative to the TOML. Run only one process per state file.
- Use **Relay devices → Revoke** to disconnect a device and remove its relay key. Revoke the Orca pairing separately. Remove an owner token and restart to disable its hosts. Back up both state and TOML before changing owners.
- A desktop client may need several simultaneous sockets for commands and live updates. The proxy must overwrite X-Real-IP. Only loopback proxies are trusted.
- A 403 at registration usually means the token is absent from TOML. A 503 during connection can mean the host is offline. Check the plugin status, local port and the reverse proxy's WebSocket support.

## Test and release

Use Rust 1.88+ and Python 3.11+. Run from the repository root. Append .exe on Windows.

~~~sh
cargo build --locked --release
python3 tests/smoke.py target/release/y-orac-self-host-relay
~~~

[Release guide](RELEASING.md) · [GitHub Actions](https://github.com/ChocoLZS/y-orac-self-host-relay/actions)

MIT. The protocol follows [Cloudflare Relay](https://github.com/truongthanhquan/orca-cloudflare-relay-plugin). See the [upstream license](LICENSE.upstream). [JonesZeng/orca-relay](https://github.com/JonesZeng/orca-relay) inspired the architecture diagram.

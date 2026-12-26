# Yet Another Self Host Relay · Server

[English](README.md) · [简体中文](README.zh-CN.md)

> **Y Self Host Relay** 是用 Rust 编写的中继服务，让手机或另一台电脑通过你的服务器连接 Orca Desktop。

每台**被控电脑**安装 [Y Self Host Relay 插件](https://orca.dev/plugins/chocolzs/y-orac-self-host-relay-plugin)。只作为控制端的手机或电脑使用原版 Orca 即可。两端都主动连接 VPS，无需安装本地转发程序、VPN、frpc 或 workerd。

## 一图看懂

![控制端和被控电脑都通过 WSS 主动连接 VPS 上的 HTTP Server](assets/architecture.svg)

1. 插件用注册令牌登记主机，在 Orca 的 Node 进程中保持一条控制连接。
2. 每份邀请有独立设备密钥。插件调用本机 Orca CLI，生成包含 WSS 地址的手机或电脑配对链接。
3. 中继核对设备密钥后，通知对应插件建立独立的数据连接。
4. 插件检查首帧是否符合 direct v2 握手格式，再连接本机 Orca。身份校验和会话加密由 Orca 完成。图中箭头表示发起连接的方向，数据双向传输。

## 使用范围

手机和电脑使用不同类型的邀请。两台电脑互连需要分别授权。插件不请求桌面自动化权限，但对方可以使用终端，请只授权可信设备。本项目兼容上游协议 3 的主要接口，不提供 Orca Cloud 登录和推送服务。

两台隔离的 Windows Orca Runtime 已通过回环中继完成双向配对。Windows 插件也已通过公网 HTTPS 反代注册到 Linux VPS 并建立 WSS 控制连接。手机扫码、公网端到端会话和 Linux 桌面安装仍需实测。

## Linux 一键安装（推荐）

适用于使用 systemd 249+ 的 x86_64 或 ARM64 服务器，例如 Ubuntu 22.04 和 24.04。需要 curl、tar、gzip、sha256sum 和 flock。命令会以 root 权限执行 [安装脚本](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/install.sh)，请先检查脚本来源。已是 root 时可省略 sudo。

~~~sh
curl -fsSL https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/install.sh | sudo bash
~~~

脚本自动识别架构、下载最新 Release、对照 SHA256SUMS 校验压缩包，并为首次安装生成随机注册令牌。服务使用 systemd 动态用户运行，开机自启。默认只监听 127.0.0.1:17689。脚本会检查健康状态，不会修改防火墙或反代。

~~~sh
sudo systemctl status y-orac-self-host-relay
sudo cat /etc/y-orac-self-host-relay/relay.toml
curl -fsS http://127.0.0.1:17689/health
~~~

只在私密终端查看配置。将 owner_tokens 中的令牌填入[被控端插件](https://github.com/ChocoLZS/y-orac-self-host-relay-plugin)。使用 [HTTPS 反代示例](deploy/openresty.conf.example) 为域名提供 WebSocket 转发，禁用 URL 日志。完成后直接跳到[注册和配对](#3-注册和配对)。

- **升级**　重跑安装命令会重启服务，保留原有配置和 /var/lib/y-orac-self-host-relay/ 中的数据。指定版本时把管道末尾改为 `sudo bash -s -- v1.0.1`。升级前请备份配置和数据。启动失败时脚本会尝试恢复旧程序及服务文件。
- **维护**　修改配置后执行 `sudo systemctl restart y-orac-self-host-relay`。如更改监听端口，下次安装时传入 `sudo env RELAY_HEALTH_PORT=新端口 bash`。请保留配置中的绝对状态路径。用 `sudo journalctl -u y-orac-self-host-relay -n 50` 查看日志。
- **停用**　执行 `sudo systemctl disable --now y-orac-self-host-relay`，配置与数据会保留。

### 无法访问 GitHub 的服务器

从可访问 GitHub 的机器下载 [install.sh](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/install.sh)、下表中匹配架构的 Linux 压缩包及同一版本的 SHA256SUMS。通过 SSH 放入服务器上仅管理员可写的同一个目录，保留原文件名。进入该目录执行以下命令，脚本仍会校验文件并启动服务。

~~~sh
sudo bash install.sh --offline .
~~~

## 手动下载服务端二进制

在 VPS 上下载对应架构的压缩包。每个包都附带 relay.example.toml。被控电脑安装 [Orca 插件](https://github.com/ChocoLZS/y-orac-self-host-relay-plugin)。

| 系统 | x86_64 | ARM64 |
| --- | --- | --- |
| Linux (musl) | [tar.gz](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/y-orac-self-host-relay-linux-x86_64.tar.gz) | [tar.gz](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/y-orac-self-host-relay-linux-arm64.tar.gz) |
| Windows | [ZIP](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/y-orac-self-host-relay-windows-x86_64.zip) | — |
| macOS | [tar.gz](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/y-orac-self-host-relay-macos-x86_64.tar.gz) | [tar.gz](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/y-orac-self-host-relay-macos-arm64.tar.gz) |

[SHA256SUMS](https://github.com/ChocoLZS/y-orac-self-host-relay/releases/latest/download/SHA256SUMS) · [所有版本](https://github.com/ChocoLZS/y-orac-self-host-relay/releases)

### 1. 在 Linux 上下载并校验

请在独立目录运行。下面的命令自动识别 CPU 架构，校验通过后才解压。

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

### 2. 配置并启动

在解压目录创建 relay.toml。复制 [relay.example.toml](relay.example.toml)，把 `openssl rand -hex 32` 生成的值作为字符串放进数组。空数组会禁止注册。

~~~toml
listen = "127.0.0.1:17689"
state = "data/hosts.json"
owner_tokens = []
~~~

**连接限制（适用于 v1.0.1 之后的源码构建）**

以下为可选配置及默认值。v1.0.1 及更早版本不支持这段配置。新版服务端可以直接使用原配置，修改配置后需重启服务。

~~~toml
[limits]
max_websockets = 50000
max_connections_per_host = 0
max_connections_per_ip = 0
max_attempts_per_minute = 0
max_hosts = 0
max_devices_per_host = 0
~~~

每项设为 `0` 表示不限制该项。全局 WebSocket 数量上限采用 [Paseo 的默认值](https://github.com/getpaseo/paseo-relay/blob/74de39d0498525436fababc49868ddebac6f8d2e/lib/paseo_relay/config.ex#L115-L119)。每台在线主机的控制通道占 1 条，每个客户端会话为控制端和被控端数据通道预留 2 条。启用全局限制时最小值为 3。实际容量还取决于内存、文件描述符和反代配置。

每台主机和每个 IP 的并发上限按客户端会话计数。IP 并发和连接频率按同一被控主机、同一来源 IP 分别计算。频率统计最近 60 秒内通过设备鉴权的连接尝试。最后两项分别限制注册主机总数和每台主机的设备密钥数。调低上限不会删除已保存的凭据。

**直接运行 Rust 服务**

~~~sh
chmod 600 relay.toml
./y-orac-self-host-relay ./relay.toml
~~~

Windows 使用 ` .\y-orac-self-host-relay.exe .\relay.toml `。在另一个终端运行 `curl http://127.0.0.1:17689/health`。serverVersion 是本项目版本，version 是上游兼容版本。

**从源码构建或使用 Docker**

下列操作需要先克隆本仓库。在源码根目录执行 `cargo build --release --locked`，可在 target/release 下找到二进制。

**或在 Linux 使用 Docker Compose**

~~~sh
sudo chown 10001:10001 relay.toml
sudo chmod 600 relay.toml
docker compose up -d --build
curl -fsS http://127.0.0.1:17689/health
~~~

容器使用宿主机网络、UID 10001 和独立数据卷。修改 TOML 后执行 `docker compose up -d --force-recreate`。请勿用多个进程同时写同一个状态文件。

使用支持 TLS 和 WebSocket 升级的 HTTP Server。可参考 [OpenResty 示例](deploy/openresty.conf.example) 修改域名和证书路径，检查配置后重载。公网只需开放 443，支持 WebSocket 升级。设备密钥在 URL 内，反代、CDN 和监控系统都不要记录请求路径。

### 3. 注册和配对

在被控端插件填入中继 HTTPS 根地址，点击 **连接**。如提示注册，输入 `owner_tokens` 中的令牌并点击 **注册并连接**。插件自动读取 Orca 的本机监听地址。

| 控制端 | 在被控端生成邀请 | 在控制端连接 |
| --- | --- | --- |
| 手机 | 手机 → 生成二维码和链接 | 在 Orca Mobile 的 Pair 页面扫码，或粘贴复制的链接 |
| 电脑 | 电脑 → 生成电脑访问链接 | 在 Settings → Remote Orca Servers → Add Server 粘贴链接 |

两台电脑互控时，A、B 都要注册主机。A 将自己的电脑访问链接交给 B，B 再生成自己的链接交给 A。两个方向可分别撤销。可选设备备注只保存在被控端。

首次网络配对可能让 Orca 开启局域网监听。保持防火墙入站限制，无需向公网开放 6768。二维码和链接五分钟后从面板隐藏，隐藏不会撤销权限，重新生成会替换待使用的邀请。切换服务器后要重新配对。

## 部署与运维

| 接口 | 功能 |
| --- | --- |
| GET /health | 健康检查及兼容协议版本 |
| POST /v1/hosts/{host}/register | 通过令牌登记主机 |
| WS /v1/hosts/{host}/control | 控制连接与心跳 |
| WS /v1/hosts/{host}/data/{id} | 单次会话数据连接 |
| WS /v1/c/{host}/{id}.{secret} | 手机和电脑入口 |
| GET /v1/hosts/{host}/phones | 列出设备密钥及连接数 |
| PUT、DELETE /v1/hosts/{host}/phones/{id} | 添加、撤销密钥 |
| PUT /v1/hosts/{host}/legacy | 上游兼容接口，默认关闭共享地址 |

- 注册令牌保存在服务端 TOML。插件使用 Orca secrets 保存主机密钥。状态文件路径相对于 TOML，保存密钥摘要和时间戳。备份状态文件和配置，切勿公开二维码。
- 移除某个注册令牌并重启服务会禁用该令牌下的主机。设备丢失时在插件点 **中继设备 → 撤销** 断开中继连接，同时在 Orca 内撤销设备授权。
- 一台桌面客户端可能同时建立多条连接来发送命令和接收实时更新。反代必须覆盖 X-Real-IP，服务端只信任回环代理写入的值。
- 注册返回 403 时检查令牌。连接返回 503 时检查主机是否在线。已连接但扫码失败时核对本机 Orca 监听状态、证书和反代的 WebSocket 配置。

## 测试与发版

使用 Rust 1.88+ 和 Python 3.11+。在仓库根目录运行以下命令，Windows 请在文件名末尾加 .exe。

~~~sh
cargo build --locked --release
python3 tests/smoke.py target/release/y-orac-self-host-relay
~~~

[发版流程](RELEASING.md) · [GitHub Actions](https://github.com/ChocoLZS/y-orac-self-host-relay/actions)

MIT 许可。中继接口参考 [Cloudflare Relay](https://github.com/truongthanhquan/orca-cloudflare-relay-plugin)，保留[上游许可](LICENSE.upstream)。架构图布局参考 [JonesZeng/orca-relay](https://github.com/JonesZeng/orca-relay)。

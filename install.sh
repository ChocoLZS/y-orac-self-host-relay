#!/usr/bin/env bash
# Install a tagged Linux release on a systemd host. Safe to pipe into bash.
set -euo pipefail
umask 077
export PATH=/usr/sbin:/usr/bin:/sbin:/bin

name=y-orac-self-host-relay
bin=/usr/local/bin/$name
unit=/etc/systemd/system/$name.service
config=/etc/$name/relay.toml
marker="# Managed by $name/install.sh"
tmp=
changed=0
upgrade=0
was_active=0
was_enabled=0

die() { printf 'Install failed: %s\n' "$*" >&2; exit 1; }
fetch() {
  curl -q --proto '=https' --proto-redir '=https' --connect-timeout 12 --max-time 120 \
    --fail --silent --show-error --location --retry 3 --output "$2" "$1"
}
cleanup() {
  local status=$?
  trap - EXIT
  set +e
  if (( changed )); then
    echo "Startup failed. Restoring the previous service state." >&2
    systemctl stop "$name"
    if (( ! was_enabled )); then systemctl disable "$name"; fi
    if (( upgrade )); then
      install -m 0755 "$tmp/old-bin" "$bin"
      install -m 0644 "$tmp/old-unit" "$unit"
    else
      rm -f -- "$unit" "$bin"
    fi
    systemctl daemon-reload
    if (( was_active )); then systemctl restart "$name"; fi
    echo "Configuration and data retained. Check journalctl -u $name." >&2
  fi
  if [[ -n $tmp ]]; then rm -rf -- "$tmp"; fi
  exit "$status"
}
main() {
  local offline=
  if [[ ${1:-} == --offline ]]; then
    [[ $# == 2 && -d $2 ]] || die "use --offline DIRECTORY with SHA256SUMS and a Linux tarball"
    offline=$2
    shift 2
  fi
  local version=${1:-latest} arch systemd_version base file digest token health pid
  if [[ $version == --help ]]; then
    echo "Usage: sudo bash install.sh [latest|vX.Y.Z|--offline DIRECTORY]"
    return
  fi
  [[ $# -le 1 && ( $version == latest || $version =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ) ]] || die "expected latest or vX.Y.Z"
  [[ $(uname -s) == Linux && -d /run/systemd/system ]] || die "requires Linux running systemd"
  (( EUID == 0 )) || die "run with sudo bash or as root"
  case "$(uname -m)" in
    x86_64) arch=x86_64 ;;
    aarch64|arm64) arch=arm64 ;;
    *) die "supported CPUs: x86_64 and ARM64" ;;
  esac
  for tool in curl sha256sum tar gzip systemctl od install awk flock; do
    command -v "$tool" >/dev/null || die "missing $tool"
  done
  systemd_version=$(systemctl --version | awk 'NR==1 {print $2}')
  [[ $systemd_version =~ ^[0-9]+$ ]] && (( systemd_version >= 249 )) || die "requires systemd 249+"
  local port=${RELAY_HEALTH_PORT:-17689}
  [[ $port =~ ^[0-9]{1,5}$ ]] || die "invalid RELAY_HEALTH_PORT"
  exec 9>"/run/$name-install.lock"
  flock -n 9 || die "another installation is running"
  for path in "$unit" "$bin" "$config" "/etc/$name"; do
    [[ ! -L $path ]] || die "refusing symlink $path"
  done
  if [[ -e $unit || -e $bin ]] || systemctl cat "$name" >/dev/null 2>&1; then
    [[ -f $unit && -f $bin && -f $config ]] && grep -Fxq "$marker" "$unit" ||
      die "an unmanaged installation exists. Back it up and migrate manually"
    upgrade=1
    if systemctl is-active --quiet "$name"; then was_active=1; fi
    if systemctl is-enabled --quiet "$name"; then was_enabled=1; fi
  fi

  tmp=$(mktemp -d /var/tmp/y-orac-relay.XXXXXXXX)
  trap cleanup EXIT
  trap 'exit 130' INT TERM HUP
  base=https://github.com/ChocoLZS/y-orac-self-host-relay/releases
  if [[ $version == latest ]]; then base+=/latest/download; else base+=/download/$version; fi
  file=$name-linux-$arch.tar.gz
  if [[ -n $offline ]]; then
    echo "Using offline archive $file"
    cp -- "$offline/SHA256SUMS" "$offline/$file" "$tmp/"
  else
    echo "Downloading $file ($version)"
    fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS"
    fetch "$base/$file" "$tmp/$file"
  fi
  digest=$(awk -v f="$file" '$2==f {print $1}' "$tmp/SHA256SUMS")
  [[ $digest =~ ^[0-9a-f]{64}$ ]] || die "missing or ambiguous checksum"
  printf '%s  %s\n' "$digest" "$tmp/$file" | sha256sum -c -
  tar -xzf "$tmp/$file" -C "$tmp" --no-same-owner -- "$name"
  [[ -f $tmp/$name && ! -L $tmp/$name ]] || die "missing executable"

  [[ -d /usr/local/bin ]] || install -d -m 0755 /usr/local/bin
  [[ -d /etc/$name ]] || install -d -m 0700 "/etc/$name"
  if [[ ! -e $config ]]; then
    token=$(od -An -N32 -tx1 /dev/urandom | tr -d ' \n')
    [[ ${#token} == 64 ]] || die "could not generate token"
    cat > "$tmp/config" <<EOF
listen = "127.0.0.1:17689"
state = "/var/lib/$name/hosts.json"
owner_tokens = ["$token"]
EOF
    install -m 0600 "$tmp/config" "$config"
    unset token
  fi
  cat > "$tmp/service" <<EOF
$marker
[Unit]
Description=Y Self Host Relay for Orca
After=network.target

[Service]
Type=exec
DynamicUser=yes
StateDirectory=$name
StateDirectoryMode=0700
WorkingDirectory=/var/lib/$name
LoadCredential=relay.toml:$config
ExecStart=$bin \${CREDENTIALS_DIRECTORY}/relay.toml
Restart=on-failure
RestartSec=5s
UMask=0077
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectControlGroups=yes
RestrictSUIDSGID=yes
CapabilityBoundingSet=

[Install]
WantedBy=multi-user.target
EOF
  if (( upgrade )); then
    cp "$bin" "$tmp/old-bin"
    cp "$unit" "$tmp/old-unit"
  fi
  changed=1
  install -m 0755 "$tmp/$name" "$bin"
  install -m 0644 "$tmp/service" "$unit"
  systemctl daemon-reload
  systemctl enable "$name"
  systemctl restart "$name"
  for _ in {1..12}; do
    pid=$(systemctl show -p MainPID --value "$name")
    if [[ $pid != 0 ]] && health=$(curl -q -fs --noproxy '*' --max-time 2 "http://127.0.0.1:$port/health") &&
      [[ $health == *'"implementation":"y-orac-self-host-relay"'* && $health == *'"ok":true'* ]]; then
      sleep 1
      if systemctl is-active --quiet "$name" && [[ $pid == "$(systemctl show -p MainPID --value "$name")" ]]; then
        changed=0
        printf 'Ready: %s\n' "$health"
        echo "Service: systemctl status $name"
        echo "Read the registration token privately: sudo cat $config"
        echo "Configure HTTPS and WebSocket proxying to 127.0.0.1:$port. Disable request path logging."
        return
      fi
    fi
    sleep 1
  done
  die "loopback health check failed on port $port"
}

main "$@"
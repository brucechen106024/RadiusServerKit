#!/usr/bin/env bash
set -Eeuo pipefail
umask 027
[[ $EUID == 0 ]] || { echo "root required" >&2; exit 1; }
SRC="$(realpath "${1:?release directory required}")"
. /etc/os-release
[[ "$ID" == ubuntu && "$VERSION_ID" == 24.04 ]] || { echo "BLOCKED: unsupported Ubuntu $ID $VERSION_ID"; exit 2; }
[[ "$(uname -m)" == x86_64 ]] || { echo "BLOCKED: only x86_64 is supported"; exit 2; }
[[ -f "$SRC/manifest.json" && -f "$SRC/Cargo.lock" ]] || { echo "BLOCKED: release manifest or lockfile missing; rebuild" >&2; exit 2; }
VER="$(cat "$SRC/VERSION")"
[[ "$VER" =~ ^[0-9]+\.[0-9]+\.[0-9]+-alpha\.[0-9]+$ ]] || exit 2
BASE=/opt/radiusserverkit; CONF=/etc/radiusserverkit; DATA=/var/lib/radiusserverkit
mkdir -p "$BASE/releases" "$CONF" "$DATA" /run/lock
chmod 755 "$BASE" "$BASE/releases" "$CONF" "$DATA"
exec 9>/run/lock/radiusserverkit-deploy.lock
flock -n 9 || { echo "Deployment in progress"; exit 2; }
first=0
if [[ -f "$CONF/managed" && ! -f "$CONF/rust-managed" ]]; then echo "BLOCKED: Python alpha migration not automatic; use a fresh Ubuntu VM"; exit 2; fi
if [[ ! -f "$CONF/managed" ]]; then
    first=1
    # Dedicated machine only: refuse an existing service/config, rather than overwrite it.
    if [[ ! -f "$CONF/provisioning" ]] && { dpkg-query -W -f='${Status}\n' freeradius nginx mariadb-server 2>/dev/null || true; } | grep -q 'install ok installed'; then echo "BLOCKED: existing service packages detected; use a fresh Ubuntu machine"; exit 2; fi
    if [[ ! -f "$CONF/provisioning" ]] && ss -H -lntu | awk '{print $5}' | grep -Eq ':(443|1812|1813|8000)$'; then echo "BLOCKED: required port occupied"; exit 2; fi
    touch "$CONF/provisioning"
fi
# Avoid starting distro services with package defaults during installation.
if [[ -e /usr/sbin/policy-rc.d && $first == 1 ]]; then echo "BLOCKED: existing policy-rc.d; manual review required"; exit 2; fi
policy_owned=0
cleanup(){ if [[ $policy_owned == 1 ]]; then rm -f /usr/sbin/policy-rc.d; fi; }
trap cleanup EXIT
if [[ $first == 1 ]]; then printf '#!/bin/sh\nexit 101\n' >/usr/sbin/policy-rc.d;chmod 755 /usr/sbin/policy-rc.d;policy_owned=1;fi
export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y freeradius freeradius-utils freeradius-mysql mariadb-server nginx apache2-utils openssl iproute2 nftables hostapd wpasupplicant tcpdump tshark iputils-ping
cleanup;policy_owned=0
# No activation of package-provided RADIUS, hostapd or default Nginx site.
systemctl disable --now freeradius.service hostapd.service 2>/dev/null || true
systemctl disable --now nginx.service 2>/dev/null || true
if ! id rskweb >/dev/null 2>&1; then useradd --system --home-dir "$DATA" --shell /usr/sbin/nologin rskweb; fi
mkdir -p "$DATA/reports" /run/freeradius
chown root:rskweb "$DATA/reports";chmod 750 "$DATA/reports"
chown freerad:freerad /run/freeradius
# Install immutable release under version plus timestamp; preserve prior release.
release="$BASE/releases/$VER-$(date +%Y%m%d%H%M%S)-$$"
mkdir -p "$release"
cp -a "$SRC/VERSION" "$SRC/bin" "$SRC/scripts" "$SRC/manifest.json" "$SRC/Cargo.lock" "$release/"
chmod 755 "$release/bin/rsk-server" "$release/bin/rsk-helper"
chown -R root:root "$release"
chmod -R go-w "$release"
find "$release" -type d -exec chmod 755 {} +; find "$release" -type f -exec chmod a+r {} +
# Initialize config once; updates preserve configuration, identities and certificates.
if [[ ! -f "$CONF/managed" ]]; then
    if [[ ! -d "$CONF/raddb" ]]; then
        "$release/bin/rsk-helper" init
    fi
    freeradius -XC -d "$CONF/raddb" >/dev/null
    if [[ ! -f "$CONF/web.pem" ]]; then openssl req -x509 -newkey rsa:3072 -nodes -days 365 -subj /CN=radiusserverkit -addext 'subjectAltName=DNS:radiusserverkit,DNS:localhost,IP:127.0.0.1' -keyout "$CONF/web.key" -out "$CONF/web.pem" >/dev/null 2>&1; fi
    chmod 600 "$CONF/web.key";chmod 644 "$CONF/web.pem"
    if [[ ! -f "$CONF/web.htpasswd" ]]; then
    password="$(openssl rand -hex 20)"
    printf '%s\n' "$password" | htpasswd -i -c -B "$CONF/web.htpasswd" admin >/dev/null
    chown root:www-data "$CONF/web.htpasswd";chmod 640 "$CONF/web.htpasswd"
    printf '%s\n' "$password" > "$CONF/admin-initial-password";chmod 600 "$CONF/admin-initial-password"
    unset password
    fi
    touch "$CONF/managed" "$CONF/rust-managed"; rm -f "$CONF/provisioning"
fi
# MariaDB installed but production SQL authorization not enabled in alpha. Bind default loopback.
systemctl enable --now mariadb.service
cat > /etc/systemd/system/rsk-radius.service <<'UNIT'
[Unit]
Description=RadiusServerKit FreeRADIUS
After=network.target
[Service]
Type=simple
User=freerad
Group=freerad
RuntimeDirectory=freeradius
IPAddressDeny=any
IPAddressAllow=localhost
ExecStartPre=/usr/sbin/freeradius -XC -d /etc/radiusserverkit/raddb
ExecStart=/usr/sbin/freeradius -f -l stdout -d /etc/radiusserverkit/raddb
Restart=on-failure
[Install]
WantedBy=multi-user.target
UNIT
cat > /etc/systemd/system/rsk-web.service <<'UNIT'
[Unit]
Description=RadiusServerKit Web API
After=network.target
[Service]
User=rskweb
Group=rskweb
ExecStart=/opt/radiusserverkit/current/bin/rsk-server
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
Restart=on-failure
[Install]
WantedBy=multi-user.target
UNIT
cat > "$CONF/nginx.conf" <<'NGINX'
pid /run/rsk-nginx.pid;
error_log /var/log/nginx/rsk-error.log;
events { worker_connections 1024; }
http {
  include /etc/nginx/mime.types;
  access_log /var/log/nginx/rsk-access.log;
  server {
    listen 127.0.0.1:443 ssl;
    server_name radiusserverkit;
    ssl_certificate /etc/radiusserverkit/web.pem;
    ssl_certificate_key /etc/radiusserverkit/web.key;
    ssl_protocols TLSv1.2 TLSv1.3;
    auth_basic "RadiusServerKit";
    auth_basic_user_file /etc/radiusserverkit/web.htpasswd;
    add_header X-Content-Type-Options nosniff always;
    add_header Referrer-Policy no-referrer always;
    location / { proxy_pass http://127.0.0.1:8000; }
  }
}
NGINX
# Worker needs permission to read the htpasswd file.
sed -i '1i user www-data;' "$CONF/nginx.conf"
cat > /etc/systemd/system/rsk-nginx.service <<'UNIT'
[Unit]
Description=RadiusServerKit HTTPS proxy (SSH tunnel only)
After=rsk-web.service
[Service]
Type=forking
PIDFile=/run/rsk-nginx.pid
ExecStartPre=/usr/sbin/nginx -t -c /etc/radiusserverkit/nginx.conf
ExecStart=/usr/sbin/nginx -c /etc/radiusserverkit/nginx.conf
ExecStop=/usr/sbin/nginx -s quit -c /etc/radiusserverkit/nginx.conf
[Install]
WantedBy=multi-user.target
UNIT
nginx -t -c "$CONF/nginx.conf"
freeradius -XC -d "$CONF/raddb" >/dev/null
old="$(readlink -f "$BASE/current" || true)"
# A release that never passed its checks (failed first install, power loss) stays marked. The last
# good release is then previous.
if [[ -e "$old/.unverified" ]]; then
    old="$(readlink -f "$BASE/previous" || true)"
    if [[ -e "$old/.unverified" ]]; then old=""; fi
fi
has_old(){ [[ -n "$old" && -d "$old" && "$old" != "$BASE/current" ]]; }
units=(rsk-radius rsk-web rsk-nginx)
# Every failure exit after the switch goes back to the release that was running.
installed=0 # $? is not reliable in an EXIT trap reached through a signal.
on_exit(){
    if [[ $installed != 1 ]] && has_old; then
        ln -sfn "$old" "$BASE/current"
        systemctl restart "${units[@]}" || true
    fi
    cleanup
}
trap on_exit EXIT
touch "$release/.unverified"
ln -sfn "$release" "$BASE/current"
systemctl daemon-reload
if ! systemctl enable --now rsk-radius rsk-web rsk-nginx || ! systemctl restart rsk-radius rsk-web rsk-nginx; then
    if ! has_old; then systemctl stop rsk-radius rsk-web rsk-nginx || true; fi
    echo "FAIL: service startup failed; check journalctl";exit 1
fi
for unit in rsk-radius rsk-web rsk-nginx mariadb; do systemctl is-active "$unit"; done
# The sockets appear only after the daemon has started; checking earlier would pass vacuously.
for _ in $(seq 30); do ss -H -lun | awk '{print $4}' | grep -q ':1812$' && break; sleep 1; done
if ! ss -H -lun | awk '{print $4}' | grep -q ':1812$'; then echo "FAIL: RADIUS is not listening on 1812" >&2; exit 1; fi
if ss -H -lun | awk '{print $4}' | grep -E ':(1812|1813)$' | grep -Ev '^(127[.]0[.]0[.]1|\[::1\]|::1):'; then
    systemctl disable --now rsk-radius
    units=(rsk-web rsk-nginx) # The listener config is shared by all releases: keep RADIUS off.
    echo "FAIL: unexpected non-loopback RADIUS listener; stopped and disabled managed RADIUS" >&2
    echo "Set each ipv6addr listener under /etc/radiusserverkit/raddb to ::1, then deploy again." >&2
    exit 1
fi
# previous is the rollback target, so it only moves once the new release has passed every check.
rm -f "$release/.unverified"
if has_old; then ln -sfn "$old" "$BASE/previous"; fi
installed=1
echo "Installation completed. Production RADIUS and HTTPS bind loopback only. Physical NAS, SQL integration and external HTTPS exposure require explicit configuration."
echo "Read initial admin password using sudo cat /etc/radiusserverkit/admin-initial-password, then change with sudo htpasswd /etc/radiusserverkit/web.htpasswd admin"
echo "SSH tunnel: ssh -L 8443:127.0.0.1:443 user@host; browse https://localhost:8443 after verifying certificate."

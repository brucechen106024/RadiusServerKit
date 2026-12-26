#!/usr/bin/env bash
set -Eeuo pipefail
umask 027
[[ $EUID == 0 ]] || { echo "root required" >&2; exit 1; }
SRC="$(realpath "${1:?release directory required}")"
CONF=/etc/radiusserverkit; BASE=/opt/radiusserverkit; DATA=/var/lib/radiusserverkit
SYSTEMD=/etc/systemd/system
for block in apt health preflight packages stage config units activate; do . "$SRC/scripts/lib/$block.sh"; done
. /etc/os-release
check_platform "$ID" "$VERSION_ID" "$(uname -m)"
check_release "$SRC"
mkdir -p "$BASE/releases" "$CONF" "$DATA" /run/lock
chmod 755 "$BASE" "$BASE/releases" "$CONF" "$DATA"
exec 9>/run/lock/radiusserverkit-deploy.lock
flock -n 9 || { echo "Deployment in progress"; exit 2; }
check_machine
first=0; [[ -f "$CONF/managed" ]] || first=1
install_packages "$first"
if ! id rskweb >/dev/null 2>&1; then useradd --system --home-dir "$DATA" --shell /usr/sbin/nologin rskweb; fi
mkdir -p "$DATA/reports" /run/freeradius
chown root:rskweb "$DATA/reports";chmod 750 "$DATA/reports"
chown freerad:freerad /run/freeradius
install_release "$SRC" "$VER"
init_config
# MariaDB installed but production SQL authorization not enabled in alpha. Bind default loopback.
systemctl enable --now mariadb.service
write_units
freeradius -XC -d "$CONF/raddb" >/dev/null
activate_release "$release"
echo "Installation completed. Production RADIUS and HTTPS bind loopback only. Physical NAS, SQL integration and external HTTPS exposure require explicit configuration."
echo "Read initial admin password using sudo cat /etc/radiusserverkit/admin-initial-password, then change with sudo htpasswd -B /etc/radiusserverkit/web.htpasswd admin"
echo "SSH tunnel: ssh -L 8443:127.0.0.1:443 user@host; browse https://localhost:8443 after verifying certificate."

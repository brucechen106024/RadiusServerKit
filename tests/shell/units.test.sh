. "$(dirname "$0")/../support/shell.sh"
lib units
record nginx freeradius chown systemctl
expect_status 0 write_units developer
for unit in rsk-radius rsk-web rsk-nginx; do [[ -f "$SYSTEMD/$unit.service" ]] || fail "missing $unit"; done
grep -q '^IPAddressDeny=any' "$SYSTEMD/rsk-radius.service" || fail "RADIUS not confined to loopback"
grep -q '^User=rskweb' "$SYSTEMD/rsk-web.service" || fail "web service runs as the wrong user"
[[ "$(head -1 "$CONF/nginx.conf")" == 'user www-data;' ]] || fail "nginx worker user missing"
grep -q 'listen 127.0.0.1:443 ssl;' "$CONF/nginx.conf" || fail "HTTPS must stay on loopback"
grep -q 'auth_basic_user_file /etc/radiusserverkit/web.htpasswd;' "$CONF/nginx.conf" || fail "no authentication"
called "nginx -t -c $CONF/nginx.conf" || fail "configuration not checked"

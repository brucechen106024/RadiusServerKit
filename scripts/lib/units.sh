# The managed systemd units and the HTTPS proxy configuration of mode $1.
write_units(){
local mode="${1:-}"
[[ $mode == general || $mode == developer ]] || { echo "BLOCKED: unknown mode '$mode'" >&2; return 2; }
cat > "$SYSTEMD"/rsk-radius.service <<'UNIT'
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
cat > "$SYSTEMD"/rsk-web.service <<'UNIT'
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
if [[ $mode == general ]]; then
write_lan_proxy
else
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
cat > "$SYSTEMD"/rsk-nginx.service <<'UNIT'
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
# nginx reads the password file again; the management service goes.
[[ ! -f "$CONF/web.htpasswd" ]] || { chown root:www-data "$CONF/web.htpasswd" && chmod 640 "$CONF/web.htpasswd"; } || return 1
if [[ -e "$SYSTEMD/rsk-admin.service" ]]; then
 systemctl disable --now rsk-admin || return 1
 rm -f "$SYSTEMD/rsk-admin.service"
fi
fi
nginx -t -c "$CONF/nginx.conf"
}
# General mode: HTTPS for private networks. The web service checks the password, which nginx cannot
# limit the tries of, and passes the fixed operations to rsk-admin.
write_lan_proxy(){
# The web service reads the password file in place of nginx.
[[ ! -f "$CONF/web.htpasswd" ]] || { chown root:rskweb "$CONF/web.htpasswd" && chmod 640 "$CONF/web.htpasswd"; } || return 1
cat > "$SYSTEMD"/rsk-nginx.service <<'UNIT' || return 1
[Unit]
Description=RadiusServerKit HTTPS proxy (private networks)
After=rsk-web.service
[Service]
Type=forking
PIDFile=/run/rsk-nginx.pid
ExecStartPre=/usr/sbin/nginx -t -c /etc/radiusserverkit/nginx.conf
ExecStartPre=/bin/bash -c '. /opt/radiusserverkit/current/scripts/lib/health.sh && wait_web_password'
ExecStart=/usr/sbin/nginx -c /etc/radiusserverkit/nginx.conf
ExecStop=/usr/sbin/nginx -s quit -c /etc/radiusserverkit/nginx.conf
[Install]
WantedBy=multi-user.target
UNIT
cat > "$SYSTEMD"/rsk-admin.service <<'UNIT' || return 1
[Unit]
Description=RadiusServerKit management service (fixed web operations)
After=network.target
[Service]
User=root
RuntimeDirectory=radiusserverkit
ExecStart=/opt/radiusserverkit/current/bin/rsk-helper admin-serve
KillMode=process
Restart=on-failure
[Install]
WantedBy=multi-user.target
UNIT
# Before the LAN configuration exists, so that nothing starts it without the check above.
systemctl daemon-reload || return 1
cat > "$CONF/nginx.conf" <<'NGINX' || return 1
user www-data;
pid /run/rsk-nginx.pid;
error_log /var/log/nginx/rsk-error.log;
events { worker_connections 1024; }
http {
  include /etc/nginx/mime.types;
  access_log /var/log/nginx/rsk-access.log;
  server {
    listen 443 ssl;
    server_name radiusserverkit;
    ssl_certificate /etc/radiusserverkit/web.pem;
    ssl_certificate_key /etc/radiusserverkit/web.key;
    ssl_protocols TLSv1.2 TLSv1.3;
    allow 127.0.0.1;
    allow 10.0.0.0/8;
    allow 172.16.0.0/12;
    allow 192.168.0.0/16;
    deny all;
    add_header X-Content-Type-Options nosniff always;
    add_header Referrer-Policy no-referrer always;
    location / {
      proxy_pass http://127.0.0.1:8000;
      proxy_set_header Host $http_host;
      proxy_set_header X-Real-IP $remote_addr;
    }
  }
}
NGINX
}

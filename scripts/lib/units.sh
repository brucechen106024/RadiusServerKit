# The managed systemd units and the HTTPS proxy configuration.
write_units(){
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
nginx -t -c "$CONF/nginx.conf"
}

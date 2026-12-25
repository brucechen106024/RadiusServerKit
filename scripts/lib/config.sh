# Initialize config once; updates preserve configuration, identities and certificates.
init_config(){
    local password
    [[ ! -f "$CONF/managed" ]] || return 0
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
}

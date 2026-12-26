# Initialize config once; updates preserve configuration and identities. The web certificate is
# cert.sh's.
init_config(){
    local password
    [[ ! -f "$CONF/managed" ]] || return 0
    if [[ ! -d "$CONF/raddb" ]]; then
        "$release/bin/rsk-helper" init
    fi
    freeradius -XC -d "$CONF/raddb" >/dev/null
    if [[ ! -f "$CONF/web.htpasswd" ]]; then
    password="$(openssl rand -hex 20)"
    printf '%s\n' "$password" | htpasswd -i -c -B "$CONF/web.htpasswd" admin >/dev/null
    chown root:www-data "$CONF/web.htpasswd";chmod 640 "$CONF/web.htpasswd"
    printf '%s\n' "$password" > "$CONF/admin-initial-password";chmod 600 "$CONF/admin-initial-password"
    unset password
    fi
    touch "$CONF/managed" "$CONF/rust-managed"; rm -f "$CONF/provisioning"
}

# The web settings that belong to one release and mode: proxy configuration, units, mode file and
# the owner of the password file. They are saved before a switch and put back as one set.
# Needs health.sh.
WEB_STATE=""
# The proxy is closed while settings and release change one at a time.
close_web(){ [[ ! -e "$SYSTEMD/rsk-nginx.service" ]] || systemctl stop rsk-nginx; }
# Also not at the next boot. A page that cannot be opened is better than an open one.
disable_web(){ systemctl stop rsk-nginx || true; systemctl disable rsk-nginx || true; }
# Whether any part of the general mode is in place.
web_was_general(){
    web_on_lan || [[ -e "$SYSTEMD/rsk-admin.service" ]] || { [[ -e "$CONF/mode" && "$(cat "$CONF/mode")" != developer ]]; }
}
web_state_units(){ printf '%s\n' "$SYSTEMD"/rsk-{radius,web,nginx,admin}.service; }
drop_web_state(){ [[ -z $WEB_STATE ]] || rm -rf -- "$WEB_STATE"; WEB_STATE=""; }
save_web_state(){
    local dir file
    dir="$(mktemp -d "$CONF/web-state.XXXXXX")" || return 1
    for file in "$CONF/nginx.conf" "$CONF/mode" $(web_state_units); do
        [[ ! -e $file ]] || cp -p "$file" "$dir/${file##*/}" || return 1
    done
    [[ ! -f "$CONF/web.htpasswd" ]] || stat -c '%u:%g %a' "$CONF/web.htpasswd" > "$dir/owner" || return 1
    if systemctl is-active --quiet rsk-nginx; then : > "$dir/serving"; fi
    WEB_STATE="$dir"
}
# Makes file $1 what it was, including not there.
put_back(){
    local saved="$WEB_STATE/${1##*/}"
    if [[ -e $saved ]]; then cp -p "$saved" "$1.restore" && mv -f "$1.restore" "$1"; else rm -f "$1"; fi
}
# Every step is checked: callers run this where `set -e` is off.
apply_web_state(){
    local file unit owner perm lan=0 units=() first=() last=()
    # Nothing was configured before: serve nothing. The files stay for the next attempt.
    if [[ ! -e "$WEB_STATE/nginx.conf" ]]; then
        for unit in rsk-nginx rsk-admin; do
            [[ ! -e "$SYSTEMD/$unit.service" ]] || systemctl disable --now "$unit" || return 1
        done
        put_back "$CONF/mode"; return
    fi
    if [[ -e "$SYSTEMD/rsk-admin.service" && ! -e "$WEB_STATE/rsk-admin.service" ]]; then
        systemctl disable --now rsk-admin || return 1
    fi
    mapfile -t units < <(web_state_units)
    # The unit that checks before serving the LAN goes back before that configuration, and only
    # goes away after the configuration that asks for the password is back.
    grep -Eq '^[[:space:]]*auth_basic_user_file[[:space:]]' "$WEB_STATE/nginx.conf" || lan=1
    if [[ $lan == 1 ]]; then first=("${units[@]}") last=("$CONF/nginx.conf")
    else first=("$CONF/nginx.conf") last=("${units[@]}")
    fi
    for file in "$CONF/mode" "${first[@]}"; do put_back "$file" || return 1; done
    [[ $lan == 0 ]] || systemctl daemon-reload || return 1
    for file in "${last[@]}"; do put_back "$file" || return 1; done
    if [[ -f "$WEB_STATE/owner" ]]; then
        read -r owner perm < "$WEB_STATE/owner" || return 1
        chown "$owner" "$CONF/web.htpasswd" && chmod "$perm" "$CONF/web.htpasswd" || return 1
    fi
    systemctl daemon-reload || return 1
    if [[ -e "$WEB_STATE/rsk-admin.service" ]]; then
        systemctl enable rsk-admin && systemctl restart rsk-admin || return 1
    fi
}
# Call after `current` points back. Returns 1 with the proxy stopped when anything stays changed.
restore_web_state(){
    if apply_web_state; then drop_web_state; return 0; fi
    disable_web
    echo "FAIL: could not restore the web settings; the HTTPS proxy is stopped. Copies are in $WEB_STATE" >&2
    WEB_STATE=""; return 1
}
# For an EXIT trap while the settings are written and no release has been switched yet.
abort_switch(){
    local serving=0
    [[ -n $WEB_STATE ]] || return 0
    trap '' HUP INT TERM
    set +e
    [[ ! -e "$WEB_STATE/serving" ]] || serving=1
    restore_web_state || return
    [[ $serving == 0 ]] || restart_units rsk-nginx
}

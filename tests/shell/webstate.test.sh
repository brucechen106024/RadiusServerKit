. "$(dirname "$0")/../support/shell.sh"
lib mode health units webstate
record systemctl nginx chown freeradius

conf="$CONF/nginx.conf"
unit(){ echo "$SYSTEMD/$1.service"; }
has(){ grep -qxF -- "$2" "$1" || { cat "$1" >&2; fail "${1##*/} lacks: $2"; }; }
lacks(){ ! grep -qF -- "$2" "$1" || fail "${1##*/} must not have: $2"; }
# The order of the calls: each one given comes after the one before it.
in_order(){
    local want line=0 at
    for want; do
        at="$(awk -v from="$line" -v want="$want" 'NR>from && index($0,want)==1{print NR; exit}' "$CALLS")"
        [[ -n $at ]] || { cat "$CALLS" >&2; fail "not in order: $want"; }
        line=$at
    done
}
echo 'admin:$2y$05$synthetic' > "$CONF/web.htpasswd"

# Developer mode writes what it always wrote, byte for byte.
developer_as_before(){
    sha256sum --quiet -c - <<SUMS || fail "developer configuration changed"
47b841f80af4337a9e55b238bc470d49a4b64ba44876fa3c54f08d1c1b7c4fe5  $conf
5fdb7ff9a430c98079893651340c9a5bffa1b9d177b182fdbf1d08a454669457  $(unit rsk-radius)
aea7a8a0e7246b0ff51355af053235b1bf74678e44fead1e1c0c6688619ba4d5  $(unit rsk-web)
45e9eec096ef18feb2feb271997eaa4a532a80a75c831675bf92df6621b1bb2c  $(unit rsk-nginx)
SUMS
}
expect_status 0 write_units developer; developer_as_before
[[ ! -e "$(unit rsk-admin)" ]] || fail "developer mode has a management service"
called "chown root:www-data $CONF/web.htpasswd" || fail "nginx cannot read the password file"
! web_on_lan || fail "developer configuration taken for the LAN one"
expect_status 2 write_units public; says BLOCKED

forget; expect_status 0 write_units general
has "$conf" 'user www-data;'
has "$conf" '    listen 443 ssl;'
[[ "$(grep -E '^ *(allow|deny) ' "$conf" | tr -d ' ')" == $'allow127.0.0.1;\nallow10.0.0.0/8;\nallow172.16.0.0/12;\nallow192.168.0.0/16;\ndenyall;' ]] || fail "wrong addresses allowed"
lacks "$conf" auth_basic
has "$conf" '      proxy_set_header Host $http_host;'
has "$conf" '      proxy_set_header X-Real-IP $remote_addr;'
has "$conf" '      proxy_pass http://127.0.0.1:8000;'
web_on_lan || fail "LAN configuration not recognised"
for line in 'User=root' 'RuntimeDirectory=radiusserverkit' 'KillMode=process' \
    'ExecStart=/opt/radiusserverkit/current/bin/rsk-helper admin-serve'; do has "$(unit rsk-admin)" "$line"; done
# The proxy does not start by itself in front of a web service that asks for no password.
has "$(unit rsk-nginx)" "ExecStartPre=/bin/bash -c '. /opt/radiusserverkit/current/scripts/lib/health.sh && wait_web_password'"
called "chown root:rskweb $CONF/web.htpasswd" || fail "the web service cannot read the password file"
[[ "$(stat -c %a "$CONF/web.htpasswd")" == 640 ]] || fail "password file mode"
called "nginx -t -c $conf" || fail "configuration not checked"
# The guard is known to systemd before the LAN configuration is there.
in_order "systemctl daemon-reload" "nginx -t"
forget; expect_status 0 write_units developer; developer_as_before
[[ ! -e "$(unit rsk-admin)" ]] || fail "management service left behind"
called "systemctl disable --now rsk-admin" || fail "management service left running"

# Only 401, or 429 while locked, shows that the web service asks for the password itself.
for code in "401 Unauthorized" "429 Too Many Requests"; do
    web_reply(){ printf 'HTTP/1.0 %s\r\n' "$code"; }; expect_status 0 wait_web_password
done
for reply in "HTTP/1.0 200 OK" "HTTP/1.0 502 Bad" ""; do
    web_reply(){ echo "$reply"; }; expect_status 1 wait_web_password
done
web_reply(){ return 1; }; expect_status 1 wait_web_password

# With the LAN configuration the proxy is closed first and opened last, only behind a password.
web_reply(){ echo "asked" >> "$CALLS"; echo "HTTP/1.0 401 Unauthorized"; }
forget; expect_status 0 write_units general; forget
expect_status 0 restart_units "${UNITS[@]}"
in_order "systemctl stop rsk-nginx" "systemctl restart rsk-radius rsk-web" asked "systemctl restart rsk-nginx"
web_reply(){ echo "HTTP/1.0 200 OK"; }
forget; expect_status 1 restart_units "${UNITS[@]}"; says "does not ask for a password"
called "systemctl stop rsk-nginx" || fail "proxy left running"
! called "restart rsk-nginx" || fail "proxy opened without a password"
forget; expect_status 1 restart_units rsk-web rsk-nginx
! called "restart rsk-nginx" || fail "proxy opened without a password"
# A proxy that cannot be closed stops everything else.
forget; systemctl(){ echo "systemctl $*" >> "$CALLS"; [[ $1 != stop ]]; }
expect_status 1 restart_units "${UNITS[@]}"; ! called restart || fail "restarted behind an open proxy"
record systemctl

# The management service is up once its socket is there and it still runs: Type=simple is "active"
# as soon as it has been started.
sleep(){ :; }
tries=0; admin_listening(){ tries=$((tries+1)); echo "look $tries" >> "$CALLS"; ((tries > 2)); }
forget; expect_status 0 wait_admin; called "look 3" || fail "did not wait for the socket"
admin_listening(){ return 1; }; expect_status 1 wait_admin; says "management service did not come up"
admin_listening(){ :; }
systemctl(){ [[ $1 != is-active ]]; }; expect_status 1 wait_admin; says "management service did not come up"
record systemctl; unset -f sleep

fake_release "$TMP/new"; : > "$TMP/new/scripts/lib/mode.sh"; fake_release "$TMP/old"
expect_status 0 web_capable "$TMP/new"
expect_status 1 web_capable "$TMP/old"

# The settings go back as one set.
record systemctl
expect_status 0 write_units developer; echo developer > "$CONF/mode"
chmod 640 "$CONF/web.htpasswd"; chmod 600 "$conf"
before(){ sha256sum "$conf" "$CONF/mode" "$SYSTEMD"/*.service; stat -c '%a %n' "$conf" "$CONF/mode" "$CONF/web.htpasswd"; }
was="$(before)"
save_web_state
write_units general; echo general > "$CONF/mode"; forget
expect_status 0 restore_web_state
[[ "$(before)" == "$was" && ! -e "$(unit rsk-admin)" ]] || fail "settings not restored"
called "chown $(id -u):$(id -g) $CONF/web.htpasswd" || fail "password file owner not restored"
called "systemctl disable --now rsk-admin" || fail "management service left running"
called "systemctl daemon-reload" || fail "systemd not reloaded"
# Back to general mode: the management service returns.
write_units general; echo general > "$CONF/mode"; was="$(before)"
WEB_STATE=""; save_web_state
write_units developer; echo developer > "$CONF/mode"; forget
expect_status 0 restore_web_state
[[ "$(before)" == "$was" && -e "$(unit rsk-admin)" ]] || fail "general settings not restored"
in_order "systemctl daemon-reload" "systemctl enable rsk-admin" "systemctl restart rsk-admin"
[[ -z "$(find "$CONF" -name '*.restore')" ]] || fail "temporary files left"

# Settings that cannot be put back close the proxy.
for broken in cp chown systemctl; do
    WEB_STATE=""; record systemctl chown; write_units developer; save_web_state; write_units general; forget
    case $broken in
    cp) cp(){ return 1; } ;;
    chown) chown(){ return 1; } ;;
    systemctl) systemctl(){ echo "systemctl $*" >> "$CALLS"; [[ $1 != daemon-reload ]]; } ;;
    esac
    expect_status 1 restore_web_state; says "could not restore"
    called "systemctl stop rsk-nginx" || fail "proxy left open ($broken)"
    called "systemctl disable rsk-nginx" || fail "proxy would return at boot ($broken)"
    unset -f cp
done

# install.sh itself with the real blocks around the switch. The stand-ins keep what the machine
# would be doing: whether the proxy runs with the LAN configuration, and whether the web service
# behind it asks for a password. The two must never disagree.
install_copy mode health units activate webstate stage <<'STUBS'
check_platform(){ :; }; check_release(){ VER=0; }; check_machine(){ :; }
install_packages(){ :; }; ensure_web_cert(){ :; }; cleanup(){ :; }
init_config(){ [[ -f "$CONF/managed" ]] || { : > "$CONF/managed"; echo 'admin:$2y$05$synthetic' > "$CONF/web.htpasswd"; }; }
flock(){ :; }; id(){ :; }; useradd(){ :; }; chown(){ :; }; sleep(){ :; }
# True the first time only, so that going back is not broken as well.
once(){ [[ $FAIL_AT == "$1" && ! -e "$TMP/failed" ]] && : > "$TMP/failed"; }
freeradius(){ ! once config; }
nginx(){ ! once proxy; }
# An exposed listener stays: the check that waits for it looks first.
ss(){
    local address=127.0.0.1
    if [[ $FAIL_AT == exposed ]]; then address=0.0.0.0; : > "$TMP/failed"; fi
    echo "UNCONN 0 0 $address:1812"
}
admin_listening(){ if [[ $FAIL_AT == admin ]]; then : > "$TMP/failed"; return 1; fi; }
server(){ cat "$TMP/server" 2>/dev/null; }
web_reply(){ if [[ $(server) == general && $FAIL_AT != silent ]]; then echo 'HTTP/1.0 401 Unauthorized'; else echo 'HTTP/1.0 200 OK'; fi; }
start_web(){
    local mode=developer
    if [[ -f "$BASE/current/scripts/lib/mode.sh" && -e "$CONF/mode" ]]; then mode="$(cat "$CONF/mode")"; fi
    echo "$mode" > "$TMP/server"
}
start_proxy(){ if web_on_lan; then echo lan; else echo local; fi > "$TMP/proxy"; }
systemctl(){
    local verb="$1" now=0 name
    echo "systemctl $*" >> "$CALLS"; shift
    [[ ${1:-} != --now ]] || { now=1; shift; }
    [[ ${1:-} != --quiet ]] || shift
    case $verb in
    is-active)
        if [[ $1 == rsk-nginx ]]; then [[ -e "$TMP/proxy" ]]
        elif [[ $1 == rsk-admin && $FAIL_AT == admindied ]]; then : > "$TMP/failed"; return 3
        fi
        return ;;
    show) return 0 ;;
    stop) for name; do [[ $name != rsk-nginx ]] || rm -f "$TMP/proxy"; done ;;
    disable) [[ $now == 0 ]] || for name; do [[ $name != rsk-nginx ]] || rm -f "$TMP/proxy"; done ;;
    restart|enable)
        [[ $verb == restart || $now == 1 ]] || return 0
        for name; do
            [[ $name != rsk-radius ]] || ! once start || return 1
            if [[ $name == rsk-web ]] && { [[ $verb == restart ]] || [[ ! -e "$TMP/server" ]]; }; then start_web; fi
            if [[ $name == rsk-nginx ]] && { [[ $verb == restart ]] || [[ ! -e "$TMP/proxy" ]]; }; then start_proxy; fi
            [[ $(cat "$TMP/proxy" 2>/dev/null) != lan || $(server) == general ]] || echo VIOLATION >> "$CALLS"
        done
        if [[ $* == *rsk-web* ]] && once signal; then kill -TERM $$; fi
        ;;
    esac
    return 0
}
STUBS

safe(){ ! called VIOLATION || { cat "$CALLS" >&2; fail "the proxy was open without a password"; }; }
proxy_is(){ [[ "$(cat "$TMP/proxy" 2>/dev/null)" == "$1" ]] || { cat "$TMP/out" "$CALLS" >&2; fail "proxy is '$(cat "$TMP/proxy" 2>/dev/null)', not '$1'"; }; }
settings(){ sha256sum "$conf" "$CONF/mode" "$SYSTEMD"/*.service; readlink -f "$BASE/current"; }
# A machine installed once in mode $1, running.
machine(){
    rm -rf "$CONF" "$BASE" "$SYSTEMD" "$TMP/server" "$TMP/proxy" "$TMP/failed"
    mkdir -p "$CONF" "$BASE/releases" "$SYSTEMD"; FAIL_AT=""
    expect_status 0 run_install "$1"; safe; forget
}

machine developer; proxy_is local; developer_as_before
expect_status 0 run_install general; safe; proxy_is lan; says "private networks"
! grep -q "SSH tunnel" "$TMP/out" || fail "tunnel advice in general mode"
[[ "$(cat "$CONF/mode")" == general && -e "$(unit rsk-admin)" ]] || fail "not in general mode"
# Closed before anything changes; opened only after the web service asks for the password.
in_order "systemctl stop rsk-nginx" "systemctl restart rsk-radius rsk-web" "systemctl restart rsk-nginx"
in_order "systemctl stop rsk-nginx" "systemctl enable --now mariadb.service"
# Enabled although not started with the rest, or the page is gone after a reboot.
called "systemctl enable rsk-nginx" || fail "proxy not enabled"
called "systemctl restart rsk-admin" || fail "management service not started"
[[ -z "$(find "$CONF" -name 'web-state*')" ]] || fail "saved settings left"
forget; expect_status 0 run_install developer; safe; proxy_is local; says "SSH tunnel"
# Closed before the first setting changes, not only when the services restart.
in_order "systemctl stop rsk-nginx" "systemctl enable --now mariadb.service"
developer_as_before; [[ ! -e "$(unit rsk-admin)" ]] || fail "management service left"

# A failure at any step goes back to the mode, settings and release that were there.
for from in developer general; do
    to=general; [[ $from == developer ]] || to=developer
    machine "$from"; was="$(settings)"
    steps=(config proxy start exposed signal); [[ $to != general ]] || steps+=(admin admindied)
    for step in "${steps[@]}"; do
        rm -f "$TMP/failed"; forget
        FAIL_AT=$step
        want=1; [[ $step != signal ]] || want=143
        expect_status "$want" run_install "$to"; safe
        [[ -e "$TMP/failed" ]] || fail "$step was never reached"
        [[ "$(settings)" == "$was" ]] || { cat "$TMP/out" >&2; fail "$from to $to, $step: not restored"; }
        if [[ $from == general ]]; then
            proxy_is lan; called "systemctl restart rsk-admin" || [[ $step == config ]] || fail "management service not back ($step)"
        else proxy_is local
        fi
        [[ -z "$(find "$CONF" -name 'web-state*')" ]] || fail "saved settings left ($step)"
    done
done
# A web service that does not ask for the password never gets an open proxy.
machine developer; was="$(settings)"; FAIL_AT=silent
expect_status 1 run_install general; safe; proxy_is local
[[ "$(settings)" == "$was" ]] || fail "not restored"

# A first installation that fails leaves nothing serving the page.
for step in config proxy start exposed signal silent admin admindied; do
    rm -rf "$CONF" "$BASE" "$SYSTEMD" "$TMP/server" "$TMP/proxy" "$TMP/failed"
    mkdir -p "$CONF" "$BASE/releases" "$SYSTEMD"; forget
    FAIL_AT=$step
    want=1; [[ $step != signal ]] || want=143
    expect_status "$want" run_install general; safe
    [[ ! -e "$TMP/proxy" ]] || fail "first installation, $step: proxy running"
    [[ "$(cat "$CONF/mode")" == general ]] || fail "the retry would not find its mode ($step)"
    # A plain retry completes it.
    FAIL_AT=""; expect_status 0 run_install ""; safe; proxy_is lan
done

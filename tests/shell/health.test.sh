. "$(dirname "$0")/../support/shell.sh"
lib health
record systemctl

listen 127.0.0.1:1812 127.0.0.1:1813 '[::1]:1812'
expect_status 0 radius_listening
expect_status 1 radius_exposed
expect_status 0 restart_checked
called "systemctl restart rsk-radius rsk-web rsk-nginx" || fail "services not restarted"
called "systemctl enable rsk-radius rsk-web rsk-nginx" || fail "services not enabled"

listen 127.0.0.1:53
expect_status 1 radius_listening
expect_status 1 restart_checked; says "not listening on 1812"

forget; listen 127.0.0.1:1812 0.0.0.0:1813
expect_status 0 radius_exposed
expect_status 2 restart_checked; says "non-loopback"; says "then run repair"; says "0.0.0.0:1813"; says "stopped and disabled"
# The exposed listener may be IPv4 or IPv6: name both settings.
says "ipaddr = 127.0.0.1"; says "ipv6addr = ::1"
called "systemctl disable --now rsk-radius" || fail "exposed RADIUS left running"

# Saying RADIUS was stopped when it was not would leave it exposed and unnoticed.
systemctl(){ [[ "$1" != disable ]]; }
expect_status 2 restart_checked; says "could NOT stop"
! grep -q "stopped and disabled" "$TMP/out" || fail "claims RADIUS was stopped"

# Exposed once, then the scan stops working: RADIUS must still be stopped, and the address shown.
record systemctl; forget; rm -f "$TMP/scans"
ss(){ [[ ! -e "$TMP/scans" ]] || return 1; : > "$TMP/scans"; echo "UNCONN 0 0 0.0.0.0:1812"; }
refused(){ radius_exposed || return 9; refuse_radius "deploy again"; }
expect_status 0 refused; says "0.0.0.0:1812"
called "systemctl disable --now rsk-radius" || fail "exposed RADIUS left running"
systemctl(){ [[ "${FAIL_SERVICE:-}" != "$2" ]]; }

# Nothing used to format the message may decide whether RADIUS counts as exposed.
listen 0.0.0.0:1812 0.0.0.0:1813
tr(){ return 1; }
expect_status 0 radius_exposed
unset -f tr
listen 0.0.0.0:1812 0.0.0.0:1813
expect_status 2 restart_checked; says "0.0.0.0:1812 0.0.0.0:1813"

# Status: every service, the version, and whether the release passed its checks.
mkdir -p "$BASE/current"; echo test-version > "$BASE/current/VERSION"
systemctl(){ if [[ "${FAIL_SERVICE:-}" == "$2" ]]; then echo inactive; return 3; fi; echo active; }
expect_status 0 show_status; says "Health: PASS"; says test-version
FAIL_SERVICE=mariadb; expect_status 1 show_status; says "Health: FAIL"; unset FAIL_SERVICE
touch "$BASE/current/.unverified"; expect_status 1 show_status; says "repair or rollback"

# An installation from before proxy_requests = no keeps its configuration: say so, change nothing.
record systemctl
systemctl(){ [[ "$1" != show ]] || echo 42; }
sockets(){
 printf 'UNCONN 0 0 127.0.0.1:1812 0.0.0.0:* users:(("freeradius",pid=42,fd=7))\n' > "$TMP/sockets"
 [[ $# == 0 ]] || printf 'UNCONN 0 0 %s *:* users:(("%s",pid=%s,fd=9))\n' "$@" >> "$TMP/sockets"
 ss(){ cat "$TMP/sockets"; }
}
mkdir -p "$CONF/raddb"; echo 'proxy_requests = yes' > "$CONF/raddb/radiusd.conf"
sockets 0.0.0.0:40000 freeradius 42 '[::]:50000' freeradius 42
expect_status 0 restart_checked
says "WARNING: FreeRADIUS proxying"; says "0.0.0.0:40000 \[::\]:50000"; says "proxy_requests = no"; says "run repair"
[[ "$(cat "$CONF/raddb/radiusd.conf")" == 'proxy_requests = yes' ]] || fail "existing configuration rewritten"
# Not set at all means on.
: > "$CONF/raddb/radiusd.conf"; sockets
expect_status 0 restart_checked; says "WARNING: FreeRADIUS proxying"
# The setting is right but the running daemon still has the socket.
echo ' proxy_requests = no' > "$CONF/raddb/radiusd.conf"; sockets 0.0.0.0:40000 freeradius 42
expect_status 0 restart_checked; says "0.0.0.0:40000"
# Other processes' sockets are not ours to judge.
sockets 0.0.0.0:40000 dnsmasq 7
expect_status 0 restart_checked
! grep -q WARNING "$TMP/out" || fail "warned about another process"

# In general mode the management service counts too, and a certificate that no longer names this
# machine is pointed out.
lib cert
rm -f "$BASE/current/.unverified" "$CONF/raddb/radiusd.conf"
ADDRS=10.1.2.3
ip(){ local a; for a in $ADDRS; do echo "2: ens33    inet $a/24 scope global ens33"; done; }
systemctl(){ if [[ "${FAIL_SERVICE:-}" == "$2" ]]; then echo inactive; return 3; fi; echo active; }
FAIL_SERVICE=rsk-admin; expect_status 0 show_status; ! grep -q rsk-admin "$TMP/out" || fail "developer mode has no management service"
echo general > "$CONF/mode"
expect_status 1 show_status; says "rsk-admin: inactive"; unset FAIL_SERVICE
ensure_web_cert general "" >/dev/null 2>&1
expect_status 0 show_status; says "rsk-admin: active"; says "Health: PASS"
! grep -q WARNING "$TMP/out" || fail "warned about a complete certificate"
ADDRS="10.1.2.3 192.168.7.8"
expect_status 0 show_status; says "WARNING:.*192.168.7.8"

# A configuration check is quiet when it passes and says why when it does not.
freeradius(){ for i in $(seq 100); do echo "loading line $i"; done; echo 'clients.conf[3]: Reference "x" not found'; return "${BROKEN:-0}"; }
expect_status 0 check_radius; [[ ! -s "$TMP/out" ]] || fail "a passing check printed its output"
BROKEN=1; expect_status 1 check_radius; says "clients.conf\[3\]"; says "FAIL: the RADIUS configuration check failed"
[[ $(wc -l < "$TMP/out") -le 25 ]] || fail "the whole dump was printed"
unset BROKEN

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

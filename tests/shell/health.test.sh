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
expect_status 2 restart_checked; says "non-loopback"; says "then run repair"
called "systemctl disable --now rsk-radius" || fail "exposed RADIUS left running"

# Status: every service, the version, and whether the release passed its checks.
mkdir -p "$BASE/current"; echo test-version > "$BASE/current/VERSION"
systemctl(){ if [[ "${FAIL_SERVICE:-}" == "$2" ]]; then echo inactive; return 3; fi; echo active; }
expect_status 0 show_status; says "Health: PASS"; says test-version
FAIL_SERVICE=mariadb; expect_status 1 show_status; says "Health: FAIL"; unset FAIL_SERVICE
touch "$BASE/current/.unverified"; expect_status 1 show_status; says "repair or rollback"

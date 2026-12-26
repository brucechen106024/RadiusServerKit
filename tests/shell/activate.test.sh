. "$(dirname "$0")/../support/shell.sh"
lib health webstate activate
record systemctl
cleanup(){ :; }
two_releases
running_one(){ rm -f "$BASE/current" "$BASE/previous" "$one/.unverified" "$two/.unverified"; ln -sfn "$one" "$BASE/current"; forget; }

listen 127.0.0.1:1812
running_one; expect_status 0 activate_release "$two"; points current "$two"; points previous "$one"
[[ ! -e "$two/.unverified" ]] || fail "a release that passed is still marked"
# Each failure goes back to the release that was running.
running_one; listen 127.0.0.1:53; expect_status 1 activate_release "$two"; says "not listening"
points current "$one"; [[ -e "$two/.unverified" && ! -e "$BASE/previous" ]] || fail "failed release not left marked"
running_one; listen 0.0.0.0:1812; expect_status 1 activate_release "$two"; says "then deploy again"
points current "$one"; called "systemctl restart rsk-web rsk-nginx" || fail "RADIUS must stay off"
running_one; listen 127.0.0.1:1812
systemctl(){ echo "systemctl $*" >> "$CALLS"; [[ "$1 ${2:-}" != "enable --now" ]]; }
expect_status 1 activate_release "$two"; says "service startup failed"; points current "$one"
# An unverified current release is never the rollback target.
record systemctl
running_one; touch "$one/.unverified"; expect_status 0 activate_release "$two"
[[ ! -e "$BASE/previous" ]] || fail "unverified release kept as previous"
# Updating an installation that still proxies succeeds, and says what is left to do.
running_one; rm -f "$BASE/previous"
mkdir -p "$CONF/raddb"; echo 'proxy_requests = yes' > "$CONF/raddb/radiusd.conf"
expect_status 0 activate_release "$two"; says "WARNING: FreeRADIUS proxying"; points current "$two"

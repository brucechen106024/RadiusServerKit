. "$(dirname "$0")/../support/shell.sh"
lib health release mode units webstate
record systemctl freeradius nginx chown
listen 127.0.0.1:1812
two_releases
both(){ ln -sfn "$two" "$BASE/current"; ln -sfn "$one" "$BASE/previous"; }

both; expect_status 0 rollback_release; points current "$one"; points previous "$two"
both; touch "$two/.unverified"; expect_status 0 rollback_release; points current "$one"
[[ ! -e "$BASE/previous" ]] || fail "an unverified release was kept as rollback target"
rm "$two/.unverified"
both; touch "$one/.unverified"; expect_status 2 rollback_release; says BLOCKED; points current "$two"
rm "$one/.unverified"
# A rollback that does not pass its checks goes back.
both; listen 127.0.0.1:53; expect_status 1 rollback_release; points current "$two"
forget; both; listen 0.0.0.0:1812; expect_status 1 rollback_release
called "systemctl restart rsk-web rsk-nginx" || fail "RADIUS must stay off"

listen 127.0.0.1:1812; both; touch "$two/.unverified"
expect_status 0 repair_release
[[ ! -e "$two/.unverified" ]] || fail "repair must clear the mark"
! called rsk-admin || fail "developer mode has no management service"
listen 127.0.0.1:53; touch "$two/.unverified"; expect_status 1 repair_release
[[ -e "$two/.unverified" ]] || fail "a failed repair must keep the mark"

forget; touch "$SYSTEMD/rsk-web.service" "$SYSTEMD/other.service"
expect_status 0 uninstall_services
[[ ! -e "$SYSTEMD/rsk-web.service" && -e "$SYSTEMD/other.service" ]] || fail "only managed units are removed"
called "systemctl daemon-reload" || fail "systemd not reloaded"

# General mode. A release without the web sign-in must never stand behind the LAN configuration.
conf="$CONF/nginx.conf"
web_reply(){ echo 'HTTP/1.0 401 Unauthorized'; }
admin_listening(){ :; }
listen 127.0.0.1:1812
echo 'admin:$2y$05$synthetic' > "$CONF/web.htpasswd"
general(){ both; write_units general >/dev/null; echo general > "$CONF/mode"; rm -f "$two/.unverified"; forget; }
settings(){ sha256sum "$conf" "$CONF/mode" "$SYSTEMD"/*.service; }
# Recorded when the release is switched while the page is still open to the LAN.
ln(){ if web_on_lan; then echo "switched-on-lan ${2##*/}" >> "$CALLS"; fi; command ln "$@"; }

general; was="$(settings)"
RSK_FROM_WEB=1; expect_status 2 rollback_release; says BLOCKED; says "command line"; unset RSK_FROM_WEB
points current "$two"; [[ "$(settings)" == "$was" ]] || fail "a refused rollback changed the settings"
! called restart || fail "a refused rollback restarted services"

general; expect_status 0 rollback_release; points current "$one"; points previous "$two"
! called switched-on-lan || fail "switched before the developer configuration was written"
[[ "$(cat "$CONF/mode")" == developer && ! -e "$SYSTEMD/rsk-admin.service" ]] || fail "not developer mode"
! web_on_lan || fail "old release left behind the LAN configuration"
called "systemctl stop rsk-nginx" || fail "proxy not closed for the switch"
[[ -z "$(find "$CONF" -name 'web-state*')" ]] || fail "saved settings left"

# A rollback that fails its checks, or is interrupted, goes back to general mode as a whole.
general; was="$(settings)"; listen 127.0.0.1:53; expect_status 1 rollback_release
points current "$two"; [[ "$(settings)" == "$was" ]] || fail "general mode not restored"
called "systemctl restart rsk-admin" || fail "management service not back"
listen 127.0.0.1:1812
general; was="$(settings)"
systemctl(){ echo "systemctl $*" >> "$CALLS"; if [[ $1 == enable && $2 == rsk-radius && ! -e "$TMP/signalled" ]]; then : > "$TMP/signalled"; kill -TERM $BASHPID; fi; }
expect_status 143 rollback_release; points current "$two"
[[ "$(settings)" == "$was" ]] || fail "general mode not restored after a signal"
record systemctl
general; was="$(settings)"; nginx(){ return 1; }; expect_status 1 rollback_release
points current "$two"; [[ "$(settings)" == "$was" ]] || fail "general mode not restored after a bad configuration"
record nginx

# A release with the web sign-in keeps the mode, from the page too.
: > "$one/scripts/lib/mode.sh"
general; was="$(settings)"
RSK_FROM_WEB=1; expect_status 0 rollback_release; unset RSK_FROM_WEB
points current "$one"; [[ "$(settings)" == "$was" ]] || fail "settings changed"
called "systemctl restart rsk-nginx" || fail "proxy not restarted"
! called "restart rsk-admin" || fail "the running job would lose its service"

# A repair never opens the proxy in front of a web service that asks for no password.
general; web_reply(){ echo 'HTTP/1.0 200 OK'; }
expect_status 1 repair_release; says "does not ask for a password"
! called "restart rsk-nginx" || fail "proxy opened without a password"
web_reply(){ echo 'HTTP/1.0 401 Unauthorized'; }; forget
expect_status 0 repair_release; ! called "restart rsk-admin" || fail "repair restarted the management service"

# A successful repair brings the management service back: a failed first deployment disables it.
# It is never restarted, since a repair started from the page runs inside it.
called "systemctl enable --now rsk-admin" || fail "repair did not start the management service"
# A repair that fails leaves it alone.
forget; listen 127.0.0.1:53; expect_status 1 repair_release; ! called rsk-admin || fail "a failed repair touched the management service"
listen 127.0.0.1:1812
# Nor does a repair pass when that service does not come up.
forget; touch "$two/.unverified"; admin_listening(){ return 1; }
expect_status 1 repair_release; says "did not come up"
[[ -e "$two/.unverified" ]] || fail "a failed repair must keep the mark"
admin_listening(){ :; }
systemctl(){ echo "systemctl $*" >> "$CALLS"; [[ "$*" != "enable --now rsk-admin" ]]; }
expect_status 1 repair_release
[[ -e "$two/.unverified" ]] || fail "a failed repair must keep the mark"
record systemctl; rm "$two/.unverified"

forget; expect_status 0 uninstall_services
[[ ! -e "$SYSTEMD/rsk-admin.service" ]] || fail "management service left behind"
called "systemctl disable --now rsk-admin" || fail "management service left running"

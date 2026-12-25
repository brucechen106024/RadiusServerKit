. "$(dirname "$0")/../support/shell.sh"
lib health release
record systemctl freeradius nginx
listen 127.0.0.1:1812
one="$BASE/releases/one" two="$BASE/releases/two"
fake_release "$one"; fake_release "$two"
both(){ ln -sfn "$two" "$BASE/current"; ln -sfn "$one" "$BASE/previous"; }
points(){ [[ "$(readlink -f "$BASE/$1")" == "$(readlink -f "$2")" ]] || fail "$1 is not ${2##*/}"; }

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
listen 127.0.0.1:53; touch "$two/.unverified"; expect_status 1 repair_release
[[ -e "$two/.unverified" ]] || fail "a failed repair must keep the mark"

forget; touch "$SYSTEMD/rsk-web.service" "$SYSTEMD/other.service"
expect_status 0 uninstall_services
[[ ! -e "$SYSTEMD/rsk-web.service" && -e "$SYSTEMD/other.service" ]] || fail "only managed units are removed"
called "systemctl daemon-reload" || fail "systemd not reloaded"

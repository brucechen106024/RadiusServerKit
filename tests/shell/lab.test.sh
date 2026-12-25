. "$(dirname "$0")/../support/shell.sh"
lib lab
record apt-get systemctl
HELPER=helper
helper(){ echo "$1" >> "$CALLS"; [[ "${FAIL_LAB:-}" != "$1" ]]; }

expect_status 0 lab_suite; says "currently BLOCKED"
[[ "$(cat "$CALLS")" == $'lab-direct\nlab-wired' ]] || fail "suite runs direct then wired"
forget; FAIL_LAB=lab-direct; expect_status 1 lab_suite
called lab-wired || fail "a failing lab must not skip the next one"
unset FAIL_LAB

forget; expect_status 0 lab_setup
called "apt-get install -y --no-upgrade eapoltest" || fail "lab tools not installed without upgrade"
called "systemctl disable --now hostapd.service" || fail "hostapd left enabled"

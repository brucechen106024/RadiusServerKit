. "$(dirname "$0")/../support/shell.sh"
lib apt lab
record apt-get systemctl
# Not the answer of the machine running this test.
dpkg-query(){ return 1; }
HELPER=helper
helper(){ echo "$1" >> "$CALLS"; [[ "${FAIL_LAB:-}" != "$1" ]]; }

expect_status 0 lab_suite; says "currently BLOCKED"
[[ "$(cat "$CALLS")" == $'lab-direct\nlab-wired' ]] || fail "suite runs direct then wired"
forget; FAIL_LAB=lab-direct; expect_status 1 lab_suite
called lab-wired || fail "a failing lab must not skip the next one"
unset FAIL_LAB

forget; expect_status 0 lab_setup
called "apt-get install -y --no-upgrade eapoltest" || fail "lab tools not installed without upgrade"
grep -q '^apt-get install .*-o DPkg::Lock::Timeout=600' "$CALLS" || fail "a busy package lock would abort lab-setup"
called "systemctl disable --now hostapd.service" || fail "hostapd left enabled"

# Only a hostapd that lab-setup itself brought in has its service switched off.
lab_line=" $(grep -m1 '^apt-get install' "$CALLS") "
for tool in hostapd wpasupplicant nftables tcpdump tshark iputils-ping; do
 [[ "$lab_line" == *" $tool "* ]] || fail "lab tool not installed: $tool"
done
dpkg-query(){ echo 'install ok installed'; }
forget; expect_status 0 lab_setup
! grep -q '^systemctl' "$CALLS" || fail "someone's own hostapd was stopped"
dpkg-query(){ return 1; }
forget; expect_status 0 lab_setup
called "systemctl disable --now hostapd.service" || fail "the packaged hostapd service was left enabled"
# A version the owner put on hold is still theirs.
dpkg-query(){ echo 'hold ok installed'; }
forget; expect_status 0 lab_setup
! grep -q '^systemctl' "$CALLS" || fail "a held hostapd was stopped"

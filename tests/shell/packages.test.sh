. "$(dirname "$0")/../support/shell.sh"
# The block that stops services starting is at a fixed path, whatever the environment says.
POLICY="$TMP/from-environment"
lib packages
[[ "$POLICY" == /usr/sbin/policy-rc.d ]] || fail "policy path taken from the environment"
POLICY="$TMP/policy-rc.d"
# `blocked`: dpkg would be told not to start any service (policy-rc.d exits 101).
state(){ local code=0; if [[ -x $POLICY ]]; then "$POLICY" || code=$?; fi; [[ $code == 101 ]] && echo blocked || { [[ -e $POLICY ]] && echo present || echo none; }; }
apt-get(){ echo "apt-get $* policy=$(state)" >> "$CALLS"; }
systemctl(){ echo "systemctl $* policy=$(state)" >> "$CALLS"; }

expect_status 0 install_packages 1
grep -q '^apt-get install -y freeradius .*policy=blocked$' "$CALLS" || fail "first install must block service starts"
[[ ! -e "$POLICY" ]] || fail "policy file left behind"
called "systemctl disable --now nginx.service policy=none" || fail "the block must end with the install, before services are touched"
forget; expect_status 0 install_packages 0
grep -q '^apt-get install .*policy=none$' "$CALLS" || fail "an update needs no policy file"
: > "$POLICY"; expect_status 2 install_packages 1; says "manual review"
[[ -e "$POLICY" ]] || fail "someone else's policy file removed"

. "$(dirname "$0")/../support/shell.sh"
# The block that stops services starting is at a fixed path, whatever the environment says.
POLICY="$TMP/from-environment"
lib apt packages
# What dpkg already has.
PRESENT=""
dpkg-query(){ [[ " $PRESENT " == *" ${@: -1} "* ]] && echo 'install ok installed'; }
[[ "$POLICY" == /usr/sbin/policy-rc.d ]] || fail "policy path taken from the environment"
POLICY="$TMP/policy-rc.d"
# `blocked`: dpkg would be told not to start any service (policy-rc.d exits 101).
state(){ local code=0; if [[ -x $POLICY ]]; then "$POLICY" || code=$?; fi; [[ $code == 101 ]] && echo blocked || { [[ -e $POLICY ]] && echo present || echo none; }; }
apt-get(){ echo "apt-get $* policy=$(state)" >> "$CALLS"; }
systemctl(){ echo "systemctl $* policy=$(state)" >> "$CALLS"; }

expect_status 0 install_packages 1
grep -q '^apt-get install -y freeradius .*policy=blocked$' "$CALLS" || fail "first install must block service starts"
# Waiting for another package run must not keep every other service from starting.
[[ "$(grep -m1 '^apt-get install' "$CALLS")" == 'apt-get install -y -o DPkg::Lock::Timeout=600 policy=none' ]] || fail "the block was up while waiting for the lock"
[[ ! -e "$POLICY" ]] || fail "policy file left behind"
called "systemctl disable --now nginx.service policy=none" || fail "the block must end with the install, before services are touched"
forget; expect_status 0 install_packages 0
grep -q '^apt-get install .*policy=none$' "$CALLS" || fail "an update needs no policy file"
: > "$POLICY"; expect_status 2 install_packages 1; says "manual review"
[[ -e "$POLICY" ]] || fail "someone else's policy file removed"

# A production install brings only what the services run with. Test tools come with lab-setup, and
# a hostapd that is already there belongs to someone else.
rm -f "$POLICY"; forget; expect_status 0 install_packages 1
installed="$(grep '^apt-get install .*freeradius' "$CALLS")"
for need in freeradius freeradius-utils freeradius-mysql mariadb-server nginx apache2-utils openssl iproute2; do
 [[ " $installed " == *" $need "* ]] || fail "production package missing: $need"
done
for lab_only in hostapd wpasupplicant nftables tcpdump tshark iputils-ping eapoltest; do
 [[ " $installed " != *" $lab_only "* ]] || fail "lab tool installed for production: $lab_only"
done
! grep -q hostapd "$CALLS" || fail "a production install touched hostapd"

# A freshly booted Ubuntu runs its own updates for minutes: wait for the package lock, do not fail.
grep -q '^apt-get install .*-o DPkg::Lock::Timeout=600' "$CALLS" || fail "a busy package lock would abort the install"

# Distro services that were here before an update are someone's own: leave them alone.
PRESENT="freeradius nginx"; forget; expect_status 0 install_packages 0
! grep -q '^systemctl' "$CALLS" || fail "an update switched off services it did not install"
# An interrupted first install left them behind; they are still ours to switch off.
rm -f "$POLICY"; forget; expect_status 0 install_packages 1
called "systemctl disable --now freeradius.service" || fail "distro RADIUS left enabled on a first install"

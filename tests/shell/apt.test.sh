. "$(dirname "$0")/../support/shell.sh"
lib apt

# A held package is still an installed one; a removed package with its settings left is not.
dpkg-query(){ [[ -n "$STATUS" ]] && echo "$STATUS"; }
for STATUS in 'install ok installed' 'hold ok installed'; do expect_status 0 installed hostapd; done
for STATUS in 'deinstall ok config-files' 'unknown ok not-installed' ''; do expect_status 1 installed hostapd; done

# The lock timeout option does not cover the package lists, so a busy lock has to be retried.
attempts(){ grep -c '^apt-get update' "$CALLS" || true; }
apt-get(){
 echo "apt-get $*" >> "$CALLS"
 (( $(attempts) > BUSY )) && return "$CODE"
 echo 'E: Could not get lock /var/lib/apt/lists/lock. It is held by process 1 (apt-get)'; return 100
}
BUSY=2 CODE=0; expect_status 0 apt_update
[[ $(attempts) == 3 ]] || fail "expected 3 attempts, got $(attempts)"
# Anything else fails at once, with apt's own status and message.
apt-get(){ echo "apt-get $*" >> "$CALLS"; echo 'E: The repository is not signed.'; return 100; }
forget; expect_status 100 apt_update; says "not signed"
[[ $(attempts) == 1 ]] || fail "a real failure was retried"
apt-get(){ echo "apt-get $*" >> "$CALLS"; echo 'E: Could not get lock'; return 100; }
forget; expect_status 100 apt_update
[[ $(attempts) == 60 ]] || fail "a lock held for good must end the run, got $(attempts)"

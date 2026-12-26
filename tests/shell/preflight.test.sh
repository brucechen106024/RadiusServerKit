. "$(dirname "$0")/../support/shell.sh"
lib apt preflight

expect_status 0 check_platform ubuntu 24.04 x86_64
expect_status 2 check_platform ubuntu 22.04 x86_64; says BLOCKED
expect_status 2 check_platform debian 24.04 x86_64
expect_status 2 check_platform ubuntu 24.04 aarch64; says x86_64

fake_release "$TMP/src"
expect_status 0 check_release "$TMP/src"
echo '1.0; rm -rf /' > "$TMP/src/VERSION"; expect_status 2 check_release "$TMP/src"
rm "$TMP/src/manifest.json"; expect_status 2 check_release "$TMP/src"; says "manifest or lockfile missing"

# Only a dedicated machine is taken over.
installed=""; ports=""
dpkg-query(){ [[ -z "$installed" ]] || echo 'install ok installed'; }
ss(){ [[ -z "$ports" ]] || echo "tcp LISTEN 0 0 $ports 0.0.0.0:*"; }
expect_status 0 check_machine
[[ -f "$CONF/provisioning" ]] || fail "provisioning not marked"
installed=1; expect_status 0 check_machine
rm "$CONF/provisioning"; expect_status 2 check_machine; says "existing service packages"
dpkg-query(){ echo 'hold ok installed'; }; expect_status 2 check_machine; says "existing service packages"
dpkg-query(){ [[ -z "$installed" ]] || echo 'install ok installed'; }
installed=""; ports=0.0.0.0:443; expect_status 2 check_machine; says "port occupied"
touch "$CONF/managed" "$CONF/rust-managed"; expect_status 0 check_machine
rm "$CONF/rust-managed"; expect_status 2 check_machine; says "Python alpha"

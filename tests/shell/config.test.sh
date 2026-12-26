. "$(dirname "$0")/../support/shell.sh"
lib health config
record chown freeradius
release="$TMP/release"; fake_release "$release"
printf '#!/bin/sh\necho init >> "%s"\nmkdir -p "%s/raddb"\n' "$CALLS" "$CONF" > "$release/bin/rsk-helper"
openssl(){
    [[ "$1" == rand ]] || fail "the web certificate belongs to cert.sh"
    echo synthetic-password
}
htpasswd(){ cat > "$TMP/stdin"; echo "htpasswd $*" >> "$CALLS"; : > "$CONF/web.htpasswd"; }
touch "$CONF/provisioning"

expect_status 0 init_config
for f in managed rust-managed raddb web.htpasswd; do [[ -e "$CONF/$f" ]] || fail "missing $f"; done
[[ ! -e "$CONF/provisioning" ]] || fail "provisioning mark left"
[[ "$(cat "$TMP/stdin")" == synthetic-password ]] || fail "password must go through stdin"
! grep -q synthetic-password "$CALLS" "$TMP/out" || fail "password in arguments or output"
[[ "$(stat -c %a "$CONF/admin-initial-password")" == 600 ]] || fail "secrets readable"
# Updates keep configuration, identities and certificates.
forget; expect_status 0 init_config
[[ ! -s "$CALLS" ]] || fail "second run changed the configuration"

# A rejected configuration stops the installation and shows the reason.
rm -f "$CONF/managed"
freeradius(){ echo 'radiusd.conf[9]: syntax error'; return 1; }
expect_status 1 init_config; says "radiusd.conf\[9\]: syntax error"
[[ ! -e "$CONF/managed" ]] || fail "marked as installed"

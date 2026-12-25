. "$(dirname "$0")/../support/shell.sh"
lib config
record chown freeradius
release="$TMP/release"; fake_release "$release"
printf '#!/bin/sh\necho init >> "%s"\nmkdir -p "%s/raddb"\n' "$CALLS" "$CONF" > "$release/bin/rsk-helper"
openssl(){
    if [[ "$1" == rand ]]; then echo synthetic-password; return; fi
    echo "openssl $1" >> "$CALLS"; : > "$CONF/web.key"; : > "$CONF/web.pem"
}
htpasswd(){ cat > "$TMP/stdin"; echo "htpasswd $*" >> "$CALLS"; : > "$CONF/web.htpasswd"; }
touch "$CONF/provisioning"

expect_status 0 init_config
for f in managed rust-managed raddb web.pem web.htpasswd; do [[ -e "$CONF/$f" ]] || fail "missing $f"; done
[[ ! -e "$CONF/provisioning" ]] || fail "provisioning mark left"
[[ "$(cat "$TMP/stdin")" == synthetic-password ]] || fail "password must go through stdin"
! grep -q synthetic-password "$CALLS" "$TMP/out" || fail "password in arguments or output"
[[ "$(stat -c %a "$CONF/admin-initial-password")" == 600 && "$(stat -c %a "$CONF/web.key")" == 600 ]] || fail "secrets readable"
# Updates keep configuration, identities and certificates.
forget; expect_status 0 init_config
[[ ! -s "$CALLS" ]] || fail "second run changed the configuration"

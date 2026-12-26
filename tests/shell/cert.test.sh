. "$(dirname "$0")/../support/shell.sh"
lib cert
umask 027
ADDRS="10.1.2.3"
ip(){ echo "ip $*" >> "$CALLS"; local a; for a in $ADDRS; do echo "2: ens33    inet $a/24 brd 10.1.2.255 scope global ens33\\       valid_lft forever"; done; }
pem="$CONF/web.pem" key="$CONF/web.key"
names(){ openssl x509 -in "$pem" -noout -ext subjectAltName | tr -d ' ' | tr ',' '\n'; }
has(){ names | grep -qxF -- "$1" || { names >&2; fail "certificate lacks $1"; }; }
sums(){ sha256sum "$pem" "$key"; stat -c '%a %Y %i' "$pem" "$key"; }
quiet(){ ! grep -q WARNING "$TMP/out" || { cat "$TMP/out" >&2; fail "unexpected warning"; }; }

expect_status 0 ensure_web_cert developer server.example; quiet
called "ip -4 -o addr show scope global" || fail "loopback addresses not excluded"
for name in DNS:radiusserverkit DNS:localhost DNS:server.example IPAddress:127.0.0.1 IPAddress:10.1.2.3; do has "$name"; done
[[ "$(openssl x509 -in "$pem" -noout -subject -issuer -nameopt RFC2253)" == $'subject=CN=radiusserverkit\nissuer=CN=radiusserverkit' ]] || fail "not marked as ours"
[[ "$(stat -c %a "$key")" == 600 && "$(stat -c %a "$pem")" == 644 ]] || fail "wrong permissions"
[[ "$(openssl x509 -in "$pem" -noout -pubkey)" == "$(openssl pkey -in "$key" -pubout)" ]] || fail "key does not belong to the certificate"
[[ -z "$(find "$CONF" -name '*.new')" ]] || fail "temporary files left"

# Complete: kept.
before="$(sums)"
expect_status 0 ensure_web_cert general server.example; quiet
expect_status 0 ensure_web_cert general ""; quiet
[[ "$(sums)" == "$before" ]] || fail "a complete certificate was replaced"
# An address is missing: only the general mode needs it.
ADDRS="10.1.2.3 192.168.7.8"
expect_status 0 ensure_web_cert developer server.example
[[ "$(sums)" == "$before" ]] || fail "developer mode replaced the certificate"
expect_status 0 ensure_web_cert general server.example; says "192.168.7.8"
has IPAddress:192.168.7.8; has DNS:server.example
# The host the server was registered with counts too, whatever its form.
expect_status 0 ensure_web_cert general 203.0.113.5; has IPAddress:203.0.113.5
expect_status 0 ensure_web_cert general 2001:db8::5; has IPAddress:2001:DB8:0:0:0:0:0:5
before="$(sums)"
expect_status 0 ensure_web_cert general 2001:db8::5
[[ "$(sums)" == "$before" ]] || fail "an IPv6 host was not recognised"

# A host cannot add names of its own, and a failed attempt keeps what was there.
expect_status 2 ensure_web_cert general 'x,IP:198.51.100.1'; says BLOCKED
ADDRS="10.9.9.9"
openssl(){ if [[ $1 == req ]]; then echo partial > "$CONF/web.key.new"; return 1; fi; command openssl "$@"; }
expect_status 1 ensure_web_cert general ""; says "FAIL:"
unset -f openssl
[[ "$(sums)" == "$before" && -z "$(find "$CONF" -name '*.new')" ]] || fail "a failed attempt changed the certificate"

# Anyone else's certificate stays as it is, byte for byte, permissions included.
keeps_theirs(){
    local mode
    chmod 640 "$key" "$pem"; before="$(sums)"
    for mode in general developer; do
        expect_status 0 ensure_web_cert "$mode" server.example; says "WARNING:"
        [[ "$(sums)" == "$before" ]] || fail "someone else's certificate changed ($1, $mode)"
    done
}
own(){ openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "$1" -keyout "$key" -out "$pem" 2>/dev/null; }
own /CN=owner.example; keeps_theirs "another name"
own /O=Owner/CN=radiusserverkit; keeps_theirs "our name among others"
# Issued by the owner's CA to our name.
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj /CN=OwnerCA -keyout "$TMP/ca.key" -out "$TMP/ca.pem" 2>/dev/null
openssl req -new -newkey rsa:2048 -nodes -subj /CN=radiusserverkit -keyout "$key" -out "$TMP/csr" 2>/dev/null
openssl x509 -req -in "$TMP/csr" -CA "$TMP/ca.pem" -CAkey "$TMP/ca.key" -CAcreateserial -days 2 -out "$pem" 2>/dev/null
keeps_theirs "issued by another"
echo 'not a certificate' > "$pem"; keeps_theirs "unreadable"

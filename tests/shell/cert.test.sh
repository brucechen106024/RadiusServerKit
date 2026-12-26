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
# Fails half way, having written wherever it was told to.
openssl(){
    [[ $1 == req ]] || { command openssl "$@"; return; }
    while (( $# )); do [[ $1 != -keyout && $1 != -out ]] || echo partial > "$2"; shift; done
    return 1
}
expect_status 1 ensure_web_cert general ""; says "FAIL:"
unset -f openssl
[[ "$(sums)" == "$before" && -z "$(find "$CONF" -name '*.new')" ]] || fail "a failed attempt changed the certificate"

# A key that is already there may be someone's only copy, say one waiting for its certificate:
# it is put aside, never over an earlier copy.
kept(){ find "$CONF" -name 'web.key.kept*' | sort; }
holds(){ local f; for f in $(kept); do [[ "$(cat "$f")" != "$1" ]] || return 0; done; return 1; }
pair(){ [[ "$(openssl x509 -in "$pem" -noout -pubkey)" == "$(openssl pkey -in "$key" -pubout)" ]] || fail "key does not belong to the certificate"; }
rm -f "$pem" "$CONF"/web.key.kept*
for theirs in "first key" "second key"; do
    rm -f "$pem"; echo "$theirs" > "$key"; chmod 640 "$key"
    expect_status 0 ensure_web_cert general ""; says "WARNING:"
    holds "$theirs" || fail "$theirs was lost"
    says "$(find "$CONF" -name 'web.key.kept*' -newer "$TMP/calls" | head -1)"
    pair
    touch "$TMP/calls"
done
holds "first key" || fail "an earlier copy was overwritten"
for f in $(kept); do [[ "$(stat -c %a "$f")" == 600 ]] || fail "kept key is readable"; done
# Also when one of ours is made again: the key may no longer be the one it was made with.
echo "third key" > "$key"; ADDRS="10.4.4.4"
expect_status 0 ensure_web_cert general ""; says "WARNING:"
holds "third key" || fail "key replaced without a copy"; pair
# The key of the certificate being replaced is nobody's only copy: no more of them pile up.
rm -f "$CONF"/web.key.kept*; ADDRS="10.5.5.5"
expect_status 0 ensure_web_cert general ""; quiet; has IPAddress:10.5.5.5; pair
[[ -z "$(kept)" ]] || fail "the key of our own certificate was kept again"
# An empty certificate is no certificate, and nothing of anyone's.
: > "$pem"; expect_status 0 ensure_web_cert developer ""; pair
# A first run stopped between the two renames leaves a key alone; the next run finishes the job.
rm -f "$pem" "$key" "$CONF"/web.key.kept*
mv(){ [[ $2 != *web.pem.new ]] || return 1; command mv "$@"; }
expect_status 1 ensure_web_cert general ""
unset -f mv
[[ -f "$key" && ! -e "$pem" ]] || fail "not the interrupted state"
expect_status 0 ensure_web_cert general ""; pair
[[ -z "$(find "$CONF" -name '*.new')" ]] || fail "temporary files left"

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

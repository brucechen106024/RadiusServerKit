# Shared by tests/shell/*.test.sh: a scratch installation and shell-function mocks. Dev-only.
set -Eeuo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf -- "$TMP"' EXIT
BASE="$TMP/base" CONF="$TMP/conf" DATA="$TMP/data" SYSTEMD="$TMP/systemd"
UNITS=(rsk-radius rsk-web rsk-nginx)
CALLS="$TMP/calls"
mkdir -p "$BASE/releases" "$CONF" "$DATA/reports" "$SYSTEMD"
: > "$CALLS"

lib(){ local name; for name in "$@"; do . "$ROOT/scripts/lib/$name.sh"; done; }
# Each named command only records how it was called.
record(){ local name; for name in "$@"; do eval "$name(){ echo \"$name \$*\" >> \"\$CALLS\"; }"; done; }
called(){ grep -qF -- "$1" "$CALLS"; }
forget(){ : > "$CALLS"; }
fail(){ echo "FAIL: $*" >&2; exit 1; }
# Runs in a subshell, so a function that exits does not end the test.
# `set -e` stays on inside, as in the real scripts: bash drops it anywhere left of `||`.
expect_status(){
    local want=$1 got; shift
    set +e
    ( set -e; "$@" ) > "$TMP/out" 2>&1
    got=$?
    set -e
    [[ $got == "$want" ]] || { cat "$TMP/out" >&2; fail "expected $want, got $got: $*"; }
}
says(){ grep -q -- "$1" "$TMP/out" || { cat "$TMP/out" >&2; fail "output lacks: $1"; }; }
# A release directory the way the deployment uploads it.
fake_release(){
    mkdir -p "$1/bin" "$1/scripts/lib"
    echo 0.2.0-alpha.1 > "$1/VERSION"
    echo '{}' > "$1/manifest.json"; : > "$1/Cargo.lock"
    printf '#!/bin/sh\n' > "$1/bin/rsk-helper"; cp "$1/bin/rsk-helper" "$1/bin/rsk-server"
    chmod +x "$1/bin/rsk-helper" "$1/bin/rsk-server"
}
# Two installed releases, and where `current` or `previous` points.
two_releases(){ one="$BASE/releases/one" two="$BASE/releases/two"; fake_release "$one"; fake_release "$two"; }
points(){ [[ "$(readlink -f "$BASE/$1")" == "$(readlink -f "$2")" ]] || fail "$1 is not ${2##*/}"; }
# What the daemon listens on, as `ss -H -lun` prints it.
listen(){ printf '%s\n' "$@" > "$TMP/listen"; ss(){ awk '{print "udp UNCONN 0 0 " $1}' "$TMP/listen" | awk '{print $2, $3, $4, $5}'; }; }
sleep(){ :; }

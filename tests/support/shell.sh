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
# A copy of install.sh that works under $TMP. The blocks named are the real ones and the others
# empty; standard input stands in for the machine and is loaded after them all.
install_copy(){
    local block
    src="$TMP/src"; fake_release "$src"
    for block in "$ROOT"/scripts/lib/*.sh; do : > "$src/scripts/lib/${block##*/}"; done
    for block; do cp "$ROOT/scripts/lib/$block.sh" "$src/scripts/lib/"; done
    cat > "$src/stubs.sh"
    sed -e '/EUID == 0/d' -e '/^CONF=/d' -e '/^SYSTEMD=/d' -e "s|/run/|$TMP/run/|g" \
        -e '/^for block in/a . "$SRC/stubs.sh"' "$ROOT/scripts/install.sh" > "$TMP/install.sh"
    ! grep -Eq '(^|[ =>])/(etc/(radiusserverkit|systemd)|opt|var|run)/' <(grep -Ev '^[[:space:]]*echo ' "$TMP/install.sh") || fail "a path of the real machine is left in the copy"
}
run_install(){ CONF="$CONF" BASE="$BASE" DATA="$DATA" SYSTEMD="$SYSTEMD" CALLS="$CALLS" TMP="$TMP" FAIL_AT="${FAIL_AT:-}" bash "$TMP/install.sh" "$src" "$@"; }

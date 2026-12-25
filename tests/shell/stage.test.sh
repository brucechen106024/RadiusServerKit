. "$(dirname "$0")/../support/shell.sh"
lib stage
record chown

fake_release "$TMP/src"; echo code > "$TMP/src/scripts/lib/a.sh"
install_release "$TMP/src" 0.2.0-alpha.1
[[ "$release" == "$BASE/releases/0.2.0-alpha.1-"* ]] || fail "unexpected release path $release"
for f in VERSION manifest.json Cargo.lock bin/rsk-server bin/rsk-helper scripts/lib/a.sh; do
    [[ -f "$release/$f" ]] || fail "missing $f"
done
[[ -x "$release/bin/rsk-helper" ]] || fail "helper not executable"
(( (8#$(stat -c %a "$release/scripts/lib/a.sh") & 8#022) == 0 )) || fail "writable by group or others"
called "chown -R root:root $release" || fail "release not owned by root"

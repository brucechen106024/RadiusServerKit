#!/usr/bin/env bash
# manage.sh as a program: which block each action runs and what exit status comes back.
# Runs a temp copy with mocked services and helper; nothing on the system is touched.
. "$(dirname "$0")/support/shell.sh"
# Replace paths and guard ONLY in the temporary fixture, never in production.
sed -e "s|^BASE=.*|BASE=$BASE|" \
    -e "s|^CONF=.*|CONF=$CONF|" \
    -e "s|^DATA=.*|DATA=$DATA|" \
    -e 's|^ \[\[ \$EUID == 0 \]\].*$| : # fixture only|' \
    -e "s|/run/lock/radiusserverkit-deploy.lock|$TMP/test.lock|" "$ROOT/scripts/manage.sh" > "$TMP/manage.sh"
cp -r "$ROOT/scripts/lib" "$TMP/lib"
mkdir -p "$BASE/current/bin" "$TMP/mock"
echo test-version > "$BASE/current/VERSION"
touch "$CONF/managed"
cat > "$TMP/mock/systemctl" <<'MOCK'
#!/usr/bin/env bash
[[ "$1" == is-active ]] || exit 99
if [[ "${FAIL_SERVICE:-}" == "$2" ]]; then echo inactive; exit 3; fi
echo active
MOCK
cat > "$BASE/current/bin/rsk-helper" <<'MOCK'
#!/usr/bin/env bash
echo "$1" >> "$TEST_CALLS"
[[ "$1" != lab-wireless ]] || exit 2
MOCK
chmod +x "$TMP/mock/systemctl" "$BASE/current/bin/rsk-helper"
export PATH="$TMP/mock:$PATH" TEST_CALLS="$CALLS"
manage(){ bash "$TMP/manage.sh" "$@"; }

expect_status 0 manage status; says "Health: PASS"
FAIL_SERVICE=rsk-radius; export FAIL_SERVICE; expect_status 1 manage status; says "Health: FAIL"; unset FAIL_SERVICE
echo '{"dispatched":1}' > "$DATA/reports/a.json"
expect_status 0 manage report; says '"dispatched":1'
# A report needs no deployment lock: one can be read while a deployment runs.
( flock 9; expect_status 0 manage report ) 9>"$TMP/test.lock" || fail "report waited for the lock"
# Root is checked before the reports are read.
sed -e "s|^BASE=.*|BASE=$BASE|" -e "s|^CONF=.*|CONF=$CONF|" -e "s|^DATA=.*|DATA=$DATA|" \
    "$ROOT/scripts/manage.sh" > "$TMP/guarded.sh"
if [[ $EUID != 0 ]]; then expect_status 2 bash "$TMP/guarded.sh" report; says "Root required"; fi
expect_status 0 manage test
[[ "$(cat "$CALLS")" == $'lab-direct\nlab-wired' ]] || fail "the suite did not reach the helper"
forget; expect_status 2 manage lab-wireless
called lab-wireless || fail "wireless did not reach the helper"
expect_status 2 manage reset; says BLOCKED
expect_status 2 manage no-such-action; says "Unsupported fixed action"
echo "PASS: manage.sh dispatch"

# The test support must not hide what `set -e` would stop at in the real scripts.
. "$(dirname "$0")/../support/shell.sh"
probe(){ false; echo "carried on"; }
expect_status 1 probe
! grep -q "carried on" "$TMP/out" || fail "set -e was off inside the function under test"

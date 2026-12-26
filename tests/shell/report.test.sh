. "$(dirname "$0")/../support/shell.sh"
lib report
expect_status 0 show_reports
[[ ! -s "$TMP/out" ]] || fail "output without reports"
echo '{"a":1}' > "$DATA/reports/a.json"
echo secret > "$TMP/secret"; ln -s "$TMP/secret" "$DATA/reports/b.json"
mkdir "$DATA/reports/c.json"; echo other > "$DATA/reports/d.txt"
expect_status 0 show_reports
[[ "$(grep . "$TMP/out")" == '{"a":1}' ]] || fail "only regular report files are printed"
# A directory that cannot be read must not look like a machine without reports.
chmod 000 "$DATA/reports"
refused=0
if [[ ! -r "$DATA/reports" ]]; then ( expect_status 2 show_reports; says "cannot read" ) || refused=1; fi
chmod 700 "$DATA/reports"
[[ $refused == 0 ]] || exit 1
# Readable names without the right to open them are no better.
chmod 600 "$DATA/reports"
if [[ ! -x "$DATA/reports" ]]; then ( expect_status 2 show_reports; says "cannot read" ) || refused=1; fi
chmod 700 "$DATA/reports"
[[ $refused == 0 ]] || exit 1
# A machine without the directory is not installed properly: that is not an empty list.
rm -rf "$DATA/reports"
expect_status 2 show_reports; says "missing"
# Nor may the directory be swapped for a link to somewhere else.
mkdir "$TMP/elsewhere"; echo '{"b":2}' > "$TMP/elsewhere/a.json"; ln -s "$TMP/elsewhere" "$DATA/reports"
expect_status 2 show_reports; says "missing"
! grep -q '"b"' "$TMP/out" || fail "a linked directory was read"

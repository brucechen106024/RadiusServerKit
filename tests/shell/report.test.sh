. "$(dirname "$0")/../support/shell.sh"
lib report
expect_status 0 show_reports
[[ ! -s "$TMP/out" ]] || fail "output without reports"
echo '{"a":1}' > "$DATA/reports/a.json"
echo secret > "$TMP/secret"; ln -s "$TMP/secret" "$DATA/reports/b.json"
mkdir "$DATA/reports/c.json"; echo other > "$DATA/reports/d.txt"
expect_status 0 show_reports
[[ "$(grep . "$TMP/out")" == '{"a":1}' ]] || fail "only regular report files are printed"

# JSON Lines of reports. No arbitrary paths or sensitive log output.
show_reports(){
 local f
 if [[ -d "$DATA/reports" && ! ( -r "$DATA/reports" && -x "$DATA/reports" ) ]]; then
  echo "BLOCKED: cannot read $DATA/reports" >&2; return 2
 fi
 for f in "$DATA"/reports/*.json; do [[ -f "$f" && ! -L "$f" ]] || continue; cat "$f";printf '\n';done
}

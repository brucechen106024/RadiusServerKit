# JSON Lines of reports. No arbitrary paths or sensitive log output.
show_reports(){
 local f
 # install.sh creates this directory: only an existing, empty one means "no reports yet".
 if [[ ! -d "$DATA/reports" || -L "$DATA/reports" ]]; then
  echo "BLOCKED: report directory missing: $DATA/reports" >&2; return 2
 fi
 if [[ ! -r "$DATA/reports" || ! -x "$DATA/reports" ]]; then
  echo "BLOCKED: cannot read $DATA/reports" >&2; return 2
 fi
 for f in "$DATA"/reports/*.json; do [[ -f "$f" && ! -L "$f" ]] || continue; cat "$f";printf '\n';done
}

# JSON Lines of reports. No arbitrary paths or sensitive log output.
show_reports(){
 local f
 for f in "$DATA"/reports/*.json; do [[ -f "$f" && ! -L "$f" ]] || continue; cat "$f";printf '\n';done
}

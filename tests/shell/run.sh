#!/usr/bin/env bash
# Runs the shell block tests: all of them, or the ones named. Dev-only; needs Linux.
cd "$(dirname "$0")" || exit 2
names=("$@")
[[ ${#names[@]} -gt 0 ]] || for f in *.test.sh; do names+=("${f%.test.sh}"); done
result=0
for name in "${names[@]}"; do
    if bash "$name.test.sh"; then echo "PASS: shell $name"; else echo "FAIL: shell $name"; result=1; fi
done
exit "$result"

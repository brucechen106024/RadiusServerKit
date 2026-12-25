#!/usr/bin/env bash
# Offline regression: run a temp copy of manage.sh with mocked services and helper.
# No real systemctl, apt, sudo, system files, or network namespace operations.
set -euo pipefail
src="$(cd "$(dirname "$0")/.." && pwd)/scripts/manage.sh"
tmp="$(mktemp -d)"
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp/base/current/bin" "$tmp/conf" "$tmp/data" "$tmp/mock"
printf 'test-version\n' > "$tmp/base/current/VERSION"
touch "$tmp/conf/managed"
# Replace paths and guard ONLY in the temporary fixture, never in production.
sed -e "s|^BASE=.*|BASE=$tmp/base|" \
    -e "s|^CONF=.*|CONF=$tmp/conf|" \
    -e "s|^DATA=.*|DATA=$tmp/data|" \
    -e 's|^ \[\[ \$EUID == 0 \]\].*$| : # fixture only|' \
    -e "s|/run/lock/radiusserverkit-deploy.lock|$tmp/test.lock|" "$src" > "$tmp/manage.sh"
cp -r "$(dirname "$src")/lib" "$tmp/lib"
cat > "$tmp/mock/systemctl" <<'MOCK'
#!/usr/bin/env bash
[[ "$1" == is-active ]] || exit 99
if [[ "${FAIL_SERVICE:-}" == "$2" ]]; then echo inactive; exit 3; fi
echo active
MOCK
cat > "$tmp/base/current/bin/rsk-helper" <<'MOCK'
#!/usr/bin/env bash
echo "$1" >> "$TEST_CALLS"
[[ "$1" != lab-wireless ]] || exit 2
[[ "${FAIL_LAB:-}" != "$1" ]]
MOCK
chmod +x "$tmp/mock/systemctl" "$tmp/base/current/bin/rsk-helper"
export PATH="$tmp/mock:$PATH"
export TEST_CALLS="$tmp/lab.calls"
bash "$tmp/manage.sh" status | grep -qx 'Health: PASS'
if FAIL_SERVICE=rsk-radius bash "$tmp/manage.sh" status > "$tmp/result"; then
  echo "inactive service returned success" >&2; exit 1
fi
grep -qx 'Health: FAIL' "$tmp/result"
# A release that never passed its checks is not healthy, even with every service running.
touch "$tmp/base/current/.unverified"
if bash "$tmp/manage.sh" status > "$tmp/result"; then
  echo "unverified release returned success" >&2; exit 1
fi
grep -qx 'Health: FAIL' "$tmp/result"
grep -q 'repair' "$tmp/result"
rm "$tmp/base/current/.unverified"
bash "$tmp/manage.sh" test > "$tmp/result"
printf 'lab-direct\nlab-wired\n' > "$tmp/expected"
cmp "$tmp/expected" "$TEST_CALLS"
grep -q 'currently BLOCKED' "$tmp/result"
if FAIL_LAB=lab-wired bash "$tmp/manage.sh" test > "$tmp/result"; then
  echo "failing lab returned success" >&2; exit 1
fi
if bash "$tmp/manage.sh" lab-wireless; then
  echo "unsupported wireless returned success" >&2; exit 1
fi
grep -qx 'lab-wireless' "$TEST_CALLS"
echo 'PASS: mocked health, baseline suite, failure and wireless BLOCKED'

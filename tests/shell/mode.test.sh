. "$(dirname "$0")/../support/shell.sh"
lib mode

resolves(){ expect_status 0 resolve_mode "$1"; [[ "$(cat "$TMP/out")" == "$2" ]] || fail "resolve_mode '$1' gave '$(cat "$TMP/out")', not $2"; }
# A new machine serves the LAN; an installation from before there were modes stays as it was.
resolves "" general
: > "$CONF/managed"; resolves "" developer
echo general > "$CONF/mode"; resolves "" general
resolves developer developer
printf 'developer\r\n' > "$CONF/mode"; resolves "" developer
resolves general general
# Anything else is refused, never guessed at.
expect_status 2 resolve_mode public; says BLOCKED
for bad in public General "gene ral" ""; do
    printf '%s\n' "$bad" > "$CONF/mode"; expect_status 2 resolve_mode ""; says BLOCKED
done
# An explicit request repairs a damaged file.
resolves general general

# The web service reads the file as another user, and the installer runs with umask 027.
rm "$CONF/mode"
printf 'admin:$2y$05$synthetic\n' > "$CONF/web.htpasswd"
umask 027
expect_status 0 write_mode general
[[ "$(cat "$CONF/mode")" == general && "$(stat -c %a "$CONF/mode")" == 644 ]] || fail "mode file not readable by the web service"
! grep -q WARNING "$TMP/out" || fail "a bcrypt password file needs no warning"
chmod 600 "$CONF/mode"; expect_status 0 write_mode developer
[[ "$(cat "$CONF/mode")" == developer && "$(stat -c %a "$CONF/mode")" == 644 ]] || fail "mode not rewritten"
expect_status 2 write_mode public
[[ "$(cat "$CONF/mode")" == developer ]] || fail "an unknown mode was written"

# The web page of the general mode can only check bcrypt.
printf 'admin:$apr1$synthetic$hash\n' > "$CONF/web.htpasswd"
expect_status 0 write_mode developer
! grep -q WARNING "$TMP/out" || fail "nginx checks the password in developer mode"
expect_status 0 write_mode general
says "WARNING:"; says "htpasswd -B $CONF/web.htpasswd admin"
! grep -q synthetic "$TMP/out" || fail "password hash shown"
# Only the entry of the account that signs in counts, the first one as the web service reads it.
printf 'other:$2y$05$x\nadmin:{SHA}x\nadmin:$2y$05$x\n' > "$CONF/web.htpasswd"
expect_status 0 write_mode general; says "WARNING:"
printf 'other:{SHA}x\nadmin:$2b$05$x\n' > "$CONF/web.htpasswd"
expect_status 0 write_mode general
! grep -q WARNING "$TMP/out" || fail "warned about another account"

# Only a new machine has its mode recorded ahead of the installation.
rm -f "$CONF/managed" "$CONF/mode"
expect_status 0 remember_first_mode developer; resolves "" developer
[[ "$(stat -c %a "$CONF/mode")" == 644 ]] || fail "mode file not readable by the web service"
rm "$CONF/mode"; : > "$CONF/managed"
expect_status 0 remember_first_mode general; [[ ! -e "$CONF/mode" ]] || fail "an existing installation was changed"
resolves "" developer

# install.sh itself, with the real mode block, stand-ins for the others and every path moved under
# $TMP: what it passes on, and what a retry finds after a failure.
src="$TMP/src"; fake_release "$src"
for block in apt health preflight packages stage cert config units activate; do : > "$src/scripts/lib/$block.sh"; done
cp "$ROOT/scripts/lib/mode.sh" "$src/scripts/lib/"
cat > "$src/scripts/lib/apt.sh" <<'STUBS'
step(){ echo "$*" >> "$CALLS"; [[ "${FAIL_AT:-}" != "$1" ]]; }
check_platform(){ :; }; check_release(){ VER=0; }; check_machine(){ :; }
install_packages(){ step packages; }; install_release(){ release="$1"; }
ensure_web_cert(){ step cert "$@"; }
init_config(){ step init; : > "$CONF/managed"; echo 'admin:$2y$05$synthetic' > "$CONF/web.htpasswd"; }
write_units(){ :; }; activate_release(){ :; }
flock(){ :; }; id(){ :; }; useradd(){ :; }; chown(){ :; }; systemctl(){ :; }; freeradius(){ :; }
STUBS
sed -e '/EUID == 0/d' -e '/^CONF=/d' -e '/^SYSTEMD=/d' -e "s|/run/|$TMP/run/|g" "$ROOT/scripts/install.sh" > "$TMP/install.sh"
! grep -Eq '(^|[ =>])/(etc/(radiusserverkit|systemd)|opt|var|run)/' <(grep -v '^echo ' "$TMP/install.sh") || fail "a path of the real machine is left in the copy"
install(){ CONF="$CONF" BASE="$BASE" DATA="$DATA" SYSTEMD="$SYSTEMD" CALLS="$CALLS" FAIL_AT="${FAIL_AT:-}" bash "$TMP/install.sh" "$src" "$@"; }
fresh(){ rm -f "$CONF/managed" "$CONF/mode" "$CONF/web.htpasswd"; forget; }
recorded(){ [[ "$(cat "$CONF/mode" 2>/dev/null)" == "$1" ]] || fail "mode recorded as '$(cat "$CONF/mode" 2>/dev/null)', not '$1'"; }

fresh; expect_status 0 install developer server.example; recorded developer
called "cert developer server.example" || fail "the requested mode or the host was dropped"
fresh; expect_status 0 install "" ""; recorded general; called "cert general " || fail "certificate not made for the new mode"
# A first installation that failed keeps what was asked for, at whatever step.
for step in packages cert init; do
    fresh; FAIL_AT=$step; expect_status 1 install developer server.example; FAIL_AT=""
    expect_status 0 install; recorded developer
done
# An existing installation stays as it was, also when a switch fails early.
fresh; : > "$CONF/managed"
FAIL_AT=packages; expect_status 1 install general; FAIL_AT=""
[[ ! -e "$CONF/mode" ]] || fail "a failed switch was recorded"
expect_status 0 install; recorded developer
expect_status 0 install general 192.0.2.7; recorded general
called "cert general 192.0.2.7" || fail "switch not passed on"

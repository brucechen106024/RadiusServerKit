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

# init_config marks the machine as installed, which would make a new one look like an old one:
# the mode is settled before it, and nothing that can fail runs between it and writing the mode.
line(){ grep -n "$1" "$ROOT/scripts/install.sh" | cut -d: -f1; }
for step in 'resolve_mode ' '^ensure_web_cert ' '^init_config$' '^write_mode '; do
    [[ "$(line "$step")" =~ ^[0-9]+$ ]] || fail "install.sh needs exactly one: $step"
done
(( $(line 'resolve_mode ') < $(line '^ensure_web_cert ') && $(line '^ensure_web_cert ') < $(line '^init_config$') )) || fail "install.sh order"
(( $(line '^write_mode ') == $(line '^init_config$') + 1 )) || fail "mode not written right after init_config"

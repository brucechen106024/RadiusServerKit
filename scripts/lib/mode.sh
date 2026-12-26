# Which of the two modes the server is in: `general` serves the web page on the LAN with a sign-in,
# `developer` only on the server itself. Recorded in $CONF/mode.
mode_known(){
    [[ $1 == general || $1 == developer ]] && return 0
    echo "BLOCKED: unknown mode '$1' (general or developer)" >&2; return 2
}
# Prints the mode to install: the one asked for ($1, may be empty), else the recorded one, else
# `developer` for an installation from before there were modes, else `general`.
# Call before init_config, which marks a new machine as installed.
resolve_mode(){
    local mode="${1:-}"
    if [[ -z $mode ]]; then
        if [[ -e "$CONF/mode" ]]; then
            mode="$(cat "$CONF/mode")" || return 2
            # As the programs read it: surrounding blanks are not part of the name.
            mode="${mode#"${mode%%[![:space:]]*}"}"; mode="${mode%"${mode##*[![:space:]]}"}"
        elif [[ -f "$CONF/managed" ]]; then mode=developer
        else mode=general
        fi
    fi
    mode_known "$mode" || return
    echo "$mode"
}
# World readable whatever the umask: the web service runs as another user.
save_mode(){
    mode_known "$1" || return
    printf '%s\n' "$1" > "$CONF/mode" && chmod 644 "$CONF/mode"
}
# A first installation that fails must find its mode again on a plain retry. An existing
# installation is left alone until the switch itself.
remember_first_mode(){
    [[ ! -f "$CONF/managed" ]] || return 0
    save_mode "$1"
}
write_mode(){
    save_mode "$1" || return
    [[ $1 != general ]] || warn_password_file
}
# In general mode the web service checks the password itself, and only knows bcrypt.
warn_password_file(){
    awk -F: '$1=="admin"{found=index($2,"$2")==1; exit} END{exit !found}' "$CONF/web.htpasswd" 2>/dev/null && return 0
    echo "WARNING: the web sign-in will be refused: $CONF/web.htpasswd has no bcrypt password for admin. Set one with: sudo htpasswd -B $CONF/web.htpasswd admin" >&2
}

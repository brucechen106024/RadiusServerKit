# The certificate of the web page. Only one this product made (subject and issuer are both its
# name) is ever replaced; any other is someone's own and is left as it is.
is_address(){ [[ $1 == *:* || $1 =~ ^[0-9]{1,3}([.][0-9]{1,3}){3}$ ]]; }
# What the certificate should name, one per line. $1: the host the server is reached by, may be empty.
web_addresses(){
    local own
    own="$(ip -4 -o addr show scope global | awk '{sub("/.*","",$4); print $4}')" || return 1
    printf '%s\n' $own ${1:+"$1"} localhost 127.0.0.1 | awk '!seen[$0]++'
}
web_cert_ours(){
    local names
    names="$(openssl x509 -in "$CONF/web.pem" -noout -subject -issuer -nameopt RFC2253 2>/dev/null)" || return 1
    [[ $names == $'subject=CN=radiusserverkit\nissuer=CN=radiusserverkit' ]]
}
# Prints those of the names given that the certificate does not cover.
web_cert_missing(){
    local name check missing=()
    for name; do
        if is_address "$name"; then check=-checkip; else check=-checkhost; fi
        openssl x509 -in "$CONF/web.pem" -noout "$check" "$name" 2>/dev/null | grep -q 'does match' || missing+=("$name")
    done
    echo "${missing[*]}"
}
# A key that does not belong to the certificate may be someone's only copy: it goes aside under a
# new name. The one that does is only ever replaced together with our own certificate.
keep_key(){
    local copy public
    [[ -s "$CONF/web.key" ]] || return 0
    if public="$(openssl x509 -in "$CONF/web.pem" -noout -pubkey 2>/dev/null)" && [[ -n $public ]] &&
        [[ $public == "$(openssl pkey -in "$CONF/web.key" -passin pass: -pubout 2>/dev/null)" ]]; then return 0; fi
    copy="$(mktemp "$CONF/web.key.kept.XXXXXX")" || return 1
    if ! cp "$CONF/web.key" "$copy"; then rm -f "$copy"; return 1; fi
    echo "WARNING: the web key that was there is kept as $copy" >&2
}
# Made beside the old pair and moved over it, so a failed attempt changes nothing.
new_web_cert(){
    local name san=DNS:radiusserverkit key="$CONF/web.key.new" pem="$CONF/web.pem.new"
    for name; do
        if is_address "$name"; then san+=",IP:$name"; else san+=",DNS:$name"; fi
    done
    rm -f "$key" "$pem"
    if ! openssl req -x509 -newkey rsa:3072 -nodes -days 365 -subj /CN=radiusserverkit -addext "subjectAltName=$san" -keyout "$key" -out "$pem" >/dev/null 2>&1; then
        rm -f "$key" "$pem"
        echo "FAIL: could not make the web certificate" >&2; return 1
    fi
    keep_key || { rm -f "$key" "$pem"; echo "FAIL: could not keep the old web key; nothing replaced" >&2; return 1; }
    chmod 600 "$key" && chmod 644 "$pem" && mv -f "$key" "$CONF/web.key" && mv -f "$pem" "$CONF/web.pem"
}
# For `status`: says which of this machine's addresses the certificate does not name.
warn_web_cert(){
    local list names missing
    list="$(web_addresses "")" || return 0
    mapfile -t names <<< "$list"
    missing="$(web_cert_missing "${names[@]}")"
    [[ -z $missing ]] || echo "WARNING: the web certificate does not name $missing, so browsers will warn there. Deploying again renews one made by this product." >&2
}
# $1 the mode, $2 the host. Makes the certificate if there is none. One of ours that lacks an
# address is made again only in general mode, where browsers use those addresses.
ensure_web_cert(){
    local mode="$1" host="${2:-}" list names missing=""
    # It becomes part of the certificate request: nothing that could add a second name.
    [[ -z $host || $host =~ ^[A-Za-z0-9][A-Za-z0-9.:_-]*$ ]] || { echo "BLOCKED: invalid host name" >&2; return 2; }
    list="$(web_addresses "$host")" || return 1
    mapfile -t names <<< "$list"
    # An empty file is no certificate; a link that leads nowhere is still someone's.
    if [[ -s "$CONF/web.pem" || ( -L "$CONF/web.pem" && ! -e "$CONF/web.pem" ) ]]; then
        [[ $mode != general ]] || missing="$(web_cert_missing "${names[@]}")"
        if ! web_cert_ours; then
            echo "WARNING: $CONF/web.pem was not made by this product; left unchanged${missing:+ (it does not name: $missing)}" >&2
            return 0
        fi
        [[ -n $missing ]] || return 0
        echo "The web certificate does not name $missing: making a new one. Browsers have to trust it again."
    fi
    new_web_cert "${names[@]}"
}

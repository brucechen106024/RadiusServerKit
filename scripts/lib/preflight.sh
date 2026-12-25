# Refusals before anything on the machine is changed.
check_platform(){
    [[ "$1" == ubuntu && "$2" == 24.04 ]] || { echo "BLOCKED: unsupported Ubuntu $1 $2"; exit 2; }
    [[ "$3" == x86_64 ]] || { echo "BLOCKED: only x86_64 is supported"; exit 2; }
}
# Sets VER from the release directory $1.
check_release(){
    [[ -f "$1/manifest.json" && -f "$1/Cargo.lock" ]] || { echo "BLOCKED: release manifest or lockfile missing; rebuild" >&2; exit 2; }
    VER="$(cat "$1/VERSION")"
    [[ "$VER" =~ ^[0-9]+\.[0-9]+\.[0-9]+-alpha\.[0-9]+$ ]] || exit 2
}
# Dedicated machine only: refuse an existing service/config, rather than overwrite it.
check_machine(){
    if [[ -f "$CONF/managed" && ! -f "$CONF/rust-managed" ]]; then echo "BLOCKED: Python alpha migration not automatic; use a fresh Ubuntu VM"; exit 2; fi
    [[ ! -f "$CONF/managed" ]] || return 0
    if [[ ! -f "$CONF/provisioning" ]] && { dpkg-query -W -f='${Status}\n' freeradius nginx mariadb-server 2>/dev/null || true; } | grep -q 'install ok installed'; then echo "BLOCKED: existing service packages detected; use a fresh Ubuntu machine"; exit 2; fi
    if [[ ! -f "$CONF/provisioning" ]] && ss -H -lntu | awk '{print $5}' | grep -Eq ':(443|1812|1813|8000)$'; then echo "BLOCKED: required port occupied"; exit 2; fi
    touch "$CONF/provisioning"
}

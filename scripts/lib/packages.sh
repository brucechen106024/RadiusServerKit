# The packages the services run with, without letting the distro services start. $1 is 1 on a first
# install. Test tools are not among them: lab.sh installs those on request.
POLICY=/usr/sbin/policy-rc.d
policy_owned=0
cleanup(){ if [[ $policy_owned == 1 ]]; then rm -f "$POLICY"; fi; }
refuse_policy(){ echo "BLOCKED: existing policy-rc.d; manual review required"; }
# noclobber: a file or link that appeared since the last look is someone else's.
block_services(){
    if ! (set -C; printf '#!/bin/sh\nexit 101\n' >"$POLICY") 2>/dev/null; then refuse_policy; return 2; fi
    policy_owned=1; chmod 755 "$POLICY"
}
# One attempt that does not wait for the package lock, so services are blocked from starting only
# while apt works, never while it queues. $1 as below.
install_attempt(){
    local code=0
    if [[ $1 == 1 ]]; then block_services || return; fi
    apt-get install -y freeradius freeradius-utils freeradius-mysql mariadb-server nginx apache2-utils openssl iproute2 -o DPkg::Lock::Timeout=0 || code=$?
    cleanup; policy_owned=0
    return "$code"
}
install_packages(){
    local svc present=" "
    # Noted before apt runs: only a service this run brings in, or a first install, is switched off.
    for svc in freeradius nginx; do if installed "$svc"; then present+="$svc "; fi; done
    # Avoid starting distro services with package defaults during installation.
    if [[ ( -e "$POLICY" || -L "$POLICY" ) && $1 == 1 ]]; then refuse_policy; exit 2; fi
    trap cleanup EXIT
    export DEBIAN_FRONTEND=noninteractive
    apt_update
    apt_retry install_attempt "$1"
    # No activation of package-provided RADIUS or default Nginx site.
    for svc in freeradius nginx; do
        if [[ $1 == 1 || "$present" != *" $svc "* ]]; then systemctl disable --now "$svc.service" 2>/dev/null || true; fi
    done
}

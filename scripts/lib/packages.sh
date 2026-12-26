# The packages the services run with, without letting the distro services start. $1 is 1 on a first
# install. Test tools are not among them: lab.sh installs those on request.
POLICY=/usr/sbin/policy-rc.d
policy_owned=0
cleanup(){ if [[ $policy_owned == 1 ]]; then rm -f "$POLICY"; fi; }
install_packages(){
    local svc present=" "
    # Noted before apt runs: only a service this run brings in, or a first install, is switched off.
    for svc in freeradius nginx; do if installed "$svc"; then present+="$svc "; fi; done
    # Avoid starting distro services with package defaults during installation.
    if [[ -e "$POLICY" && $1 == 1 ]]; then echo "BLOCKED: existing policy-rc.d; manual review required"; exit 2; fi
    trap cleanup EXIT
    export DEBIAN_FRONTEND=noninteractive
    apt_update
    # Wait for other package runs before services are blocked from starting, not while they are.
    apt-get install -y -o DPkg::Lock::Timeout=600
    if [[ $1 == 1 ]]; then printf '#!/bin/sh\nexit 101\n' >"$POLICY";chmod 755 "$POLICY";policy_owned=1;fi
    apt-get install -y freeradius freeradius-utils freeradius-mysql mariadb-server nginx apache2-utils openssl iproute2 -o DPkg::Lock::Timeout=600
    cleanup;policy_owned=0
    # No activation of package-provided RADIUS or default Nginx site.
    for svc in freeradius nginx; do
        if [[ $1 == 1 || "$present" != *" $svc "* ]]; then systemctl disable --now "$svc.service" 2>/dev/null || true; fi
    done
}

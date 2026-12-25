# The packages the services run with, without letting the distro services start. $1 is 1 on a first
# install. Test tools are not among them: lab.sh installs those on request.
POLICY=/usr/sbin/policy-rc.d
policy_owned=0
cleanup(){ if [[ $policy_owned == 1 ]]; then rm -f "$POLICY"; fi; }
install_packages(){
    # Avoid starting distro services with package defaults during installation.
    if [[ -e "$POLICY" && $1 == 1 ]]; then echo "BLOCKED: existing policy-rc.d; manual review required"; exit 2; fi
    trap cleanup EXIT
    if [[ $1 == 1 ]]; then printf '#!/bin/sh\nexit 101\n' >"$POLICY";chmod 755 "$POLICY";policy_owned=1;fi
    export DEBIAN_FRONTEND=noninteractive
    apt-get update
    apt-get install -y freeradius freeradius-utils freeradius-mysql mariadb-server nginx apache2-utils openssl iproute2 -o DPkg::Lock::Timeout=600
    cleanup;policy_owned=0
    # No activation of package-provided RADIUS or default Nginx site.
    systemctl disable --now freeradius.service 2>/dev/null || true
    systemctl disable --now nginx.service 2>/dev/null || true
}

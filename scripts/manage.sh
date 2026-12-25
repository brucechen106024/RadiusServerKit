#!/usr/bin/env bash
set -Eeuo pipefail
umask 077
BASE=/opt/radiusserverkit
CONF=/etc/radiusserverkit
DATA=/var/lib/radiusserverkit
UNITS=(rsk-radius rsk-web rsk-nginx)
listeners(){ ss -H -lun | awk '{print $4}'; }
# A successful restart says nothing about RADIUS itself, so check what install.sh checks.
# Returns 1 when the services are not healthy and 2 when RADIUS is reachable beyond loopback.
restart_checked(){
 local unit
 systemctl restart "${UNITS[@]}" || return 1
 for unit in "${UNITS[@]}"; do systemctl is-active "$unit" >/dev/null || return 1; done
 for _ in $(seq 30); do listeners | grep -q ':1812$' && break; sleep 1; done
 listeners | grep -q ':1812$' || { echo "FAIL: RADIUS is not listening on 1812" >&2; return 1; }
 if listeners | grep -E ':(1812|1813)$' | grep -Ev '^(127[.]0[.]0[.]1|\[::1\]|::1):' >/dev/null; then
  systemctl disable --now rsk-radius
  echo "FAIL: unexpected non-loopback RADIUS listener; stopped and disabled managed RADIUS" >&2
  echo "Set each ipv6addr listener under $CONF/raddb to ::1, then run repair." >&2
  return 2
 fi
 systemctl enable "${UNITS[@]}"
}
action="${1:-status}"
case "$action" in
status)
 result=0
 for s in rsk-radius rsk-web rsk-nginx mariadb; do
  printf '%s: ' "$s"
  systemctl is-active "$s" || result=1
 done
 cat "$BASE/current/VERSION" || result=1
 if [[ -e "$BASE/current/.unverified" ]]; then
  echo "Release has not passed its checks: run repair or rollback."; result=1
 fi
 if [[ $result == 0 ]]; then echo "Health: PASS"; else echo "Health: FAIL"; fi
 exit "$result"
 ;;
report)
 # JSON Lines of reports. No arbitrary paths or sensitive log output.
 for f in "$DATA"/reports/*.json; do [[ -f "$f" && ! -L "$f" ]] || continue; cat "$f";printf '\n';done
 ;;
*)
 [[ $EUID == 0 ]] || { echo "Root required";exit 2; }
 [[ -f "$CONF/managed" ]] || { echo "Managed install marker missing";exit 2; }
 exec 9>/run/lock/radiusserverkit-deploy.lock; flock -n 9 || { echo "Busy";exit 2; }
 HELPER="$BASE/current/bin/rsk-helper"
 case "$action" in
 lab-setup)
  # Lab-only tools. --no-upgrade leaves the installed RADIUS and web packages as they are.
  export DEBIAN_FRONTEND=noninteractive
  apt-get update
  apt-get install -y --no-upgrade eapoltest freeradius-utils hostapd wpasupplicant iproute2 nftables iputils-ping tcpdump tshark openssl
  systemctl disable --now hostapd.service 2>/dev/null || true ;;
 lab-preflight|lab-direct|lab-wired|lab-wired-keep|lab-wireless) "$HELPER" "$action";;
 test)
   result=0
   echo "Baseline test suite: direct and wired"
   for mode in lab-direct lab-wired; do "$HELPER" "$mode" || result=1; done
   echo "Wireless not included: run lab-wireless separately (currently BLOCKED)."
   exit "$result";;
 repair) freeradius -XC -d "$CONF/raddb";nginx -t -c "$CONF/nginx.conf";restart_checked;rm -f "$BASE/current/.unverified";;
 rollback)
  old="$(readlink -f "$BASE/previous")";current="$(readlink -f "$BASE/current")"
  [[ "$old" == "$BASE/releases/"* && -x "$old/bin/rsk-helper" && "$old" != "$current" && ! -e "$old/.unverified" ]] || { echo "BLOCKED: compatible previous release unavailable";exit 2; }
  freeradius -XC -d "$CONF/raddb"
  ln -sfn "$old" "$BASE/current"
  result=0; restart_checked || result=$?
  if [[ $result == 0 ]]; then
   # Never offer a release that did not pass its checks as the next rollback target.
   if [[ -e "$current/.unverified" ]]; then rm -f "$BASE/previous"; else ln -sfn "$current" "$BASE/previous"; fi
  else
   ln -sfn "$current" "$BASE/current"
   [[ $result != 2 ]] || UNITS=(rsk-web rsk-nginx) # Shared listener config: keep RADIUS off.
   systemctl restart "${UNITS[@]}" || true
   exit 1
  fi
 ;;
 uninstall)
  systemctl disable --now rsk-nginx rsk-web rsk-radius
  rm -f /etc/systemd/system/rsk-nginx.service /etc/systemd/system/rsk-web.service /etc/systemd/system/rsk-radius.service
  systemctl daemon-reload
  echo 'Managed services removed; data, config, packages, releases intentionally preserved.'
 ;;
 lab-clean) echo 'BLOCKED: root-only retained evidence/orphan namespace recovery needs manual review in this alpha';exit 2;;
 reset) echo 'BLOCKED: destructive reset not implemented';exit 2;;
 *) echo "Unsupported fixed action";exit 2;;
 esac
 ;;
esac

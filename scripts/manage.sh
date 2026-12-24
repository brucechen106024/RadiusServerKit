#!/usr/bin/env bash
set -Eeuo pipefail
umask 077
BASE=/opt/radiusserverkit
CONF=/etc/radiusserverkit
DATA=/var/lib/radiusserverkit
action="${1:-status}"
case "$action" in
status)
 for s in rsk-radius rsk-web rsk-nginx mariadb; do printf '%s: ' "$s";systemctl is-active "$s" || true;done
 cat "$BASE/current/VERSION"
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
 lab-preflight|lab-direct|lab-wired|lab-wired-keep|lab-wireless) "$HELPER" "$action";;
 test)
   result=0; for mode in lab-direct lab-wired lab-wireless;do "$HELPER" "$mode" || result=1;done;exit "$result";;
 repair) freeradius -XC -d "$CONF/raddb";nginx -t -c "$CONF/nginx.conf";systemctl restart rsk-radius rsk-web rsk-nginx;;
 rollback)
  old="$(readlink -f "$BASE/previous")";current="$(readlink -f "$BASE/current")"
  [[ "$old" == "$BASE/releases/"* && -x "$old/bin/rsk-helper" && "$old" != "$current" ]] || { echo "BLOCKED: compatible previous release unavailable";exit 2; }
  freeradius -XC -d "$CONF/raddb"
  ln -sfn "$old" "$BASE/current"
  if systemctl restart rsk-radius rsk-web rsk-nginx;then ln -sfn "$current" "$BASE/previous";else ln -sfn "$current" "$BASE/current";systemctl restart rsk-radius rsk-web rsk-nginx || true;exit 1;fi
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

#!/usr/bin/env bash
# Entry point of the fixed management operations; the work is in lib/.
set -Eeuo pipefail
umask 077
BASE=/opt/radiusserverkit
CONF=/etc/radiusserverkit
DATA=/var/lib/radiusserverkit
SYSTEMD=/etc/systemd/system
UNITS=(rsk-radius rsk-web rsk-nginx)
# Resolved once: `current` may be switched while this runs.
LIB="$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/lib"
for block in apt health report lab mode cert units webstate release; do . "$LIB/$block.sh"; done
action="${1:-status}"
case "$action" in
status) show_status ;;
*)
 [[ $EUID == 0 ]] || { echo "Root required";exit 2; }
 # Reading needs no lock, so reports stay readable while a deployment runs.
 if [[ "$action" == report ]]; then show_reports; exit; fi
 [[ -f "$CONF/managed" ]] || { echo "Managed install marker missing";exit 2; }
 exec 9>/run/lock/radiusserverkit-deploy.lock; flock -n 9 || { echo "Busy";exit 2; }
 HELPER="$BASE/current/bin/rsk-helper"
 case "$action" in
 lab-setup) lab_setup ;;
 lab-preflight|lab-direct|lab-wired|lab-wired-keep|lab-wireless) "$HELPER" "$action";;
 test) lab_suite ;;
 repair) repair_release ;;
 rollback) rollback_release ;;
 uninstall) uninstall_services ;;
 lab-clean) echo 'BLOCKED: root-only retained evidence/orphan namespace recovery needs manual review in this alpha';exit 2;;
 reset) echo 'BLOCKED: destructive reset not implemented';exit 2;;
 *) echo "Unsupported fixed action";exit 2;;
 esac
 ;;
esac

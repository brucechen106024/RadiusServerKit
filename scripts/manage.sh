#!/usr/bin/env bash
set -Eeuo pipefail
BASE=/opt/radiusserverkit; CONF=/etc/radiusserverkit; DATA=/var/lib/radiusserverkit
action="${1:-status}"
case "$action" in
status)
 for s in rsk-radius rsk-web rsk-nginx mariadb; do printf '%s: ' "$s";systemctl is-active "$s" || true;done
 cat "$BASE/current/VERSION"
 ;;
report)
 python3 - "$DATA/reports" <<'PY'
import json,sys,pathlib
p=pathlib.Path(sys.argv[1]); print(json.dumps([json.loads(f.read_text()) for f in sorted(p.glob("*.json"))],indent=2))
PY
 ;;
*)
 [[ $EUID == 0 ]] || { echo "Root required";exit 2; }
 [[ -f "$CONF/managed" ]] || { echo "Managed install marker missing";exit 2; }
 exec 9>/run/lock/radiusserverkit-deploy.lock; flock -n 9 || { echo "Busy";exit 2; }
 export PYTHONPATH="$BASE/current/server"
 case "$action" in
 lab-preflight) python3 -m rsk_server.lab preflight ;;
 lab-direct) python3 -m rsk_server.lab direct ;;
 lab-wired) python3 -m rsk_server.lab wired ;;
 lab-wired-keep) python3 -m rsk_server.lab wired --keep ;;
 test)
  result=0
  python3 -m rsk_server.lab direct || result=1
  python3 -m rsk_server.lab wired || result=1
  python3 -m rsk_server.lab wireless || result=1
  exit "$result"
  ;;
 lab-clean)
  # Never delete arbitrary namespaces or kill an unrelated PID.
  python3 - "$DATA/labs" <<'PY'
import json,pathlib,re,subprocess,sys,shutil
root=pathlib.Path(sys.argv[1])
for p in root.iterdir() if root.exists() else []:
 if not p.is_dir() or p.is_symlink() or not re.fullmatch(r"[0-9a-f]{12}",p.name): continue
 try:
  obj=json.loads((p/"owner.json").read_text()); expected=["rsk-a-"+p.name,"rsk-c-"+p.name]
  if obj.get("id")!=p.name or obj.get("namespaces")!=expected:continue
  live=set(x.split()[0] for x in subprocess.check_output(["ip","netns","list"],text=True).splitlines())
  if any(n in live for n in expected):
   print("BLOCKED: active/orphan namespace requires administrator investigation:",p.name);continue
  shutil.rmtree(p);print("Removed retained evidence:",p.name)
 except (OSError,ValueError):continue
PY
 ;;
 repair) freeradius -XC -d "$CONF/raddb";nginx -t -c "$CONF/nginx.conf";systemctl restart rsk-radius rsk-web rsk-nginx ;;
 rollback)
  old="$(readlink -f "$BASE/previous")"; current="$(readlink -f "$BASE/current")"
  [[ "$old" == "$BASE/releases/"* && -d "$old" && -f "$old/VERSION" && "$old" != "$current" ]] || { echo "BLOCKED: previous release unavailable";exit 2; }
  freeradius -XC -d "$CONF/raddb"
  ln -sfn "$old" "$BASE/current"
  if systemctl restart rsk-radius rsk-web rsk-nginx; then ln -sfn "$current" "$BASE/previous";else ln -sfn "$current" "$BASE/current";systemctl restart rsk-radius rsk-web rsk-nginx || true;exit 1;fi
  ;;
 uninstall)
  systemctl disable --now rsk-nginx rsk-web rsk-radius
  rm -f /etc/systemd/system/rsk-nginx.service /etc/systemd/system/rsk-web.service /etc/systemd/system/rsk-radius.service
  systemctl daemon-reload
  # Leave data, PKI, SQL and package dependencies; this alpha does not purge them.
  echo "Managed services removed; application/config/data and packages preserved intentionally."
  ;;
 reset) echo 'BLOCKED: destructive production reset not implemented in alpha; use a fresh VM for clean reset.';exit 2;;
 *) echo "Unsupported action";exit 2;;
 esac
 ;;
esac

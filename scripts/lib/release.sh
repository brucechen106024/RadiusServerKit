# Operations on an installed release. Needs health.sh.
repair_release(){
 freeradius -XC -d "$CONF/raddb" || return 1
 nginx -t -c "$CONF/nginx.conf" || return 1
 restart_checked || return
 rm -f "$BASE/current/.unverified"
}
rollback_release(){
 local old current result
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
}
uninstall_services(){
 local unit
 systemctl disable --now rsk-nginx rsk-web rsk-radius
 for unit in "${UNITS[@]}"; do rm -f "$SYSTEMD/$unit.service"; done
 systemctl daemon-reload
 echo 'Managed services removed; data, config, packages, releases intentionally preserved.'
}

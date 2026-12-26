# Operations on an installed release. Needs health.sh, mode.sh, units.sh and webstate.sh.
repair_release(){
 freeradius -XC -d "$CONF/raddb" || return 1
 nginx -t -c "$CONF/nginx.conf" || return 1
 restart_checked || return
 # A failed first deployment disables it. Never restarted: a repair from the page runs inside it.
 if [[ -e "$SYSTEMD/rsk-admin.service" ]]; then
  systemctl enable --now rsk-admin && wait_admin || return 1
 fi
 rm -f "$BASE/current/.unverified"
}
rollback_release(){
 local old current result downgrade=0
 old="$(readlink -f "$BASE/previous")";current="$(readlink -f "$BASE/current")"
 [[ "$old" == "$BASE/releases/"* && -x "$old/bin/rsk-helper" && "$old" != "$current" && ! -e "$old/.unverified" ]] || { echo "BLOCKED: compatible previous release unavailable";exit 2; }
 # A release without its own sign-in may only stand behind the developer mode proxy.
 if ! web_capable "$old"; then
  [[ ${RSK_FROM_WEB:-} != 1 ]] || { echo "BLOCKED: the previous release has no web sign-in. Roll back on the command line: sudo bash $BASE/current/scripts/manage.sh rollback"; exit 2; }
  ! web_was_general || downgrade=1
 fi
 freeradius -XC -d "$CONF/raddb"
 # Global: the EXIT trap reads them.
 ROLLBACK_FROM="$current" ROLLED_BACK=0
 trap '[[ $ROLLED_BACK == 1 ]] || revert_rollback' EXIT
 if [[ $downgrade == 1 ]]; then
  save_web_state
  close_web
  write_mode developer
  write_units developer
  systemctl daemon-reload
  echo "The previous release has no web sign-in: the web page is now in developer mode (this server only)."
 fi
 ln -sfn "$old" "$BASE/current"
 result=0; restart_checked || result=$?
 if [[ $result == 0 ]]; then
  # Never offer a release that did not pass its checks as the next rollback target.
  if [[ -e "$current/.unverified" ]]; then rm -f "$BASE/previous"; else ln -sfn "$current" "$BASE/previous"; fi
  ROLLED_BACK=1
  drop_web_state
 else
  [[ $result != 2 ]] || UNITS=(rsk-web rsk-nginx) # Shared listener config: keep RADIUS off.
  exit 1
 fi
}
# Back to the release and web settings from before the rollback.
revert_rollback(){
 local ok=1 unit again=()
 trap '' HUP INT TERM
 set +e
 [[ -z $WEB_STATE ]] || close_web
 ln -sfn "$ROLLBACK_FROM" "$BASE/current"
 [[ -z $WEB_STATE ]] || restore_web_state || ok=0
 for unit in "${UNITS[@]}"; do [[ $ok == 1 || $unit != rsk-nginx ]] && again+=("$unit"); done
 restart_units "${again[@]}"
}
uninstall_services(){
 local unit
 systemctl disable --now rsk-nginx rsk-web rsk-radius
 for unit in "${UNITS[@]}"; do rm -f "$SYSTEMD/$unit.service"; done
 if [[ -e "$SYSTEMD/rsk-admin.service" ]]; then
  systemctl disable --now rsk-admin
  rm -f "$SYSTEMD/rsk-admin.service"
 fi
 systemctl daemon-reload
 echo 'Managed services removed; data, config, packages, releases intentionally preserved.'
}

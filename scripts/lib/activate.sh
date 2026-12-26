# Switches to release $1, and back again, web settings included, if it does not pass its checks.
# Needs health.sh and webstate.sh.
# The variables stay global: the EXIT trap reads them.
activate_release(){
release="$1"
old="$(readlink -f "$BASE/current" || true)"
# A release that never passed its checks (failed first install, power loss) stays marked. The last
# good release is then previous.
if [[ -e "$old/.unverified" ]]; then
    old="$(readlink -f "$BASE/previous" || true)"
    if [[ -e "$old/.unverified" ]]; then old=""; fi
fi
has_old(){ [[ -n "$old" && -d "$old" && "$old" != "$BASE/current" ]]; }
units=(rsk-radius rsk-web rsk-nginx)
# Every failure exit after the switch goes back to the release that was running.
installed=0 # $? is not reliable in an EXIT trap reached through a signal.
on_exit(){
    if [[ $installed != 1 ]]; then revert_switch; fi
    cleanup
}
trap on_exit EXIT
touch "$release/.unverified"
ln -sfn "$release" "$BASE/current"
systemctl daemon-reload
if ! start_services; then
    if ! has_old; then systemctl stop rsk-radius rsk-web rsk-nginx || true; fi
    echo "FAIL: service startup failed; check journalctl";exit 1
fi
for unit in rsk-radius rsk-web rsk-nginx mariadb; do systemctl is-active "$unit"; done
[[ ! -e "$SYSTEMD/rsk-admin.service" ]] || systemctl is-active rsk-admin
wait_radius || exit 1
if radius_exposed; then
    units=(rsk-web rsk-nginx) # The listener config is shared by all releases: keep RADIUS off.
    refuse_radius "deploy again"
    exit 1
fi
# previous is the rollback target, so it only moves once the new release has passed every check.
rm -f "$release/.unverified"
if has_old; then ln -sfn "$old" "$BASE/previous"; fi
installed=1
drop_web_state
warn_proxy
}
# A proxy open to the LAN is not started together with the rest: the web service that runs may
# still be one that asks for no password. rsk-admin is only ever (re)started by a deployment.
start_services(){
 if web_on_lan; then
  close_web && systemctl enable --now rsk-radius rsk-web && systemctl enable rsk-nginx || return 1
 else
  systemctl enable --now rsk-radius rsk-web rsk-nginx || return 1
 fi
 restart_units rsk-radius rsk-web rsk-nginx || return 1
 [[ ! -e "$SYSTEMD/rsk-admin.service" ]] || { systemctl enable rsk-admin && systemctl restart rsk-admin; }
}
# Goes back to the release and web settings that were there. Without such a release, or settings
# that cannot be put back, the web page stays closed.
revert_switch(){
 local ok=1 unit again=()
 trap '' HUP INT TERM
 set +e
 close_web
 has_old && ln -sfn "$old" "$BASE/current"
 [[ -z $WEB_STATE ]] || restore_web_state || ok=0
 if ! has_old; then disable_web; return; fi
 for unit in "${units[@]}"; do [[ $ok == 1 || $unit != rsk-nginx ]] && again+=("$unit"); done
 restart_units "${again[@]}"
}

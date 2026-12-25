# Switches to release $1, and back again if it does not pass its checks. Needs health.sh.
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
    if [[ $installed != 1 ]] && has_old; then
        ln -sfn "$old" "$BASE/current"
        systemctl restart "${units[@]}" || true
    fi
    cleanup
}
trap on_exit EXIT
touch "$release/.unverified"
ln -sfn "$release" "$BASE/current"
systemctl daemon-reload
if ! systemctl enable --now rsk-radius rsk-web rsk-nginx || ! systemctl restart rsk-radius rsk-web rsk-nginx; then
    if ! has_old; then systemctl stop rsk-radius rsk-web rsk-nginx || true; fi
    echo "FAIL: service startup failed; check journalctl";exit 1
fi
for unit in rsk-radius rsk-web rsk-nginx mariadb; do systemctl is-active "$unit"; done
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
warn_proxy
}

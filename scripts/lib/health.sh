# Service and listener checks, shared by install.sh and manage.sh.
listeners(){ ss -H -lun | awk '{print $4}'; }
radius_listening(){ listeners | grep -q ':1812$'; }
# The sockets appear only after the daemon has started; checking earlier would pass vacuously.
wait_radius(){
 for _ in $(seq 30); do radius_listening && break; sleep 1; done
 radius_listening || { echo "FAIL: RADIUS is not listening on 1812" >&2; return 1; }
}
# True when RADIUS is reachable beyond loopback; EXPOSED keeps the addresses that were seen.
radius_exposed(){
 EXPOSED="$(listeners | grep -E ':(1812|1813)$' | grep -Ev '^(127[.]0[.]0[.]1|\[::1\]|::1):')" || true
 [[ -n $EXPOSED ]]
}
# Stops RADIUS first, then shows what radius_exposed saw and says what to do next ($1).
# Returns 1 when RADIUS could not be stopped: callers run this where `set -e` may be off.
refuse_radius(){
 local stopped=0 seen="${EXPOSED:-}"
 seen="${seen//$'\n'/ }"
 systemctl disable --now rsk-radius || stopped=1
 if [[ $stopped == 0 ]]; then
  echo "FAIL: unexpected non-loopback RADIUS listener ${seen}; stopped and disabled managed RADIUS" >&2
 else
  echo "FAIL: unexpected non-loopback RADIUS listener ${seen}; could NOT stop managed RADIUS: stop rsk-radius by hand" >&2
 fi
 echo "Under $CONF/raddb set each listener to loopback (ipaddr = 127.0.0.1, ipv6addr = ::1), then $1." >&2
 return "$stopped"
}
# An installation made before proxying was switched off keeps its own configuration. This only reads
# it and the daemon's sockets; changing someone's configuration is left to them.
warn_proxy(){
 local file="$CONF/raddb/radiusd.conf" pid open="" on=0
 [[ ! -f "$file" ]] || grep -Eq '^[[:space:]]*proxy_requests[[:space:]]*=[[:space:]]*no([[:space:]]|$)' "$file" || on=1
 pid="$(systemctl show -p MainPID --value rsk-radius 2>/dev/null)" || pid=""
 if [[ "$pid" =~ ^[1-9][0-9]*$ ]]; then
  open="$(ss -H -lunp | awk -v pid="pid=$pid," 'index($0,pid){print $4}' | grep -Ev '^(127[.]0[.]0[.]1|\[::1\]|::1):' | grep -Ev ':(1812|1813)$')" || true
 fi
 [[ $on == 1 || -n $open ]] || return 0
 echo "WARNING: FreeRADIUS proxying is still on${open:+: it listens on UDP ${open//$'\n'/ }}. Set proxy_requests = no in $file, then run repair." >&2
}
# Quiet when FreeRADIUS accepts its configuration; otherwise the end of what it said, where the
# reason is.
check_radius(){
 local out
 out="$(freeradius -XC -d "$CONF/raddb" 2>&1)" && return 0
 printf '%s\n' "$out" | tail -n 20 >&2
 echo "FAIL: the RADIUS configuration check failed; the reason is in the lines above" >&2
 return 1
}
# True unless the proxy configuration asks for the password itself, as the developer mode one does.
# The other one is open to the LAN and relies on the web service to ask.
web_on_lan(){
 [[ -f "$CONF/nginx.conf" ]] && ! grep -Eq '^[[:space:]]*auth_basic_user_file[[:space:]]' "$CONF/nginx.conf"
}
# The first line the web service answers to a request without a password. Run in a subshell.
web_reply(){
 local line
 exec 3<>/dev/tcp/127.0.0.1/8000 || return 1
 printf 'GET / HTTP/1.0\r\n\r\n' >&3 && IFS= read -r -t 5 line <&3 && printf '%s\n' "$line"
}
# Waits for the web service to refuse that request: 401, or 429 while the caller is locked out.
# rsk-nginx.service runs this too, before it serves the LAN.
wait_web_password(){
 local line
 for _ in $(seq 30); do
  line="$(web_reply 2>/dev/null)" || line=""
  [[ ! $line =~ ^HTTP/[0-9.]+\ (401|429)([[:space:]]|$) ]] || return 0
  sleep 1
 done
 return 1
}
# The socket rsk-admin serves; its directory goes whenever the service stops.
admin_listening(){ [[ -S /run/radiusserverkit/admin.sock ]]; }
# Type=simple is "active" as soon as it is started, also when the program then exits at once.
wait_admin(){
 for _ in $(seq 10); do admin_listening && break; sleep 1; done
 admin_listening && systemctl is-active rsk-admin >/dev/null && return 0
 echo "FAIL: the management service did not come up; check journalctl -u rsk-admin" >&2
 return 1
}
# Restarts the units given. A proxy open to the LAN is closed first and opened last, and only
# once the web service behind it asks for the password.
restart_units(){
 local unit proxy=0 rest=()
 for unit; do if [[ $unit == rsk-nginx ]]; then proxy=1; else rest+=("$unit"); fi; done
 if [[ $proxy == 0 ]] || ! web_on_lan; then systemctl restart "$@"; return; fi
 systemctl stop rsk-nginx || return 1
 [[ ${#rest[@]} == 0 ]] || systemctl restart "${rest[@]}" || return 1
 if ! wait_web_password; then
  echo "FAIL: the web service does not ask for a password; the HTTPS proxy stays stopped" >&2; return 1
 fi
 systemctl restart rsk-nginx
}
# A successful restart says nothing about RADIUS itself.
# Returns 1 when the services are not healthy and 2 when RADIUS is reachable beyond loopback.
restart_checked(){
 local unit
 restart_units "${UNITS[@]}" || return 1
 for unit in "${UNITS[@]}"; do systemctl is-active "$unit" >/dev/null || return 1; done
 wait_radius || return 1
 if radius_exposed; then refuse_radius "run repair" || true; return 2; fi
 warn_proxy
 systemctl enable "${UNITS[@]}"
}
show_status(){
 local s result=0 mode="" services=(rsk-radius rsk-web rsk-nginx)
 [[ ! -f "$CONF/mode" ]] || read -r mode < "$CONF/mode" || true
 [[ $mode != general ]] || services+=(rsk-admin)
 for s in "${services[@]}" mariadb; do
  printf '%s: ' "$s"
  systemctl is-active "$s" || result=1
 done
 cat "$BASE/current/VERSION" || result=1
 if [[ -e "$BASE/current/.unverified" ]]; then
  echo "Release has not passed its checks: run repair or rollback."; result=1
 fi
 [[ $mode != general ]] || warn_web_cert
 if [[ $result == 0 ]]; then echo "Health: PASS"; else echo "Health: FAIL"; fi
 return "$result"
}

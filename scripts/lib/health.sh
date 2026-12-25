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
# A successful restart says nothing about RADIUS itself.
# Returns 1 when the services are not healthy and 2 when RADIUS is reachable beyond loopback.
restart_checked(){
 local unit
 systemctl restart "${UNITS[@]}" || return 1
 for unit in "${UNITS[@]}"; do systemctl is-active "$unit" >/dev/null || return 1; done
 wait_radius || return 1
 if radius_exposed; then refuse_radius "run repair" || true; return 2; fi
 warn_proxy
 systemctl enable "${UNITS[@]}"
}
show_status(){
 local s result=0
 for s in rsk-radius rsk-web rsk-nginx mariadb; do
  printf '%s: ' "$s"
  systemctl is-active "$s" || result=1
 done
 cat "$BASE/current/VERSION" || result=1
 if [[ -e "$BASE/current/.unverified" ]]; then
  echo "Release has not passed its checks: run repair or rollback."; result=1
 fi
 if [[ $result == 0 ]]; then echo "Health: PASS"; else echo "Health: FAIL"; fi
 return "$result"
}

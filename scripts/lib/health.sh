# Service and listener checks, shared by install.sh and manage.sh.
listeners(){ ss -H -lun | awk '{print $4}'; }
radius_listening(){ listeners | grep -q ':1812$'; }
# The sockets appear only after the daemon has started; checking earlier would pass vacuously.
wait_radius(){
 for _ in $(seq 30); do radius_listening && break; sleep 1; done
 radius_listening || { echo "FAIL: RADIUS is not listening on 1812" >&2; return 1; }
}
radius_exposed(){ listeners | grep -E ':(1812|1813)$' | grep -Ev '^(127[.]0[.]0[.]1|\[::1\]|::1):' >/dev/null; }
# Stops RADIUS and says what to do next ($1).
refuse_radius(){
 systemctl disable --now rsk-radius
 echo "FAIL: unexpected non-loopback RADIUS listener; stopped and disabled managed RADIUS" >&2
 echo "Set each ipv6addr listener under $CONF/raddb to ::1, then $1." >&2
}
# A successful restart says nothing about RADIUS itself.
# Returns 1 when the services are not healthy and 2 when RADIUS is reachable beyond loopback.
restart_checked(){
 local unit
 systemctl restart "${UNITS[@]}" || return 1
 for unit in "${UNITS[@]}"; do systemctl is-active "$unit" >/dev/null || return 1; done
 wait_radius || return 1
 if radius_exposed; then refuse_radius "run repair"; return 2; fi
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

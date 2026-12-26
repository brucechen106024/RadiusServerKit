# Package facts and waiting for apt, shared by the blocks that install.
# Installed by dpkg's own account; a package the owner put on hold counts too.
installed(){ dpkg-query -W -f='${Status}\n' "$1" 2>/dev/null | grep -q ' ok installed$'; }
# Runs "$@" again for as long as it fails only because another package run holds a lock.
apt_retry(){
 local log code try
 log="$(mktemp)"
 for try in $(seq 60); do
  code=0; LC_ALL=C "$@" >"$log" 2>&1 || code=$?
  cat "$log"
  [[ $code != 0 ]] && grep -q 'Could not get lock' "$log" || break
  sleep 10
 done
 rm -f "$log"
 return "$code"
}
# DPkg::Lock::Timeout does not cover the package lists, which a freshly booted system keeps busy.
apt_update(){ apt_retry apt-get update; }

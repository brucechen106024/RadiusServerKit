# Package facts and waiting for apt, shared by the blocks that install.
# Installed by dpkg's own account; a package the owner put on hold counts too.
installed(){ dpkg-query -W -f='${Status}\n' "$1" 2>/dev/null | grep -q ' ok installed$'; }
# DPkg::Lock::Timeout does not cover the package lists, which a freshly booted system keeps busy.
apt_update(){
 local out code try
 for try in $(seq 60); do
  code=0; out="$(LC_ALL=C apt-get update 2>&1)" || code=$?
  printf '%s\n' "$out"
  [[ $code != 0 && "$out" == *"Could not get lock"* ]] || return "$code"
  sleep 10
 done
 return "$code"
}

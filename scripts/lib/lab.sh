# Lab-only tools. --no-upgrade leaves the installed RADIUS and web packages as they are.
lab_setup(){
 local had_hostapd=0
 # A hostapd that was here before is in use by someone; only our own install is switched off.
 if dpkg-query -W -f='${Status}\n' hostapd 2>/dev/null | grep -q 'install ok installed'; then had_hostapd=1; fi
 export DEBIAN_FRONTEND=noninteractive
 apt-get update
 apt-get install -y --no-upgrade eapoltest freeradius-utils hostapd wpasupplicant iproute2 nftables iputils-ping tcpdump tshark openssl -o DPkg::Lock::Timeout=600
 if [[ $had_hostapd == 0 ]]; then systemctl disable --now hostapd.service 2>/dev/null || true; fi
}
# The baseline suite: every mode runs even when an earlier one fails.
lab_suite(){
 local mode result=0
 echo "Baseline test suite: direct and wired"
 for mode in lab-direct lab-wired; do "$HELPER" "$mode" || result=1; done
 echo "Wireless not included: run lab-wireless separately (currently BLOCKED)."
 return "$result"
}

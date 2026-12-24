# Handoff — RadiusServerKit v0.1.0-alpha.1
To: Claude Code / Codex (local engineering continuation)

## Goal
Implement the approved complete RADIUS / IEEE 802.1X server and virtual lab, deploy from Windows to dedicated Ubuntu 22.04/24.04 via SSH, with full dual WebUI and lifecycle. See the two architecture documents and IMPLEMENTATION_STATUS.md. Alpha is a starting point, not a product release.

## First action
Read README.md; run local unit tests. Use a disposable Ubuntu VM with console access. Verify actual OpenSSH host key before making any connection. Run bootstrap, connect, check, deploy, status. Save a real report with OS/kernel and package versions. If configuration fails, inspect sanitized logs; do not weaken TLS, host-key checks or packet-source restrictions merely to pass.

## Acceptance gates
1. Actual Windows SSH key bootstrap and verified SFTP; no persistent passwords.
2. Two supported versions install and repeat deploy safely. RADIUS/Nginx/MariaDB and API healthy on reboot; update/rollback/repair & explicit purge tested.
3. FreeRADIUS direct authentication, reject and EAP-TLS positive/negative verification. RADIUS Accounting session correlation and CoA/Disconnect.
4. Wired virtual 802.1X EAPOL, multi-client authenticator, fail-closed controlled data plane, VLAN/ACL test. Actual packet traces and traffic verification.
5. Virtual wireless capability/driver, WPA2/WPA3 enterprise and EAP; report unavailable dependencies as BLOCKED.
6. Full PKI and external CA/CSR/CRL, user/NAS SQL, physical devices, dual web administrative controls (narrow privilege helper; no arbitrary shell).
7. Report/export, PCAP access and decoder, interactive debug retention and crash cleanup. Ensure no lab resource affects host SSH/physical network.
Do not call delivery complete until each gate with claimed feature is backed by actual evidence.

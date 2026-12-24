# RadiusServerKit 0.1.0-alpha.1 — implementation status
## Confirmed decisions
Dedicated clean Ubuntu 22.04/24.04; initial password then SSH key; Windows local WebUI + CLI; built-in/external PKI; isolated virtual+physical networks; on-demand lab with debug retention; packet analysis and reports; full lifecycle. Requirement clarity 97%, not verified feature percentage.

## Build status
| Component | Implementation | Evidence / constraint |
|---|---|---|
| Windows shared CLI / BAT / local WebUI | Implemented alpha | Python compile / unit tests; Windows runtime unverified |
| SSH pinned key, password bootstrap, SFTP checksum | Implemented alpha | validators and bundle tests; actual SSH unverified, Paramiko not installed in build environment |
| Ubuntu native deployment | Script implemented | bash syntax checked; actual package setup and systemd unverified |
| HTTPS / initial admin / loopback WebUI | Script and read-only API implemented | syntax checked; live service unverified |
| FreeRADIUS configuration | Template implemented | actual freeradius -XC required on Ubuntu |
| MariaDB | Package install only | SQL users/NAS/accounting schema integration pending |
| PKI | OpenSSL CA/server/client generation and standalone PKI CLI (CSR, CA signing, verification, CRL) | locally tested issue/revoke; external chain verification available; RADIUS activation, integrated PKI UI and production policy pending |
| Direct RADIUS and EAP-TLS | Runner implemented | runtime BLOCKED here, eapol_test optional capability |
| Wired EAP-TLS | Runner implemented | runtime BLOCKED here; actual single-client EAPOL and controlled ICMP only, not full bridge/NAC |
| Virtual Wi-Fi/WPA2/WPA3 | BLOCKED | runner pending, do not claim support |
| Virtual multi-port switch, VLAN, CoA, Accounting, MAB, MACsec | Pending | require separate validation |
| Physical Switch/AP/ARM device management | Pending | production listeners limited to loopback |
| Live packet decoder, sequence analyzer, PCAP download | Pending | tcpdump capture and JSON reports only; retained PCAP root-only on Ubuntu |
| Automatic cleanup | Normal/signal cleanup implemented | orphan cleanup and interactive live retained lab pending |
| Update/rollback/repair | Basic versioned releases | remote unverified; not delta transfer, not DB rollback |
| Uninstall/reset | Remove service units only, reset blocked | complete purge/policy pending |

## Gate results (build environment)
- Local Python unit tests: PASS (15 tests, including OpenSSL issuance/verification).
- Python compilation: PASS.
- Bash syntax: PASS.
- G1 Windows SSH/SFTP real login: BLOCKED — no target / Paramiko unavailable here.
- G2 Ubuntu LTS deployment, recovery: BLOCKED — no Ubuntu target.
- G3 systemd services / HTTPS: BLOCKED — no Ubuntu target.
- G4 RADIUS Access-Accept/Reject: BLOCKED — FreeRADIUS not installed.
- G5 EAPOL/traffic enforcement: BLOCKED — hostapd/wpa_supplicant/nft/privileges unavailable.
- G6 full production WebUI / ACL / PKI / SQL: NOT_IMPLEMENTED.
- G7 full virtual wireless / CoA / VLAN / physical interoperability: NOT_IMPLEMENTED.
- Rollback / reset / purge on real Ubuntu: BLOCKED/PENDING.
No whole-product acceptance is claimed.

## Next implementation order
1. Run disposable Ubuntu 22.04 and 24.04 remote install and repair any package/configuration errors; attach real reports.
2. Complete real direct and wired cases and event-based fail-closed authorization; multiple clients, bridge/VLAN verification.
3. Implement MariaDB schema and secure users/NAS CRUD, external CA import, CSR signing and revocation validation.
4. Add mac80211_hwsim wireless, Accounting, CoA, policy enforcement and full regression suite.
5. Expose authorized operation jobs in Ubuntu UI through narrowly scoped helper, packet decoder and PCAP download, live topology and diagnostics.
6. Complete managed uninstall/purge, transactional configuration/DB rollback, physical network onboarding and actual Windows/ARM device verification.

# Rust Edition v0.2.0-alpha.1 validation
## Scope / decisions
Approved Rust change: all self-owned application code in Rust; mature native tools retained; Windows centrally controls build, Linux x64 compiled on dedicated Ubuntu 22.04 host over SSH. Slint + local WebUI + CLI selected as a reasonable assumption after user authorized start (no separate answer to final UI choice). Native OpenSSH/SFTP adapter selected for safer console bootstrap and no new protocol implementation. Nine original functional requirements remain targets.

## What is in this source
| Module | Implemented source | Runtime validation |
|---|---|---|
| Cargo workspace / common typed contracts | Yes | BLOCKED, Rust unavailable |
| Windows CLI / Axum local WebUI / Slint GUI | Yes | No build, no native UI runtime |
| Pinned SSH enrollment / interactive key bootstrap / SFTP | Yes (OpenSSH adapter) | No authorized Ubuntu target, no Windows host |
| Remote build / SHA-256 / build vs deploy profiles | Yes | BLOCKED real Cargo build |
| Ubuntu installer / versioned release / Nginx + Axum | Yes | Bash syntax only; deployment BLOCKED |
| Rust PKI / FreeRADIUS config / standalone CSR CA-CRL | Source | OpenSSL CLI primitives checked; Rust integration BLOCKED |
| Direct and wired EAPOL runner | Source | Real FreeRADIUS, hostapd, root required; BLOCKED here |
| Virtual Wi-Fi WPA2/3 | NOT_IMPLEMENTED | Explicit BLOCKED |
| SQL integration / Accounting / CoA / Dynamic VLAN / multi-port | NOT_IMPLEMENTED | Not claimed |
| Physical Switch/AP/ARM management | NOT_IMPLEMENTED | Loopback by default |
| Live packet decode, authenticated PCAP download | NOT_IMPLEMENTED | Capture to private evidence only; JSON reports |
| Full PKI UI / CA trust activation / EAP revocation policy | NOT_IMPLEMENTED | Standalone Rust helper only |
| Update/rollback/repair | Source | Real rollback BLOCKED; no DB/package rollback |
| Full reset/purge/crash recovery/live retain | NOT_IMPLEMENTED | Reset and lab-clean refuse; uninstall removes units only |

## Verification in preparation environment
- Cargo/Rust toolchain: BLOCKED (not installed, download timed out). No Cargo.lock or binaries fabricated.
- Rust unit tests: BLOCKED, not run. Test sources included.
- Windows/Ubuntu real deployment: BLOCKED (no reachable authorized target supplied).
- Slint compiler/UI: BLOCKED.
- Linux live RADIUS/802.1X: BLOCKED (tools and privileges unavailable).
- Source static checks: separately recorded in build/reports/static-validation.txt. These are not Rust compilation or functional acceptance.
- Python alpha.1 15 tests were prior-version evidence only, not Rust evidence.

## Required gates
R1: cargo fmt/check/test/build on Windows, Slint launch, both local interfaces, key protection.
R2: dedicated Ubuntu 22.04 remote build, locked dependencies, artifact verification, 24.04 compatibility.
R3: actual SSH/SFTP enrollment, idempotent native deployment, service/reboot recovery, HTTPS trust.
R4: real direct RADIUS and wired EAPOL, actual controlled data plane; positive and negative EAP-TLS.
R5: multi-client, virtual wireless, VLAN, CoA, Accounting, actual NAS and ARM interoperability.
R6: secure SQL/PKI admin, external CA/CRL and test trust isolation, capture decoding/PCAP access.
R7: robust cancel/retain/recovery, delta update and full reset/purge, authorization and audit.
Do not represent project as fully complete until all claimed capabilities pass real tests.

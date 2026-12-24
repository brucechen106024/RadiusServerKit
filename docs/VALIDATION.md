# Rust Edition v0.2.0-alpha.1 validation

Updated 2026-12-25. Candidate code commit: `32dead7` (branch `rust-migration`). alpha.2 is not declared.

## Scope / decisions
All self-owned application code in Rust; mature native tools retained. Windows controls the build; Linux x86_64 is compiled over SSH. Native OpenSSH/SFTP adapter. **Since 2026-12-25 the only supported build and deploy platform is Ubuntu 24.04 x86_64** (owner decision); 22.04 is deferred. Nine original functional requirements remain targets.

## Environment tested
Windows 10.0.26300, Rust/Cargo 1.101.0, Slint 1.19.1, OpenSSH for Windows 9.5p2. One Ubuntu 24.04.5 VM as build and deploy host: kernel 6.8.0-163-generic, glibc 2.39, OpenSSL 3.0.13, Rust/Cargo 1.101.0, FreeRADIUS 3.2.5, nginx 1.24.0, MariaDB 10.11.14, hostapd/wpa_supplicant 2.10.

## Results
| Gate | Result | Evidence |
|---|---|---|
| R1 Windows | PASS, limits below | `cargo fmt --check`, 10 tests `--locked`, `cargo check -p radiusstudio`, release build; Slint ran `check` against the deploy profile; WebUI rejected bad token/origin/host, unknown action and unconfirmed deploy, returned 409 for a duplicate job and completed `check`; wrong fingerprint refused without creating a key; private key ACL is current user only |
| R2 Ubuntu 24.04 build | PASS | `build_release.bat --all` exit 0 with `--locked`; binaries on the VM match the manifest hashes |
| R3 deploy | PASS, limits below | services active and enabled; TCP 443/8000/3306 and UDP 1812/1813 loopback only; FreeRADIUS and nginx config checks pass; certificate verified and login tested through `radiusctl tunnel`; certificate, htpasswd, `clients.conf`, CA unchanged by redeploy |
| R4 RADIUS / EAPOL / data plane | NOT_RUN | |
| R5+ (virtual wireless, SQL, Accounting, CoA, VLAN, physical NAS, ARM64, full PKI UI, reset/purge) | NOT_IMPLEMENTED / NOT_RUN | |

## Limits
- R1: the GUI confirmation checkbox was not exercised; absence of passwords in logs was checked for the WebUI only.
- R3: the final deployment ran the same `install.sh` through a test helper, not `radiusctl deploy`. The reboot test was done with an earlier build of the same installer. Not tested: browser trust of the certificate, clean install from a snapshot, rollback, repair, uninstall. The initial admin password has not been changed or removed.
- FreeRADIUS also opens ephemeral UDP sockets on all addresses; not examined.
- The standalone PKI script passed on an earlier build of `rsk-helper`.

## SHA-256
    049cc2f11d75ff1ef10651fdac6b0d7a55a75508aa40ef33c569ffc1c2649c19  Cargo.lock
    f9b2c5ca249963a0695fb6dac1b867d7e9da83867b373f4e37dd89d0e1863eb7  radiusctl.exe
    23ed9b7d3eabeffc9ac226523bac2ed1b6d1366d1387d7ee79adf26c6d997699  radiusstudio.exe
    c72e346ae099801c975b56da6d2bd5b0f89548d96fc8a7a9ba42a37ba21dc41d  rsk-server
    6ea0e328815b40f632c0fd6f3eefcefa66a8de7d583b7efd1b500399affefd3d  rsk-helper

## Required gates
R1: cargo fmt/check/test/build on Windows, Slint launch, both local interfaces, key protection.
R2: Ubuntu 24.04 remote build, locked dependencies, artifact verification.
R3: SSH/SFTP enrollment, idempotent native deployment, service/reboot recovery, HTTPS trust.
R4: real direct RADIUS and wired EAPOL, actual controlled data plane; positive and negative EAP-TLS.
R5: multi-client, virtual wireless, VLAN, CoA, Accounting, actual NAS and ARM interoperability.
R6: secure SQL/PKI admin, external CA/CRL and test trust isolation, capture decoding/PCAP access.
R7: robust cancel/retain/recovery, delta update and full reset/purge, authorization and audit.
Do not represent project as fully complete until all claimed capabilities pass real tests.

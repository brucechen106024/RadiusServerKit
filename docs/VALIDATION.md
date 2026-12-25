# Rust Edition v0.2.0-alpha.1 validation

Updated 2026-12-25. Candidate code commit: `2ec08c0` (branch `rust-migration`). alpha.2 is not declared.

## Scope / decisions
All self-owned application code in Rust; mature native tools retained. Windows controls the build; Linux x86_64 is compiled over SSH. Native OpenSSH/SFTP adapter. **Since 2026-12-25 the only supported build and deploy platform is Ubuntu 24.04 x86_64** (owner decision); 22.04 is deferred. Nine original functional requirements remain targets.

## Environment tested
Windows 10.0.26300, Rust/Cargo 1.101.0, Slint 1.19.1, OpenSSH for Windows 9.5p2. One Ubuntu 24.04.5 VM as build and deploy host: kernel 6.8.0-163-generic, glibc 2.39, OpenSSL 3.0.13, Rust/Cargo 1.101.0, FreeRADIUS 3.2.5, nginx 1.24.0, MariaDB 10.11.14, hostapd/wpa_supplicant 2.10, `eapoltest` 2:2.10-21ubuntu0.4 (added by hand for R4).

## Results
| Gate | Result | Evidence |
|---|---|---|
| R1 Windows | PASS, limits below | `cargo fmt --check`, 15 tests `--locked`, `cargo check -p radiusstudio`, release build; Slint ran `check` against the deploy profile; WebUI rejected bad token/origin/host, unknown action and unconfirmed deploy, returned 409 for a duplicate job and completed `check`; wrong fingerprint refused without creating a key; private key ACL is current user only |
| R2 Ubuntu 24.04 build | PASS | `build_release.bat --all` exit 0 with `--locked`; binaries on the VM match the manifest hashes |
| R3 deploy | PASS at `2ec08c0`, limits below | services active and enabled; TCP 443/8000/3306 and UDP 1812/1813 loopback only; FreeRADIUS and nginx config checks pass; certificate verified and login tested through `radiusctl tunnel`; certificate, htpasswd, `clients.conf`, CA unchanged by redeploy |
| R4 RADIUS / EAPOL / data plane | PASS, limits below | direct 5 of 5 PASS, twice (RADIUS configuration and listener, password accept and reject, EAP-TLS); wired 11 of 11 PASS, twice (pre-auth blocked, EAP-TLS authorized, traffic allowed, logoff revokes, untrusted client certificate rejected, RADIUS down not authorized) |
| R5+ (virtual wireless, SQL, Accounting, CoA, VLAN, physical NAS, ARM64, full PKI UI, reset/purge) | NOT_IMPLEMENTED / NOT_RUN | |

## Limits
- At `d02dede` only `scripts/manage.sh` changed: `rollback` and `repair` now require active units and loopback-only listeners. On the VM `rollback` succeeded normally, both failed and left `rsk-radius` disabled with a listener set to `::`, and `repair` re-enabled it after the config was restored; direct 5 of 5 and wired 11 of 11 PASS afterwards. `uninstall` was not run.
- At `d5dd9a2` only `scripts/install.sh` changed (release links on failed installs); binaries are unchanged from `2ec08c0`. Stubbed tests cover each failure exit; on the VM a deploy, an injected listener failure and a redeploy kept `current`/`previous` correct. The other failure exits were not injected live, and `rollback` itself was not run at that commit.
- After the code review, at `2ec08c0`: unit tests on Windows and (core, ssh, deploy, pki, lab) on the VM, release build with `--all`, `radiusctl check`, and the wired lab run twice from a `/tmp` build of `rsk-helper` all passed. With the lab deliberately broken (trusted certificate in the rejection case, hostapd killed) three negative cases now FAIL. Then the `2ec08c0` build was deployed to the VM: certificate, htpasswd, `clients.conf` and CA unchanged; services active and enabled, listeners loopback only; direct 5 of 5 and wired 11 of 11 PASS on the installed build. Live installer checks: a faked `aarch64` `uname` was refused before any change; with one listener set to `::` the install failed, printed the remedy and left `rsk-radius` disabled; restoring `::1` and deploying again recovered. Not repeated: reboot, `radiusctl tunnel` login, GUI launch, WebUI.
- R4: `eapol_test` receives the random per-run lab secret in argv (it offers no other way); it is visible to local users while the direct test runs.
- R1: the GUI confirmation checkbox was not exercised; absence of passwords in logs was checked for the WebUI only.
- R3: the final deployment ran the same `install.sh` through a test helper, not `radiusctl deploy`. The reboot test was done with an earlier build of the same installer. Not tested: browser trust of the certificate, clean install from a snapshot, rollback, repair, uninstall. The initial admin password has not been changed or removed.
- FreeRADIUS also opens ephemeral UDP sockets on all addresses; not examined.
- The standalone PKI script passed on an earlier build of `rsk-helper`.
- R4: the direct EAP-TLS case is positive only; certificate rejection is tested on the wired path. `scripts/install.sh` does not install `eapoltest`, so a fresh host reports that case BLOCKED.
- R4: run on the deployment VM through the installed `manage.sh` with sudo, not through `radiusctl`. One client; the data plane is a private ICMP gate in a network namespace, not a bridge or VLAN. Packet counts from one passing run: Access-Accept 1, Access-Reject 1, ICMP 4 requests and 1 reply (the authorized one). The VM's interfaces, routes, ruleset and namespaces were unchanged afterwards; retained evidence with lab keys was deleted. Timeout/revocation during an authorized session, crash cleanup and `lab-wired-keep` live retention were not tested.

## SHA-256
    049cc2f11d75ff1ef10651fdac6b0d7a55a75508aa40ef33c569ffc1c2649c19  Cargo.lock
    b75c495ddbd609b5883709f1f0729476c3ee310dea9c74f4d1c15bd0a8d214a1  radiusctl.exe
    6d7aae30fb204851db2cc34ac93d14294ad680a2af8e37842e12208ec33d80af  radiusstudio.exe
    27d9f23a4bd4d71e078784e0ca693dfb57a75701a4abc37b6f8d98a589d7eb2c  rsk-server
    7d42f678a1b96bf3c73cf64ae91ecb46838cdb94a249199c354ffb526ea3c2b4  rsk-helper

## Required gates
R1: cargo fmt/check/test/build on Windows, Slint launch, both local interfaces, key protection.
R2: Ubuntu 24.04 remote build, locked dependencies, artifact verification.
R3: SSH/SFTP enrollment, idempotent native deployment, service/reboot recovery, HTTPS trust.
R4: real direct RADIUS and wired EAPOL, actual controlled data plane; positive and negative EAP-TLS.
R5: multi-client, virtual wireless, VLAN, CoA, Accounting, actual NAS and ARM interoperability.
R6: secure SQL/PKI admin, external CA/CRL and test trust isolation, capture decoding/PCAP access.
R7: robust cancel/retain/recovery, delta update and full reset/purge, authorization and audit.
Do not represent project as fully complete until all claimed capabilities pass real tests.

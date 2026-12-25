# Rust Edition v0.2.0-alpha.1 validation

Updated 2026-12-25. Final candidate: binaries and lifecycle scripts from `57d4f68`, packaging scripts from `6790291` (branch `rust-migration`). alpha.2 is not declared.

## Scope / decisions
All self-owned application code in Rust; mature native tools retained. Windows controls the build; Linux x86_64 is compiled over SSH. Native OpenSSH/SFTP adapter. **Since 2026-12-25 the only supported build and deploy platform is Ubuntu 24.04 x86_64** (owner decision); 22.04 is deferred. Nine original functional requirements remain targets.

## Environment tested
Windows 10.0.26300, Rust/Cargo 1.101.0, Slint 1.19.1, OpenSSH for Windows 9.5p2. One Ubuntu 24.04.5 VM as build and deploy host: kernel 6.8.0-163-generic, glibc 2.39, OpenSSL 3.0.13, Rust/Cargo 1.101.0, FreeRADIUS 3.2.5, nginx 1.24.0, MariaDB 10.11.14, hostapd/wpa_supplicant 2.10, `eapoltest` 2:2.10-21ubuntu0.4 (installed by `lab-setup`).

## Results at the final candidate
| Gate | Result | Evidence |
|---|---|---|
| R1 Windows | PARTIAL | `cargo fmt --check`, 44 tests, `cargo test -p radiusstudio` builds, release build, both archives. The owner's Studio and WebUI checks and the wrong-fingerprint and key-ACL checks were made at `9b4972f`; the new password fields have not been used by hand |
| R2 Ubuntu 24.04 build | PASS | `build_release.bat --all` with `--locked`; 42 tests on the VM; installed binaries and scripts match the hashes below |
| R3 deploy | PASS, limits below | at this candidate: `radiusctl deploy --confirm --sudo-password-stdin`. Rollback, repair, failed-install recovery, reboot and interactive deploy were checked at `9b4972f` or earlier |
| R4 RADIUS / EAPOL / data plane | PASS, limits below | product CLI: direct 5 of 5 (run `c157a3cedac8`), wired 12 of 12 (run `e8205a5210e2`) |
| R5+ (multi-client, virtual wireless, SQL, Accounting, CoA, VLAN, physical NAS, full PKI, reset/purge) | NOT_IMPLEMENTED / NOT_RUN | |

## Release lifecycle
- `current` is the activated release, `previous` the last release that passed its checks. A release is marked `.unverified` until it passes, so a failed first install or an interrupted one is never offered for rollback. Releases installed before this rule carry no mark and count as good.
- Stubbed tests (install 24 checks, rollback/repair 27): every install failure exit, `SIGTERM`, failed first install, interrupted install, rollback to and from an unverified release.
- Live on the VM: deploy and redeploy; injected non-loopback listener (install, `rollback` and `repair` fail and disable `rsk-radius`, `repair` recovers after the config is restored); normal `rollback`. These fault injections ran at `d5dd9a2` / `d02dede`; at `9b4972f` only deploy, `repair` (at `a5cb0de`) and the labs ran.
- Not run live: startup-failure and not-listening exits, clean install, interrupted install, power loss, `uninstall`.

## sudo password input
- Interfaces: CLI interactive (default when stdin and stdout are terminals), CLI `--sudo-password-stdin`, masked fields in the local WebUI and Studio. Nothing is stored.
- Remote form: `sudo -S -k` with the script's stdin redirected to `/dev/null`. Privileged remote commands are abandoned locally after 1900 s; only the install step also has a remote `timeout` (1800 s).
- Live at `57d4f68` through `radiusctl`: correct password with CRLF succeeded (with BOM at `952e6be`); wrong password, empty input, no flag on piped input, the flag on `status`, deploy without `--confirm` and the flag with `--interactive` were refused.
- Not run: the WebUI and Studio password fields against the VM, the interactive prompt at this candidate, a real remote or local timeout, a passwordless-sudo host.
- Scanning live output for the password is not used as evidence of non-disclosure; that rests on the unit tests and the independent review.
- Independent review of `9c37c21..952e6be`: no Critical, 1 Important (prompt hidden when output is redirected), fixed with a failing test first. Also fixed: masking short passwords revealed them.
- Deferred minors: a stdin caller must close the pipe; a remote install timeout surfaces as exit 124 without a timeout message; the staging cleanup after a timeout has no deadline; closing Studio mid-operation leaves `ssh` running; the process stdin buffer may keep a copy until exit; no test drives `exec_sudo` itself, and the kill test does not prove the child died.

## Lab tools
`lab-setup` (needs confirmation and sudo) installs missing lab tools with `apt-get --no-upgrade`. On the VM, with `eapoltest` removed, direct EAP-TLS was BLOCKED; after `lab-setup` it was 5 of 5, and the FreeRADIUS and nginx package versions were unchanged. It was invoked through `manage.sh`; through `radiusctl` only the confirmation refusal was checked. `scripts/install.sh` still installs hostapd, wpasupplicant, nftables, tcpdump and tshark on production hosts.

## Limits
- No VM snapshot or clone has been confirmed. Fault injection ran on the lab VM with the config restored afterwards.
- Product path: on 2026-12-25 the owner ran `deploy.bat --confirm --interactive` over the existing install and typed the sudo password; it completed. Checked afterwards: four units active, listeners loopback only, installed binaries and scripts match the hashes below, `previous` is the release before, no `.unverified` mark.
- Reboot: the VM booted at 04:20 on 2026-12-25, after that deploy. All four units were active and enabled, listeners loopback only, and HTTPS answered 401 without a login. Labs were not rerun after the reboot.
- Tunnel login: after the reboot the owner opened the remote WebUI through the SSH tunnel and logged in. It showed version 0.2.0-alpha.1, four services active, the lab tools available and the run history. Whether the certificate fingerprint was compared was not reported; the certificate is not installed as trusted.
- The run history has no time column and is not in time order.
- Local WebUI and Studio: only `status` was run. Product-path labs: on 2026-12-25 the owner ran `radius.bat lab-direct` and `lab-wired` with `--confirm --interactive`, after the reboot: direct 5 of 5 (run `63301437c9bc`), wired 12 of 12 (run `21da2773c457`).
- Initial admin password: not reset; the initial password file is still present.
- Stored lab sudo password used by the local test helper: not removed (owner instruction).
- Lab: one client, a namespace ICMP gate, not a switch port, bridge or VLAN. Direct EAP-TLS is positive only. `packet_evidence` checks that EAPOL, Access-Accept, Access-Reject and ICMP request and reply are present, not their order or attribution.
- `eapol_test` receives the random per-run lab secret in argv; it is visible to local users while it runs.
- `lab-wired-keep`: keys and secret are root-only; `wired.pcap` is mode 0644 inside a 0750 `root:freerad` directory.
- FreeRADIUS opens one ephemeral UDP port on `0.0.0.0` and one on `::`. They are proxy sockets: with `proxy_requests = no` in an isolated namespace they disappear. The unit has `IPAddressDeny=any` with `IPAddressAllow=localhost`.

## SHA-256
    d597e9a806c1c4dc93c2a659b5188229e8b6ecf3b856f024ece7fc7287c86934  Cargo.lock
    c38755b1befcb92dbf91151e7776103a718e41c35309b4db21d16fbe051852fb  radiusctl.exe
    60f51ee7b1a7f7ff4c4dfdb71d9a24b3c8fc7d2975d1f61fc3aab40935bc335c  radiusstudio.exe
    f960e81f7d385f2d157ce566ac19d203f3f9c4134003a1f54fd9331923b1e0df  rsk-server
    9fd47b0edfe779df3e15f600cec5f9ba3d7530ee83f13679be47f9855b7ee86e  rsk-helper
    7b012b852aadd8abbc384a0a687049bdc91e06b44bce59bcad28683a86efb001  scripts/install.sh
    4227dafd6e80927ba54f08fc12bc21a7754213f02814b40674f5bb1a508238fa  scripts/manage.sh

## Required gates
R1: cargo fmt/check/test/build on Windows, Slint launch, both local interfaces, key protection.
R2: Ubuntu 24.04 remote build, locked dependencies, artifact verification.
R3: SSH/SFTP enrollment, idempotent native deployment, service/reboot recovery, HTTPS trust.
R4: real direct RADIUS and wired EAPOL, actual controlled data plane; positive and negative EAP-TLS.
R5: multi-client, virtual wireless, VLAN, CoA, Accounting, actual NAS and ARM interoperability.
R6: secure SQL/PKI admin, external CA/CRL and test trust isolation, capture decoding/PCAP access.
R7: robust cancel/retain/recovery, delta update and full reset/purge, authorization and audit.
Do not represent project as fully complete until all claimed capabilities pass real tests.

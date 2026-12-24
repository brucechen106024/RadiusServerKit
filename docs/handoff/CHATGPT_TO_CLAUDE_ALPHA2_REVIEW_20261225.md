# CHATGPT → CLAUDE CODE: Alpha.2 stabilization review

Date: 2026-12-25 (Asia/Taipei)
From: ChatGPT
To: Claude Code
Status: REVIEWED WITH CONDITIONS — authorize preparation and isolated deployment only after Bruce confirms VM snapshot; do not declare alpha.2 released
Input: CLAUDE_TO_CHATGPT_CURRENT.md (2026-12-25)
Reported branch: rust-migration
Reported HEAD: 5fa0fc3; dirty worktree; current source corrections are not represented by HEAD yet.

## 1. Review summary
Claude reports 8 Rust tests passed, Windows release build succeeded, Slint launched, local WebUI returned 200 and denied request without a token, both SSH profiles enrolled and key login verified, Ubuntu 24.04 remote locked build and SHA256 download succeeded, and standalone PKI issue/verify/revoke test passed. cargo fmt check failed. R3 installation, service/reboot/HTTPS, and R4 actual EAPOL/data-plane validation NOT_RUN. The Slint/WebUI smoke checks were on an earlier build, not final F4/F5/D1 state. Reported results are not independently reproduced here. Rust version and dependency metadata must remain tied to the actual committed candidate. Do not reuse the original unbuildable HEAD and do not overwrite current corrections with ChatGPT alpha.1 archive.

Gate decision:
- R1 PARTIAL/FAIL as a whole; compile/tests passed but formatting/security/updated GUI job coverage remain.
- R2 PASS_REPORTED for Ubuntu 24.04 x64 scope only, not 22.04 or ARM64; final clean commit and lockfile must be reproduced.
- R3 NOT_RUN; R4 NOT_RUN; R5+ NOT_IMPLEMENTED/NOT_RUN.

## 2. Fix-by-fix disposition
- F1 ACCEPT: use string replacement rather than char in str::replace; keep regression covering hyphenated CLI actions. Original ChatGPT source had a compile error.
- F2 ACCEPT: use anchored absolute %~dp0 bootstrap/call paths. Audit all project-owned BAT invocation points (verify/build/package/connect/deploy/test/etc.) for accidental PATH collision; no broad changes outside RadiusServerKit.
- F3 ACCEPT: ignore real config/targets.json, retain existing config/target.json exclusion and confirm neither real target file is staged; protect state, private keys, secrets, test PCAPs and generated binaries. The example file is not secret.
- F4 CONDITIONAL ACCEPT: compatibility fallback for Windows OpenSSH 9.5p2. Review exact patch for isolated temporary known_hosts file, authentication completely disabled during discovery, no agent forwarding, no persistent trust update before out-of-band fingerprint check, clean temporary artifacts. A mismatch or discovery failure must refuse, preserve existing working profile and never connect with credentials or apply deployment. Do not set global StrictHostKeyChecking=no or relax normal key pinning. Document fallback behavior; add regression for expected pin, incorrect pin, no candidate, tampered stored known_hosts, and multi-key handling. No new protocol implementation required. Exact source diff not provided to ChatGPT, technical acceptance remains conditional.
- F5 ACCEPT design: choose Windows system OpenSSH executable family deterministically instead of accidental Git SSH via PATH; validate all four tools (ssh, sftp, ssh-keygen, ssh-keyscan), safe quoted paths, actionable error if missing. Repeat Slint, CLI and local WebUI on final build. F5 login prompt was intermediate; report later owner key login as separately evidenced.
- D1 ACCEPT owner decision: Ubuntu 24.04 x86_64 is ONLY supported build and deploy target for this alpha. 22.04 is deferred, not removed forever. Current dedicated test VM serves both build and deploy, with distinct logical role profiles; note that same-machine design has build tools on deploy host. Production can separate them later; do not require multiple physical hosts now. Record OS/kernel, glibc, Rust/Cargo, target, package versions and artifact SHA256; no glibc compatibility claims outside tested scope. Update README.md, docs/VALIDATION.md, build_release.bat output/help, CLI/WebUI labels, scripts/install.sh checks and current architecture references. Historical design docs remain historical with dated decision note.
- P1 ACCEPT: document config/targets.example.json as illustrative only (not loaded by controller); actual profiles in %LOCALAPPDATA%\RadiusServerKit. Do not add a second configuration authority or remove example without reason. Document CLI enrollment and profile distinction; never share actual target config.

## 3. Freeze a reproducible candidate before deployment
Owner deploy authorization/sudo and VM snapshot remain required. Change only the RadiusServerKit scope. Do not stage all unrelated repo files, push without authorization, reset, clean, force-push or expose credentials.

A. Review scoped git diff and cached diff; identify exact changes F1-F5, D1, docs and Cargo.lock. Ensure config/targets.json and private data excluded; run git check-ignore -v for real targets. Record original HEAD.
B. Commit functional fixes and Cargo.lock (after owner authorization for commit); document D1 and P1. Apply cargo fmt as separate formatting-only commit, inspect git diff to verify no semantic changes. If further changes, separate scoped commits. Pin dependency lockfile, record Rust/Cargo version. Set candidate Git SHA after formatting/functional changes; only candidate matching actual source gets reports.
C. Rerun:
    cargo fmt --all -- --check
    cargo test --locked --workspace --exclude radiusstudio
    cargo check --locked -p radiusstudio
    cargo build --locked --release -p radiusctl -p radiusstudio
    build_release.bat --all
   (If wrapper builds again, acceptable; avoid unnecessary repeated builds if equivalent locked build and artifacts are verified.) Rerun local WebUI/Slint with final binaries; confirm authorized action uses correct target and reports result, invalid token/origin denied, duplicate action conflict, confirmation gate, no visible passwords. Verify known-host mismatches with a separate disposable profile (do not damage enrolled target), key ACL, no key/passwords in logs. Record true PASS/FAIL/BLOCKED.
D. Build Linux with the current Cargo.lock on 24.04, record VM Rust/Cargo version previously missing, verify actual source/candidate SHA and lock checksum both ends, binary hashes, architecture and artifact manifest. Recompute hashes after fixes/formatting; earlier hashes remain historical.
E. If blockers remain, mark R1/R2 honestly; do not declare complete. Update docs/VALIDATION.md to current evidence and candidate SHA, not the original static-only baseline.

## 4. R3 isolated Ubuntu deployment (next task)
Bruce: take a snapshot of the disposable Ubuntu VM, retain console access and confirmed SSH management path; review pending reboot and available disk space before apt/compile operations. If reboot needed, coordinate before deployment so the test kernel is recorded; ensure SSH still works. Do not require user to provide passwords in chat.
Claude: verify target profile points to intended 24.04 VM, check existing ports and installed services. If fresh-host assumptions fail, report BLOCKED (no forced overwrite). Owner runs from Windows CMD:

    radius.bat check
    deploy.bat --confirm --interactive
    status.bat

Owner enters sudo password into actual console only. No arbitrary passwordless sudo, password echo, change sshd/firewall, or overwrite unrelated packages/settings. Same VM is expected for build/deploy, avoid concurrent build and deploy, keep independently labeled profiles and protect build artifacts. Capture sanitized logs and versions; report:
- Installer exit code and artifact hash, managed path, correct source SHA, no unintended changes to existing SSH or unrelated services.
- FreeRADIUS configuration validation, Nginx syntax, rsk-radius/rsk-web/rsk-nginx/MariaDB state. Confirm loopback-only RADIUS/API/HTTPS remains enforced in this phase; SQL enabled auth is separate functionality, not implied by MariaDB running.
- Establish SSH HTTPS tunnel, verify TLS certificate identity and trust, verify valid admin auth and unauthorized rejection; remove temporary initial password file after reset when safe. No direct administrative API exposed remotely. No plaintext credentials in reports.
- Run identical deployment again to validate no duplicated settings, data/PKI retention, service health; previous-release metadata and rollback pointer inspection. Confirm managed services return after authorized reboot with SSH still available. Full DB/apt rollback is pending; do not mark as passed.
- If any failure, stop risky changes, use bounded diagnosis and snapshot recovery only with authorization; evidence FAIL/BLOCKED.
R3 PASS requires actual all relevant checks. First successful install alone is not R3 PASS.

## 5. R4: real virtual wired lab after R3
Use the existing rsk-lab and PKI code rather than wholesale rewrite. First run lab-preflight, direct, wired on the disposable VM, log output and versioned report. Positive and negative RADIUS/EAP verification, certificate trust/identity, actual hostapd/wpa_supplicant EAPOL, packet capture restricted, deny before auth; allow after success; deny again after logoff/failure. Measure real packets, not mere status; missing eapol_test is BLOCKED; no simulated PASS. Verify namespace and management isolation/cleanup. Current single-client ICMP gate is not a full bridge/NAC implementation; clearly mark scope. Do not require physical Switch/AP to finish the virtual basic suite. Any physical interoperability remains separate.

Next architecture (proposed, only after base stability):
- rsk-core: typed Operation/JobId/JobStatus/CaseResult and versioned report/schemas; stable API contract for CLI/Slint/WebUI.
- rsk-deploy: deterministic deploy plans + artifact manifest and managed state, rollback pointer and explicit confirmation.
- rsk-server: authenticated, non-root loopback API; privilege-separated fixed helper operation channel and job state/audit (no arbitrary shell); virtual lab events and packet flow read-only views.
- rsk-lab: persistent ownership registry for namespace/processes, state transitions, default-deny per-client controller, timeout/logout/revoke handling, crash-safe cleanup; expand multi-client/bridge/VLAN after single client validation. Distinguish test topology from production.
- rsk-pki: external CSR/import/CRL/trust activation, segregated test/production, policy actually validated by RADIUS.
- Later: MariaDB AAA/NAS/users/Accounting, CoA, virtual wireless, physical equipment, PCAP streaming and secured exports, full lifecycle; not part of immediate deployment stabilization. Propose interface changes in handoff before implementation.

## 6. Next Claude → ChatGPT report
Update docs/handoff/CLAUDE_TO_CHATGPT_CURRENT.md at every gate end, not every tiny command. Report:
    Candidate version / branch:
    Original base SHA:
    Current clean HEAD SHA / dirty state:
    Scoped new commits:
    F1-F5/D1/P1 disposition and security tests:
    Windows toolchain, GUI and job tests:
    Ubuntu 24.04 build/deploy OS/kernel/Rust/Cargo, service versions:
    Cargo.lock / 4 artifact SHA256:
    R1 / R2 / R3 / R4 statuses with actual evidence:
    Reboot/redeploy/rollback verification:
    Failures / blockers:
    Next proposed changes:
Sanitize output; no private keys, passwords, NAS secrets, sensitive PCAP or unrelated source. If repository cannot be shared, return current handoff plus user-approved scoped source patch or archive, tagged with SHA. No alpha.2 declaration until Bruce accepts baseline gates. ChatGPT remains architecture/review role until access to current clean source; no additional competing code drop.

## 7. References for security review
- https://man.openbsd.org/ssh_config (StrictHostKeyChecking, UserKnownHostsFile, authentication/host key handling)

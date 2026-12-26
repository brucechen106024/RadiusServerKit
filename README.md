# RadiusServerKit v0.2.0-alpha.1 Rust Edition

**Source alpha, not production-ready.** This release migrates self-owned controller/service/test code to Rust and uses a single embedded HTML/CSS/JavaScript WebUI for Windows and Ubuntu, served by Axum. It uses OS OpenSSH, OpenSSL, FreeRADIUS, Nginx, MariaDB, hostapd, wpa_supplicant, nftables and Linux networking tools. No Python/Node.js application runtime. It builds and deploys on Windows and Ubuntu 24.04 x86_64; see VALIDATION.md for what has and has not been verified.

**Supported platform (decided 2026-12-25): Ubuntu 24.04 x86_64 only, for both build and deployment.** Ubuntu 22.04 is deferred. 22.04 and ARM64 are not tested.

**Getting started:** [docs/QUICK_START.md](docs/QUICK_START.md) (繁體中文): one-command install, parameters, local and remote web UI.

## Two modes
| | `general` (default for a new installation) | `developer` |
|---|---|---|
| Server web page | HTTPS 443 for private IPv4 networks (`10/8`, `172.16/12`, `192.168/16`) | the server itself only (SSH tunnel) |
| Page can | read, and run `repair`, `test`, `lab-setup`, `rollback` | read only |
| `rsk-admin` service | runs | not installed |

`provision`, `deploy` and `update` take `--general` or `--developer`. Without a flag an installed server keeps its mode, and an installation from before there were modes stays `developer`: redeploying does not open the network. RADIUS binds loopback in both modes.

    provision.bat --confirm
    deploy.bat --confirm --interactive --developer
    update.bat --confirm --interactive --general

After a general mode deployment the controller prints `https://<server>`; on a first installation in a terminal it also shows the initial password once (an interactive `deploy` asks for the sudo password a second time to read it). The certificate is self-signed, so browsers warn.

## Differences from original plan
- UI decision B (2026-12-25): a single WebUI frontend, with Windows controller and Ubuntu server pages (read-only in developer mode, four fixed operations in general mode). CLI/BAT remain. Slint and radiusstudio.exe are removed.
- OpenSSH / SFTP command adapter replaces planned russh in this source alpha, so first password entry happens in the terminal. No password argument, no plaintext storage. Native Rust SSH library may be added after real validation.
- Build and deployment hosts have individual saved profiles; one Ubuntu 24.04 machine may serve both. Linux builds on the remote host, downloads binaries, verifies SHA-256.
- Existing Python alpha is preserved separately, not shipped as a runtime dependency. Do not update Python alpha in place with this release.

## Prerequisites
Windows 10/11 x64: Rust stable x86_64-pc-windows-msvc, Visual Studio Build Tools C++ workload / Windows SDK, OpenSSH Client (ssh, ssh-keygen, ssh-keyscan, sftp), and tar.
Ubuntu 24.04 build host: Rust stable/Cargo, C linker and compiler (build-essential), OpenSSH and tar, network to the Cargo registry. Cargo.lock is committed and used with `--locked`.
Ubuntu 24.04 dedicated disposable target: OpenSSH, sudo, apt repository connectivity, systemd, kernel networking namespace capabilities. The target needs no Rust/Cargo unless it is also the build host.

## Windows build and deployment
From Windows CMD, extract source and enter directory.

    bootstrap.bat
    verify.bat
    build_release.bat

verify.bat runs every offline check through `node tests/run.js` (same command on Ubuntu; `--browser` adds the Playwright test). Checks that did not run are listed as NOT_RUN, not as passed. Without Node.js it runs the Rust tests only.

Get each SSH host SHA256 fingerprint independently at its physical or VM console:
    
    sudo ssh-keygen -E sha256 -lf /etc/ssh/ssh_host_ed25519_key.pub

If negotiation uses a different host key, verify that actual key out-of-band; never accept an unverified mismatch.
Enrolled profiles are stored in `%LOCALAPPDATA%\RadiusServerKit\`. `config/targets.example.json` is an illustration only; the controller does not read it or `config/targets.json`.

On Windows the OpenSSH client in `System32\OpenSSH` is used. If its `ssh-keyscan` returns no key, the host key is read with `ssh` with authentication disabled; either way only a key matching your fingerprint is saved.

Enroll the build profile (example placeholders; use real IP and verified fingerprint):

    radius.bat connect --build-host --host BUILD_HOST_IP --username ubuntu --fingerprint SHA256:VERIFIED_BUILD_FINGERPRINT
    radius.bat build-linux --confirm

Enroll the deployment host:

    connect.bat --host DEPLOY_HOST_IP --username ubuntu --fingerprint SHA256:VERIFIED_DEPLOY_FINGERPRINT
    radius.bat check
    deploy.bat --confirm --interactive
    status.bat

The first connection uses OpenSSH console prompt. A dedicated per-target Ed25519 key with restricted local file permissions is created; it is not encrypted at rest, protect the user storage. Host fingerprint verified each operation; no automatic acceptance or unrestricted sudo grants. No secrets in the project config, command line or reports.

`report` reads files only root and the web service can see, so it uses sudo like the other privileged commands (`radius.bat report --interactive`).

**sudo password.** In a terminal, a privileged command without flags prompts interactively (same as --interactive). The local WebUI has a masked password field, used once and not stored; empty means sudo -n. The WebUI sends it as plain text over 127.0.0.1. For trusted automation, `--sudo-password-stdin` reads it from piped input (close the pipe after writing); never put it on a command line. PowerShell:

    (Get-Credential -UserName ubuntu -Message sudo).GetNetworkCredential().Password | .\radius.bat lab-preflight --sudo-password-stdin

Windows PowerShell may alter non-ASCII characters in piped text. Privileged remote commands give up after 1900 s; the remote state is then unknown.

**One command.** `provision.bat` checks the built files, enrolls the deployment host, runs `check`, deploys, checks `status`, installs the lab tools, runs the direct and wired tests and checks `status` again. It stops at the first failure and names the steps that did not run. Because it adds the lab tools, use `deploy` alone for a production host: that installs only what the services need. It does not take `--interactive`.

    provision.bat --confirm --host DEPLOY_HOST_IP --username ubuntu --fingerprint SHA256:VERIFIED_DEPLOY_FINGERPRINT

After a host was enrolled once, `provision.bat --confirm` is enough, also after restoring its VM snapshot. A terminal asks for the sudo password once; OpenSSH asks for the login password only when the key is not yet accepted. It needs the Linux files from `build_release.bat --all` and does not build them.

To rebuild both Windows and Linux after enrollment:

    build_release.bat --all

Linux output: bin/linux/x86_64, rsk-server and rsk-helper plus Cargo.lock and manifest.json (schema 2). Build requires the committed Cargo.lock; manifest records hashes of the source snapshot, installer scripts and Linux artifacts. Rebuild after changes to those inputs; pre-schema-2 outputs must be rebuilt. Use `radius.bat verify-release` for offline checks before product packaging. This is consistency checking, not digital signing or Windows executable attestation.

## UI
- open_webui.bat: start the Windows controller WebUI on an ephemeral loopback port. Select an action, review the displayed build/deploy profile, confirm if required, and run. Refresh after re-enrollment; enrollment remains CLI.
- open_studio.bat: compatibility wrapper calling open_webui.bat; no separate GUI executable. Do not run old radiusstudio.exe from earlier builds.
- Both environments embed webui/index.html, styles.css and js/*.js through rsk-core::ui at compile time. There is no Node runtime or frontend build step. The mode and operation policy come from Rust, not from URL parameters. For development, run `node tests/run.js` (Node only); its optional `--browser` check requires Playwright and Chromium (set CHROMIUM if using a system browser). See docs/UI_UNIFICATION.md.
- radius.bat tunnel: authenticated SSH tunnel from local 8443 to remote loopback HTTPS 443. Verify and trust server TLS certificate independently, then visit https://localhost:8443. Obtain initial admin password via authorized Ubuntu console command `sudo cat /etc/radiusserverkit/admin-initial-password`; set new password with `sudo htpasswd -B /etc/radiusserverkit/web.htpasswd admin`, remove initial password file. Do not skip certificate validation.
- Ubuntu UI reports services, capabilities and JSON reports. It is read-only in developer mode; in general mode it also runs the four operations above through `rsk-admin`, a root service that accepts only those names over a local Unix socket. Everything else goes through Windows SSH.

## Lab
    radius.bat lab-preflight --interactive
    radius.bat lab-setup --confirm --interactive   (installs missing lab tools, including eapoltest)
    radius.bat lab-direct --confirm --interactive
    radius.bat lab-wired --confirm --interactive
    radius.bat lab-wired-keep --confirm --interactive
    radius.bat report
    test.bat --confirm --interactive
    accept_remote.bat
    accept_remote.bat --full

The baseline suite includes direct and wired tests only. Wireless is separately BLOCKED until implemented; --full includes that gate and returns nonzero on failure/BLOCKED. Status returns nonzero if any managed service is not active or the current version is missing.

The private test CA and virtual namespaces are separate from the production listener. Lab wired test uses one authenticator, one supplicant, real EAPOL plus private ICMP gate (not a continuous bridge/VLAN controller). Default cleanup kills its own child processes and removes its own namespaces. Keep mode retains private evidence only; live interactive lab retention, crash cleanup, wireless, VLAN, accounting/CoA not implemented; wireless explicitly BLOCKED. Root-only PCAP can contain sensitive material; no public PCAP download in alpha. No alteration of physical NIC or existing SSH management route.

## Standalone PKI
On Linux, after compiling rsk-helper:
    
    bash tests/test_pki.sh target/release/rsk-helper

Helper subcommands: pki-init-ca, pki-csr, pki-sign, pki-crl, pki-revoke, pki-verify. CA workspace separate from active RADIUS. External CSR supported after operator approves exact CN and DNS, no implicit copying of requested extensions. CA private key access must be protected; generated lab keys are not encrypted. Independent CA / CRL operations do not automatically apply to live RADIUS. Full PKI UI, external CA installation, EAP revocation policy and production CA hardening are pending.

## Lifecycle limitations
An existing `raddb` is preserved on update. Installs made before 2026-12-25 may listen on `[::]:1812`; the installer now fails on this, and the `ipv6addr` line in `raddb/sites-available/default` must be set to `::1`.
Install/update versioned releases, preserve configuration. RADIUS binds loopback; Nginx binds loopback in developer mode and port 443 for private networks in general mode. The managed application should not be exposed to the internet. MariaDB installed but not yet used for RADIUS SQL auth. Update uploads whole release, not binary delta. Rollback app pointer only; not a transactional package/schema rollback. Uninstall removes owned service units but preserves application/data/packages. Reset and orphan cleanup intentionally blocked. Production physical NAS enrollment and full management unavailable.
 
## Packaging
package_source.bat creates source ZIP without local state or binaries; the optional public example is included only when present. package_product.bat requires Windows binaries and verifies the Linux manifest before packaging. The installer retains the manifest and Cargo.lock in the new release. Product archive may only be distributed once compile, security and real integration gates pass. Python alpha.1 remains a reference in the prior separate artifact.

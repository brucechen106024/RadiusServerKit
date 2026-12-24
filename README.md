# RadiusServerKit v0.1.0-alpha.1

Windows → Headless Ubuntu 22.04 / 24.04 LTS through SSH. RADIUS deployment controller and isolated virtual 802.1X lab foundation.

**Alpha engineering build — not production-ready.** Local unit tests and syntax checks passed, but no Ubuntu host, FreeRADIUS, hostapd, or actual SSH environment was available here. Remote deployment and EAPOL testing remain unverified. Read docs/IMPLEMENTATION_STATUS.md before use. Deploy only to a disposable, dedicated Ubuntu VM with console access. The implementation does not yet satisfy the complete approved scope.

## Quick start (Windows CMD)
1. Extract project, install Python 3.10+ and use a fresh Ubuntu Server with OpenSSH enabled. Ubuntu account must have sudo permission.
2. On Ubuntu console, obtain the SSH host fingerprint (choose the key used by the SSH server):
   `sudo ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`
   Verify the SHA256 fingerprint out of band. If the SSH server negotiates a different host key, verify that key independently; do not blindly accept a mismatch.
3. At Windows CMD run:

    bootstrap.bat
    connect.bat --host 192.168.1.20 --username ubuntu --fingerprint SHA256:VERIFIED_FINGERPRINT
    radius.bat check
    deploy.bat --sudo-password --confirm
    status.bat
    radius.bat lab-preflight --sudo-password
    radius.bat lab-direct --sudo-password
    radius.bat lab-wired --sudo-password
    radius.bat report
    open_webui.bat

   CLI prompts for passwords; never store them on the command line. The Windows GUI binds loopback only and requires a per-process token. Target data (host/user/port/pinned fingerprint) and a per-target SSH key are stored under LocalAppData/RadiusServerKit (or user home fallback). Key is protected by local file permissions; it is not encrypted at rest, so protect the Windows account and storage. On first deployment, apt downloads packages from Ubuntu repositories. The controller does not change SSH or host firewall rules.
4. To access Ubuntu WebUI, establish a tunnel using the existing SSH login/key:
   
    ssh -L 8443:127.0.0.1:443 ubuntu@192.168.1.20

   If using RadiusServerKit-generated key, add `-i` and its absolute path. On Ubuntu, retrieve initial admin credential with `sudo cat /etc/radiusserverkit/admin-initial-password`; change it using `sudo htpasswd /etc/radiusserverkit/web.htpasswd admin`, then remove the initial password file. Export the server TLS certificate `/etc/radiusserverkit/web.pem`, verify its SHA256 fingerprint independently and trust it explicitly in a test browser/OS; never ignore certificate validation. Visit https://localhost:8443.

## Operations
- `radius.bat check`: remote read-only environment inventory.
- `radius.bat deploy --sudo-password --confirm`: versioned deployment.
- `radius.bat update --sudo-password --confirm`: reinstall/reconcile dependencies and activate new immutable application release; preserves config/credentials. This is not binary delta transfer.
- `radius.bat status`: RADIUS, Nginx, MariaDB and web service states.
- `radius.bat lab-direct --sudo-password`: isolated RADIUS test, valid/invalid password and EAP-TLS if eapol_test installed.
- `radius.bat lab-wired --sudo-password`: isolated wired EAP-TLS test with ICMP gate and EAPOL capture. One client, one-shot data-plane gate only.
- `radius.bat lab-wired-keep --sudo-password`: retain root-only evidence (PCAP and logs); process/network cleanup still runs. NOT interactive retained virtual lab.
- `radius.bat lab-clean --sudo-password --confirm`: remove retained evidence only when no associated namespace is present; orphan namespace requires manual review.
- `radius.bat test --sudo-password`: direct and wired tests and explicit BLOCKED wireless case. A nonzero result is expected until remaining features are implemented.
- `radius.bat rollback --sudo-password --confirm`: previous application release symlink.
- `radius.bat repair --sudo-password --confirm`: syntax checks and service restart.
- `radius.bat uninstall --sudo-password --confirm`: deregister managed units; preserve data and installed packages. Full purge not implemented.
- `radius.bat reset --sudo-password --confirm`: blocked in alpha (no destructive reset by default).

## Safety notes
- Deploy on disposable Ubuntu only. Installer checks version, marker, existing packages and ports on first run. No automatic firewall change. Initial setup temporarily inhibits apt package service autostart using policy-rc.d, then restores the previous absence of the file. Existing policy-rc.d causes refusal.
- Default RADIUS, API and HTTPS listeners are loopback. MariaDB installed, but user/NAS SQL integration is not enabled yet. Physical network configuration is intentionally not automatically activated.
- SSH pin required. Privileged actions fixed commands via sudo; no passwordless unrestricted sudo configuration.
- Lab network namespace uses disposable veths, no host physical NIC or main routing table changes. Private CA and temporary credential files are neither committed nor included in test reports. Debug evidence may contain sensitive material; restrict access, manually remove after investigation. Do not run lab on a production host until integration testing passes.
- Lab process cleanup uses recorded PIDs and namespace names; orphaned namespaces require manual recovery in this alpha.
- WebUI server read-only in alpha; privileged tasks run through Windows SSH. Local users of Ubuntu can reach localhost API, which exposes service/report metadata only; do not place sensitive output there.
- Update rollback covers application release pointer, not apt package versions or schema migrations; not full transactional deployment.

## Verification
Run `python -m unittest discover -s tests -v` (OpenSSL required for real PKI test).
Ubuntu validation must run on both supported versions. Expected reports distinguish PASS, FAIL, BLOCKED and SKIPPED; unexecuted scenarios are not reported as PASS.


## Standalone PKI helper (Ubuntu terminal)
This helper is not linked to the managed RADIUS trust configuration yet. Use a separate workspace, execute one CA operation at a time, and verify CSR identity and DNS authorization manually before signing. External CA chains can be independently verified with the same helper. Use a protected directory, not the project source tree.

    export PYTHONPATH=/opt/radiusserverkit/current/server
    python3 -m rsk_server.pki_tool --root "$HOME/rsk-private-ca" init
    python3 -m rsk_server.pki_tool --root "$HOME/rsk-private-ca" csr camera01 --algorithm ECCP256
    python3 -m rsk_server.pki_tool --root "$HOME/rsk-private-ca" issue camera01 --csr "$HOME/rsk-private-ca/requests/camera01.csr" --role client
    python3 -m rsk_server.pki_tool --root "$HOME/rsk-private-ca" crl
    python3 -m rsk_server.pki_tool --root "$HOME/rsk-private-ca" verify "$HOME/rsk-private-ca/issued/camera01.pem" --crl "$HOME/rsk-private-ca/ca.crl.pem" --purpose sslclient
    python3 -m rsk_server.pki_tool --root "$HOME/rsk-private-ca" revoke camera01

The tool creates unencrypted private keys with restricted permissions for the lab. Production CA must use an approved protected/offline key process. Issuing or revoking a certificate in this standalone workspace does not alter the active FreeRADIUS service.

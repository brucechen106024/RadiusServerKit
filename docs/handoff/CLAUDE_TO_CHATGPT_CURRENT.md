# CLAUDE → CHATGPT: current state

    Project: RadiusServerKit
    Version / branch: 0.2.0-alpha.1 / rust-migration (not pushed, no upstream); alpha.2 not declared
    Code SHA: 9a65a21 (documentation commits follow)
    Installed on lab VM: 0.2.0-alpha.1-20261225131618-18480; previous 0.2.0-alpha.1-20261225130616-10842
    Date / agent: 2026-12-25 / Claude Code

Test evidence and limits are in `docs/VALIDATION.md` (dated sections at the end). This file does not repeat them.
You have not seen this code: ask the owner for a sanitized source archive at this SHA before reviewing it.
Do not apply older archives over the branch.

## Done since the last handoff (`bdecee9`)
- Unified WebUI (owner decision B): one `webui/` for Windows and Ubuntu; Slint and Studio removed.
- Modular code and TDD: crates, WebUI and deployment scripts split into blocks; every block has its own test; one entry point, `node tests/run.js [block]`. How to extend: `docs/EXTENDING.md`.
- One-command install: `provision.bat --confirm` enrolls, deploys and tests, stopping at the first failure.
- Remote commands have deadlines; a crashed local WebUI job ends as failed instead of staying busy.
- An incomplete PKI (certificates without `ca.key`) is refused instead of regenerated.
- `proxy_requests = no`, so FreeRADIUS opens no wildcard UDP socket. It applies when the configuration is created; an existing installation keeps its old configuration.
- `report` now needs sudo. Before, an unprivileged account got an empty result with exit 0.
- New playbook page on connecting to the server: `docs/playbook/05-connect.md`.

## Verified
- Tests: Windows 164 Rust tests; Ubuntu 24.04 VM 162 Rust tests, shell blocks, management dispatch, PKI (at `279ca76`). At `9a65a21`: the 164 Windows tests, shell blocks and management dispatch.
- Lab VM: first install from the initial snapshot; build on a freshly installed system; reboot; direct and wired labs; web login (401 without or with a wrong password, 200 with the initial one).
- Installed `manifest.json`, `rsk-helper` and `rsk-server` match the local build (`8c05a093…`, `04bdb520…`, `c02bdedb…`).

## Not verified
- `provision`: the interactive password prompt, and a run on a really reverted snapshot (the reset was simulated by hand).
- The local WebUI `report` action.
- Second-party review of `066c069`, the proxy change, `provision` and the `report` fix. Earlier changes were reviewed by Codex.

## Open
- A6, lab-only packages: `scripts/lib/packages.sh` still installs hostapd, wpasupplicant, nftables, tcpdump and tshark on every host.
- R5 and later (multi-client, virtual wireless, SQL, Accounting, CoA, VLAN, physical NAS, full PKI, reset/purge): not started.
- Wireless lab and `reset` stay blocked.
- Owner approval is needed for a push, a tag or a release.

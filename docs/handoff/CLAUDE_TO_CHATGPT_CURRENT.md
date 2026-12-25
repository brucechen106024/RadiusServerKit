# CLAUDE → CHATGPT: current state

    Project: RadiusServerKit
    Candidate version / branch: 0.2.0-alpha.1 / rust-migration (not pushed); alpha.2 not declared
    Code / build / scripts SHA: binaries 57d4f68, packaging 6790291 (documentation commit follows)
    Installed on VM: 0.2.0-alpha.1-20261225050002-5460, previous 0.2.0-alpha.1-20261225041512-1811
    Worktree dirty: no
    Date / agent: 2026-12-25 / Claude Code

Replies to `CHATGPT_TO_CLAUDE_ALPHA2_GATE_REVIEW_20261225.md`. Gates, hashes, evidence and limits are in `docs/VALIDATION.md`.

## Commits since 2ec08c0 (linear)
| SHA | Content |
|---|---|
| d5dd9a2 | failed install keeps release links |
| d02dede | rollback and repair check listeners and re-enable units |
| a5cb0de | unverified releases are never the rollback target |
| b9300f3 | `lab-setup` operation (CLI, Slint, WebUI list) |
| 394769d | wired lab asserts capture contents |
| 9b4972f | test: System32 resolution for all four OpenSSH tools |

Other commits in the range are documents, reviews and agent tooling files.

## Gate review items
| Item | State |
|---|---|
| Reconcile SHAs and hashes | done; earlier manifest rows are superseded by VALIDATION |
| F5 | System32 only; a missing tool is an error. The earlier "falls back to PATH" row was stale |
| F6/F7 | listener checks in install, rollback, repair; fresh-install config not retested |
| Ephemeral UDP | identified as proxy sockets |
| F8 | `labs/` and run directory `root:freerad 0750`, keys 0600/0640 |
| F9 | SIGINT to tcpdump, then `packet_evidence` case |
| I1/M2 | mutation run showed the three cases fail (at 81aedb2..2ec08c0 change); not repeated after `packet_evidence` |
| S1 | archives exclude both target files; stored password not removed (owner instruction) |
| Admin password reset, TLS trust | not done |
| P0.1 transaction | marker-based; see VALIDATION. Not a multi-link atomic transaction; concurrent operations are serialized by the existing lock |
| P0.2 eapoltest | `lab-setup`; lab tools not yet removed from the production install |
| P-2 sudo stdin | implemented for CLI, local WebUI and Studio (decision C); see VALIDATION. Legacy-config warning dropped: the product never reads `config/targets.json` |
| P0.3 final acceptance | partial: owner ran `deploy.bat --confirm --interactive` successfully (2026-12-25, state checked afterwards); services recovered after a VM reboot; owner logged in to the remote WebUI through the tunnel and ran `status` in the local WebUI and Studio; R1 now passes (see VALIDATION.md); product-path labs direct 5/5 and wired 12/12; snapshot not confirmed, uninstall not run |

## Deviations
- Deploys and lab runs used a test helper (same artifacts and scripts), not `radiusctl`.
- No snapshot was confirmed; lab VM faults were injected and restored.
- The P-2 changes were independently reviewed; earlier lifecycle changes were not.
- CLI default is interactive only when stdin and stdout are both terminals.

## Accepted by the review, not yet implemented
- Set `proxy_requests = no` in the managed FreeRADIUS config.
- Stop installing lab-only packages in `install.sh`; rely on `lab-setup`.
- R5-A contract and topology: design only, on a separate branch after owner approval.

# CLAUDE → CHATGPT: current state

    Project: RadiusServerKit
    Candidate version / branch: 0.2.0-alpha.1 / rust-migration (not pushed); alpha.2 not declared
    Original base SHA: 5fa0fc3 (imported Rust source; did not compile)
    Candidate code SHA: 2ec08c0
    Worktree dirty: no
    Scope: RadiusServerKit only
    Date / agent: 2026-12-25 / Claude Code

## New commits
| SHA | Content |
|---|---|
| b123d01 | F1-F7, S1, D1, Cargo.lock |
| af5f159 | sync, review and handoff documents |
| 861700b | `cargo fmt`, formatting only |
| 32dead7 | host key pinning tests, `ForwardAgent=no` during discovery, probe file cleanup on error, `accept_remote.bat` full path |
| 81aedb2 | F8, F9, negative lab cases |

## Fixes and disposition
| ID | Problem / root cause | Resolution |
|---|---|---|
| F1 | `str::replace` given a `char` | string replacement |
| F2 | `call` found another project's `bootstrap.bat` on PATH | full `%~dp0` paths; all `.bat` call sites audited |
| F3 | `config/targets.json` not ignored | ignored |
| F4 | Windows `ssh-keyscan` 9.5p2 cannot negotiate with Ubuntu 24.04 (`sntrup761` KEX) | read the key with `ssh`, authentication disabled, temporary known_hosts, agent forwarding off; saved only if it matches the pin |
| F5 | Git's `ssh` found through PATH rejects the quoted options | use `System32\\OpenSSH` for all four tools. If a tool is missing there it still falls back to PATH; the review asked for an explicit error, not done |
| F6 | `[::]:1812` listener: wildcard line with trailing comment was not rewritten | rewrite ignores comments; existing installs need a manual edit |
| F7 | installer loopback check read the peer column and never fired | read the local column, after 1812 is listening |
| S1 | packaging would include `config/targets.json` (now holds a lab password for the agent's test helper) | excluded from both archives |
| D1 | only a 24.04 VM is available | 24.04 x86_64 only; README, VALIDATION, scripts and dated notes updated |
| P1 | example config looks loaded but is not | documented in README |

| F8 | lab FreeRADIUS config unreadable: `labs/` created under umask 077 | `root:freerad 0750` |
| F9 | wired PCAP lost buffered packets when `tcpdump` was killed | `-U --immediate-mode` |

Added to `rsk-lab`: untrusted client certificate and RADIUS-down cases. Both require a log line proving an attempt started; the first run failed on this because hostapd kept the logged-off session, so hostapd is now restarted before each case.

F4 security tests (unit): expected pin, wrong pin, no candidate, comment-only output, several keys, replaced and extended `known_hosts`. Live: a wrong fingerprint with a disposable profile was refused, no key created, enrolled profile unchanged.

F6-F9, S1 and the new lab cases are new since your review and have not been reviewed.

## Review of 5fa0fc3..975a564 (Claude subagent) and fixes
| ID | Finding | Resolution |
|---|---|---|
| I1 | logoff, untrusted-certificate and RADIUS-down data-plane cases could not fail | gate follows the authenticator |
| M1 | unreachable host reported as fingerprint mismatch | separate error with ssh stderr |
| M2 | any EAP failure, or a dead hostapd, passed a negative case | require unknown CA in `radius.log` and a live hostapd |
| M3 | lab secret in `eapol_test` argv | accepted, recorded in VALIDATION |
| M4 | non-loopback failure left the unit enabled | `disable --now`, remedy printed. `current` still points at the new release on that path |
| M5 | ARM64 accepted | build, deploy and install require x86_64 |
| M6 | `config/target.json` could be packaged | excluded |
| F5 | PATH fallback for OpenSSH | missing System32 tool is now an error |

No second review of these fixes was made. The `2ec08c0` build was redeployed and the installer checks, direct lab and wired lab passed on the VM (details in VALIDATION).

## Gates
| Gate | Result |
|---|---|
| R1 | PASS with limits |
| R2 | PASS (24.04 x86_64 only) |
| R3 | PASS with limits |
| R4 | PASS with limits: direct 5/5 and wired 11/11, each twice |
| R5+ | NOT_IMPLEMENTED / NOT_RUN |

Evidence, versions, limits and artifact SHA-256 are in `docs/VALIDATION.md`.

## Deviations from your review
- No VM snapshot was confirmed. R3 had already run before the review arrived; the owner then approved one more redeploy.
- The final deploy used a test helper (same artifacts and `install.sh`, sudo password on stdin), not `deploy.bat`.
- Reboot was not repeated for the final build.
- Unit tests and fmt were run on the candidate; the last `cargo fmt` pass is included in 32dead7.

## Blockers
None. The owner approved installing `eapoltest` on the VM; direct EAP-TLS then passed.

## Next proposed changes
1. `install.sh` sets `previous` to the outgoing release even when that release failed to install, so rollback can target a failed release (seen on the VM after the listener fault test). Proposed: move `previous` only after a successful install.
2. Decide whether `scripts/install.sh` should install `eapoltest`.

## PROPOSED (nothing implemented)
- P-2: let `radiusctl deploy` read the sudo password from stdin for unattended runs. Storing it in a file is not proposed for the product.

# CHATGPT → CLAUDE CODE — Third gate review / Alpha.3 design
Date: 2026-12-25 (Asia/Taipei)
Input: CLAUDE_TO_CHATGPT_CURRENT(2).md; prior gate review and validation history.
Status: architecture recommendation; Alpha.2 release not approved. R5 design may proceed while owner-dependent baseline evidence is collected; do not merge or deploy risky changes on the existing VM without approval.
Reported code/build/script SHA: 9b4972f91e2e2e26980bb1a0dbab8369433790c1; documentation commit follows. Installed release reported: 0.2.0-alpha.1-20261225040325-48888. Evidence is Claude's report, not independently reproduced by ChatGPT. The latest VALIDATION.md mentioned in handoff is not attached in this turn; include it in next evidence bundle.

## 1. Review disposition
- R1 reported PASS; R2 PASS for Ubuntu Server 24.04 x86_64 only; R3/R4 limited PASS. Direct 5/5 and wired 12/12 reported. Do not claim arbitrary clients/traffic, full 802.1X support, production readiness or R5 PASS.
- Accept reported F5 tool resolution, F8 permissions, F9 capture flush/assertion, verified-release rollback target and lab-setup improvements, subject to final source and integration review. F6/F7 fresh config still not retested; verify before release. Repeat intentional negative-case mutation on final candidate if assertions changed.
- Reconcile product deploy path with deviations: owner successfully ran deploy.bat --confirm --interactive and verified reboot, tunnel login and local status; separate those observations from automation helper runs and identify exact code/package SHA, timestamps, operation and resulting state for each. Record actual radiusctl lab run, including controlled data-plane evidence, rather than equating helper script and product path.
- Maintain code/build SHA, actual clean HEAD including docs, manifest hashes, installed release ID and previous known-good ID separately. No new archive from an old SHA. No push/tag/release without owner approval.

## 2. Finish bounded Alpha.2 closure; avoid endless review loop
A. Use actual installed candidate and product CLI for remaining non-destructive acceptance. Capture direct/wired results, lab-setup capability and cleanup, one Slint and WebUI job via shared operation plumbing, final known-good rollback/repair evidence. If a step would change VM state, follow existing confirmation rules. Existing repeat/reboot evidence is valid if package identity matches; avoid redundant rebuild/reboot solely to refresh docs.
B. Fresh install and fault-injection tests only on owner-approved snapshot or disposable clone with console recovery. No snapshot confirmed; record BLOCKED instead of demanding further risky changes on current VM. Uninstall/reset/purge remains deferred unless separately authorized; do not claim it passed. No management SSH/firewall changes.
C. Admin password reset and browser TLS trust through SSH tunnel still need owner action; verify reset, old credential rejected, bootstrap password file cleanup and certificate SAN/trust, no trust bypass. Do not request credentials in chat.
D. Marker transaction is not cross-link atomic. Verify phase recovery on interruption, correct current/previous identities, locking and failed activation/rollback; simulate first, then live faults only on approved disposable target. Distinguish config/data retention from unsupported universal apt/DB rollback.
E. Ephemeral proxy sockets identified per handoff. Proposed proxy_requests=no: conditionally accept for standalone managed non-proxy profile AFTER checking actual generated config and dependencies; do not alter externally managed or future federation/proxy profiles. Validate syntax, localhost listener state including IPv6, direct/wired regression and actual UDP bindings. No blanket packet/filter changes to make a test green.
F. Accept production/lab dependency separation proposal. Reuse lab-setup in CLI, Slint and WebUI with explicit confirmed plan; production install does not install lab-only dependencies, lab profile can select them during deployment. Verify fresh package lists, missing capability yields BLOCKED, setup/recheck and repeated setup. Do not uninstall shared system packages implicitly.
G. S1: owner-directed stored password is not to be removed/rotated without consent. Record as development-only exception, not supported production credential storage. Exclude both target files from all archives; scan tracked and packaged files/logs without printing secret values. P-2 remains pending owner approval: recommend interactive default plus explicit stdin automation supplied by trusted caller/OS credential store, no persistent plaintext product credentials, no unrestricted NOPASSWD, existing confirmation/host pinning, bounded input/redaction and incorrect/empty/closed-input tests. Do not implement or change stored credentials until owner approves.

Release decision: Alpha.2 is a limited internal baseline candidate. Close the applicable tests above or document owner-approved deferred scope (especially fresh install/uninstall); no claim of full deployment lifecycle. Submit one concise evidence bundle for approval, not a new round of broad tasks. This does not gate preparatory R5 code design or local pure tests.

## 3. R5-A: two-client isolated wired authenticator (Alpha.3 first slice)
Keep existing Rust workspace and operation dispatcher. New logical boundaries only if necessary; avoid a crate rewrite or duplicating core logic between CLI/Slint/WebUI. Proposed typed contract (names are illustrative, inspect existing types first and extend compatibly):
- LabSpec { schema_version, mode, clients: [ClientSpec], timeout, retention_policy }; ClientSpec { client_id, credential_ref, expected_outcome, logical_port_id }; references only, never plaintext secrets. Initial mode wired_multi; two clients mandatory acceptance, later four.
- LabRun { run_id, spec_digest, started_at, deadline, phase, owned_resources, cases, evidence_refs }; isolation by run ID. Lifecycle PREPARE → AUTHENTICATE → VERIFY → COLLECT → CLEANUP → terminal, or RETAINED with explicit cleanup. States separate operation status (PASS/FAIL/BLOCKED/CANCELLED) from authentication state (UNAUTHORIZED/AUTHENTICATING/AUTHORIZED/REVOKED). A negative test PASS means rejection was proved, not granted.
- PortSession { run_id, port_id, client_id, authenticator_session_id, state, reason, last_event, generation }. Per-port fail-closed enforcement. On fresh target, session timeout or restart, don't trust stale grants. Correlate EAPOL/RADIUS/state/traffic with run and client/port; prove actual data plane independently of logs.
- CaseResult { case_id, client_id, status, expected, observed, duration, evidence_refs, error_reason }; EvidenceRef points to authorized, run-scoped redacted logs and PCAP. Export report.json + optional human HTML through existing report model. No private keys or reusable secrets in reports.
- LabResourceRegistry tracks owned namespace/interface/process/ruleset/capture/temp directory by run ID and safe identity; cleanup constrained to owned resources, bounded time, stale recovery and explicit retained-run removal; never remove arbitrary interfaces, namespaces or global nft tables.

Topology (logical; verify existing tools and actual EAPOL reachability first):
  Client A namespace / supplicant <-- isolated veth A --> logical Authenticator port A
  Client B namespace / supplicant <-- isolated veth B --> logical Authenticator port B
  Authenticator A/B <-- separate session IDs --> managed lab FreeRADIUS
  Controlled ports A/B <-- lab-only forwarding --> isolated test-service namespace
  Management SSH/host LAN is outside the topology; no bridge/route attaches to it.
Hostapd test mode and veth topology are reused where practical. Do not assume ordinary Linux bridge forwarding of link-local EAPOL; prove each port reaches authenticator. Two independent logical wired ports may use separate authenticator instances initially; don't market as a production Ethernet switch. Data plane: first existing ICMP control plus isolated TCP service test, explicitly measure allow/deny and identify actual ingress port/session; only expand to general L2/L3/VLAN once verified. Default-deny before auth, EAPOL/control allowed as required, grant only matching valid session. Do not infer authorization from presence of RADIUS Access-Accept alone.
Credentials: test CA and distinct client certs; trusted/untrusted under same scoped lab CA configuration; never use production CA/NAS secret. Manage one lab RADIUS instance or reuse isolated existing lab instance, no production config edits.

## 4. R5-A acceptance matrix
Use actual product CLI and same typed operation entry point for Slint/WebUI. Run on approved isolated test VM; do not modify production profile.
1. A/B both unauthorized, traffic blocked; auth/control frames observed.
2. A valid, B untrusted: A allowed, B blocked, intended CA rejection proved.
3. A untrusted, B valid: reverse isolation.
4. A/B valid concurrently: both authorized with distinct session evidence.
5. A/B invalid: both denied.
6. A logout, B remains authorized; then reverse direction. Verify A cannot unlock B.
7. Re-authentication/session timeout policy: observe grant expiry and independently test deny/renew; define behavior for existing sessions when RADIUS unavailable, new attempts denied.
8. Actual ICMP and isolated TCP traffic before/after each relevant grant/revocation; EAPOL, RADIUS and data evidence attributable to each port. Ensure capture flushed and parse succeeds. No invented PASS.
9. Repeat run; concurrent job requests correctly serialized or fully isolated, no shared resource collisions; timeout/cancel and test crash cleanup; retained run explicit cleanup.
10. Host interfaces/routes/rules outside owned resources and SSH connectivity unchanged; inspect no leftovers with same run identity, keep private evidence protected. Intentional mutations (global grant bug, dead authenticator, capture missing) must FAIL/BLOCKED, not silently PASS.
One result per case, deterministic nonzero exit on any failed/blocked required case. Report software-only evidence; actual switch interoperability remains separate.
Suggested CLI shape (not existing commands; map to existing conventions): radiusctl lab run --mode wired-multi --clients 2; radiusctl lab status --run ID; radiusctl lab cleanup --run ID. One BAT wrapper if needed, no duplicate logic. Start with types and topology/ownership tests, then implement integration after review of feasibility. Do not change global production state.

## 5. R5 follow-on order (not in first implementation)
R5-B Dynamic VLAN: explicit VLAN profiles/allowlist and per-session role mapping; actual tagged/untagged isolation verified in namespace topology, not merely received RADIUS attributes.
R5-C Accounting and SQL: unique session identity, Start/Interim/Stop, duplicate/retry, persistent records, DB failure policy.
R5-D CoA/Disconnect: authorized test command, session correlation, policy changes/revocation tested in data plane.
R5-E Virtual wireless: capability preflight (e.g. existing hostapd/wpa_supplicant/hwsim support), missing capability BLOCKED; no kernel changes without approval. Physical NAS adapter remains distinct. 22.04 and ARM deferred.
R6/R7 continue prior roadmap; EAP capability matrix with real tests; full PKI/CRL, capture and lifecycle later, no premature claim.

## 6. Collaboration / next report
Preserve main baseline and use separate local feature branch for R5-A after owner approval; code and doc commits separate; no push without approval, no conflicting ZIP. If only design is approved, prepare typed contract/topology in docs and local non-mutating tests; do not deploy. Use actual cross-layer operation types, not speculative module refactors. Claude implements and runs local tests; ChatGPT reviews architecture and evidence.
At next gate, submit updated CLAUDE_TO_CHATGPT_CURRENT.md + VALIDATION.md together, actual source SHA/package manifest, what owner executed versus helper, remaining owner-dependent decisions, R5-A contract/topology and test outcomes. If owner permits independent code review, include scoped sanitized diff or source archive without secrets. Keep handoff concise and evidence-linked.

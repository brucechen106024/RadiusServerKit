# RadiusServerKit — B：正式統一 WebUI 架構
Date: 2026-12-25 (Asia/Taipei). Status: source candidate only; not an alpha.2 release.

## 技術決策摘要

使用者指出 Windows 的 Slint Studio 和 Local WebUI 重複開發，選擇 B（全面 WebUI）。因此取消 Slint，將 Windows 和 Ubuntu 介面集中至同一份 HTML/CSS/JavaScript，Rust 提供角色及權限契約。不能把「共用 UI」誤認為「開放相同權限」：Windows 的 SSH 管理控制與 Ubuntu 的唯讀管理必須保持隔離。

Base: prior ChatGPT ReviewFix candidate archive SHA256 `79cfafc3048958fa50a81933d213728784f261c2c1bba2d2835414fc860e1a63` (includes lifecycle, target snapshot, manifest fixes). Original owner source SHA256 `88f7831ee6988d09d56e4f2db57bc6e809be7ebe804db6126f70b5bffe13e774`. Do not overwrite divergent Claude Code Git work. VERSION remains 0.2.0-alpha.1; no tag/push/deploy.

## Architecture

```text
    browser (one HTML/CSS/JS codebase, embedded)
            |                          |
    Windows controller mode        Ubuntu server mode
    radiusctl / Axum                Nginx HTTPS -> rsk-server / Axum
    127.0.0.1:ephemeral             127.0.0.1:8000 (read-only)
    GET/POST /api/job               GET /api/status
    token + Host + Origin           GET /api/reports
    target snapshot + consent       GET /api/report/{id}
            |                          |
    rsk-deploy / OS OpenSSH         status + report reading
            |
    verified Ubuntu profile + fixed operation
```

- webui/index.html: common shell with inert role templates; styles.css: shared responsive layout; app.js: role-specific initialization and API adapter.
- crates/rsk-core/src/ui.rs: embeds all three assets at compile time; JSON config is serialized and escapes HTML tag delimiters. Server config contains only mode and version; no controller token, profiles, or operation metadata. No external JS/CSS/CDN, no frontend build step.
- Operation::ALL supplies actions, role, privileged flag and confirmation policy from Rust. The browser does not determine authority. Existing backend still validates action, confirmation, token, origin, host, target snapshot and busy job.
- Windows retains check/status/build-linux/deploy/update/lab-preflight/lab-setup/direct/wired/keep/wireless/test/report/rollback/repair/lab-clean/uninstall/reset via the original run_operation. Wireless/reset remain blocked where the existing implementation says so.
- Controller: profile, fingerprint, explicit authorization where required; password field only for privileged operations, masked, wiped on selection and submission, never persisted by the app. Empty means sudo -n. Loopback HTTP exposes password to local browser extensions/malware; no change to underlying threat model.
- Ubuntu: health, available tools, reports, limitations. No controller buttons mounted in server mode. Remote backend stays read-only; no job POST route, no SSH/sudo credential handling on server.
- Native radiusstudio crate, Slint manifest dependency, old local.html/server.html, separate executable build/package entries removed. open_studio.bat calls open_webui.bat for backward compatibility. Do not launch both wrappers simultaneously (each invocation creates a new controller process; job locking is per process, as before).
- No changes to actual FreeRADIUS, PKI, deployment, sudo policy, VM state, enrollment or authentication protocol.

## Verification (this candidate)

| Gate | Status | Evidence |
|---|---|---|
| JS syntax | PASS | node --check webui/app.js and both UI test scripts |
| Shared UI logic | PASS | node tests/test_local_target.js, mock DOM and HTTP |
| Existing lifecycle baseline | PASS | bash tests/test_manage_baseline.sh (mocked) |
| Patch and source | PASS | git diff --check; patch application/reproduction and ZIP integrity checked at delivery |
| Browser real rendering | BLOCKED | Playwright installed but Chromium executable missing; no screenshot/render validation. Optional tests/test_ui_browser.js provided. |
| Cargo/Windows CMD | BLOCKED | rustc/cargo/rustfmt and Windows not available. Lock pruned from existing graph (600 to 99 resolved package entries, no Slint); this is not Cargo regeneration. Feature-dependent resolution may require correction. |
| VM/SSH/Nginx/FreeRADIUS | NOT_RUN | no live commands or deployment executed; historical results not reused as current evidence. |

## Claude Code / Codex handoff

1. Work from clean local Git branch. Compare against both uploaded base and previous ReviewFix. Apply UI-only patch only to ReviewFix source; if divergent, integrate scoped changes rather than forcing the patch. Preserve existing fixes.
2. Check `cargo metadata --locked --format-version 1`. If Cargo explicitly reports a lock update required, run `cargo check --workspace` once to regenerate minimally from existing pins, inspect diff (no unrelated upgrades), and retain the resulting Cargo.lock. Then run `cargo fmt --all`, `cargo fmt --all -- --check`, `verify.bat`. Do not bypass --locked for release builds.
3. Run node tests/test_local_target.js and optional real browser test (install dev-only Playwright and its Chromium outside product runtime; optionally set CHROMIUM to system browser path). Confirm desktop/mobile layout, refresh, target change, consent, password and errors. Confirm no local credential storage, invalid token/host/origin rejected, stale target rejected before SSH, duplicate job blocked within process.
4. build_release.bat; open_webui.bat. Stop controller and verify open_studio.bat opens the same interface. Check actual operation against authorized disposable target, not production. Do not execute old radiusstudio.exe; rebuilt product no longer contains it.
5. build_release.bat --all (only with confirmed build host), radius.bat verify-release, package_source.bat and package_product.bat. Manifest must bind new assets and lockfile; do not reuse old Linux release. With separate authorization install/update VM and verify authenticated HTTPS tunnel, service health, report details and GET-only mode (no privileged operation endpoint).
6. Record actual commit, manifests, binary hashes, Windows and Ubuntu checks in docs/VALIDATION.md before declaring release. No version bump until previous acceptance gates plus UI acceptance pass.

## Local integration (Windows, 2026-12-25)

Merged three-way (base: the ReviewFix archive above) into branch `rust-migration` on top of `24b63f1`. This section supersedes the BLOCKED rows for Cargo and browser rendering.

- Changes on top of the candidate: restored the Copy output button (added after the base); the "Job status unavailable" notice now clears once polling recovers; `Cargo.lock` regenerated by Cargo from the previous pins (no version changes); `cargo fmt`.
- PASS: `cargo test --locked --workspace`, release build of `radiusctl`, `cargo fmt --check`, `node tests/test_local_target.js`, `node tests/test_ui_browser.js` (Edge), server-mode page from `rsk-server` loaded in Edge.
- NOT_RUN: `tests/test_manage_baseline.sh` (no `flock` on this Windows host, same before the merge), Linux build, deployment, SSH, VM.

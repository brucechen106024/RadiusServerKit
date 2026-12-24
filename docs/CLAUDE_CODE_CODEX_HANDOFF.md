# Local engineering handoff — RadiusServerKit Rust alpha.1
Read README.md and VALIDATION.md. This artifact was prepared without Rust or Cargo, so first run verify.bat and fix actual compiler errors rather than assume compile success. Do not silently rewrite decisions or disable security.

1. Install stable Rust/MSVC on Windows, resolve and lock dependencies, run cargo test and cargo check -p radiusstudio, build native exe. Make a screenshot/GUI interaction check.
2. Enroll separate Ubuntu 22.04 build host using out-of-band known host fingerprint. Compile x64 rsk-server/rsk-helper over SSH with Cargo.lock. Compare artifact SHA256. Run helper PKI test script.
3. Use disposable Ubuntu 22.04 and 24.04 deployment targets, never a production host initially. Verify install logs, RADIUS config, service reboot, local HTTPS and real direct/wired runner. Preserve SSH connectivity and lab/production isolation.
4. Implement missing advanced functions in VALIDATION.md before claiming full feature set. Keep reports truthful: PASS, FAIL, BLOCKED, SKIPPED.
5. Do not copy Python runtime back into Rust distribution. Keep mature native tools and narrow privilege boundaries.

# Day 14 Remaining Release Blockers

**Date:** 2026-12-19  
**Current Classification:** **`READY FOR LOCAL TESTING ONLY`**  
*(A green GitHub Actions workflow does NOT establish production readiness.)*

---

## Confirmed Facts, Remaining Blockers & Environment Limitations

| Blocker | Current State | Scope / Action Needed |
|---|---|---|
| **1. Post-Fix CI Rerun Pending** | **NOT RUN** (waiting on user push of remediation commit) | Push updated `main`, confirm `175/175` Rust tests pass on `windows-2022`, verify `cargo-audit` reports `0` advisories on `zip 9.10.0` + `quick-xml 0.42.0`, verify Node 24 & Cache v2 warning resolution |
| **2. Authenticode Code Signing** | **BLOCKED (`NotSigned`)** | `signtool.exe` and code-signing certificate (`EKU 1.3.6.1.5.5.7.3.3`) + RFC-3161 TSA unavailable on host and CI |
| **3. Windows VM E2E (`VM-E2E-01`..`13`)** | **NOT RUN** (`DISPOSABLE VM UNAVAILABLE`) | Run all 13 interactive desktop/registry/UAC/Dialog/Explorer tests in disposable Windows 10/11 x64 VM |
| **4. Installer Runtime (`INS-01`..`08`)** | **NOT RUN** | CI generated `.msi` (`5,996,544` B) & `-setup.exe` (`4,370,959` B) on run `50461062538`, but live install/upgrade/uninstall/rollback inside a disposable VM remains unexecuted |
| **5. Pre-Existing Rust Legacy Formatting (`22` files)** | **PRESENT (`cargo fmt --check` exits `1`)** | Preserved untouched legacy modules intentionally; CI `continue-on-error: true` records debt without masking diff output |
| **6. External Production Contracts** | **BLOCKED / FAIL-CLOSED** | Trusted production P-256 keys, approved HTTPS release hosts, signed `FPM-MANIFEST-V1` manifests, verified Python pins (`package_mappings_verified: false`), `Hima-ASR-ONNX` legal clearance, and proprietary `3.0.4` specs unavailable |
| **7. Local Host Non-Admin Sandbox** | **ENVIRONMENT LIMITATION** | `12` Rust tests (`11` `mklink /J` + `1` `%LOCALAPPDATA%`) cannot execute on local non-admin sandbox; all `12` passed on GitHub-hosted `windows-2022` |

# Day 12 — Final Release Blockers Register

- **Scope:** Authoritative Day 12 register of all genuine unresolved blockers precluding Controlled Beta or Production Release.
- **Environment & Commands Executed:** Host probes across virtualization (`vmms`, `VBoxSDS`, `WindowsSandbox.exe`), bundlers (`candle.exe`, `light.exe`, `wix.exe`, `makensis.exe`), certificates (`Cert:\*\My`), network audits (`npm audit --json`, `cargo-audit`), CI (`.git`, `.github`), and Rust `cargo test`.
- **Results & Evidence Paths:** `DAY_12_WINDOWS_VM_E2E_REPORT.md`, `DAY_12_INSTALLER_VALIDATION_REPORT.md`, `DAY_12_AUTHENTICODE_SIGNING_REPORT.md`, `DAY_12_DEPENDENCY_SECURITY_REPORT.md`, `DAY_12_EXTERNAL_CONTRACT_HANDOFF.md`.

| # | Blocker | Severity | Status Today | Exact Remediation Needed | Remaining Risk |
|---:|---|---|---|---|---|
| 1 | No disposable Windows 10/11 VM or approved CI runner | **Blocker** | **`VM-E2E-01`..`13` NOT RUN** | Provision Win10/11 x64 VM per `WINDOWS_VM_SETUP_GUIDE.md` (`4 vCPU`, `8 GB`, `64 GB`, clean snapshot) or authorize Windows CI runner | Registry HKCU, UAC `icacls`, Shared CEP, WebView2 & Explorer paths unverified live. |
| 2 | WiX Toolset `3.14` unavailable offline | **Blocker** | **MSI NOT GENERATED** | Install approved WiX `3.14` binaries cleanly | No `.msi` package built or tested. |
| 3 | NSIS `3.13` unavailable offline | **Blocker** | **NSIS NOT GENERATED** | Install approved NSIS `3.13` binaries cleanly; run `npx.cmd tauri build` & `INS-01`..`08` | No NSIS `-setup.exe` built or tested. |
| 4 | No Code Signing cert (EKU `1.3.6.1.5.5.7.3.3`) | **Blocker** | **`AUTHENTICODE BLOCKED`** | Install authorized OV/EV cert & sign via `scripts/sign-release.ps1` | Binary triggers SmartScreen (`NotSigned`). |
| 5 | No online RFC-3161 TSA access | **Blocker** | Offline blocked | Approve HTTPS TSA endpoint (`https://timestamp.digicert.com` or org TSA) in online CI | Signed binaries lack trusted timestamps without TSA. |
| 6 | Live `npm audit` & `cargo-audit` unavailable offline | **High** | Not executed offline | Run live `npm audit` + `cargo audit` with synced advisory DBs on approved host | Undetected newly disclosed CVEs possible. |
| 7 | External P-256 keys, HTTPS hosts, `FPM-MANIFEST-V1` manifests absent | **Prod Blocker** | Fail-closed (`DownloadUnavailable`) | Supply trusted SPKI P-256 keys, CDN domain list, signed manifests for 12+12+3+16 items | Remote catalog, licensing, and add-on downloads stay disabled. |
| 8 | Python `package_mappings_verified: false` | **Prod Blocker** | `MappingUnverified` | Verify & pin exact versions + `--require-hashes` across 4 feature groups | Fix/Python module installs warn unverified mappings. |
| 9 | `Hima-ASR-ONNX` legal clearance pending | **Prod Blocker** | `Pending clarification` | Written Gemma ToU legal clearance & Step 4D.6 Q1–Q6 policy decision | STT engines/models remain fail-closed. |
| 10 | Proprietary specs missing (`.flexbundle`, `NMX-`, `flex.log`, `secure_core.bin`, relay, updater) | **Scope / Prod** | Blocked / Excluded | Provide official clean-room specs & authorization if desired | Proprietary 3.0.4 formats remain unsupported cleanly. |
| 11 | `12` Rust tests require non-sandboxed junction / writable `%LOCALAPPDATA%` | **Env Limit** | `163/175` in host sandbox | Run `cargo test -- --test-threads=1` in isolated privileged VM / dev drive | Junction-creation tests untested on this sandboxed host. |
| 12 | `cargo fmt --check` formatting debt in untouched legacy Rust files | **Low / Debt** | Exit `1` | Dedicated legacy `cargo fmt` PR when scheduled | Cosmetic CI fmt noise only. |

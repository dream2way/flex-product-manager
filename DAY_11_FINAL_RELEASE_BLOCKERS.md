# Day 11 — Final Release Blockers Register

**Project:** `C:\Users\Admin\Downloads\flex-product-manager` (`v0.1.0`)  
**Audit Date:** 2026-12-19

---

## Remaining Unresolved Release Blockers

| Priority | Category | Exact Blocker Status | Affected Scenarios / Artifacts | Resolution Path Required |
|---|---|---|---|---|
| **P0** | Disposable Windows VM Infrastructure | **`WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE`** (Hyper-V, VirtualBox, VMware, QEMU, Windows Sandbox absent on host) | `VM-E2E-01` .. `VM-E2E-13` (`NOT RUN`) | Provision disposable Win10/11 x64 VM per `WINDOWS_VM_SETUP_GUIDE.md`, take clean snapshot, run `WINDOWS_VM_E2E_CHECKLIST.md`. |
| **P0** | Windows Installer Toolchain | WiX Toolset `3.14` (`candle.exe`/`light.exe`) & NSIS `3.13` (`makensis.exe`) absent offline | **MSI: NOT GENERATED**, **NSIS: NOT GENERATED**; `INS-01`..`08` (`NOT RUN`) | Install approved WiX `3.14` + NSIS `3.13`, run `npx.cmd tauri build`, verify installers in VM (`INS-01`..`08`). |
| **P0** | Authenticode Signing | **`AUTHENTICODE SIGNING BLOCKED — VALID CODE-SIGNING CERTIFICATE UNAVAILABLE`** (`0` certs w/ EKU `1.3.6.1.5.5.7.3.3`) | `flex-product-manager.exe` (`NotSigned`), future `.msi` / `-setup.exe` | Provision valid Code Signing cert + HTTPS RFC-3161 TSA and sign via `scripts/sign-release.ps1`. |
| **P1** | Dependency Vulnerability Advisory Sync | Offline sandbox blocks `npm audit` (`ENOTFOUND registry.npmjs.org`) & `cargo-audit` | Live NPM & RustSec CVE verification | Run online `npm audit --json` + `cargo audit` on an approved build runner. |
| **P1** | External Production Contracts | Missing P-256 prod keys, HTTPS release hosts, signed `FPM-MANIFEST-V1` manifests, Python `package_mappings_verified` pins | Remote catalog/licensing, 16 models, 3 helpers, 12 plugins, 12 apps, 4 Python groups | Provision verified signed contracts & pins. |
| **P1** | Legal & Spec Approvals | `Hima-ASR-ONNX` legal ToU `Pending clarification`; `.flexbundle`, `NMX-`, `flex.log`, `secure_core.bin`, updater feed, CEP relay specs unavailable | STT activation & unsupported 3.0.4 proprietary integrations | Obtain written legal clearance / authoritative specs (keep fail-closed otherwise). |
| **P2** | Host Sandbox Test Limitations | Standard non-admin sandbox blocks `mklink /J` (`11` tests) & `%LOCALAPPDATA%` writes (`1` test); untouched legacy files have `cargo fmt --check` diffs | `12` of `175` Rust unit tests in sandbox only | Run full Rust suite in elevated/privileged isolated Windows CI VM to confirm `175/175`. |

# Day 10 — Final Release Blockers Register

**Project:** `C:\Users\Admin\Downloads\flex-product-manager` (`v0.1.0`)  
**Audit Date:** 2026-12-19

---

## 1. Windows VM Infrastructure (`WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE`)

- **Blocker:** No Hyper-V (`vmms`), Oracle VirtualBox (`VBoxManage.exe`), VMware (`vmrun.exe`), QEMU (`qemu-system-x86_64.exe`), or Windows Sandbox (`WindowsSandbox.exe`) exists on the development host.
- **Impact:** All `13` live Windows scenarios (`VM-E2E-01`..`VM-E2E-13`: HKCU `CSXS.9–14`, UAC `icacls`, Shared `Program Files` CEP deploy/rollback, WebView2 resizing, native `OpenFileDialog`, Explorer launches, restart persistence, LogDrawer live clipboard) remain **`NOT RUN`**.

---

## 2. Installer Toolchain (`INSTALLER VALIDATION BLOCKED` · MSI/NSIS Not Generated)

- **Blocker:** Neither `makensis.exe` (`NSIS 3.13`) nor `candle.exe` / `light.exe` (`WiX Toolset v3.14`) is installed on the host, and the offline sandbox prevents automatic bundler downloads (`os error 11001`).
- **Impact:** Both `MSI` and `NSIS` installer artifacts are **`NOT GENERATED`**, leaving all `8` installer scenarios (`INS-01`..`INS-08`) **`NOT RUN`**.

---

## 3. Code Signing (`AUTHENTICODE SIGNING BLOCKED — VALID CODE-SIGNING CERTIFICATE UNAVAILABLE`)

- **Blocker:** `signtool.exe` (`10.0.26100.0 x64`) and `scripts/sign-release.ps1` are ready, but `Cert:\CurrentUser\My` and `Cert:\LocalMachine\My` contain **`0` valid Code Signing certificates (`1.3.6.1.5.5.7.3.3`)**, and the offline host cannot reach external RFC-3161 timestamp servers.
- **Impact:** `flex-product-manager.exe` remains **`NotSigned`**.

---

## 4. External Production Contracts (Implemented Clean-Room Engines Awaiting Configuration)

| External Contract | Current Status | Missing External Input | Security Impact if Unprovisioned | Implementation Permitted Now? |
|---|---|---|---|---|
| **Trusted Production P-256 Public Keys** (Catalog & Licensing) | Placeholder fallback only | Production SPKI P-256 public key(s) | Cannot verify remote catalogs or leases; fails closed. | Keep fail-closed (`No` hardcoded prod private keys). |
| **Approved HTTPS Release Hosts** | `DownloadUnavailable` | Exact production CDN domain allowlist (`PRODUCTION_APPROVED_RELEASE_HOSTS`) | Rejects all remote downloads cleanly. | Keep fail-closed. |
| **Signed `FPM-MANIFEST-V1` Manifests** (12 Plugins, 12 Apps, 3 Helpers, 16 Models) | Staging engines ready; manifests missing | Signed manifest JSONs, versioned URLs, SHA-256s, Authenticode policy | Zero unsigned remote downloads permitted. | Keep fail-closed. |
| **Python Feature-Group Package Pins & `package_mappings_verified`** | `package_mappings_verified: false` | Exact verified `pip` pins + `--require-hashes` per group | Fix/Python UI explicitly flags `MappingUnverified`. | Wait for verified pin table. |
| **Self-Updater Feed Contract** | Not implemented (`settings` badge `0`) | Release feed URL, JSON schema, P-256 signature verification contract | No automatic update feed exists. | Out of scope until contract supplied. |

---

## 5. Legal Clearance

- **`Hima-ASR-ONNX` (Gemma Terms of Use / Dual-Script STT):** Classification remains **`Pending clarification`** (`MILESTONE_6_STEP_4D_5` & `4D_6`). No implementation or weight distribution is permitted without legal clearance and Step 4D.6 Q1–Q6 policy approval.

---

## 6. Undocumented Proprietary Specifications (`OUT OF SCOPE` / Fail-Closed)

| Proprietary Area | Status | Evidence / Missing Input | Security Implications | Permitted? |
|---|---|---|---|---|
| **`.flexbundle` (FXB2) Format** | Rejected explicitly (`OUT OF SCOPE`) | Binary format & signing keys proprietary to Reference 3.0.4 | Never attempt unverified FXB2 extraction. | No. |
| **Nemitrix `NMX-` Protocol** | `requires_license_key: true` surfaced (`BLOCKED`) | `FlexNemitrixLicense.exe` / server activation spec missing | Cannot activate Nemitrix keys without verified contract. | Wait for spec. |
| **`flex.log` Crash Signatures & `secure_core.bin`** | Bounded standard CEP log tailing only (`OUT OF SCOPE`) | Reference signature database / binary spec missing | No fabricated log diagnoses or core verification. | No. |
| **Local CEP Relay (`relay/alive.json`, `relay/res_req_*`)** | Not implemented (`NOT IMPLEMENTED`) | Internal relay protocol schema missing | Would create unauthenticated local IPC attack surface if guessed. | Wait for clean-room spec if ever in scope. |

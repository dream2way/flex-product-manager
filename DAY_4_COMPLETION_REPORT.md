# Day 4 — Companion Flex Apps Provisioning & Feature Parity Completion Report

**Date:** 2026-12-18  
**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Reference Target:** `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe`  
**Primary Gap Baseline:** [`DAY_4_COMPANION_APPS_GAP_REPORT.md`](DAY_4_COMPANION_APPS_GAP_REPORT.md)

---

## Updated Parity Status Summary

| Feature | Before Day 4 | After Day 4 | Evidence |
|---|---|---|---|
| **Companion Apps Catalog (12 entries + `flex-dial` OS lock)** | COMPLETE *(Catalog)* / BLOCKED *(Prod metadata)* | COMPLETE *(Catalog)* / BLOCKED *(Prod metadata)* | `COMPANION_APP_CATALOG` validated with 11 Windows `.exe` entries + macOS-only `flex-dial`. |
| **Read-Only + Managed Discovery** | PARTIAL | COMPLETE | `scan_companion_apps_in_all_roots` scans Windows base roots + managed `companion_apps`, checks PE & SHA-256 against external receipts (`InstalledVerified`, `InstalledUnverified`, `InstalledInvalidBinary`, `UnsupportedPlatform`, `NotInstalled`), preserving user-installed `%ProgramFiles%` apps (`remove_allowed: false`, `launch_allowed: false`). |
| **Install & Update Lifecycle** | MISSING / BLOCKED | BLOCKED *(Production feeds)* / COMPLETE *(Clean-room architecture & loopback verified)* | `install_companion_app_in_roots` / `install_or_update_companion_app` fail closed (`download_unavailable`) when `PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64 = None` & `PRODUCTION_APPROVED_RELEASE_HOSTS = &[]`; `flex-dial` returns `unsupported_platform`. Full signed `ZipArchive`/`DirectBinary` promotion verified via `install_companion_app_with_transport_in_roots`. |
| **Safe Launch (`app_open`)** | MISSING | COMPLETE *(For receipt-verified managed apps)* / NOT IMPLEMENTED *(Unverified external apps)* | `launch_companion_app_in_roots` + `launch_companion_app_command` verify containment, non-reparse, PE validity, and SHA-256 against `CompanionAppReceipt`, spawning `Command::new(&canon_exe)` directly (no shell, no arbitrary args) and refusing missing, tampered, `flex-dial`, and unreceipted binaries. |
| **Ownership Receipts & Rollback** | MISSING | COMPLETE | Receipts (`fpm-companion-app-receipt-v1`) and prior snapshots live strictly in `companion_apps_state\{receipts,rollback}` (zero receipt pollution in app dirs); automatic restore on failed swap + confirmed rollback verified in `day4_install_*`. |
| **Confirmed Ownership Removal & Staging Cleanup** | MISSING | COMPLETE | `remove_companion_app_in_roots` enforces `confirmed: true`, ownership receipt, path containment, and reparse rejection (refusing unreceipted user installs); `cleanup_abandoned_companion_app_staging_in_roots` cleans stale staging dirs/temps safely. |
| **Third-Party Setup Installers (NSIS/Inno/MSI)** | BLOCKED / UNVERIFIED | NOT IMPLEMENTED *(Unverified contract)* | Quiet/attended installer CLI flags, arbitrary Program Files install dirs, and ARP Uninstall registry integration remain unverified/unimplemented per strict non-invention rules. |
| **UI, IPC, Progress & Cancellation** | PARTIAL | COMPLETE | Typed IPC wrappers, `CompanionAppsSection` lifecycle controls (`Launch`, `Install`, `Update`, `Rollback`, `Remove`, `Cancel`, `Clean Staging`), confirmation modals, `ProgressBar`, and `inFlightAppOpsRef` duplicate-click protection (`tests/companionAppsUi.test.mjs`). |

> **Clean-Room vs Production Readiness Distinction:** The clean-room Companion Flex Apps acquisition, atomic promotion, rollback, ownership removal, and direct launch engine are **COMPLETE** and verified via isolated loopback HTTP transports and compiled PE fixtures. **Production Deployment Readiness remains BLOCKED** because production signing public keys, approved HTTPS release hosts, signed `FPM-MANIFEST-V1` app manifests, Authenticode policy, and external GUI setup installer contracts are unavailable.

---

## 1. Scope Completed

- Completed Day 4 audit in [`DAY_4_COMPANION_APPS_GAP_REPORT.md`](DAY_4_COMPANION_APPS_GAP_REPORT.md).
- Implemented Companion Flex Apps managed installation, update, atomic promotion, rollback preservation/restoration, external ownership receipts, safe direct launch, confirmed removal, and staging cleanup in `src-tauri/src/companion_apps.rs`.
- Wired 6 new Tauri IPC commands and updated `scan_companion_apps_core(None)` in `src-tauri/src/commands.rs` and `src-tauri/src/lib.rs`.
- Upgraded `CompanionAppsSection`, `AddonsScreen`, `App.tsx`, `ipc.ts`, `types/app.ts`, and `milestone6Ui.ts` (preserving Step 2 read-only mode when management callbacks are omitted).
- Added comprehensive Rust unit tests (`day4_*`) and 3 Node UI/IPC unit tests (`tests/companionAppsUi.test.mjs`).

---

## 2. Exact Reference Behavior Confirmed

- Confirmed from static inspection evidence (`MILESTONE_6_ADDONS_EXPANSION_PLAN.md` §B, §3.2; `FINAL_PARITY_MASTER_MATRIX.md` §91):
  - Exact 12-app catalog (`11` Windows `.exe` filenames + macOS-only `flex-dial`).
  - Read-only discovery across Windows base paths + clean-room managed directory (`PE` + `VS_FIXEDFILEINFO`).
  - Direct clean launching of installed companion `.exe` executables (`app_open` parity, no shell, macOS-only `flex-dial` forbidden on Windows).
  - Unverified/blocked contracts: authoritative download URLs, hashes, sizes, signed manifests, silent installer switches (`Flex Downloader`, `Flex Disk Analyzer` setup `.exe`), and `WinVerifyTrust` policy.

---

## 3. Files Created and Modified

### Created Files
- `DAY_4_COMPANION_APPS_GAP_REPORT.md`
- `tests/companionAppsUi.test.mjs`
- `DAY_4_COMPLETION_REPORT.md`

### Modified Files
- `src-tauri/src/companion_apps.rs`
- `src-tauri/src/commands.rs`
- `src-tauri/src/lib.rs`
- `src/types/app.ts`
- `src/utils/milestone6Ui.ts`
- `src/services/ipc.ts`
- `src/components/Milestone6DiscoverySections.tsx`
- `src/screens/AddonsScreen.tsx`
- `src/App.tsx`

---

## 4. Rust Modules and IPC Commands Added or Changed

- **`src-tauri/src/companion_apps.rs`:**
  - Extended `CompanionAppInstallState` with `InstalledVerified`; added `CompanionAppReceipt` (`fpm-companion-app-receipt-v1`), `CompanionAppRollbackMeta`, `CompanionAppOperationError`, `CompanionAppProvisionResult`, `CompanionAppLaunchResult`, `CompanionAppRemoveResult`, `CompanionAppRollbackResult`, `CompanionAppStagingCleanupResult`.
  - Extended `CompanionAppDiscoveryStatus` & `CompanionAppsScanReport` with version/rollback/blocked/permission/receipt/policy fields.
  - Added `default_managed_companion_apps_root()`, `default_managed_companion_apps_state_root()`, `scan_companion_apps_in_all_roots()`, `install_companion_app_with_options_in_roots()`, `install_companion_app_with_transport_in_roots()`, fail-closed `install_companion_app_in_roots()`, `launch_companion_app_in_roots()`, `rollback_companion_app_in_roots()`, `remove_companion_app_in_roots()`, and `cleanup_abandoned_companion_app_staging_in_roots()`.
- **`src-tauri/src/commands.rs` & `src-tauri/src/lib.rs`:**
  - Updated `scan_companion_apps_core(None)` to scan default Windows roots + managed app storage + managed receipt state.
  - Registered `install_or_update_companion_app`, `launch_companion_app_command`, `remove_companion_app_command`, `rollback_companion_app_command`, `cleanup_companion_app_staging_command`, and `cancel_companion_app_operation` (routing `"companion_app_operation"` in `PythonOperationRegistry::cancel_operation_for_kind`).

---

## 5. Frontend Components and Screens Changed

- **`src/utils/milestone6Ui.ts` & `src/types/app.ts`:** Mapped `"installed_verified"` to `"Installed – Verified"` (`"ok"`), added Day 4 receipt/lifecycle/outcome interfaces.
- **`src/services/ipc.ts`:** Extended `buildBrowserPreviewCompanionAppsReport()` and added `installOrUpdateCompanionApp`, `launchCompanionApp`, `removeCompanionApp`, `rollbackCompanionApp`, `cleanupCompanionAppStaging`, and `cancelCompanionAppOperation` with allowlist, `flex-dial` guard, `confirmed` check, and op-ID checks.
- **`src/components/Milestone6DiscoverySections.tsx`, `src/screens/AddonsScreen.tsx`, `src/App.tsx`:** Upgraded `CompanionAppsSection` with `Downloads Blocked` callout, Clean Staging button, installed/latest version display, `Launch`, `Install`, `Update`, `Rollback`, `Remove`, `Cancel` buttons, `ProgressBar`, last operation outcomes, confirmation modals for `Remove` and `Rollback`, `inFlightAppOpsRef` duplicate-click guard, and post-action `refreshCompanionApps()`. Shared sidebar, status bar, log drawer, Day 1–3 workflows, and Step 2 read-only compatibility remained untouched.

---

## 6. Discovery and Lifecycle Behavior Implemented

- Discovery examines `%ProgramFiles%`, `%ProgramFiles(x86)%`, `%LOCALAPPDATA%\Programs`, and managed `companion_apps` (`<= 2` depth, `<= 1024` entries, reparse points skipped).
- Receipt-backed Flex PM installations under `companion_apps\<id>\` verify schema, `FPM-MANIFEST-V1` signature flag, target path equality, PE headers, and SHA-256 -> `InstalledVerified` (`launch_allowed: true`, `remove_allowed: true`).
- Unreceipted executables in Windows base folders are marked `InstalledUnverified` (`launch_allowed: false`, `remove_allowed: false`), preserving user installations untouched.
- Receipt/binary mismatches or corrupt PE files mark `InstalledInvalidBinary` fail-closed without silently repairing receipts.

---

## 7. Security Controls Implemented

- **Fail-Closed Production Downloads:** `install_companion_app_in_roots` rejects unconfigured production keys/hosts (`download_unavailable`) before creating directories or initiating network requests.
- **macOS-Only Lock:** `flex-dial` refuses both installation and launch on Windows (`unsupported_platform`) in frontend IPC and Rust backend.
- **External State Separation:** All receipts, rollback snapshots, and staging data live in `companion_apps_state\` rather than app installation folders.
- **Direct No-Shell Launch:** `launch_companion_app_in_roots` spawns `Command::new(&canon_exe)` directly with empty arg slice (`[]`), canonical `current_dir`, stdio nulled, only after ownership receipt + SHA-256 + PE + non-reparse verification passes inside managed root.
- **Host Isolation Verified:** Live `%LOCALAPPDATA%\com.independent.flexproductmanager\companion_apps` (`LOCAL_APPS=False`) and `companion_apps_state` (`LOCAL_APPS_STATE=False`) remained completely untouched.

---

## 8. Tests Added and Exact Results

- **New Rust Tests (`src-tauri/src/companion_apps.rs`):**
  1. `day4_production_install_fails_closed_and_flex_dial_blocked` — **ok**
  2. `day4_security_rejects_bad_sig_host_hash_archive_zip_slip_cancel_lock_and_malformed_receipt` — **ok**
  3. `day4_install_update_failed_swap_rollback_removal_cleanup_and_safe_launch` (compiling and launching minimal native Windows PE `.exe` binaries) — **ok**
- **New Frontend Tests (`tests/companionAppsUi.test.mjs`):**
  1. `companionAppStateBadge maps installed_verified and CompanionAppsSection enforces ownership/OS/policy gates` — **ok**
  2. `CompanionAppsSection renders ProgressBar, Cancel, button disabling, loading, and scan error retry` — **ok**
  3. `Companion App IPC wrappers enforce allowlist, flex-dial block, confirmations, op-ID checks, and App.tsx wiring` — **ok**

---

## 9. Full Validation Command Results

1. **`npx.cmd tsc --noEmit`:** Exit `0`.
2. **`npm.cmd run build` (`tsc && vite build`):** Exit `0` (`vite v8.4.4`, `50` modules transformed, built in `337ms` / `310ms`).
3. **`node --test .\tests\*.test.mjs`:** Exit `0` — **39 passed, 0 failed, 0 skipped** (including `3` Day 4 tests in `tests/companionAppsUi.test.mjs`, `13` tests in `tests/milestone6Ui.test.mjs`, `3` in `tests/helperBinariesUi.test.mjs`, `3` in `tests/nativePluginsUi.test.mjs`, `5` in `tests/mediaSubtitleUi.test.mjs`, and `12` Python/screen/package tests).
4. **`cargo check --manifest-path .\src-tauri\Cargo.toml`:** Exit `0`.
5. **`cargo clippy --manifest-path .\src-tauri\Cargo.toml --all-targets`:** Exit `0` (**17** lib / **21** lib-test warnings — all pre-existing in untouched modules; **0 warnings** in `companion_apps.rs`, `commands.rs`, `lib.rs`).
6. **`cargo fmt --manifest-path .\src-tauri\Cargo.toml -- --check`:** Exit `1` (pre-existing multi-line diffs across existing files such as `stt_provisioning.rs`; not auto-reformatted globally).
7. **`cargo test --manifest-path .\src-tauri\Cargo.toml -- --test-threads=1`:** Exit `101` — **160 passed, 12 failed, 0 ignored**:
   - **Companion Apps (`9` total):** **8 passed** (including all `3` Day 4 suites), **1 failed** (`rejects_reparse_search_root_and_skips_reparse_subdir` — pre-existing sandbox `mklink /J` `Access is denied`).
   - **Full Crate Failures (`12` total, 0 new Day 4 failures):** Strictly `11` pre-existing sandbox `mklink /J` junction tests (`Access is denied`) + `1` pre-existing `%LOCALAPPDATA%` read-only sandbox test (`commands::tests::step4_4_and_5_interpreter_selection_clearing_and_settings_backward_compat`).
8. **`npx.cmd tauri build --no-bundle` (with MSVC `vcvars64.bat`):** Exit `0` (`Built application at: src-tauri\target\release\flex-product-manager.exe`).

---

## 10. Production Blockers

1. **Unconfigured Production Signing Key, Release Hosts, and Manifests:** `PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64 = None`, `PRODUCTION_APPROVED_RELEASE_HOSTS = &[]`, and unresolved companion app hashes/URLs keep live downloads disabled (`download_unavailable`).
2. **Third-Party Setup Installers vs Portable Archives:** Setup `.exe` installer silent flags, custom install roots, and Windows ARP Uninstall entries remain unverified/unimplemented.
3. **PE Authenticode Policy:** Whether `WinVerifyTrust` is mandatory alongside `FPM-MANIFEST-V1` P-256 signatures remains an unresolved product policy question.

---

## 11. VM-Only Tests Still Pending

- Disposable Windows VM end-to-end validation for live signed companion app downloads, real `%ProgramFiles%` / shared ACL permissions, real installer `.exe` setup workflows (if later authorized), and multi-app process launch UX under standard/elevated accounts.

---

## 12. Remaining Feature Gaps

- External Companion App installers / ARP uninstall integration remain `NOT IMPLEMENTED` until vendor installer contracts exist.
- Production P0 core screens (`Home`, `Panels`, `Fix`), `Settings`/`Help` edge parity items, and authorized dual-script STT runtime validation remain per `FINAL_PARITY_MASTER_MATRIX.md`.

---

## 13. Recommended Day 5 Priority

- **P0 Core Parity Sequence (`Home` / `Panels` / `Fix`) or `Settings` & `Help` Parity:** Per Stage 2 of `FINAL_PARITY_MASTER_MATRIX.md`, pivot from blocked external CDN feeds (`Add-ons` Day 2–4 lifecycles now cleanly implemented & gated) to verifying and completing remaining offline/clean-room P0 functionality across **Home** (product/license lifecycle), **Panels** (complete CEP panel management parity), and **Fix** (diagnostics/remediation parity).

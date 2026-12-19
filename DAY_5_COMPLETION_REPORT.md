# Day 5 — P0 Core Screens Feature Parity Completion Report (Home, Panels & Fix)

**Date:** 2026-12-19  
**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Reference Target:** `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe`  
**Primary Gap Baseline:** [`DAY_5_CORE_SCREENS_GAP_REPORT.md`](DAY_5_CORE_SCREENS_GAP_REPORT.md)

---

## 1. Summary

Day 5 addressed the actionable P0 feature-parity gaps across the three core screens (**Home**, **Panels**, and **Fix**) while preserving the existing 7-screen shell, Day 1–4 implementations, and all Phase 3B/4A security invariants:

- **Home:** Exposed `"Deploy from local .zip..."` with native file picker, `.zip`-only / size / `manifest.json` (`kind: "cep-panel"`) validation, `.flexbundle` rejection, destructive-replacement confirmation, progress display, duplicate-submission prevention, and post-deploy refresh reusing `cep_deploy.rs`. Realigned the three `"This computer"` summary tiles to **Python Runtime** (`-> Fix`), **Permissions** (`-> Permissions`), and **Local AI Models** (`-> Add-ons > Local Models`) driven by live backend state.
- **Panels:** Added **CEP Debug Mode** `Enabled / Disabled / Unknown` state display + confirmation-gated quick toggle (`apply_csxs_debug_registry`), exposed inline **Rollback…** strictly for eligible receipt-verified managed panels with progress (`cep-rollback`) and error display, and classified per-panel enable/disable semantics as `UNVERIFIED` / `BLOCKED` without inventing `.disabled` folder renaming.
- **Fix:** Integrated isolated managed Python feature-module readiness (`11` modules, `4` feature groups, explicit `package_mappings_verified: false` / `MappingUnverified` honesty) into `diagnostics.rs` and `FixScreen.tsx`, exposed confirmation-gated `"Open Python Download"` (`https://www.python.org/downloads/windows/`) exclusively when Python 3 is missing, and enhanced diagnostic rows with explicit severity, fixability, blocked reasons, action buttons, and post-remediation verification summaries.
- **Tests:** Added `13` new frontend tests across `tests/homeUi.test.mjs` (`5`), `tests/panelsUi.test.mjs` (`4`), and `tests/fixUi.test.mjs` (`4`), plus `2` new Rust unit tests (`cep_deploy::tests::rejects_unsupported_extension_flexbundle_and_empty_zip_on_deploy` and `diagnostics::tests::python_feature_readiness_classifies_all_states_and_never_trusts_unverified_mappings`).

> **Clean-Room vs Production Readiness Distinction:** Clean-room Home, Panels, and Fix UI/IPC/backend implementations are complete and tested; **production readiness remains `BLOCKED` / `UNVERIFIED`** where external server contracts, P-256 signing keys, proprietary `.flexbundle` / `flex.log` / `secure_core.bin` specs, or disposable Windows VM UAC/HKCU validation are required.

---

## 2. Home Changes

- **Local CEP `.zip` Deployment UI (`src/screens/HomeScreen.tsx`, `src/App.tsx`, `src-tauri/src/cep_deploy.rs`):**
  - Added `"Deploy from local .zip..."` button and scope selector (`User CEP` / `Shared CEP`) in the Home `Product Catalog & Activation` header.
  - Enforced `.zip` extension check (explicitly rejecting `.flexbundle` FXB2 and non-`.zip` files) and non-zero/bounded file-size check (`1..=256 MB`) in `cep_deploy::validate_cep_zip_archive_path_and_size` inside `deploy_cep_package_to_root`.
  - Wired `handleDeployFromLocalZip` in `App.tsx` using `pickZipFile()` + `validatePackageZip()` + `cep-panel` kind check + existing-panel collision detection (destructive-replacement warning in confirmation modal) + `deployCepProduct({ localZipPath, ... })` + `deployingLocalZipRef` duplicate-submission guard + `cep-deploy` `ProgressBar` + post-deploy `refreshHomeAndPanels()` and `runSystemDiagnostics()`.
- **Three Computer Summary Tiles (`src/screens/HomeScreen.tsx`, `src/App.tsx`):**
  - **Python Runtime:** Displays live `pythonDiscovery` interpreter count/version/architecture and `pythonEnvironments` healthy venv counts (or honest unavailable/invalid states), navigating to `"fix"`.
  - **Permissions:** Displays live `permissionsSnapshot` shared-folder UAC elevation count, `CSXS Debug` status, and confirmed tool-guide count, navigating to `"permissions"`.
  - **Local AI Models:** Displays live `modelScanReport` / `modelCatalog` installed/verified/corrupt counts and honest `"Remote downloads blocked (signed manifests pending)"` state, navigating to `"addons"` with filter `"models"`.
- **`compare_catalog_versions` Review:** Confirmed `catalog.rs::compare_installed_with_server` (`/v1/catalog/compare`) and `is_version_newer` already drive `CatalogSnapshot.products[].update_available`; no unnecessary duplicate IPC command was added.

---

## 3. Panels Changes

- **Inline Rollback (`src/screens/PanelsScreen.tsx`, `src/App.tsx`, `src-tauri/src/commands.rs`):**
  - Exposed `Rollback…` button strictly for eligible managed panels (`!is_backup && !is_reparse_point && rollback_available && receipt_product_id && (receipt_status === "verified" || receipt_status === "local_integrity_ok")`), refusing unmanaged, tampered, wrong-device, backup, and reparse-point folders.
  - Confirmation modal displays panel name, `productId`, `bundleId`, current version, folder name, and scope; `commands.rs::rollback_cep_product` now emits `"cep-rollback"` `pm-progress` events, `PanelsScreen` renders inline `ProgressBar` and `panelsError` banner, and post-rollback refreshes `refreshHomeAndPanels()` + `runSystemDiagnostics()`.
- **CEP Debug Quick Control (`src/screens/PanelsScreen.tsx`, `src/App.tsx`):**
  - Updated status badge to distinguish **Enabled**, **Disabled**, and **Unknown** (`!scanResult || cep_debug_keys.length === 0`).
  - Added `Enable Debug Mode…` / `Disable Debug Mode…` quick button (disabled when `Unknown` or busy) wired to confirmation-gated `handleRequestToggleCsxsRegistry` -> `applyCsxsDebugRegistry(enable, true)`, refreshing `permissionsSnapshot`, `settings`, `panelsScan`, and `diagnosticsSnapshot`.
- **Per-Panel Enable/Disable Semantics (`UNVERIFIED` / `BLOCKED`):**
  - Inspected `PHASE_4B_FEATURE_PARITY_ROADMAP.md` and `FINAL_PARITY_MASTER_MATRIX.md`: reference `3.0.4` exposes `panels_scan` and `panel_uninstall` only; no `.disabled` rename or per-panel disable semantics exist in reference evidence. Left unimplemented and classified `UNVERIFIED` / `BLOCKED` rather than inventing speculative `.disabled` folder renames or silent quarantine.

---

## 4. Fix Changes

- **Managed Python Feature-Module Readiness (`src-tauri/src/diagnostics.rs`, `src/screens/FixScreen.tsx`, `src/App.tsx`):**
  - Added `PythonFeatureReadinessState` (`Ready`, `Missing`, `VersionMismatch`, `EnvironmentUnavailable`, `MappingUnverified`, `InspectionFailed`), `PythonFeatureModuleReadiness`, `PythonFeatureGroupReadiness`, and `PythonFeatureReadinessReport` to `DiagnosticsSnapshot`.
  - Integrated `analyze_python_feature_readiness_in_root` using `python_environment::list_environments_in_root` and bounded `-I` isolated `python_packages::list_environment_packages_in_root` without auto-installing packages or treating unverified mappings (`package_mappings_verified: false`) as authoritative.
  - Added `"Python Feature-Module Readiness"` section in `FixScreen.tsx` rendering all `4` feature groups (`Captions`, `Background Removal`, `Image Generation`, `Colour`) with `Mappings Unverified` / `MappingUnverified` badges and all `11` modules (`whisper`, `torch`, `moviepy`, `rembg`, `PIL`, `onnxruntime`, `diffusers`, `transformers`, `accelerate`, `numpy`, `cv2`) with exact readiness pills.
  - Updated `App.tsx::refreshDiagnostics` and `handleVerifyPythonPackages` to keep `pythonPackagesOverview` and `diagnosticsSnapshot` synchronized.
- **Open Python Download (`src-tauri/src/permissions.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `src/services/ipc.ts`, `src/screens/FixScreen.tsx`, `src/App.tsx`):**
  - Added `permissions::open_official_python_download(confirmed)` + `open_python_download` IPC command opening only the compile-time allowlisted constant `https://www.python.org/downloads/windows/` (zero frontend URL parameters accepted).
  - Exposed `"Open Python Download"` in `FixScreen.tsx` **only** when Python 3 is missing (`interpreters.length === 0`), behind an explicit confirmation modal.
- **Actionable Diagnostics & Post-Remediation Verification (`src/screens/FixScreen.tsx`, `src/App.tsx`):**
  - Added explicit severity (`Severity: High` / `Severity: Advisory`), fixability (`Fixable` / `Manual / Blocked`), blocked-reason explanations for non-auto-fixable items, and direct action buttons (`Review in Permissions` on `cep_roots` issues, `Clear selection` on invalid Python path, `Select Copy Below` on duplicates, `Open Python Download` when missing, `Manage Runtimes →` on `python_feature_modules`).
  - Added `lastVerificationNotice` for single-action Fix operations (verified strictly against post-action re-scans) and updated `batchResult` UI to display `Unverified / Remaining Issues` and `succeeded (unverified after re-scan)` whenever `verified_resolved` is `false`.

---

## 5. Rust Files Changed

- `src-tauri/src/cep_deploy.rs` — Added `validate_cep_zip_archive_path_and_size` (`.zip` allowlist, `.flexbundle` rejection, non-zero & `<= 256 MB` size checks) + unit test.
- `src-tauri/src/permissions.rs` — Added `OFFICIAL_PYTHON_DOWNLOAD_URL` and confirmation-gated `open_official_python_download` + unit test.
- `src-tauri/src/diagnostics.rs` — Added `PythonFeatureReadinessState` and `PythonFeatureReadinessReport` integration into `DiagnosticsSnapshot`, `python_feature_modules` check, `build_diagnostic_report_text` output, and unit tests.
- `src-tauri/src/commands.rs` — Added `open_python_download` command and `"cep-rollback"` `pm-progress` emissions in `rollback_cep_product`.
- `src-tauri/src/lib.rs` — Registered `commands::open_python_download`.

---

## 6. Frontend Files Changed

- `src/types/app.ts` — Added `PythonFeatureReadinessState`, `PythonFeatureModuleReadiness`, `PythonFeatureGroupReadiness`, `PythonFeatureReadinessReport`, `FixVerificationNotice`, and `DiagnosticsSnapshot.python_feature_readiness`.
- `src/services/ipc.ts` — Added `openPythonDownload(confirmed)` and `python_feature_readiness` browser-preview fallback on `runSystemDiagnostics()`.
- `src/screens/HomeScreen.tsx` — Added `"Deploy from local .zip..."` + scope selector + `cep-deploy` progress bar + realigned 3 `"This computer"` tiles (`Python Runtime`, `Permissions`, `Local AI Models`).
- `src/screens/PanelsScreen.tsx` — Added `Enabled / Disabled / Unknown` CEP Debug control, inline receipt-gated `Rollback…`, inline rollback `ProgressBar`, and `panelsError` banner.
- `src/screens/FixScreen.tsx` — Added `Python Feature-Module Readiness` section (11 modules + 4 groups), `"Open Python Download"` when Python 3 is missing, severity/fixability/blocked-reason presentation, `diagnosticsError`, and `lastVerificationNotice`.
- `src/App.tsx` — Wired `handleDeployFromLocalZip`, `handleRequestOpenPythonDownload`, `panelsError`, `panelsDebugBusy`, `diagnosticsError`, `lastFixVerificationNotice`, post-remediation verification updates, and Home/Panels/Fix props.

---

## 7. IPC Changes

- **Added:** `open_python_download(confirmed: bool) -> Result<String, String>` (hardcoded allowlisted `https://www.python.org/downloads/windows/`, zero URL arguments).
- **Updated:**
  - `run_system_diagnostics` (`DiagnosticsSnapshot` now includes `python_feature_readiness`).
  - `rollback_cep_product` (emits `"cep-rollback"` `pm-progress` events).
- **Reused Unchanged:** `pick_zip_file`, `validate_package_zip`, `deploy_cep_product` (`local_zip_path`), `uninstall_cep_panel`, `scan_panels`, `apply_csxs_debug_registry`, `enable_csxs_debug_from_fix`, `quarantine_duplicate_cep`, `restore_quarantined_cep`, `apply_cep_remediation_plan`, `export_report_to_desktop`, `get_python_packages_status`, `verify_python_environment_packages`.

---

## 8. Tests Added and Results

- **Rust Unit Tests Added (`2`):**
  1. `cep_deploy::tests::rejects_unsupported_extension_flexbundle_and_empty_zip_on_deploy` — **PASSED**
  2. `diagnostics::tests::python_feature_readiness_classifies_all_states_and_never_trusts_unverified_mappings` — **PASSED**
  *(Plus `open_official_python_download(false)` fail-closed and URL allowlist assertions added inside `permissions::tests::fails_closed_when_not_explicitly_confirmed` — **PASSED**.)*
- **Frontend Unit/Integration Tests Added (`13` across `3` new suites):**
  - `tests/homeUi.test.mjs` (`5` tests, all **PASSED**): loading/empty/version badges/`Deploy from local .zip...`, aligned 3 summary tiles & unavailable states, duplicate-deploy guard + progress bar, local catalog CRUD & fail-closed remote sync & `localZipPath` IPC, `App.tsx` wiring.
  - `tests/panelsUi.test.mjs` (`4` tests, all **PASSED**): Flex/Other makers counts + Enabled/Disabled/Unknown debug states, inline Rollback/Uninstall eligibility gating, rollback progress/error UI, IPC confirmation & no `.disabled` speculative renames.
  - `tests/fixUi.test.mjs` (`4` tests, all **PASSED**): `Open Python Download` visibility only when Python missing, all 6 Python module readiness states + `MappingUnverified` + `EnvironmentUnavailable` + error/loading states, severity/fixability/blocked-reason/post-remediation verification honesty, confirmation-gated IPC & post-remediation refresh wiring.

---

## 9. Full Validation Results

All checks executed after the final code edit:

1. **`npx.cmd tsc --noEmit`:** Exit `0` (`TSC_EXIT=0`).
2. **`npm.cmd run build` (`tsc && vite build`):** Exit `0` (`BUILD_EXIT=0`, `vite v8.4.4`, `50` modules transformed in `434ms` / `287ms`).
3. **`node --test .\tests\*.test.mjs`:** Exit `0` (`NODE_TEST_EXIT=0`) — **52 passed, 0 failed, 0 skipped** (`39` existing + `13` new Day 5 tests).
4. **`cargo fmt --manifest-path .\src-tauri\Cargo.toml -- --check`:** Exit `1` (`CARGO_FMT_EXIT=1`) — pre-existing multi-line formatting diffs across older crate files (such as `addons.rs`, `stt_provisioning.rs`); not globally reformatted.
5. **`cargo check --manifest-path .\src-tauri\Cargo.toml`:** Exit `0` (`CHECK_EXIT=0`).
6. **`cargo clippy --manifest-path .\src-tauri\Cargo.toml --all-targets`:** Exit `0` (`CLIPPY_EXIT=0`) — `17` lib / `21` lib-test pre-existing warnings in untouched modules; **0 warnings** in `diagnostics.rs`, `permissions.rs`, `commands.rs`, and `lib.rs`.
7. **`cargo test --manifest-path .\src-tauri\Cargo.toml -- --test-threads=1`:** Exit `1` — **161 passed, 13 failed, 0 ignored** (`174` total):
   - **Pre-existing sandbox failures (`12`):** `11` `mklink /J` junction tests failing with `Access is denied` inside standard sandbox + `1` `%LOCALAPPDATA%` read-only sandbox check (`commands::tests::step4_4_and_5_interpreter_selection_clearing_and_settings_backward_compat`).
   - **Transient Day 4 test failure during full sequential run (`1`):** `companion_apps::tests::day4_install_update_failed_swap_rollback_removal_cleanup_and_safe_launch` hit transient Windows `Access is denied. (os error 5)` at `src\companion_apps.rs:2992` (untouched in Day 5). Re-running `cargo test --manifest-path .\src-tauri\Cargo.toml companion_apps::tests::day4_install_update_failed_swap_rollback_removal_cleanup_and_safe_launch -- --nocapture` immediately after passed (**1 passed, 0 failed**, Exit `0`).
   - **Day 5 New Tests:** `diagnostics::tests::python_feature_readiness_classifies_all_states_and_never_trusts_unverified_mappings`, `cep_deploy::tests::rejects_unsupported_extension_flexbundle_and_empty_zip_on_deploy`, and `permissions::tests` all **passed** (`0` new regressions).
8. **`npx.cmd tauri build --no-bundle` (with MSVC `vcvars64.bat`):** Exit `0` — built `C:\Users\Admin\Downloads\flex-product-manager\src-tauri\target\release\flex-product-manager.exe`.

---

## 10. Security Verification

- **No `.flexbundle` / FXB2 Claims:** `cep_deploy::validate_cep_zip_archive_path_and_size` and `handleDeployFromLocalZip` explicitly reject `.flexbundle` and any non-`.zip` files, accepting only bounded clean-room `.zip` / `.fpmpkg.zip` packages validated with single-handle anti-TOCTOU SHA-256 + `CSXS/manifest.xml` checks.
- **No Arbitrary URL Opening:** `open_python_download` accepts zero URL parameters from React and opens only `https://www.python.org/downloads/windows/` after explicit confirmation.
- **No Direct Registry Writes or Unmanaged Panel Edits:** Panels Debug control uses confirmation-gated `apply_csxs_debug_registry`; inline rollback & uninstall require verified `.fpm_receipt.json`, canonical CEP root containment, and non-reparse checks.
- **No Speculative Disable Convention:** Per-panel enable/disable was not invented (`UNVERIFIED` / `BLOCKED`).
- **No Auto-Install or Arbitrary Python Execution:** Fix Python feature-module readiness uses isolated `-I` bounded inspection (`list_environment_packages_in_root`), marks unverified mappings `MappingUnverified`, and never runs `pip install` during diagnostics.

---

## 11. Remaining Production Blockers

1. **Production Catalog, License & Signing Keys:** `PINNED_FALLBACK_PUBLIC_KEY_B64` placeholder, unconfigured production server URLs, and missing production signed manifests keep remote catalog/license and Add-ons M5/M6 downloads fail-closed.
2. **Proprietary Formats & Signatures:** `.flexbundle` (`FXB2`), `.flex_pm_receipt.json`, `secure_core.bin`, and `flex.log` crash signatures remain blocked/unverified without authoritative specifications.
3. **Python Feature-Group PyPI Pins:** `FEATURE_GROUPS` (`captions`, `bgremove`, `imagen`, `colour`) still have `package_mappings_verified: false` until verified version pins and CUDA rules are approved.
4. **Per-Panel Enable/Disable Semantics:** Blocked/unverified pending authoritative reference evidence or maintainer product specification.
5. **External Auth, Nemitrix (`NMX-`), Self-Update Feed, Hima-ASR Legal Decision, & CEP Relay Protocol:** Remain out of scope / blocked.

---

## 12. VM-Only Validation Still Pending

No live disposable Windows VM validation was executed in Day 5. The following remain pending in a disposable Windows VM:
- Live `HKCU\Software\Adobe\CSXS.9..14` `PlayerDebugMode` toggle/verification from Panels and Fix.
- Live Shared CEP (`Program Files (x86)\Common Files\Adobe\CEP\extensions`) UAC `icacls` grant, deployment, rollback, and uninstall.
- Live interactive WebView2 UI click-through of `HomeScreen`, `PanelsScreen`, `FixScreen`, native `OpenFileDialog`, and external `python.org` browser launch.

---

## 13. Updated Parity Matrix (Day 5 Scope)

| Feature Area | Before Day 5 | After Day 5 | Notes |
|---|---|---|---|
| **Home — Local CEP `.zip` Deploy UI** | `PARTIAL` | `COMPLETE` *(Clean-room)* / `BLOCKED` *(`.flexbundle`)* / `UNVERIFIED` *(VM Shared)* | `"Deploy from local .zip..."` wired to `pickZipFile` -> `validatePackageZip` -> confirmation -> `cep_deploy.rs` + `.zip`/size checks. |
| **Home — 3 Summary Tiles** | `PARTIAL` | `COMPLETE` | Aligned to **Python Runtime** (`-> Fix`), **Permissions** (`-> Permissions`), **Local AI Models** (`-> Add-ons > Models`) using live backend state. |
| **Home — Remote Catalog Sync & Compare** | `PARTIAL / BLOCKED` | `PARTIAL / BLOCKED` *(Prod Server)* | Clean-room `compare_installed_with_server` & `is_version_newer` verified; live prod server blocked. |
| **Home — Frontend Tests (`tests/homeUi.test.mjs`)** | `NOT IMPLEMENTED` | `COMPLETE` | `5` tests covering catalog CRUD, empty/loading, SemVer badges, local `.zip` deploy, and 3 summary tiles. |
| **Panels — Inline Rollback** | `PARTIAL` | `COMPLETE` *(Clean-room)* / `UNVERIFIED` *(VM Shared)* | Receipt-verified managed panels expose `Rollback…` with confirmation, `"cep-rollback"` progress, error banner, and refresh. |
| **Panels — CEP Debug Quick Control** | `PARTIAL` | `COMPLETE` *(Code)* / `UNVERIFIED` *(VM Registry)* | Displays `Enabled / Disabled / Unknown` and confirmation-gated `apply_csxs_debug_registry` toggle. |
| **Panels — Per-Panel Enable/Disable** | `PARTIAL` | `UNVERIFIED` / `BLOCKED` | No authoritative reference semantics; `.disabled` renaming intentionally not invented. |
| **Panels — Frontend Tests (`tests/panelsUi.test.mjs`)** | `NOT IMPLEMENTED` | `COMPLETE` | `4` tests covering tabs, debug states, inline rollback eligibility, unmanaged restrictions, and confirmation. |
| **Fix — Managed Python Feature-Module Readiness** | `PARTIAL` | `COMPLETE` *(Clean-room)* / `PARTIAL` *(Pins Unverified)* | `11` modules & `4` groups integrated into `DiagnosticsSnapshot` & `FixScreen`; `package_mappings_verified: false` surfaced honestly as `MappingUnverified`. |
| **Fix — `Open Python Download`** | `NOT IMPLEMENTED` | `COMPLETE` | Exposed only when Python 3 is missing; confirmation-gated `open_python_download` opens allowlisted `https://www.python.org/downloads/windows/`. |
| **Fix — Actionable Diagnostics & Post-Scan Verification** | `PARTIAL` | `COMPLETE` *(Code)* / `UNVERIFIED` *(VM)* | Severity, fixability, blocked reasons, action buttons, and post-remediation re-scan verification displayed honestly. |
| **Fix — Proprietary `flex.log` / `secure_core.bin`** | `BLOCKED / UNVERIFIED` | `UNVERIFIED` / `BLOCKED` | Bounded read-only CEP log inspection preserved; proprietary crash signatures & `secure_core.bin` not fabricated. |
| **Fix — Frontend Tests (`tests/fixUi.test.mjs`)** | `NOT IMPLEMENTED` | `COMPLETE` | `4` tests covering missing Python action, all 6 module readiness states, `MappingUnverified`, blocked reasons, verification & export. |

---

## 14. Remaining P0/P1 Priorities

1. **Permissions, Settings, Help & Shell Tests:** Add dedicated frontend test suites for `PermissionsScreen`, `SettingsScreen`, `HelpScreen`, `Sidebar`, `StatusBar`, and `LogDrawer`, and reconcile `addons`/`settings` sidebar badges where clean-room state applies.
2. **Pre-existing Rust Lint & Formatting Debt:** Clean up pre-existing `17` Clippy warnings in untouched M1–M5 files if `-D warnings` CI gating is desired.
3. **Disposable Windows VM Validation:** Execute deferred VM tests for UAC `icacls`, HKCU `CSXS.9..14`, Shared CEP deploy/rollback/uninstall, and live WebView2 E2E.

---

## 15. Recommended Day 6 Scope

- **Screens 5–7 & Shell Parity + Verification:**
  - Verify and complete remaining clean-room P1 items across **Permissions**, **Settings** (including quick cache `Open` shortcuts if desired and `addons` sidebar badge derivation), **Help**, and global shell (`Sidebar`, `StatusBar`, `LogDrawer`).
  - Add `tests/permissionsUi.test.mjs`, `tests/settingsUi.test.mjs`, `tests/helpUi.test.mjs`, and `tests/shellUi.test.mjs` so all 7 screens and global shell components have dedicated automated frontend coverage.
  - Prepare the disposable Windows VM E2E checklist for live UAC/registry/shared-CEP verification.

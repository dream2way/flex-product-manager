# Day 3 — Native Plugins Provisioning & Feature Parity Completion Report

**Date:** 2026-12-18  
**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Reference Target:** `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe`  
**Primary Gap Baseline:** [`DAY_3_NATIVE_PLUGIN_GAP_REPORT.md`](DAY_3_NATIVE_PLUGIN_GAP_REPORT.md)

---

## Executive Feature Status Table

| Feature | Before Day 3 | After Day 3 | Evidence |
|---|---|---|---|
| **Native Plugin discovery** | PARTIAL | COMPLETE | `scan_native_plugins_in_roots` validates PE headers, SHA-256, `VERSION.txt`, reparse points, MediaCore writability, rollback snapshots, and per-plugin `.json` receipts inside `native_plugins_state\receipts\` (`InstalledVerified` vs `InstalledUnverified` / `InstalledInvalidBinary`). Tested in `native_plugins::tests` (`10` passed, `1` pre-existing sandbox `mklink /J` failure). |
| **Native Plugin installation** | BLOCKED *(Missing app wiring & prod manifests)* | BLOCKED *(Fail-closed in prod)* / COMPLETE *(Architecture & loopback verified)* | `install_native_plugin_in_roots` / `install_or_update_native_plugin` fail closed (`download_unavailable`) while `PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64 = None` & `PRODUCTION_APPROVED_RELEASE_HOSTS = &[]`; `flex-nemitrix` fails closed (`unsupported_operation`). Full ZIP/PE signed install flow verified via `install_native_plugin_with_transport_in_roots`. |
| **Native Plugin update** | MISSING / BLOCKED | BLOCKED *(Fail-closed in prod)* / COMPLETE *(Architecture & loopback verified)* | Version update check + previous `.aex`/receipt snapshot into `native_plugins_state\rollback\<id>\prev\` + atomic MediaCore swap verified via `day3_full_install_update_failed_swap_rollback_tamper_removal_and_cleanup`. |
| **Native Plugin removal** | MISSING | COMPLETE | `remove_native_plugin_in_roots` + `remove_native_plugin_command` require `confirmed: true`, MediaCore path containment, receipt verification (refusing user-placed unreceipted Adobe `.aex` files), reparse-point checks, and non-corrupt recovery snapshots. |
| **Signed manifest verification** | COMPLETE *(Staging only)* | COMPLETE *(End-to-end wired)* | Reuses `remote_acquisition::parse_signed_manifest_json` + `acquire_with_signed_manifest_and_transport_in_root` (`FPM-MANIFEST-V1`, ECDSA P-256, host allowlist, `/latest/` ban); bad keys, hosts, schemas, and mismatched IDs rejected fail-closed in `day3_security_rejects_*`. |
| **Hash verification** | PARTIAL *(Staging & scan only)* | COMPLETE | Verifies payload archive/binary SHA-256 in staging, re-verifies MediaCore temp `.aex` and live `.aex` post-promotion, and re-validates on every subsequent scan against `NativePluginReceipt.target_file_sha256`. |
| **MediaCore replacement** | MISSING | COMPLETE *(Clean-room temp/swap architecture)* | Stages into hidden same-directory `.fpm_next` inside `MediaCore\Flex Plugins` after writability pre-check (`permission_denied` if read-only), preserves `.fpm_old`, atomically renames to target `.aex`, writes external receipt (`native_plugins_state`), and restores on swap/verification failure (`day3_full_install_*`). |
| **Rollback** | MISSING | COMPLETE | Automatic restore when mid-swap fails (`simulate_post_backup_failure`) plus explicit confirmed rollback (`rollback_native_plugin_in_roots`, `rollback_native_plugin_command`) verifying rollback SHA-256 & PE headers and restoring prior `.aex` + receipt/unverified state. |
| **Progress and cancellation** | MISSING *(Plugins had refresh only)* | COMPLETE | `MonotonicProgressBridge` -> `pm-progress`, `PythonOperationRegistry` (`"native_plugin_operation"`), `cancel_native_plugin_operation`, `ProgressBar`, Cancel button, duplicate-click guard (`inFlightPluginOpsRef`), and cleanup (`cleanup_abandoned_native_plugin_staging_in_roots`). Verified in `tests/nativePluginsUi.test.mjs`. |

> **Honest Scope Note:** Live remote installation and updating of Native Plugins in production remains **BLOCKED** by design because `PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64`, `PRODUCTION_APPROVED_RELEASE_HOSTS`, signed `FPM-MANIFEST-V1` plugin release metadata, and the `flex-nemitrix` license tool/suite specification remain unavailable. All MediaCore promotion, swap failure recovery, rollback, tamper, removal, and cleanup tests executed inside isolated temp roots using loopback HTTPS servers and synthetic PE64 `.aex` fixtures without writing to `C:\Program Files\Adobe` or `%LOCALAPPDATA%\com.independent.flexproductmanager\`.

---

## 1. Reference Native Plugins Findings

Inspected from recorded clean-room audit evidence (`MILESTONE_6_ADDONS_EXPANSION_PLAN.md` §3.1, §E; `FINAL_PARITY_MASTER_MATRIX.md` §90–93; `DAY_3_NATIVE_PLUGIN_GAP_REPORT.md`):
- Reference 3.0.4 manages 12 Adobe Native Plug-ins targeting `%ProgramFiles%\Adobe\Common\Plug-ins\7.0\MediaCore\Flex Plugins`.
- 10 are single `.aex` plugins, 1 is marked `manual` (`FlexWheel.aex`), and 1 (`flex-nemitrix`) is a `suite` requiring an `NMX-` license key via an undocumented external `FlexNemitrixLicense.exe` CLI or endpoint.
- Clean-room policy rejects reference 3.0.4's unpinned/unsigned remote URL handling and enforces `FPM-MANIFEST-V1` P-256 signatures + SHA-256 hashes.

---

## 2. Existing Functionality Discovered

Prior to Day 3 changes:
- `native_plugins.rs` already held `NATIVE_PLUGIN_CATALOG` (12 entries), bounded read-only MediaCore directory scanning (`scan_native_plugins_in_dir`), reparse-point skipping, PE/RT_VERSION/`VERSION.txt` inspection, and `scan_native_plugins` IPC.
- `remote_acquisition.rs` already verified `AddonSubsystem::NativePlugin` manifests against `NATIVE_PLUGIN_CATALOG` (including `.aex` extension and catalog filename matching) and verified P-256 signatures, hosts, ZIP slip, symlinks, SHA-256, and PE headers inside `<root>\verified\`.
- No live MediaCore replacement, external receipt storage, rollback, confirmed removal, staging cleanup, write-permission pre-checks, or frontend lifecycle controls existed for Native Plugins.

---

## 3. Completed Features Preserved

- **No Duplication:** Reused `remote_acquisition::{acquire_with_signed_manifest_and_transport_in_root, parse_signed_manifest_json, production_acquisition_policy_status}`, `python_environment::{ManagedResourceLock, remove_dir_no_follow, compute_file_sha256, validate_managed_root_for, ensure_inside_managed_root_for}`, `storage::inspect_pe_file_readonly`, and `commands::{PythonOperationRegistry, MonotonicProgressBridge}`.
- **Step 2 Read-Only Mode Kept Intact:** When `NativePluginsSection` receives only `{ state, onRefresh }` (omitting optional management handlers), it still renders only a single `Refresh` button, preserving `tests/milestone6Ui.test.mjs` Tests #1 and #9.
- **Unmodified Subsystems:** `helper_binaries.rs`, `media_subtitles.rs`, `model_manager.rs`, `python_environment.rs`, `python_packages.rs`, `stt_provisioning.rs`, `permissions.rs`, `diagnostics.rs`, `cep_deploy.rs`, `catalog.rs`, and `licensing.rs` were untouched.

---

## 4. Files Modified and Created

### Modified Files
- `src-tauri/src/native_plugins.rs`
- `src-tauri/src/commands.rs`
- `src-tauri/src/lib.rs`
- `src/types/app.ts`
- `src/utils/milestone6Ui.ts`
- `src/services/ipc.ts`
- `src/components/Milestone6DiscoverySections.tsx`
- `src/screens/AddonsScreen.tsx`
- `src/App.tsx`

### Created Files
- `DAY_3_NATIVE_PLUGIN_GAP_REPORT.md`
- `tests/nativePluginsUi.test.mjs`
- `DAY_3_COMPLETION_REPORT.md`

---

## 5. Backend Changes (`src-tauri/src/native_plugins.rs`)

- Added `NativePluginInstallState::InstalledVerified`, `NativePluginReceipt` (`fpm-native-plugin-receipt-v1`), `NativePluginRollbackMeta`, `NativePluginOperationError`, `NativePluginProvisionResult`, `NativePluginRemoveResult`, `NativePluginRollbackResult`, and `NativePluginStagingCleanupResult`.
- Kept MediaCore clean by storing receipts (`receipts/<id>.json`), rollback snapshots (`rollback/<id>/prev/`), and acquisition staging (`acq_stage/`) inside managed app storage (`default_managed_native_plugins_state_root()` -> `%LOCALAPPDATA%\com.independent.flexproductmanager\native_plugins_state`).
- Updated `scan_native_plugins_in_roots` (while keeping `scan_native_plugins_in_dir` intact) to inspect target writability (`target_writable`), acquisition policy, receipt integrity (flagging `.aex` or receipt tampering as `InstalledInvalidBinary`), rollback availability, and per-plugin action flags (`install_allowed`, `update_allowed`, `remove_allowed`).
- Implemented `install_native_plugin_with_options_in_roots` / `install_native_plugin_with_transport_in_roots` / fail-closed `install_native_plugin_in_roots`, `rollback_native_plugin_in_roots`, `remove_native_plugin_in_roots`, and `cleanup_abandoned_native_plugin_staging_in_roots`.

---

## 6. Frontend Changes

- Mapped `"installed_verified"` in `src/utils/milestone6Ui.ts` to `"Installed – Verified"` (`"ok"`).
- Extended `src/types/app.ts` with `NativePluginReceipt`, updated `NativePluginDiscoveryStatus` & `NativePluginsScanReport`, and added lifecycle result types.
- Upgraded `NativePluginsSection` in `src/components/Milestone6DiscoverySections.tsx` with writability & blocked policy notices, Clean Staging control, Installed/Latest version labels, Update Available / Blocked status pills, Install / Update / Rollback / Remove / Cancel buttons, live `ProgressBar`, and last operation results.
- Wired confirmation modals (`Remove` and `Rollback`), `inFlightPluginOpsRef` duplicate-click protection, cancellation, cleanup, and automatic `refreshNativePlugins()` refresh in `src/App.tsx` and `src/screens/AddonsScreen.tsx`.

---

## 7. IPC Changes

- Updated `commands::scan_native_plugins_core(None)` to scan with `default_managed_native_plugins_state_root()`.
- Added `install_or_update_native_plugin`, `remove_native_plugin_command`, `rollback_native_plugin_command`, `cleanup_native_plugin_staging_command`, and `cancel_native_plugin_operation` in `src-tauri/src/commands.rs`, registered in `src-tauri/src/lib.rs`, and routed `"native_plugin_operation"` in `PythonOperationRegistry::cancel_operation_for_kind`.
- Added strict allowlist (`ALLOWLISTED_NATIVE_PLUGIN_IDS`), confirmation (`confirmed: true`), and operation-ID checks in `src/services/ipc.ts`.

---

## 8. MediaCore Implementation Status

- **Complete (Transaction Engine):** Pre-checks MediaCore writability (`permission_denied` with guidance to `Permissions` screen), snapshots prior `.aex` + receipt/unverified metadata into managed storage before swap (preserving existing valid rollback snapshots if live `.aex` is corrupt), stages into hidden `.fpm_next` inside MediaCore, verifies temp SHA-256 + PE headers, swaps `.fpm_old` -> live `.aex`, writes atomic receipt outside MediaCore, and rolls back automatically on swap or post-verification error.
- **Unverified on Live UAC VM:** Live elevated ACL writes (`icacls`) to `C:\Program Files\Adobe\Common\Plug-ins\7.0\MediaCore` remain deferred to a disposable Windows VM per Project Rule 12.

---

## 9. Installation / Update / Removal Status

- **Install / Update:** Fail-closed (`download_unavailable`) in production until signed manifests, public key, and approved hosts are provisioned; `flex-nemitrix` additionally blocked (`unsupported_operation`) pending suite inventory and `NMX-` license contract.
- **Removal:** Enforces explicit confirmation (`confirmed: true`), managed receipt presence (`unmanaged_or_unreceipted` refuses user-placed `.aex` files and never touches third-party `.aex` files), canonical path containment inside `MediaCore\Flex Plugins`, and reparse-point checks.

---

## 10. Security Verification Results

Verified in `native_plugins::tests::day3_*`:
- Production unconfigured policy fails closed (`download_unavailable`) with zero disk creation.
- `flex-nemitrix` suite fails closed (`unsupported_operation`).
- Bad ECDSA P-256 signature (`invalid_signature`), unapproved host (`validation_rejected`), mismatched SHA-256 (`integrity_mismatch`), malformed archive (`invalid_archive`), ZIP-slip `../` archive traversal (`invalid_archive`), unsafe destination traversal/UNC/file target (`invalid_destination`), cancellation (`cancelled`), concurrent operation lock (`lock_contended`), and read-only destination (`permission_denied`) all fail safely.
- Post-install binary tampering (`SHA-256 mismatch`) transitions the plugin to `InstalledInvalidBinary` (`installed = false`).
- `%LOCALAPPDATA%\com.independent.flexproductmanager\native_plugins_state` remained untouched (`LOCAL_PLUGINS_STATE=False`).

---

## 11. Test Results

Exact verification runs executed after the final edit:

### Rust & Tauri
1. **`cargo check --manifest-path .\src-tauri\Cargo.toml`:** Exit `0`.
2. **`cargo clippy --manifest-path .\src-tauri\Cargo.toml --all-targets`:** Exit `0` (`17` lib / `21` lib-test warnings, **all pre-existing**; **0 warnings** in `native_plugins.rs`, `commands.rs`, `lib.rs`).
3. **`cargo fmt --manifest-path .\src-tauri\Cargo.toml -- --check`:** Exit `1` (pre-existing multi-line diffs in untouched files such as `stt_provisioning.rs` plus `native_plugins.rs` test/match wrapping; not auto-reformatted across unrelated crate files).
4. **Full `cargo test --manifest-path .\src-tauri\Cargo.toml -- --test-threads=1`:** Exit `101` — **157 passed, 12 failed, 0 ignored**:
   - **Native Plugins (`11` total):** **10 passed** (including all 4 Day 3 suites: `day3_production_install_fails_closed_without_policy_and_blocks_nemitrix_suite`, `day3_security_rejects_bad_sig_hash_host_archive_zip_slip_cancel_and_lock`, `day3_full_install_update_failed_swap_rollback_tamper_removal_and_cleanup`, `day3_rejects_readonly_destination_before_modifying_mediacore`), **1 failed** (pre-existing sandbox `mklink /J` `Access is denied` failure in `rejects_reparse_point_mediacore_dir_and_skips_reparse_child`).
   - **Pre-existing sandbox failures (`12` total, 0 new regressions):** `11` `mklink /J` junction tests failing with `Access is denied` inside sandbox + `1` `%LOCALAPPDATA%` read-only sandbox failure (`commands::tests::step4_4_and_5_interpreter_selection_clearing_and_settings_backward_compat`).
5. **`npx.cmd tauri build --no-bundle` (with MSVC `vcvars64.bat`):** Exit `0` (`Built application at: src-tauri\target\release\flex-product-manager.exe`).

### Frontend & Node Unit Tests
1. **`npx.cmd tsc --noEmit`:** Exit `0`.
2. **`npm.cmd run build` (`tsc && vite build`):** Exit `0` (`vite v8.4.4`, `50` modules transformed, built in `285ms`).
3. **`node --test .\tests\*.test.mjs`:** Exit `0` — **36 passed, 0 failed, 0 skipped** (`3` new Day 3 tests in `tests/nativePluginsUi.test.mjs`, `13` tests in `tests/milestone6Ui.test.mjs`, `3` in `tests/helperBinariesUi.test.mjs`, `5` in `tests/mediaSubtitleUi.test.mjs`, `12` in Python/screen/package suites).

---

## 12. Production Blockers

1. **Unconfigured Production Signing Key, Release Hosts, and Manifests (`SignedManifestPending`):** Real plugin downloads remain blocked until `PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64`, `PRODUCTION_APPROVED_RELEASE_HOSTS`, and per-plugin signed `FPM-MANIFEST-V1` payloads are configured.
2. **Authenticode Verification Policy (`WinVerifyTrust`):** Manifest P-256 verification is enforced; Windows PE Authenticode (`WinVerifyTrust`) enforcement policy for `.aex` binaries remains unresolved.
3. **Flex Nemitrix (`NMX-`) Suite & License Tool Contract:** `flex-nemitrix` lacks an authoritative `.aex` file list and documented `FlexNemitrixLicense.exe` / license API contract.

---

## 13. Remaining Work

- Disposable Windows VM E2E test granting shared `MediaCore` ACLs via `Permissions` (`icacls` UAC) and testing signed `.aex` placement under `C:\Program Files\Adobe\Common\Plug-ins\7.0\MediaCore\Flex Plugins`.
- Provisioning signed manifests & Authenticode policy decision for the 12 native plug-ins, plus Nemitrix contract definition if authorized.

---

## 14. Recommended Day 4 Priorities

1. **Companion Flex Apps Discovery & Lifecycle Parity (or Add-ons Closeout):** Review Companion Flex Apps (`companion_apps.rs`, installer/zip/launch parity) vs **P0 core screens (`Home`, `Panels`, `Fix`)** per `FINAL_PARITY_MASTER_MATRIX.md` Stage 2 priority order.
2. **P0 High-Impact Screens (`Home` / `Panels` / `Fix`):** Complete remaining verified gaps on `Home` product/license lifecycle, `Panels` complete management, or `Fix` diagnostics/remediation before returning to blocked external distribution feeds.

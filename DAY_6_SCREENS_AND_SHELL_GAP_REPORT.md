# Day 6 — Permissions, Settings, Help & Global Shell Gap Report

**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Reference:** `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe`  
**Date:** 2026-12-19  
**Scope:** Day 6 P1/P2 Feature Parity Audit (`PermissionsScreen`, `SettingsScreen`, `HelpScreen`, `Sidebar`, `StatusBar`, `LogDrawer`)

---

## 1. Existing Implementation Inventory

| Surface | Existing Implementation | Backend Support | Current Status |
|---|---|---|---|
| **PermissionsScreen** (`src/screens/PermissionsScreen.tsx`) | Directory writability probes, CSXS HKCU debug toggle banner, Windows Privacy ConsentStore list + Settings URI links, 5 companion tool checkmarks. | `permissions.rs` (`inspect_permissions_snapshot`, `apply_csxs_debug_registry`, `open_windows_privacy_settings`, `request_shared_folder_acl_elevation`), `commands.rs`, `storage.rs` (`confirmToolPermissionSetting`). | Working core; minor UI state & error-feedback gaps + no UI tests. |
| **SettingsScreen** (`src/screens/SettingsScreen.tsx`) | Local-mode banner, hardware `MachineGuid` card + re-check, unconfigured catalog/license API card, `cep_debug_mode` toggle + registry shortcut, active Python interpreter display/clear/link, validated STT directory picker/editor, `settings.json` open-config/reset, backup snapshot export/restore/file-picker. | `storage.rs` (`load_or_default`, `write_settings`, `validate_directory_path`, `export_config_backup`, `list_config_backups`, `restore_config_backup`), `licensing.rs` (`inspect_device_identity`), `commands.rs` (`open_existing_folder`, `pick_backup_json_file`). | Working core; missing verified cache `Open` shortcuts card, error banners, and UI tests. |
| **HelpScreen** (`src/screens/HelpScreen.tsx`) | Environment info summary (`runtime_mode`, `os_version`, `cep_panel_count`, `python_count`, `config_dir`, `packages_dir`), `Open Config Dir`, diagnostic report preview/export/copy, local 5-card workflow documentation. | `commands.rs` (`get_environment_info`, `export_diagnostic_report`, `open_existing_folder`). | Working core; missing `Open Packages Dir`, honest unavailable notices for support contact/updater, error feedback, and UI tests. |
| **Sidebar** (`src/components/Sidebar.tsx`, `src/App.tsx`) | 7 navigation destinations (`home`, `panels`, `addons`, `fix`, `permissions`, `settings`, `help`), active highlighting, dark theme CSS, footer local-mode indicator clicking to Settings. | `App.tsx` `badges` memo (`home`, `addons`, `fix`, `permissions`, `settings`). | `addons` badge hardcoded `0`; `settings` badge `0` (intentionally 0 because no updater exists). |
| **StatusBar** (`src/components/StatusBar.tsx`, `src/App.tsx`, `src-tauri/src/commands.rs`) | Busy dot, stage text, determinate bar (`4%–100%`) + compact byte counter + `%`, `Technical details` toggle button. Backend `MonotonicProgressBridge` clamps `pct` monotonic per operation. | `commands.rs` `MonotonicProgressBridge`, `subscribeProgressEvents` in `App.tsx`. | Frontend `subscribeProgressEvents` overwrote `busyJob.pct` directly without checking monotonic progression per `job_id` or tracking cancellation/failure context. |
| **LogDrawer** (`src/components/LogDrawer.tsx`, `src/App.tsx`) | Collapsible drawer (`165px`), entry count, `Copy log`, `Clear`, `Hide`, monospace pre-wrap output, persisted `technical_drawer_open` state, 400-line cap in `pushLog`. | `emit_log` in `commands.rs` + `pushLog` in `App.tsx`. | Works; lacks frontend redaction/sanitization helper on rendered/copied entries and clipboard error checking, and has no UI tests. |

---

## 2. Reference Parity Evidence vs. Unverified / Blocked Behavior

| Feature | Classification | Evidence & Analysis |
|---|---|---|
| Folder permission probes (`user_cep`, `shared_cep`, `mediacore`, `app_config`, `app_packages`) | **Confirmed (Codebase + Reference parity)** | `permissions.rs` probes writability, existence, ACL/elevation need, and reparse points without modifying host folders on startup. |
| CSXS `PlayerDebugMode` HKCU toggle (`CSXS.9`–`CSXS.14`) | **Confirmed (Codebase + Reference parity, VM-only live verification)** | Implemented with explicit user confirmation modal via `apply_csxs_debug_registry`. Live HKCU verification belongs in disposable Windows VM checklist. |
| Shared folder ACL (`icacls` via UAC) | **Confirmed (Codebase + Reference parity, VM-only live verification)** | Uses `request_shared_folder_permission(targetId, true)` only on explicit UAC modal confirmation; never bypasses UAC. |
| Privacy ConsentStore read-only inspection & Settings URIs | **Confirmed (Codebase)** | Read-only HKCU ConsentStore inspection + allowlisted `ms-settings:` launches only. |
| Companion tools confirmation cards (`flex-wheel`, `flexhelper`, `flex-dial`, `flex-notch`, `flex-ai`) | **Confirmed (Reference companion list + Codebase)** | `COMPANION_TOOL_GUIDES` in `PermissionsScreen.tsx` accurately marks `flex-dial` macOS-only and stores user confirmation locally. |
| Cache directory `Open` shortcuts in Settings | **Confirmed (Codebase parity from `addonsInventory.caches`)** | `addons.rs::inspect_cache_dirs` already inspects `packages`, `stt_models`, `whisper`, `rembg`, `huggingface` with `exists: boolean` and safe `open_existing_folder` backend validation. |
| Settings persistence, reset JSON, backup/restore | **Confirmed (Codebase)** | Already persisted to `settings.json` with schema-validated `.json` backups and confirmation gates. |
| Self-updater / Settings update badge (`updater`) | **BLOCKED (No external feed/manifest contract)** | No signed app update feed exists in clean-room scope. Sidebar `settings` badge MUST stay `0` (not shown); no fake updater may be created. |
| External support email / upload-report API in Help | **UNVERIFIED / BLOCKED** | No support endpoint or verified official contact string in repo contract. Help must never invent emails, URLs, or claim reports were uploaded. |
| `addons` sidebar badge count | **Confirmed (Codebase)** | Matrix notes `App.tsx` had `addons: 0`. Deriving badge strictly from real actionable Add-ons states (verified updates available or broken/invalid/corrupt/interrupted local items, NOT healthy installs or blocked catalog items) gives truthful dynamic feedback. |

---

## 3. Exact Gaps Identified

### 3.1 PermissionsScreen (`src/screens/PermissionsScreen.tsx` & `src/App.tsx`)
1. **Uninspected / Unknown CSXS state ambiguity:** When `snapshot === null` or `snapshot.csxs_keys.length === 0`, the CSXS card previously rendered `"Disabled"` (`bad` tone) instead of `"Unknown"` (`neutral` tone).
2. **Reparse-point & missing-folder messaging:** Folder rows checked `f.exists` / `f.writable` / `f.is_reparse_point`, but didn't surface a crisp status pill differentiating `"Unavailable"` (missing), `"Blocked (Reparse)"`, `"Denied / UAC Needed"`, `"Denied / Read-Only"`, `"Unknown"`, and `"Writable"`.
3. **Post-UAC honest verification & error surfacing:** `App.tsx::handleRequestSharedFolderAcl` always toasted `"Updated permissions for ..."` on resolution even if `snap.folders` still reported `writable: false` (e.g., UAC cancelled or ACL unchanged), and `PermissionsScreen` lacked an inline `permissionsError` banner when `inspectPermissions`, `applyCsxsDebugRegistry`, or `requestSharedFolderPermission` fails.

### 3.2 SettingsScreen (`src/screens/SettingsScreen.tsx` & `src/App.tsx`)
1. **Verified Cache & Storage Shortcuts:** Settings already exposes `Open config folder` for `settings.json`, but does not expose safe `Open` buttons for verified directories in `addonsInventory.caches` (`packages`, `stt_models`, `whisper`, `.u2net`, `huggingface`) with disabled buttons when `!c.exists`.
2. **Error Feedback & Device Re-check Handling:** `App.tsx` ignored Promise rejections on `onRefreshDeviceIdentity={() => void getDeviceIdentity().then(setDeviceIdentity)}`, and `SettingsScreen` lacked an inline error callout (`settingsError`) when settings reset, device re-check, folder open, or backup actions fail.
3. **Settings Sidebar Badge Check:** Verified `settings` badge stays `0` with no simulated updates.

### 3.3 HelpScreen (`src/screens/HelpScreen.tsx` & `src/App.tsx`)
1. **Missing `Open Packages Dir` button:** `HelpScreen` displays `Packages Dir` (`envInfo.packages_dir`) and has `Open Config Dir`, but had no `Open Packages Dir` button even when `envInfo.packages_dir` is present.
2. **Honest Unavailable Notices & Loading Distinction:** When `envInfo === null`, values showed `"loading..."` instead of distinguishing loading vs unavailable/error state; Help also lacked an explicit local-only troubleshooting / unsupported remote-support notice clarifying that reports are local `.txt` files only (not uploaded) and no support email/feed URL is configured.
3. **Clipboard / Report Error Handling:** `HelpScreen` called `navigator.clipboard?.writeText(...)` without catching promise rejections or handling missing Clipboard API cleanly, and lacked an inline `helpError` banner.

### 3.4 Global Shell (`Sidebar`, `StatusBar`, `LogDrawer`, `App.tsx`)
1. **Dynamic `addons` Sidebar Badge (`src/App.tsx`):** Currently hardcoded `addons: 0`. Should derive from genuine actionable states across inspected Add-ons subsystems:
   - Native plugins / Companion apps / Helper binaries: `update_available === true` or `install_state === "installed_invalid_binary"` or `install_state === "rejected_reparse_point"` (never counting `"installed_verified"`/`"installed_unverified"` as pending, never counting `"not_installed"` blocked catalog entries as actionable).
   - Managed Models (`modelScanReport`): `interrupted_staging_dirs.length` + corrupt/missing-digest installed models (`install_state === "corrupt"` or `install_state === "interrupted"` or `orphaned_install_dirs.length > 0`).
   - Managed Python environments (`pythonEnvironments`): unhealthy/repairable environments (`!env.environment_healthy && env.can_repair` or `"broken"`/`"corrupted"`/`"missing_base_interpreter"`).
   - Selected Python package issues (`pythonPackagesOverview`): installed packages with `"import_failed"` or `"incompatible"` (not `"missing"` optional modules when unverified).
2. **`StatusBar` & Frontend Progress Monotonicity (`src/App.tsx` & `src/components/StatusBar.tsx`):**
   - `App.tsx::subscribeProgressEvents` should preserve monotonic `pct` within the same active `ev.job_id` (`Math.max(prev.pct, clampedPct)`), resetting cleanly when `ev.job_id` changes or `ev.done === true`.
   - `StatusBar` should handle `statusBadge` / terminal or cancelled states cleanly if surfaced and clamp invalid/NaN percentages without leaving stale progress after completion or failure.
3. **`LogDrawer` Sanitization, Copy & 400-line Cap (`src/components/LogDrawer.tsx` & `src/App.tsx`):**
   - Extract reusable pure helpers (e.g., `src/utils/shellUi.ts`) for:
     - `sanitizeLogMessage(msg)` so secret-like patterns (`Bearer ...`, `FLEX-...` keys, raw PEM keys, `password=`/`token=`/`secret=`/`api_key=` assignments) are masked before UI storage/copy.
     - `appendLogEntry(prev, level, message, timestamp)` enforcing `MAX_LOG_ENTRIES = 400`.
     - `formatLogText(logs)` for copy output and safe clipboard copy handling.
     - `computeShellBadges(...)` and `applyMonotonicBusyJob(prev, ev)`.

---

## 4. Planned Changes

1. Create `src/utils/shellUi.ts` containing pure, testable logic for:
   - `computeShellBadges(...)` (`addons` dynamic count, `settings: 0`, `home`, `fix`, `permissions`)
   - `applyMonotonicBusyJob(...)` (monotonic progress per `job_id`, phase/new-job reset, clean clearing on `done`)
   - `sanitizeLogMessage(...)`, `appendLogEntry(...)` (400-line cap), `formatLogsForClipboard(...)`
   - Permissions & Settings/Help presentation helpers where useful (e.g. `summarizeFolderPermissionState`, `summarizeCsxsRegistryState`).
2. Update `src/screens/PermissionsScreen.tsx` and `src/App.tsx`:
   - Clear `Unknown` vs `Enabled` vs `Disabled` CSXS status, folder status pill (`Unavailable`, `Denied (Reparse)`, `Denied / UAC`, `Read-Only`, `Writable`), `permissionsError` banner, and post-UAC verification toast check.
3. Update `src/screens/SettingsScreen.tsx` and `src/App.tsx`:
   - Pass `addonsInventory` (`caches`) and `settingsError` to `SettingsScreen`.
   - Add `"Verified Cache & Storage Folders"` card in `SettingsScreen` listing `addonsInventory.caches` with path, stats, existence badge, and `Open` button (disabled when `!c.exists`).
   - Surface errors on `onRefreshDeviceIdentity`, `openExistingFolder`, reset, and backup calls cleanly.
4. Update `src/screens/HelpScreen.tsx` and `src/App.tsx`:
   - Add `Open Packages Dir` button (disabled when path unavailable), `envLoading`/`envError`/`helpError` states, honest local-only support/update notice (no invented URLs/emails), and safe async clipboard copy error handling.
5. Update `src/components/StatusBar.tsx` and `src/components/LogDrawer.tsx` as needed for defensive clamping/sanitization and accessibility/testability, keeping existing layout, dark theme, and prop contracts backward compatible.
6. Add dedicated frontend tests:
   - `tests/permissionsUi.test.mjs`
   - `tests/settingsUi.test.mjs`
   - `tests/helpUi.test.mjs`
   - `tests/shellUi.test.mjs`
7. Create `WINDOWS_VM_E2E_CHECKLIST.md` covering all 13 required VM test protocols.
8. Run all frontend, Rust, and no-bundle Tauri validations and write `DAY_6_COMPLETION_REPORT.md`.

---

## 5. Security Considerations

- All HKCU registry writes remain strictly inside Rust (`apply_csxs_debug_registry`) behind explicit confirmation modals.
- UAC ACL elevation (`request_shared_folder_permission`) remains user-triggered via explicit modal; frontend inspects the returned `PermissionsSnapshot` instead of assuming writability.
- Cache and Help `Open` shortcuts delegate solely to `open_existing_folder`, which validates Windows local paths, rejects symlinks/junctions, and verifies the directory exists before launching Explorer.
- `LogDrawer` sanitization provides defense-in-depth so sensitive tokens/keys never leak into displayed or copied logs.
- No fake updaters, unverified endpoints, login/OAuth, telemetry, or proprietary format support are introduced.

# Day 4 — Companion Flex Apps Gap Report

**Date:** 2026-12-18  
**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Reference Target:** `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe`  
**Scope Inspected:** `FINAL_PARITY_MASTER_MATRIX.md` (§91, §105, §127), `MILESTONE_6_ADDONS_EXPANSION_PLAN.md` (§B, §3.2), `MILESTONE_6_STEP_3_REPORT.md`, `DAY_1_*.md`, `DAY_2_*.md`, `DAY_3_*.md`, `src-tauri/src/{companion_apps.rs,remote_acquisition.rs,helper_binaries.rs,native_plugins.rs,commands.rs,lib.rs}`, `src/{App.tsx,screens/AddonsScreen.tsx,components/Milestone6DiscoverySections.tsx,services/ipc.ts,types/app.ts,utils/milestone6Ui.ts}`, and `tests/{milestone6Ui.test.mjs,helperBinariesUi.test.mjs,nativePluginsUi.test.mjs}`.

---

## 1. Reference Observations and Evidence

From clean-room static evidence recovered from `Flex-Product-Manager-3.0.4-Windows-x64 (1).exe` (`MILESTONE_6_ADDONS_EXPANSION_PLAN.md` §B, §3.2; `FINAL_PARITY_MASTER_MATRIX.md` §91):
- **12 Reference Companion App Entries:**
  1. `flex-maps` — **Flex Maps (Beta)** (`MapRigs.exe`, relation: `Flex GUI Pro > Map Rigs`)
  2. `flex-studio` — **Flex Studio (Beta)** (`Flex Studio.exe`, relation: `Flex GUI Pro & Flex ULTIMATE > Flex Studio`)
  3. `flexbrowser` — **FlexBrowser** (`FlexBrowser.exe`, relation: `"Free"`, standalone browser for Flex panels)
  4. `flex-downloader` — **Flex Downloader** (`Flex Downloader.exe`, ref hints `2.1.0` / `win-x64` setup `.exe`)
  5. `flex-disk-analyzer` — **Flex Disk Analyzer** (`Flex Disk Analyzer.exe`, ref hints `1.1.0` / `Windows-x64-Setup.exe`)
  6. `flex-console` — **Flex Console** (`Flex Console.exe`, standalone command console)
  7. `flexhelper` — **FlexHelper** (`FlexHelper.exe`, desktop helper tray utility)
  8. `flex-notch` — **Flex Dynamic Notch** (`Flex Dynamic Notch.exe`, notch overlay utility)
  9. `flex-dial` — **Flex Dial** (no Windows `.exe`; **macOS-only** utility)
  10. `flex-echo` — **Flex Echo** (`Flex Echo.exe`, screen mirroring companion)
  11. `flex-void` — **Flex VOID** (`Flex VOID.exe`, cloud drive companion)
  12. `flex-ai` — **Flex AI** (`FlexAI.exe`, desktop AI assistant)
- **Confirmed Constraints & Unverified Reference Contracts:**
  - Executable filenames for all 11 Windows apps and the macOS-only status of `flex-dial` are **Confirmed**.
  - Version inspection via Win32 PE `VS_FIXEDFILEINFO` (without executing untrusted binaries) is **Confirmed** / implemented.
  - Safe launching of installed companion `.exe` binaries (`app_open` parity without shell interpolation or arbitrary arguments) is **Required by Parity Matrix §91**.
  - Authoritative installer URLs, SHA-256 checksums, byte sizes, signed `FPM-MANIFEST-V1` payloads, silent GUI setup flags (NSIS/Inno setup `.exe` vs portable `.zip`), Windows Registry Uninstall integration, and Authenticode (`WinVerifyTrust`) policy remain **Blocked / Unverified**.

---

## 2. Existing Implementation Inventory

| Component | Current Implementation | Status |
|---|---|---|
| **Catalog (`companion_apps.rs:65-318`)** | Exact 12 entries (`COMPANION_APP_CATALOG`) with `id`, `display_name`, `expected_windows_executable`, `macos_only`, `supported_on_windows`, `source_url: None`, `expected_sha256: None`, `availability: UnavailableUnresolvedSource` / `UnsupportedOnCurrentOs`. | COMPLETE *(Catalog)* / BLOCKED *(Prod metadata)* |
| **Read-Only Scanner (`companion_apps.rs:538-705`)** | `scan_companion_apps_in_roots` validates roots (rejects `..`, UNC, reparse points), walks depth `<= 2` up to `1024` entries, inspects PE headers and SHA-256, and detects invalid binaries & macOS-only `flex-dial`. | COMPLETE *(Basic scan)* / PARTIAL *(Managed root & receipt verification missing)* |
| **Signed Acquisition (`remote_acquisition.rs`)** | `AddonSubsystem::CompanionApp` validates catalog ID, rejects `flex-dial` with `UnsupportedPlatform`, verifies P-256 manifest, HTTPS host, zip-slip/symlinks, SHA-256, and PE validity into `<stage>\verified\`. | COMPLETE *(Staging)* / BLOCKED *(Prod key & hosts)* |
| **Lifecycle Promotion, Receipts & Rollback** | No live managed promotion (`companion_apps/<id>/`), external receipt storage (`companion_apps_state/receipts/<id>.json`), rollback preservation, or staging cleanup. | MISSING *(Clean-room wiring)* / BLOCKED *(Prod feeds)* |
| **Safe Launch (`launch_companion_app`)** | Not implemented in `companion_apps.rs`, `commands.rs`, or `lib.rs`. | MISSING |
| **Confirmed Removal** | Not implemented; no receipt ownership check preventing deletion of user-installed `%ProgramFiles%` apps. | MISSING |
| **Frontend UI & IPC** | `CompanionAppsSection` (`Milestone6DiscoverySections.tsx:459`) & `scan_companion_apps` (`commands.rs:4063`) support read-only Refresh/Retry only (`tests/milestone6Ui.test.mjs` Test #9 enforces read-only when action props omitted). | PARTIAL |

---

## 3. Feature-by-Feature Gap Classification

| Feature | Classification | Remaining Work / Blockers |
|---|---|---|
| Companion Apps Catalog (12 entries + `flex-dial` OS guard) | **COMPLETE** *(Catalog)* / **BLOCKED** *(Prod metadata)* | Keep unresolved/fail-closed until external signed manifests, public key, and hosts exist. |
| Read-Only Windows Base + Managed Discovery | **PARTIAL** | Add managed root + external `companion_apps_state` receipt verification (`InstalledVerified` vs `InstalledUnverified` vs `InstalledInvalidBinary`), `rollback_available`, version comparison, and action allowance flags without writing receipts inside app dirs. |
| Install & Update Lifecycle | **MISSING** *(App wiring)* / **BLOCKED** *(Prod manifests)* | Add `install_companion_app_with_options_in_roots` (reusing `remote_acquisition.rs`), `ManagedResourceLock`, previous-version rollback snapshot, atomic swap into `companion_apps\<id>\`, verified receipt write in `companion_apps_state\receipts\`, swap/post-probe rollback on error, and fail-closed `install_companion_app_in_roots`. |
| Safe Launch (`app_open` Parity) | **MISSING** | Implement `launch_companion_app_in_roots` validating canonical path inside managed root, rejecting `flex-dial` / missing / unreceipted / tampered / corrupt / reparse binaries, spawning via `Command::new(&canon_exe)` directly (no shell, no args). |
| Confirmed Ownership Removal & Rollback | **MISSING** | Implement confirmed removal requiring valid ownership receipt in managed state, refusing unreceipted `%ProgramFiles%` / user-placed binaries, preserving unrelated files, plus confirmed rollback restoration. |
| UI & Tauri IPC Integration | **PARTIAL** | Add IPC commands, allowlist/confirmation wrappers, status/blocked pills, Install/Update/Launch/Rollback/Remove/Cancel buttons, `ProgressBar`, confirmation modals, duplicate-click guard, and auto-refresh while keeping Step 2 read-only mode intact. |

---

## 4. Security and Compatibility Constraints

- **External Receipt Isolation:** All Flex PM receipts, rollback snapshots, and staging directories live inside `%LOCALAPPDATA%\com.independent.flexproductmanager\companion_apps_state\`, never inside user/installed application directories.
- **Strict Launch Gate:** Only verified Flex PM-managed `.exe` binaries passing PE and receipt SHA-256 verification may be spawned, directly without `cmd.exe`, shell interpolation, or user arguments.
- **Protected Modules Unmodified:** `helper_binaries.rs`, `native_plugins.rs`, `media_subtitles.rs`, `model_manager.rs`, `python_environment.rs`, `stt_provisioning.rs`, `permissions.rs`, `diagnostics.rs`, `cep_deploy.rs`, `catalog.rs`, and `licensing.rs`.

---

## 5. Explicitly Blocked or Unverified Items

1. **Production Download Sources (`DownloadUnavailable` / `SignedManifestPending`):** Missing `PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64`, `PRODUCTION_APPROVED_RELEASE_HOSTS`, and signed `FPM-MANIFEST-V1` manifests for all 11 Windows companion apps.
2. **Third-Party Setup Installers (NSIS / Inno / MSI):** Exact installer CLI flags, unattended modes, custom Program Files targets, and ARP Uninstall registry integration remain **Unverified**; no speculative installer execution is implemented.
3. **PE Authenticode Policy:** `WinVerifyTrust` enforcement policy for companion executables remains **Blocked** on product decision.
4. **Live Windows `%ProgramFiles%` / VM Validation:** Deferred to a disposable Windows VM per Project Rule 12.

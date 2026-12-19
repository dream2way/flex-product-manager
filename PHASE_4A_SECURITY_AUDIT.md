# PHASE 4A – Security Remediation & Controlled Testing Audit Report

**Project**: `C:\Users\Admin\Downloads\flex-product-manager` (`flex-product-manager.exe` v0.1.0, Tauri v2 + Rust + React 19 + TypeScript + Vite 8)  
**Scope**: Step 1 source-code security review, Step 2 automated security regression tests, Step 3 allowed non-destructive live Windows host verification, Step 4 minimal backend & CSP security fixes for Findings #1–#9, and Step 5 full Rust/frontend/Tauri build verification.  
**Protected Paths**: `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe` and `C:\Users\Admin\Downloads\rea` were not modified (`git -C C:\Users\Admin\Downloads\rea status --short` empty).

---

## 1. Original Findings (Severity Classification)

| ID | Severity | Finding Summary | Primary Locations | Status |
|---|---|---|---|---|
| **#1** | **High** | Unvalidated `active_python_path` in `save_settings`, `set_active_python`, and `restore_config_backup` allowed storing arbitrary executables/scripts/UNC paths and executing them in `diagnostics::probe_python_executable`. | `src-tauri/src/commands.rs`, `src-tauri/src/storage.rs`, `src-tauri/src/diagnostics.rs` | **Fixed & Tested** |
| **#2** | **High** | `export_config_backup` accepted arbitrary `dest_path` values outside `config_dir/backups` and silently deleted/overwrote existing files without confirmation. | `src-tauri/src/commands.rs`, `src-tauri/src/storage.rs` | **Fixed & Tested** |
| **#3** | **Medium** | ZIP validation/extraction trusted ZIP header `entry.size()` (vulnerable to header-spoofed ZIP bombs), re-opened `zip_path` between validation and extraction (TOCTOU), and did not normalize `./` prefixes when checking duplicate `manifest.json`. | `src-tauri/src/addons.rs` | **Fixed & Tested** |
| **#4** | **Medium** | `validate_directory_path`, `open_existing_folder`, `save_settings`, and `ensure_cache_dir` accepted UNC (`\\server\share`), device (`\\.\`, `\\?\`), or `..` traversal paths (and `open_existing_folder` accepted relative paths). | `src-tauri/src/storage.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/addons.rs` | **Fixed & Tested** |
| **#5** | **Medium** | `CatalogProduct.id` was not validated with `validate_package_id` in `upsert_product` or `restore_config_backup`, allowing `../` path traversal into `packages_dir.join(&product.id)`. | `src-tauri/src/catalog.rs`, `src-tauri/src/storage.rs` | **Fixed & Tested** |
| **#6** | **Medium** | Windows tools (`powershell.exe`, `cmd.exe`, `icacls.exe`, `where.exe`, `py.exe`, `explorer.exe`) were invoked by bare name via `PATH`, and `pick_directory` / `pick_backup_json_file` / `request_shared_folder_acl_elevation` interpolated paths into PowerShell `-Command` strings. | `src-tauri/src/permissions.rs`, `src-tauri/src/diagnostics.rs`, `src-tauri/src/commands.rs` | **Fixed & Tested** |
| **#7** | **Low** | WebView2 Content Security Policy was disabled (`"csp": null`). | `src-tauri/tauri.conf.json` | **Fixed & Tested** |
| **#8** | **Low** | `restore_config_backup` confirmation check lived only in `commands.rs` (not `storage.rs`), and backup files were not checked for `.json` extension, symlinks, or file size limits. | `src-tauri/src/storage.rs`, `src-tauri/src/commands.rs` | **Fixed & Tested** |
| **#9** | **Low** | `validate_package_id` and `validate_windows_local_path` did not reject Windows reserved device names (`CON`, `NUL`, `PRN`, `AUX`, `COM1`–`COM9`, `LPT1`–`LPT9`). | `src-tauri/src/addons.rs`, `src-tauri/src/storage.rs` | **Fixed & Tested** |
| **#10** | **Informational** | `request_shared_folder_acl_elevation` grants `*S-1-5-32-545:(OI)(CI)M /T /C` (`BUILTIN\Users` Modify) on shared Adobe folders when confirmed via UAC; `update_cep_debug` log text referenced Phase 2. | `src-tauri/src/permissions.rs`, `src-tauri/src/commands.rs` | **Documented / Log Updated** |

*(No Critical vulnerabilities were found.)*

---

## 2. Fixes Applied

1. **Finding #1 — `active_python_path` Validation & Restricted Execution**
   - Added `diagnostics::is_valid_python_binary_name` (`python.exe`, `python3.exe`, `python3.<digits>.exe`) and `diagnostics::validate_python_executable_path` (local non-UNC/non-symlink/canonicalized file check, rejecting `WindowsApps` Store stubs and non-Python binaries).
   - Removed the `extra_selected` parameter from `diagnostics::discover_python_interpreters()` so diagnostics **never** executes an arbitrary path supplied via `settings.json`, backup JSON, or IPC. Added CWD hijack filtering (`is_cwd_hijack_risk`) for `where.exe` results and `-I` isolated-mode flag on Python probe execution.
   - `analyze_python_state` validates `active_python_path` and checks membership against `discover_python_interpreters()`, flagging unverified or missing paths as `"issue"` without executing them.
   - `commands::set_active_python`, `commands::save_settings`, and `storage::restore_config_backup` (via `storage::validate_app_settings`) validate any newly supplied `active_python_path` against both `validate_python_executable_path` and verified local interpreters.

2. **Finding #2 — Scoped Backup Export & Overwrite Protection**
   - Added `storage::export_config_backup_checked(config_dir, dest_path, prefix, overwrite_confirmed)` (with `export_config_backup` defaulting `overwrite_confirmed = false` and `commands::export_config_backup` accepting `overwrite: Option<bool>` defaulting to `false`).
   - Explicit `dest_path` values are validated via `validate_backup_export_dest`: must be local non-UNC `.json` paths, non-directory, non-symlink, and canonicalized strictly inside `config_dir/backups`.
   - Existing files are never silently deleted or overwritten unless `overwrite_confirmed == true`. Automatic `dest_path: None` exports generate collision-safe filenames and write temporary files with `create_new(true)`.

3. **Finding #3 — Streamed ZIP Limits, Symlink/Normalization & Single-Handle Anti-TOCTOU**
   - Added `addons::copy_bounded_stream` using `Read::take(...)` on **actual decompressed bytes** (not trusting ZIP header `entry.size()`), enforcing `MAX_MANIFEST_BYTES` (256 KB), `MAX_ZIP_ENTRY_BYTES` (64 MB per entry), and `MAX_ZIP_UNCOMPRESSED_BYTES` (256 MB total) during both `validate_local_zip_package` and `install_local_zip_package`.
   - Added `addons::validate_entry_safety` normalizing `Component::CurDir` (`./`), rejecting `".."`, null bytes, `:`, Windows reserved names, and Unix symlinks (`0o120000`) during both validation and extraction.
   - `validate_open_zip_file` and `install_local_zip_package` now operate on a **single open `File` descriptor** (no re-open TOCTOU), reject duplicate `manifest.json` entries (including `./manifest.json`), and clean up `.staging-<id>` on any extraction or finalization error.

4. **Finding #4 & #9 — Windows Local Path Validation & Reserved Device Names**
   - Added `storage::is_windows_reserved_name` (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`, including `name.ext` stems) and applied it to `addons::validate_package_id`, `addons::validate_entry_safety`, and `storage::validate_windows_local_path`.
   - Added `storage::validate_windows_local_path`, `storage::strip_verbatim_disk_prefix`, and `storage::canonicalize_existing_or_ancestor`, rejecting empty paths, relative paths, UNC (`\\...`, `//...`), Windows device prefixes (`\\.\`, `\\?\`), `.`/`..` traversal segments, `:` after the drive prefix, control characters, and symlinks/junctions.
   - Applied consistently across `storage::validate_directory_path`, `storage::validate_app_settings`, `commands::save_settings`, `commands::open_existing_folder`, `addons::ensure_cache_dir`, and `diagnostics::write_diagnostic_report`.

5. **Finding #5 — `CatalogProduct.id` Validation**
   - `catalog::LocalCatalogService::upsert_product` and `storage::restore_config_backup` now enforce `addons::validate_package_id(&product.id)` (rejecting traversal and Windows reserved names), and `catalog::find_local_package_install` guards `validate_package_id(&product.id)` before path construction.

6. **Finding #6 — Verified System Executables & Interpolation-Free PowerShell**
   - Added `storage::resolve_system_executable` anchored to `%SystemRoot%` (`System32\WindowsPowerShell\v1.0\powershell.exe`, `System32\cmd.exe`, `System32\icacls.exe`, `System32\where.exe`, `explorer.exe`, `py.exe`) and updated `permissions.rs`, `diagnostics.rs`, and `commands.rs` to use verified system paths instead of bare `PATH` lookups.
   - Replaced PowerShell `-Command` string interpolation in `commands::pick_directory`, `commands::pick_backup_json_file`, and `permissions::request_shared_folder_acl_elevation` with static PowerShell scripts reading validated paths from environment variables (`FPM_PICK_INITIAL_DIR`, `FPM_ACL_TARGET`, `FPM_ICACLS_EXE`).

7. **Finding #7 — Restrictive WebView2 CSP**
   - Configured `"csp"` in [tauri.conf.json](file:///C:/Users/Admin/Downloads/flex-product-manager/src-tauri/tauri.conf.json#L25):
     `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self' data:; connect-src 'self' ipc: http://ipc.localhost https://ipc.localhost; object-src 'none'; base-uri 'self'; frame-ancestors 'none'; form-action 'self'`

8. **Finding #8 — Domain-Boundary Restore Confirmation & Backup Validation**
   - Moved `confirmed: bool` enforcement directly into `storage::restore_config_backup`, added `.json` extension, symlink, regular-file, and 10 MB size-limit checks, and validated restored `settings` + `catalog` entries before writing.

---

## 3. Automated Tests Added & Verification Results

### 3.1 Rust Unit & Security Regression Suite
Command run after final edit:
```powershell
cargo test --manifest-path src-tauri\Cargo.toml
```
**Exit code**: `0` — **27 passed; 0 failed; 0 ignored** (plus `0` failures in `main.rs` and doc-tests):

- **Existing regression tests (17)**: all passed unchanged (with `restore_config_backup` test updated for the new `confirmed: true` signature).
- **New Phase 4A security tests (10)**:
  1. `permissions::tests::validates_csxs_versions_and_values_strictly` — positive (`9`–`14`, `"0"`, `"1"`) & negative (`"8"`, `"15"`, `""`, `"9\\..\\Run"`, `"CSXS.11"`, `"11\0evil"`, `"2"`, `"true"`, `"0;calc"`).
  2. `permissions::tests::validates_privacy_uri_allowlist` — positive (`microphone`, `WEBCAM`, ` privacy `) & negative (`arbitrary:evil`, raw URI bypass, command injection string, empty).
  3. `permissions::tests::rejects_invalid_acl_targets_even_when_confirmed` — verifies invalid/traversal/arbitrary ACL targets fail closed without spawning `powershell.exe` or `icacls.exe`.
  4. `diagnostics::tests::rejects_malicious_non_python_and_unc_active_python_paths` — rejects `cmd.exe`, `powershell.exe`, `.bat`, `calc.exe`, UNC, device, traversal, `WindowsApps`, and directories; proves an unverified temp `python.exe` is flagged as `"issue"` and never executed; verifies report `dest_path` rejects UNC/traversal.
  5. `storage::tests::rejects_unc_device_traversal_and_reserved_paths` — rejects empty, relative, UNC (`\\server\share`, `//server/share`), device (`\\.\PhysicalDrive0`, `\\?\C:\Temp`), `..`/`.`, `:stream`, control chars, and `CON`/`NUL`/`PRN`/`AUX`/`COM1`/`LPT9`.
  6. `storage::tests::backup_export_blocks_arbitrary_paths_and_unconfirmed_overwrites` — verifies external files are untouched, directories/non-`.json`/traversal/UNC fail closed, new files inside `backups/` succeed, unconfirmed overwrite preserves sentinel content, and confirmed overwrite succeeds.
  7. `storage::tests::restore_enforces_confirmation_and_validates_settings_and_catalog` — verifies `confirmed == false` fails closed, non-`.json` fails, backup JSON with `cmd.exe` in `active_python_path` fails, backup JSON with `../escape` in `CatalogProduct.id` fails, and `validate_app_settings` rejects invalid `last_page` and UNC `stt_models_dir`.
  8. `addons::tests::rejects_reserved_package_ids_symlinks_duplicate_manifest_and_oversized_manifest` — verifies reserved package IDs (`CON`, `NUL`, `COM1`, etc.) fail, Unix symlink ZIP entries fail, 65 MB deflate stream hits 64 MB per-file limit, >256 KB `manifest.json` fails, duplicate `manifest.json` + `./manifest.json` fails, failed install leaves no `.staging-*` dir, and `ensure_cache_dir` rejects UNC/traversal/reserved paths.
  9. `catalog::tests::rejects_traversal_and_reserved_catalog_product_ids` — verifies `upsert_product` and `find_local_package_install` reject `../escape`, `a\b`, `.hidden`, `CON`, `NUL`, `COM1`, `LPT9`, and empty IDs.
  10. `commands::tests::open_existing_folder_rejects_relative_unc_traversal_and_files` & `commands::tests::resolves_trusted_windows_system_executables` — verifies `open_existing_folder` rejects empty/relative/UNC/traversal/reserved/file paths and `resolve_system_executable` resolves verified Windows system executables.

*(Note: `permissions::tests::fails_closed_when_not_explicitly_confirmed` already verifies registry, privacy, and UAC operations all fail closed when `confirmed == false`.)*

### 3.2 Frontend TypeScript, Vite & Tauri Release Build
- `npx tsc --noEmit` & `npm run build` (`tsc && vite build`): **Exit code `0`** — 38 modules bundled (`dist/assets/index-BvRwQDlx.js` 288.50 kB, `dist/assets/index-BT1uQWok.css` 13.66 kB).
- `npx tauri build --no-bundle`: **Exit code `0`** — compiled [flex-product-manager.exe](file:///C:/Users/Admin/Downloads/flex-product-manager/src-tauri/target/release/flex-product-manager.exe) in release profile.

---

## 4. Controlled Live Windows Host Tests (Non-Destructive)

| Test | Initial State | Requested Operation | Confirmation Status | Actual Result | Final State / Rollback |
|---|---|---|---|---|---|
| **CSXS.9–14 Read-Only Inspection** | `CSXS.9..11,13..14` absent; `CSXS.12` exists (`PlayerDebugMode` unset) | Read-only inspection via `Permissions` screen & PowerShell | N/A (read-only) | Reported `Not enabled across inspected CSXS keys` | Unchanged (`CSXS.9..14` verified identical after run) |
| **CSP + 7-Screen IPC Walkthrough** | Release binary with new CSP | Launch `flex-product-manager.exe`, navigate all 7 screens (`Home`, `Panels`, `Add-ons`, `Fix`, `Settings`, `Help`, `Permissions`) | N/A | All 7 buttons invoked (`True`), `Ready · phase3b-local` rendered with live IPC data | Clean exit; CSP did not break Tauri IPC or UI |
| **Microphone Privacy Settings** | `ConsentStore\microphone` `Value=Allow`, `NonPackaged=Allow` | Click `Open Windows Settings…` -> confirm modal -> observe `SystemSettings` -> close `SystemSettings` | Explicit modal confirm (`Open Windows Settings`) | `SystemSettings` process opened (`SYSTEM_SETTINGS_RUNNING_AFTER_MIC: True`) and was closed without changing settings | `ConsentStore\microphone` unchanged |
| **Webcam Privacy Settings** | `ConsentStore\webcam` `Value=Allow`, `NonPackaged=Allow` | Launch `ms-settings:privacy-webcam` via `%SystemRoot%\System32\cmd.exe /C start "" ms-settings:privacy-webcam` -> observe `SystemSettings` -> close | Confirmed URI pattern | `SystemSettings` process opened (`WEBCAM_SYSTEM_SETTINGS_OPENED=True`) and was closed without changing settings | `ConsentStore\webcam` unchanged |

*(Note: During UIA automation of the second privacy button, the script's `StartsWith("Open Windows Settings")` matched a background page button rather than the modal confirm button, so Webcam launch was verified directly via the exact `cmd.exe /C start "" ms-settings:privacy-webcam` invocation used by `open_windows_privacy_settings`.)*

---

## 5. Operations Deferred to Disposable Windows VM

Per approval boundaries, the following were **not** executed on the live host and must be run inside a disposable Windows VM:
1. **Actual `HKCU\Software\Adobe\CSXS.9..14` Registry Write & Rollback Test**: `apply_csxs_debug_registry(true, true)` -> verify `PlayerDebugMode="1"` -> `apply_csxs_debug_registry(false, true)` -> restore initial key presence/absence.
2. **Actual Shared Adobe Folder ACL Modification & Rollback Test**: `request_shared_folder_acl_elevation("shared_cep", true)` / `"mediacore"` with interactive UAC approval, verifying `icacls` grant and ACL rollback (`icacls /reset` or `icacls /remove:g *S-1-5-32-545`).
3. **Interactive UAC Prompt Cancellation Test**: Clicking "No" on the Windows Secure Desktop UAC prompt to confirm non-zero status maps to `"Elevation request was cancelled or did not complete."` with zero ACL changes.

---

## 6. Remaining Security Risks & Production Readiness Assessment

### Remaining Security Risks
1. **Shared Folder ACL Scope (Low/Medium Operational Risk)**: When an administrator explicitly confirms UAC for `request_shared_folder_acl_elevation`, `icacls` grants `BUILTIN\Users:(OI)(CI)M /T` on the target shared Adobe directory. While disclosed in the modal, this broadens write access to all local standard user accounts on that machine.
2. **WebView2 `style-src 'unsafe-inline'` (Low)**: Retained in CSP to remain compatible with React/Vite inline styles; scripts remain strictly locked to `'self'` (`script-src 'self'`, `object-src 'none'`).
3. **Unauthenticated Local Disk Profile Integrity (Informational)**: If malware or another local process already has write access to `%APPDATA%\com.independent.flexproductmanager\`, it can modify `settings.json` / `catalog.json` directly on disk (though `diagnostics.rs` still refuses to execute unverified `active_python_path` entries on load).
4. **Deferred Phase 4B Capabilities**: Remote authentication (`OAuth`/`OTP`), HTTPS package downloaders, and MSI/NSIS code-signing are intentionally not implemented yet (`RemoteCatalogAdapter` remains fail-closed).

### Production Readiness Assessment
- **Local Phase 3B / Phase 4A Desktop Scope**: **Ready for controlled local use**, with all 9 identified security findings remediated, 27 automated Rust tests passing, TypeScript/Vite/Tauri release builds passing, and non-destructive host checks verified.
- **Public Distribution Readiness**: **Not yet ready for public release** until (a) the 3 VM-deferred Registry/UAC/ACL tests are completed in a disposable Windows VM, (b) `RemoteCatalogAdapter` / downloader / auth are implemented and audited if remote sync is added, and (c) release binaries/installers are Authenticode-signed.

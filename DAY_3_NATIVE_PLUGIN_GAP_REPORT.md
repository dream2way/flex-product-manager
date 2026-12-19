# Day 3 — Native Plugins Gap Report

**Date:** 2026-12-18  
**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Reference Target:** `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe`  
**Scope Inspected:** `FINAL_PARITY_MASTER_MATRIX.md`, `MILESTONE_6_ADDONS_EXPANSION_PLAN.md`, `MILESTONE_6_STEP_3_REPORT.md`, `DAY_2_*.md`, `src-tauri/src/{native_plugins.rs,remote_acquisition.rs,helper_binaries.rs,permissions.rs,commands.rs,lib.rs}`, `src/{App.tsx,screens/AddonsScreen.tsx,components/Milestone6DiscoverySections.tsx,services/ipc.ts,types/app.ts,utils/milestone6Ui.ts}`, and `tests/milestone6Ui.test.mjs`.

---

## 1. Reference 3.0.4 Native Plugins Observations

From static inspection of `Flex-Product-Manager-3.0.4-Windows-x64 (1).exe` recorded in `MILESTONE_6_ADDONS_EXPANSION_PLAN.md` (§3.1, §E) and `FINAL_PARITY_MASTER_MATRIX.md` (§90–93):
- **12 Catalog Entries:** `flex-preview` (`FlexPreview.aex`), `flex-particles` (`FlexParticleSimulator.aex`), `flex-studio-effect` (`FlexStudio.aex`), `flex-studio-warp` (`FlexStudioWarp.aex`), `flex-nemitrix` (`Suite`, `requires_license_key: true`), `flex-wheel` (`FlexWheel.aex`, `Manual`), `flex-liquid-glass` (`FlexLiquidGlass.aex`), `flex-masker` (`FlexMasker.aex`), `flex-mosaic-max` (`FlexMosaicMAX.aex`), `flex-grid` (`FlexGrid.aex`), `flex-glow` (`FlexGlow.aex`), and `flex-command-console` (`FlexSwitcher.aex`).
- **Destination:** `%ProgramFiles%\Adobe\Common\Plug-ins\7.0\MediaCore\Flex Plugins` (`default_mediacore_flex_plugins_dir()`).
- **Permissions / UAC Behavior:** Writing into `%ProgramFiles%\Adobe\Common\Plug-ins\7.0\MediaCore` requires writable ACLs (already probed read-only and optionally elevated via `icacls` on the `Permissions` screen in `permissions.rs`).
- **Nemitrix Exception:** `flex-nemitrix` is a `Suite` entry requiring an external `FlexNemitrixLicense.exe` / `NMX-` activation contract whose CLI/server protocol is undocumented (`Blocked`).
- **Authenticity / Policy Gap in Reference vs Clean Room:** Clean-room production rules reject unverified direct downloads and require `FPM-MANIFEST-V1` ECDSA P-256 signed manifests, approved HTTPS hosts, exact SHA-256 hashes, and verified receipts (`PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64 = None`, `PRODUCTION_APPROVED_RELEASE_HOSTS = &[]`).

---

## 2. Existing Implementation Classification

| Feature | Classification | Existing Implementation | Gap Remaining for Day 3 |
|---|---|---|---|
| **Native Plugin Catalog (12 entries)** | **COMPLETE** *(Catalog)* / **BLOCKED** *(Prod metadata)* | `NATIVE_PLUGIN_CATALOG` in `native_plugins.rs:72-301` validates IDs, `.aex` filenames, and fails closed (`SignedManifestPending`, `UnavailableUnresolvedSource`). | External signed release manifests, versions, sizes, and SHA-256 hashes remain unavailable. |
| **MediaCore Read-Only Discovery** | **COMPLETE** *(Basic scan)* / **PARTIAL** *(Receipt & update fields)* | `scan_native_plugins_in_dir` (`native_plugins.rs:607-804`) bounds entries (`256`), depth (`1`), rejects reparse points, checks PE headers, hashes `.aex` files, detects unmanaged `.aex` files, and reads `VERSION.txt`. | Needs per-plugin receipt verification (`InstalledVerified` vs `InstalledInvalidBinary` on tamper), rollback snapshot discovery, MediaCore writability status, acquisition policy status, and update/action-allowance flags without polluting MediaCore with receipt JSONs. |
| **Signed Manifest & HTTPS Staging Engine** | **COMPLETE** *(Engine)* / **BLOCKED** *(Prod keys/hosts)* | `remote_acquisition.rs` validates `AddonSubsystem::NativePlugin` against `NATIVE_PLUGIN_CATALOG` & `.aex` extension, verifies P-256 signature, HTTPS hosts, `/latest/` ban, SHA-256, zip-slip, symlinks, PE validity, and stages under `<root>\verified\`. | Not connected to MediaCore promotion, writability pre-check, lock contention guard, receipt storage, rollback snapshots, or Tauri IPC. Production policy keys/hosts remain unconfigured (`DownloadUnavailable`). |
| **Native Plugin Installation** | **MISSING** *(App wiring)* / **BLOCKED** *(Prod manifests)* | No install orchestrator or IPC exists in `native_plugins.rs` / `commands.rs`. | Implement `install_native_plugin_with_transport_in_roots` (testable via transport injection) and fail-closed `install_native_plugin_in_roots` checking policy, writability, signed manifest, staging, rollback backup, atomic MediaCore promotion, receipt write, and cancellation. |
| **MediaCore Atomic Replacement & Rollback** | **MISSING** | No atomic swap inside `MediaCore\Flex Plugins` or rollback snapshot storage exists. | Implement atomic same-directory temp staging + swap inside MediaCore, preserving prior `.aex` + receipt in validated managed state storage (`native_plugins_state\rollback\<id>\prev\`), restoring automatically on swap/verification failure, and supporting confirmed rollback IPC. |
| **Native Plugin Update & Removal** | **MISSING** | No update comparison, confirmed removal, or receipt-checked deletion exists. | Implement version comparison + update allowance, confirmed removal checking receipt & MediaCore containment (refusing unreceipted user-placed `.aex` files & reparse points), and abandoned staging cleanup. |
| **Frontend UI & IPC Integration** | **PARTIAL** | `NativePluginsSection` + `commands::scan_native_plugins` support read-only Refresh/Retry (`tests/milestone6Ui.test.mjs` Test #9 enforces read-only when action props omitted). | Add Tauri IPC commands + TypeScript wrappers, writability & policy notices, verified badges, Install / Update / Rollback / Remove / Cancel buttons, confirmation modals, `ProgressBar`, duplicate-click guard, and auto-refresh. |
| **Flex Nemitrix (`NMX-`) Suite Activation** | **BLOCKED** | `requires_license_key: true`, `aex_filename: None`. | Remains blocked until `FlexNemitrixLicense.exe` CLI / license API contract and exact `.aex` suite inventory exist. |

---

## 3. Clean-Room Storage & Safety Design for Day 3

- **Zero MediaCore Metadata Pollution:** Adobe After Effects and Premiere Pro scan `%ProgramFiles%\Adobe\Common\Plug-ins\7.0\MediaCore\Flex Plugins`. Therefore, Flex PM staging (`acq_stage/`), active receipts (`receipts/<plugin_id>.json`), and rollback snapshots (`rollback/<plugin_id>/prev/`) MUST live inside application-owned managed storage (`%LOCALAPPDATA%\com.independent.flexproductmanager\native_plugins_state\`), keeping `MediaCore\Flex Plugins` strictly to clean `.aex` files (and honoring Day 1's `scan_native_plugins_in_dir` invariant that `.fpm_plugin_receipt.json` is not written into MediaCore).
- **Protected Modules Unmodified:** `helper_binaries.rs`, `media_subtitles.rs`, `model_manager.rs`, `python_environment.rs`, `stt_provisioning.rs`, `cep_deploy.rs`, `catalog.rs`, `licensing.rs`, `permissions.rs`.

# Day 2 — Existing Helper Binaries Gap Report

**Date:** 2026-12-18  
**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Scope Inspected:** `FINAL_PARITY_MASTER_MATRIX.md`, `DAY_1_*.md`, `MILESTONE_6_ADDONS_EXPANSION_PLAN.md`, `MILESTONE_6_STEP_3_REPORT.md`, `src-tauri/src/{helper_binaries.rs,remote_acquisition.rs,media_subtitles.rs,commands.rs,lib.rs,models.rs}`, `src/{App.tsx,screens/AddonsScreen.tsx,components/Milestone6DiscoverySections.tsx,services/ipc.ts,types/app.ts,utils/milestone6Ui.ts}`, and `tests/milestone6Ui.test.mjs`.

---

## 1. Reference 3.0.4 Helper Binaries Observations

From static inspection of `Flex-Product-Manager-3.0.4-Windows-x64 (1).exe` documented in `MILESTONE_6_ADDONS_EXPANSION_PLAN.md` (§2.C, §3.3) and `PHASE_4B_FEATURE_PARITY_ROADMAP.md` (§1):
- **3 Managed Helpers:** `bin:ffmpeg` (`ffmpeg.exe`, *"audio extraction for captions / transcode after download"*), `bin:yt-dlp` (`yt-dlp.exe`, *"media downloader behind Editor / Reference tab"*), and `bin:deno` (`deno.exe`, *"JS runtime yt-dlp needs for YouTube extraction"*).
- **Storage & Lifecycle:** Stored under a dedicated helper directory (`flex_gui_bin` in 3.0.4; `%LOCALAPPDATA%\com.independent.flexproductmanager\tools\` in clean-room design) with version probing, install/update, removal, progress feedback, and error logging.
- **Reference Security Defect Rejected by Clean-Room Architecture:** 3.0.4 embeds floating `/releases/latest/download/` URLs (`yt-dlp`, `deno`) and an unhashed `ffmpeg-static` b5.0.1 URL without embedded SHA-256 digests (`MILESTONE_6_ADDONS_EXPANSION_PLAN.md:86`). Our clean-room security policy enforces HTTPS allowlists, P-256 signed manifests (`FPM-MANIFEST-V1`), rejection of `/latest/` URLs, and exact SHA-256 verification before promotion.

---

## 2. Current Implementation Classification

| Feature | Classification | Existing Implementation | Gap Remaining for Day 2 |
|---|---|---|---|
| **Helper Catalog (`bin:ffmpeg`, `bin:yt-dlp`, `bin:deno`)** | **COMPLETE** *(Catalog)* / **BLOCKED** *(Release metadata)* | `HELPER_BINARY_CATALOG` in `helper_binaries.rs:56-111` defines all 3 entries, executable filenames, fixed version args, and unresolved metadata (`source_url: None`, `expected_sha256: None`). | Production URLs, versions, sizes, and SHA-256 checksums remain unavailable (`SignedManifestPending`). |
| **Helper Discovery & PE/Version Probe** | **COMPLETE** *(Basic scan)* / **PARTIAL** *(Receipt/update fields)* | `scan_helper_binaries_in_root` (`helper_binaries.rs:295-480`) scans `<tools_root>`, blocks reparse points/symlinks, checks `inspect_pe_file_readonly`, computes SHA-256, and probes bounded `-version`/`--version`. | Does not validate `.fpm_helper_receipt.json`, cannot distinguish `InstalledVerified` vs `InstalledUnverified`, and lacks `installed_version`, `latest_verified_version`, `update_available`, `rollback_available`, `blocked_reason`, and action-allowance flags. |
| **Signed Manifest & HTTPS Staging Engine** | **COMPLETE** *(Engine)* / **BLOCKED** *(Prod keys/hosts)* | `remote_acquisition.rs` implements `FPM-MANIFEST-V1` ECDSA P-256 verification, HTTPS host allowlisting, `/latest/` rejection, `WinHttpStreamTransport` streaming, SHA-256/size verification, zip-slip/symlink checks, PE check, `.fpm_acquisition_receipt.json`, and `StagingWorkspaceGuard`. | Not wired to `helper_binaries.rs` live promotion (`tools/<slug>/`), rollback snapshot preservation, `commands.rs`, or `lib.rs`. `PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64` and `PRODUCTION_APPROVED_RELEASE_HOSTS` remain `None` / `&[]`. |
| **FFmpeg / Helper Install & Update Lifecycle** | **MISSING** *(App wiring)* / **BLOCKED** *(Prod manifests)* | `acquire_production_addon_with_manifest` exists in `remote_acquisition.rs:1534` (unwired) and fails closed with `DownloadUnavailable`. | Add helper install/update coordinator with signed manifest ingestion (fail-closed in prod when policy unconfigured; fully testable via transport injection), atomic live swap into `tools/<slug>/`, previous-version rollback preservation (`.rollback/<slug>/prev`), post-install probe, concurrency lock (`helper:<id>`), and `PythonOperationRegistry` cancellation. |
| **Helper Binary Rollback** | **MISSING** | Only `.backup.*` temporary staging recovery exists inside `remote_acquisition.rs` for `verified/` directory swaps. | Explicit snapshot of prior live `<tools_root>/<slug>/` before promotion + automatic restore on failed promotion/post-probe + confirmed rollback IPC. |
| **Helper Binary Removal** | **MISSING** | No removal function or IPC command exists for `helper_binaries.rs`. | Confirmed (`confirmed: true`) removal inside canonical `<tools_root>` removing live `<slug>/` / loose `<exe>` and rollback snapshot via `remove_dir_no_follow`, rejecting reparse points and unconfirmed requests. |
| **Day 1 FFmpeg Integration** | **PARTIAL** | `media_subtitles::resolve_managed_ffmpeg_status` calls `scan_helper_binaries_in_root`, blocking `NotInstalled` / `InstalledInvalidBinary` / `ProbeTimedOut`. | Connect verified receipt state (`InstalledVerified` vs tampered/corrupt receipt blocked before `ffmpeg.exe` launch), and test missing, invalid, tampered-receipt, and verified FFmpeg paths end-to-end against `extract_audio_from_managed_ffmpeg`. |
| **Frontend Helper Binaries UI & IPC** | **PARTIAL** | `HelperBinariesSection.tsx` & `commands::scan_helper_binaries` support read-only Refresh/Retry only (`milestone6Ui.test.mjs` Test #9 enforces read-only when action props omitted). | Add policy status + Install / Update / Remove (modal-confirmed) / Rollback / Cancel buttons, live `ProgressBar` (`pm-progress`), duplicate/conflict disabling, error display, last operation outcome, and auto readiness refresh for both Helper Binaries and Day 1 Media Workflow. |

---

## 3. Modules Preserved Without Duplication

- **Reuse directly:** `remote_acquisition::{acquire_with_signed_manifest_and_transport_in_root, acquire_production_addon_with_manifest, production_acquisition_policy_status, parse_signed_manifest_json}`, `python_environment::{ManagedResourceLock, remove_dir_no_follow, compute_file_sha256, check_existing_tree_reparse_free}`, `commands::{PythonOperationRegistry, MonotonicProgressBridge}`, and `storage::{inspect_pe_file_readonly, canonicalize_existing_or_ancestor}`.
- **Do not modify:** `catalog.rs`, `licensing.rs`, `cep_deploy.rs`, `python_manager.rs`, `python_environment.rs`, `python_packages.rs`, `model_manager.rs`, `stt_provisioning.rs`, `diagnostics.rs`, `permissions.rs`, `Sidebar.tsx`, `StatusBar.tsx`, `LogDrawer.tsx`.

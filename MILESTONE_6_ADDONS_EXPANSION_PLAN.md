# Milestone 6 – Step 0: Add-ons Expansion Architecture Audit & Implementation Plan

**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Reference Binary (Read-Only Static Inspection Only):** `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe`  
**Scope:** Investigation and architecture planning only. Zero application source code, frontend, test, dependency, registry, ACL, UAC, REA repository, or reference binary modifications were performed.

---

## 1. Existing Implementation Audit

An audit of Milestones 1–5 in `C:\Users\Admin\Downloads\flex-product-manager` shows substantial production infrastructure that Milestone 6 can reuse directly rather than reimplementing.

| Area | Existing File(s) | Key Existing Primitives & Patterns | Reusability & Boundary Notes for Milestone 6 |
| --- | --- | --- | --- |
| **Managed Path & Storage Security** | `src-tauri/src/storage.rs` | `validate_windows_local_path`, `canonicalize_existing_or_ancestor`, `strip_verbatim_disk_prefix`, `is_windows_reserved_name`, `resolve_system_executable`, `export_config_backup_checked`, `restore_config_backup` | Reuse for all Windows path validation, UNC/device prefix rejection, reserved-name blocking, and anchored system executable lookups (`icacls.exe`, `powershell.exe`, `reg.exe`, `where.exe`). Keep `AppSettings` backward-compatible. |
| **Local `.zip` Packages & Legacy Cache Visibility** | `src-tauri/src/addons.rs` | `MAX_ZIP_ENTRIES` (`2000`), `MAX_ZIP_ENTRY_BYTES` (`64 MB`), `MAX_ZIP_UNCOMPRESSED_BYTES` (`256 MB`), `MAX_MANIFEST_BYTES` (`256 KB`), `validate_package_id`, `copy_bounded_stream`, `validate_entry_safety`, single-handle anti-TOCTOU validation, `inspect_cache_dirs`, `scan_addons_inventory` | Reuse ZIP slip, Unix symlink rejection, and bounded decompression streaming for zipped `.aex` plug-in archives and zipped helper binaries (`deno`, Windows plug-in archives). Note `.zip` streaming caps (e.g., `64 MB`/`256 MB`) may need size-profile parameterization for larger native plug-in suites or app installers. |
| **Model Download Engine, Staging, Locking & Catalog** | `src-tauri/src/model_manager.rs` | `ModelOperationLock` (wraps `ManagedResourceLock`), `ModelStagingWorkspace`, `WinHttpStreamTransport`, `validate_model_download_url`, `validate_redirect_target`, incremental SHA-256 + byte verification, HTTP `Range` + `ETag`/`Last-Modified` resume validation, atomic commit + `.fpm_model_receipt.json`, `sanitize_model_url_for_log`, `sanitize_model_log_text`, fail-closed unresolved `CATALOG_MODELS` | Directly reusable HTTPS/WinHTTP streaming engine, redirect validator, URL/log sanitizer, and lock/staging/atomic-promotion state machine. **Critical trust difference:** Milestone 5 treats models as passive data files (`onnx`, `.pt`, diffusers weights), whereas Milestone 6 handles **executable PE binaries** (`.aex`, `.exe`, installers) and **PyPI packages**, requiring stricter code-signing / manifest-signature / allowlist checks before execution or promotion. |
| **Python Environments & Pip Runner** | `src-tauri/src/python_manager.rs`, `src-tauri/src/python_environment.rs`, `src-tauri/src/python_packages.rs` | `ManagedResourceLock`, `check_ancestors_and_self_reparse_free`, `check_existing_tree_reparse_free`, `remove_dir_no_follow`, `check_available_disk_space`, `create_environment_from_interpreter_in_root`, isolated `pip` runner with `CREATE_NO_WINDOW`, bounded stdout/stderr, `sanitize_pip_log_line`, timeouts, `AtomicBool` cancellation, `FEATURE_MODULES` (11 modules) / `FEATURE_GROUPS` (4 groups) | **Core foundation for STT Engines.** Avoid creating a second Python venv manager or pip executor. Extend allowlisted module tables and add purpose-tagged isolated STT environments on top of `python_environment.rs` + `python_packages.rs`. |
| **Shared Folder ACLs & CSXS Permissions** | `src-tauri/src/permissions.rs` | `shared_folder_targets()` already includes `"mediacore"` → `%ProgramFiles%\Adobe\Common\Plug-ins\7.0\MediaCore`; `inspect_folder_access`, `validate_acl_target_path`, `request_shared_folder_acl_elevation` (`icacls <path> /grant *S-1-5-32-545:(OI)(CI)M /T /C` via confirmation-gated `powershell.exe -Verb RunAs`), `open_windows_privacy_settings` | Reuse `shared_folder_targets()` and read-only folder writability inspection for MediaCore before attempting shared plug-in deployment. Preserve strict confirmation gating and avoid automatic UAC prompts. |
| **CEP Deployment, Receipts & Quarantine** | `src-tauri/src/cep_deploy.rs`, `src-tauri/src/panels.rs` | Per-file SHA-256 receipts (`.fpm_receipt.json`), `FPM-PKG-V1` ECDSA P-256 package signatures, rollback snapshot retention (`cep-rollbacks`), quarantine + restore with hash verification, `is_metadata_reparse_point` | Reuse the atomic swap + previous-version rollback snapshot + per-file hash receipt + P-256 manifest verification design for `.aex` native plug-ins inside MediaCore. |
| **Catalog, Device Binding, Crypto & Licensing** | `src-tauri/src/catalog.rs`, `src-tauri/src/device.rs`, `src-tauri/src/crypto_p256.rs`, `src-tauri/src/licensing.rs`, `src-tauri/src/api_client.rs` | Hardware-bound device hash (`MachineGuid` → SHA-256, never logged raw), native Windows CNG ECDSA P-256 verification (`bcrypt.dll`), `OfflineLeaseRecord` (`lease.json` + monotonic `lease_clock.json`), `validate_api_base_url`, WinHTTP/loopback API client, `validate_license_key_format` | Provides existing clean-room cryptography, lease persistence, and API URL allowlisting. Note `validate_license_key_format` already accepts `NMX-XXXX-XXXX-XXXX`-shaped keys (8–64 uppercase alphanumeric + hyphens), though Nemitrix server/helper contract remains distinct and unverified. |
| **IPC Registry, Cancellation & Progress Events** | `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/models.rs` | `PythonOperationRegistry` (shared registry supporting `register_targeted_operation`, per-operation `AtomicBool` cancellation, duplicate target prevention, stale cancellation isolation), `MonotonicProgressBridge`, `BackendProgressEvent` (`pm-progress`), `BackendLogEvent` (`pm-log`), `spawn_blocking` pattern, typed `PythonCommandError` | **Do not duplicate.** Reuse `PythonOperationRegistry`, `MonotonicProgressBridge`, and `pm-progress` (with distinct target prefixes such as `plugin:`, `app:`, `helper:`, `stt:`, `nemitrix:`) across all Milestone 6 async operations. |
| **Frontend Screens & Wrappers** | `src/screens/AddonsScreen.tsx`, `src/components/ModelManagementSection.tsx`, `src/components/PythonRuntimesSection.tsx`, `src/services/ipc.ts`, `src/types/app.ts`, `src/data/mockData.ts` | `AddonsScreen` filter tabs (`All`, `local_models`, `packages`, `caches`, `runtimes`), `ModelManagementSection` (16 unresolved catalog entries, staging cleanup/delete confirmations, operation-ID-isolated `pm-progress`), `PythonRuntimesSection`, typed `ipc.ts` wrappers | Preserve existing tabs and Milestone 1–5 components. Add dedicated sections/tabs cleanly (`Adobe Plug-ins`, `Companion Apps`, `Helper Binaries`, `STT Engines`, and `Nemitrix Activation` panel) sharing the dark UI tokens, inline progress bars, and explicit confirmation modals. Note `mockData.ts` contains incomplete mock arrays (11 plug-ins, 11 apps) for browser/preview fallback only. |

---

## 2. Exact Remaining Reference Feature Inventory

From static inspection of `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe` (`.rdata` catalog tables and command strings) and workspace parity docs (`PHASE_4B_FEATURE_PARITY_ROADMAP.md`, `src/data/mockData.ts`), the remaining Add-ons scope breaks into five distinct subsystems:

### A. Adobe Native Plug-ins (12 Reference `.aex` Entries)

- **Installation Directory:** `C:\Program Files\Adobe\Common\Plug-ins\7.0\MediaCore\Flex Plugins` (Windows MediaCore shared plug-in path; macOS counterpart strings reference `/Library/Application Support/Adobe/Common/Plug-ins/7.0/MediaCore/Flex Plugins` with `.plugin` / `.bundle`).
- **Complete 12-Entry Reference List (Statically Recovered from Reference Binary `.rdata`):**
  1. `flex-preview` — **Flex Preview** (`FlexPreview.aex`, `single`, associated feature: `Flex GUI Pro › FX & ADV RIGS › Force Preview Render`)
  2. `flex-particles` — **Flex Particle Simulator** (`FlexParticleSimulator.aex`, associated feature: `Flex GUI Pro › FX & ADV RIGS › Particle Simulator`)
  3. `flex-studio-effect` — **Flex STUDIO** (`FlexStudio.aex`, associated feature: `Flex GUI Pro › FX & ADV RIGS › Flex Studio`, `"No key needed"`)
  4. `flex-studio-warp` — **Flex Studio Warp** (`FlexStudioWarp.aex`, associated feature: `Flex Studio › tracking`, `"Beta · no key needed"`) — *Note: omitted from `src/data/mockData.ts`, which only had 11 plug-in entries.*
  5. `flex-nemitrix` — **Flex Nemitrix** (`suite`, `"600+ GPU effects and transitions for After Effects & Premiere Pro"`, `"Needs a key"`, info page `https://www.captureflex.in/flex-nemitrix`)
  6. `flex-wheel` — **Flex Wheel** (`FlexWheel.aex`, `manual`, info page `https://www.captureflex.in/flex-wheel`)
  7. `flex-liquid-glass` — **Flex Liquid Glass** (`FlexLiquidGlass.aex`)
  8. `flex-masker` — **Flex Masker** (`FlexMasker.aex`)
  9. `flex-mosaic-max` — **Flex Mosaic MAX** (`FlexMosaicMAX.aex`)
  10. `flex-grid` — **Flex Grid** (`FlexGrid.aex`, associated feature: `Flex GUI Pro › Shape Tools › Flex Grid`)
  11. `flex-glow` — **Flex Glow** (`FlexGlow.aex`)
  12. `flex-command-console` — **Flex Command Console** (`FlexSwitcher.aex`, `"Also gives Flex GUI Pro its global shortcuts"`)
- **Lifecycle Requirements:**
  - Read-only MediaCore directory & `.aex` scan (installed flag, PE file existence/size/mtime/SHA-256, `VERSION.txt` or clean-room `.fpm_plugin_receipt.json` inspection; note raw `.aex` binaries without clean-room receipts must be classified as `"installed_unverified"` rather than `"verified"`).
  - Install / update via signed manifest + verified SHA-256 ZIP or `.aex` extraction, staging, optional `VERSION.txt` / `.fpm_plugin_receipt.json`, atomic swap + previous-version rollback backup.
  - Safe removal & rollback with explicit user confirmation and containment checks inside `MediaCore\Flex Plugins`.
  - **User vs. Shared Permission Boundary:** Unlike CEP panels (which have per-user `%APPDATA%\Adobe\CEP\extensions`), standard Adobe MediaCore on Windows lives under `%ProgramFiles%\Adobe\Common\Plug-ins\7.0\MediaCore` (shared system location requiring writable ACL or UAC elevation to write; `permissions.rs` already models `"mediacore"`). Adobe custom per-user plug-in paths are NOT standard Adobe MediaCore defaults; therefore, shared-directory writes MUST require writability pre-check + explicit user confirmation (and separate UAC grant flow if non-writable), never silent elevation.

### B. Companion Flex Applications (12 Reference Desktop App Entries)

- **Complete 12-Entry Reference List (Statically Recovered from Reference Binary `.rdata`):**
  1. `flex-maps` — **Flex Maps (Beta)** (`MapRigs.exe`, relation: `Flex GUI Pro › Map Rigs`)
  2. `flex-studio` — **Flex Studio (Beta)** (`Flex Studio.exe`, relation: `Flex GUI Pro & Flex ULTIMATE › Flex Studio`)
  3. `flexbrowser` — **FlexBrowser** (`FlexBrowser.exe`, relation: `"Free"`, `"Flex panels open pages in it"`)
  4. `flex-downloader` — **Flex Downloader** (`Flex Downloader.exe`)
  5. `flex-disk-analyzer` — **Flex Disk Analyzer** (`Flex Disk Analyzer.exe`)
  6. `flex-console` — **Flex Console** (`Flex Console.exe`)
  7. `flexhelper` — **FlexHelper** (`FlexHelper.exe`)
  8. `flex-notch` — **Flex Dynamic Notch** (`Flex Dynamic Notch.exe`)
  9. `flex-dial` — **Flex Dial** (`"A radial switcher for windows and apps on macOS"` — macOS-only entry, no Windows `.exe`) — *Note: omitted from `src/data/mockData.ts`, which only had 11 app entries.*
  10. `flex-echo` — **Flex Echo** (`Flex Echo.exe`)
  11. `flex-void` — **Flex VOID** (`Flex VOID.exe`)
  12. `flex-ai` — **Flex AI** (`FlexAI.exe`)
- **Discovery, Lifecycle & Execution Safety Requirements:**
  - Read-only discovery across canonical allowlisted install roots (`%ProgramFiles%`, `%ProgramFiles(x86)%`, `%LOCALAPPDATA%\Programs`) and read-only Uninstall registry keys mapped strictly to the 12 allowlisted exact executable names (`MapRigs.exe`, etc.) — **never** executing arbitrary registry-discovered paths without canonicalization, reparse checks, PE `.exe` verification, and exact filename allowlist checks.
  - Version inspection via Win32 PE `VS_FIXEDFILEINFO` / `VERSION.txt` / `.fpm_app_receipt.json` (read-only, without executing the companion binary).
  - Install / update via verified HTTPS installer or zip + SHA-256 + Authenticode/P-256 signature verification; note GUI setup `.exe` installers (e.g., NSIS/Inno setups for companion apps) differ from raw `.zip` drops and require explicit user confirmation before launching any downloaded installer (or saving verified installer to Downloads/staging without auto-executing unconfirmed installers).
  - Safe process launch (`app_open`): launch only allowlisted, validated installed executables using Rust `Command::new(&verified_exe_path)` or `ShellExecuteW` without shell interpolation (`cmd.exe /c` forbidden), no arbitrary user-supplied CLI arguments, and reparse-free containment.
  - Uninstall workflow: clean-room managed `.zip` apps removed cleanly from managed app folder with receipt check + confirmation; third-party/setup-installed apps routed only to verified Windows Uninstall mechanisms with explicit confirmation (never silent registry deletion or arbitrary `UninstallString` shell execution).

### C. Helper Binaries (3 Reference CLI Tools)

- **Reference Entries (Statically Recovered from Reference Binary `.rdata`):**
  1. `bin:ffmpeg` — **FFmpeg** (`ffmpeg.exe`), purpose: audio extraction for captions / transcode after download; reference binary directory hint `flex_gui_bin`.
  2. `bin:yt-dlp` — **yt-dlp** (`yt-dlp.exe`), purpose: media downloader behind Editor / Reference tab.
  3. `bin:deno` — **Deno** (`deno.exe`), purpose: JS runtime `yt-dlp` needs for YouTube extraction (`deno-x86_64-pc-windows-msvc.zip`).
- **Requirements:**
  - Managed installation inside `%LOCALAPPDATA%\com.independent.flexproductmanager\tools\` (avoiding polluting user `PATH` or touching external caches implicitly).
  - Version detection via bounded, `CREATE_NO_WINDOW`, fixed-arg read-only probes (`ffmpeg -version`, `yt-dlp --version`, `deno --version`) only on verified, canonicalized binaries inside the managed root.
  - Executable validation (PE32+ file check, non-reparse, SHA-256 verification before promotion, Authenticode/signature check where publisher signs).
  - Safe removal & update gated by explicit confirmation and lock ownership.
  - **Security Gap in Reference:** Reference binary embeds mutable floating `/releases/latest/download/` URLs (`yt-dlp`, `deno`) and an `ffmpeg-static` b5.0.1 URL without embedded SHA-256 pins. Clean-room production design **must not** download unpinned `:latest` binaries without either pinned checksums or a signed release manifest providing `{url, version, sha256, size_bytes}`.

### D. STT Engines (5 Reference Speech-to-Text Engines)

- **Reference Entries (Statically Recovered from Reference Binary `.rdata` & `mockData.ts`):**
  1. `qwen3-asr` — **Qwen3-ASR 0.6B** (Alibaba, repos `Qwen/Qwen3-ASR-0.6B`, `Qwen/Qwen3-ForcedAligner-0.6B`)
  2. `moonshine` — **Moonshine Medium** (Moonshine AI)
  3. `canary` — **NVIDIA Canary 1B v2** (NVIDIA, repo `nvidia/canary-1b-v2`)
  4. `indicconformer` — **AI4Bharat IndicConformer 600M** (AI4Bharat, gated repo `ai4bharat/indic-conformer-600m-multilingual`)
  5. `sravaani` — **SraVaani 1.0** (IISc · ARTPARK, gated repo `ARTPARK-IISc/SraVaani-1.0`)
- **Reference Implementation Evidence vs. Missing Implementation:**
  - Reference binary statically mentions `flex_stt_engines.py` (`--engine`, `--prefetch`), `stt_engines.json`, `hf_token.txt`, `HF_HOME`, `FLEX_MOONSHINE_CACHE`, `HF_TOKEN`, `HUGGING_FACE_HUB_TOKEN`, `moonshine-voice`, `qwen-asr==0.0.6`, `transformers==4.57.6`, `accelerate==1.12.0`, `onnxruntime==1.20.1`, `onnx==1.20.1`, `torch`, `torchaudio`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub`.
  - Clean-room repository currently has **no** `flex_stt_engines.py`, no `stt_engines.json` provisioning code, and no STT-specific venv provisioning.
  - **Scope & Safety Requirements:** Isolate each STT engine (or compatible stack) in a managed Python venv via `python_environment.rs`, pin/verify packages before pip install, isolate downloaded weights into managed/configured STT directories, enforce explicit user consent before prefetching multi-GB model weights, and treat gated Hugging Face models (`indicconformer`, `sravaani`) as **unavailable until an approved credential-storage and gated-HF decision is made** (never plaintext `hf_token.txt`; never auto-enable token storage without user approval).

### E. Nemitrix Activation

- **Documented Reference Evidence:**
  - `flex-nemitrix` catalog card states `"Needs a key"` and `https://www.captureflex.in/flex-nemitrix`.
  - Reference binary command string table lists `nemitrix_activate`, and `.rdata` adjacent strings contain `FlexNemitrixLicense.exe`, `Tools`, `"Flex Nemitrix license tool not found. Install or update Flex Nemitrix first."`, `"activate"`, `"Activation failed."`, `"Flex Nemitrix activated."`, `"Enter your Flex Nemitrix key (starts with NMX-)."`, `"License tool error: "`.
- **Key Architectural Finding:**
  - Even in the reference `3.0.4` binary, the Desktop Manager itself does **not** directly validate `NMX-...` keys offline or embed Nemitrix server endpoints; it checks for an installed `FlexNemitrixLicense.exe` inside the installed Nemitrix `Tools` directory and delegates CLI activation to that external executable (`activate` + key).
  - Exact CLI flags, stdin/stdout JSON contract, exit codes, HTTP license endpoints, cryptographic envelope, and local license file format inside `FlexNemitrixLicense.exe` are **unknown / external**.
  - Clean-room Milestone 6 must **never** fabricate `NMX-` validation algorithms, private endpoints, or synthetic success responses. It must stay strictly fail-closed until either the external server API contract is specified (reusing `licensing.rs` + `api_client.rs`) or an official signed `FlexNemitrixLicense.exe` CLI specification is supplied.

---

## 3. Evidence Ledger and Unresolved Metadata

Every catalog entry and subsystem detail is classified strictly against observed evidence:
- **Ref Confirmed:** Observed in `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe` `.rdata` or verified parity docs.
- **Clean-Room Impl:** Already implemented and tested in `C:\Users\Admin\Downloads\flex-product-manager`.
- **Missing Impl:** Not yet implemented in `flex-product-manager`.
- **Unresolved Metadata:** Official version / URL / size / SHA-256 / package entry / license contract missing or partially absent.
- **External API Dep:** Depends on external HTTP feed, Hugging Face API, PyPI, or licensing endpoint.
- **Security-Sensitive:** Executes native/Python code, alters `Program Files` ACLs, launches external installers/apps, or handles credentials.

### 3.1 Adobe Native Plug-ins (12 Entries)

| ID | Ref Confirmed Metadata | Unresolved Metadata | Status & Dependencies |
| --- | --- | --- | --- |
| `flex-preview` | Name `Flex Preview`, `.aex` `FlexPreview.aex`, `single` | Version, download URL, archive internal layout, expected SHA-256, byte size, signature | **Missing Impl**, **Unresolved Metadata**, **External API Dep** (release manifest), **Security-Sensitive** (native `.aex` under MediaCore) |
| `flex-particles` | Name `Flex Particle Simulator`, `FlexParticleSimulator.aex` | Version, download URL, expected SHA-256, byte size, signature | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-studio-effect` | Name `Flex STUDIO`, `FlexStudio.aex`, `"No key needed"` | Version, download URL, expected SHA-256, byte size, signature | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-studio-warp` | Name `Flex Studio Warp`, `FlexStudioWarp.aex`, `"Beta · no key needed"` | Version, download URL, expected SHA-256, byte size, signature *(also missing in `mockData.ts`)* | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-nemitrix` | Name `Flex Nemitrix`, `suite`, `Needs a key`, info URL `https://www.captureflex.in/flex-nemitrix`, feed hint `.../flex-nemitrix/latest.json` | Exact `.aex` / installer list, version, Windows payload SHA-256, byte size, `latest.json` schema, signature | **Missing Impl**, **Unresolved Metadata**, **External API Dep** (Cloudflare Worker manifest), **Security-Sensitive** (installer/suite + Nemitrix tool) |
| `flex-wheel` | Name `Flex Wheel`, `FlexWheel.aex`, `manual`, ref `v2.0.0`, zip path suffix `Flex-Wheel-2.0.0-Windows.zip` + 64-hex string in ref `.rdata` | Whether ref URL/hash is authoritative for current clean-room upstream, internal archive layout of Windows `.zip`, Authenticode/manifest signature | **Missing Impl**, **Unresolved Metadata** (unverified publisher trust/current feed), **External API Dep**, **Security-Sensitive** |
| `flex-liquid-glass` | Name `Flex Liquid Glass`, `FlexLiquidGlass.aex`, ref `v2.0.0`, GitHub path suffix, entry path `.../Windows/FlexLiquidGlass.aex` + 64-hex string | Authoritative signed manifest / SHA-256 confirmation for clean-room distribution, byte size | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-masker` | Name `Flex Masker`, `FlexMasker.aex`, ref `1.2`, entry `.../Windows/FlexMasker.aex` + 64-hex string | Authoritative signed manifest confirmation, byte size, publisher Authenticode expectation | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-mosaic-max` | Name `Flex Mosaic MAX`, `FlexMosaicMAX.aex`, ref `1.1.0`, entry `.../Windows/FlexMosaicMAX.aex` + 64-hex string | Authoritative signed manifest confirmation, byte size | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-grid` | Name `Flex Grid`, `FlexGrid.aex`, ref `1.3.0`, entry `Flex Grid 1.3.0/Windows-FlexGrid.aex` + 64-hex string | Authoritative signed manifest confirmation, byte size | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-glow` | Name `Flex Glow`, `FlexGlow.aex`, ref `1.1`, ref strings contain `.aex` URL + 2 64-hex strings | Which 64-hex hash maps to `.aex` vs macOS `.plugin.zip`, signed manifest confirmation, byte size | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-command-console` | Name `Flex Command Console`, `FlexSwitcher.aex`, ref `2.7` + 64-hex string | Exact Windows `.aex` archive member subpath, signed manifest confirmation, byte size | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |

### 3.2 Companion Flex Applications (12 Entries)

| ID | Ref Confirmed Metadata | Unresolved Metadata | Status & Dependencies |
| --- | --- | --- | --- |
| `flex-maps` | `Flex Maps (Beta)`, `MapRigs.exe` | Version, installer URL, SHA-256, byte size, default install dir | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** (app download/launch) |
| `flex-studio` | `Flex Studio (Beta)`, `Flex Studio.exe` | Version, installer URL, SHA-256, byte size, default install dir | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flexbrowser` | `FlexBrowser`, `FlexBrowser.exe`, `Free` | Version, installer URL, SHA-256, byte size, default install dir | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-downloader` | `Flex Downloader`, `Flex Downloader.exe`, ref `2.1.0`, `win-x64` setup filename + 64-hex string, GitHub base path hint | Exact full asset URL composition, upstream manifest signature, byte size, default install dir & uninstaller | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-disk-analyzer` | `Flex Disk Analyzer`, `Flex Disk Analyzer.exe`, ref `1.1.0`, `Windows-x64-Setup.exe` + 64-hex string, GitHub base path hint | Exact asset URL, upstream manifest signature, byte size, default install dir & uninstaller | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-console` | `Flex Console`, `Flex Console.exe` | Version, installer/zip URL (`flex-native/latest.json`?), SHA-256, byte size, install dir | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flexhelper` | `FlexHelper`, `FlexHelper.exe` | Version, download URL, SHA-256, byte size, install dir | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-notch` | `Flex Dynamic Notch`, `Flex Dynamic Notch.exe` | Version, download URL, SHA-256, byte size, install dir | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-dial` | `Flex Dial`, macOS-only radial switcher *(missing in `mockData.ts`)* | N/A on Windows (must explicitly display `macOS only / Unsupported on Windows` without Windows download/launch) | **Missing Impl**, **Unresolved Metadata** (OS constraint confirmed) |
| `flex-echo` | `Flex Echo`, `Flex Echo.exe` | Version, download URL, SHA-256, byte size, install dir | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-void` | `Flex VOID`, `Flex VOID.exe` | Version, download URL, SHA-256, byte size, install dir | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `flex-ai` | `Flex AI`, `FlexAI.exe` | Version, download URL, SHA-256, byte size, install dir | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |

### 3.3 Helper Binaries (3 Entries)

| ID | Ref Confirmed Metadata | Unresolved Metadata | Status & Dependencies |
| --- | --- | --- | --- |
| `bin:ffmpeg` | `FFmpeg`, `ffmpeg.exe`, ref URL hint `github.com/eugeneware/ffmpeg-static/releases/download/b5.0.1/win32-x64` | Pinned release filename/extension, expected SHA-256, byte size, Authenticode trust status | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** (executes downloaded PE binary) |
| `bin:yt-dlp` | `yt-dlp`, `yt-dlp.exe`, ref base `github.com/yt-dlp/yt-dlp/releases/latest/download/` | **Pinned** versioned URL (unpinned `/latest/` is unsafe without signed checksum feed!), official `SHA2-256SUMS` verification workflow, byte size | **Missing Impl**, **Unresolved Metadata**, **External API Dep** (`GitHub` + `objects.githubusercontent.com` redirect), **Security-Sensitive** |
| `bin:deno` | `Deno`, `deno.exe`, ref zip `github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip` | **Pinned** versioned URL + official `.sha256sum` verification, byte size, zip entry validation | **Missing Impl**, **Unresolved Metadata**, **External API Dep** (`GitHub` + `objects.githubusercontent.com`), **Security-Sensitive** |

### 3.4 STT Engines (5 Entries)

| ID | Ref Confirmed Metadata | Unresolved Metadata | Status & Dependencies |
| --- | --- | --- | --- |
| `qwen3-asr` | `Qwen3-ASR 0.6B` (Alibaba), HF repos `Qwen/Qwen3-ASR-0.6B` & `Qwen/Qwen3-ForcedAligner-0.6B`, static deps include `qwen-asr==0.0.6`, `transformers==4.57.6`, `accelerate==1.12.0` | Exact Python compatibility matrix, CUDA vs CPU torch wheel pin, SHA-256 / LFS commit pins, exact disk budget, `flex_stt_engines.py` CLI schema | **Missing Impl**, **Unresolved Metadata**, **External API Dep** (`PyPI`, `huggingface.co`), **Security-Sensitive** (`pip` + Python script execution + multi-GB model prefetch) |
| `moonshine` | `Moonshine Medium` (Moonshine AI), static dep `moonshine-voice`, cache env `FLEX_MOONSHINE_CACHE` | Exact pinned version (`moonshine-voice`), `onnxruntime`/`onnx` exact matrix, model artifact SHA-256s, prefetch CLI details | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `canary` | `NVIDIA Canary 1B v2` (NVIDIA), HF repo `nvidia/canary-1b-v2` | Exact PyPI packages (`nemo_toolkit` vs clean-room wrapper — not verified!), Python/CUDA requirements, artifact SHA-256s | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** |
| `indicconformer` | `AI4Bharat IndicConformer 600M`, HF repo `ai4bharat/indic-conformer-600m-multilingual`, `gated: true` | Exact PyPI dependency matrix, terms-acceptance verification, secure token storage approval, artifact SHA-256s | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** (gated auth credential + Python execution) |
| `sravaani` | `SraVaani 1.0` (IISc · ARTPARK), HF repo `ARTPARK-IISc/SraVaani-1.0`, `gated: true` | Exact PyPI dependency matrix, terms-acceptance verification, secure token storage approval, artifact SHA-256s | **Missing Impl**, **Unresolved Metadata**, **External API Dep**, **Security-Sensitive** (gated auth credential + Python execution) |

### 3.5 Nemitrix Activation

| Aspect | Ref Confirmed Evidence | Existing Clean-Room Impl | Missing / Unresolved / External |
| --- | --- | --- | --- |
| UI & Key Prefix | Key input expects prefix `NMX-` (`Enter your Flex Nemitrix key (starts with NMX-).`), product `flex-nemitrix`, `Needs a key` | `licensing.rs::validate_license_key_format` accepts uppercase ASCII/digits/hyphens (`8..=64` chars) | Exact Nemitrix segment count/character set (`NMX-XXXX-XXXX-XXXX` vs others) unverified — **Unresolved Metadata** |
| Execution Mechanism | Static strings reference external binary `FlexNemitrixLicense.exe` inside `Tools` (`activate`, `Activation failed.`, `Flex Nemitrix activated.`) | None for Nemitrix (`commands.rs` has `activate_product_license` for clean-room `/v1/licenses/activate` leases only) | **Missing Impl**, **Unresolved Metadata** (CLI args, JSON output, exit codes, executable signature), **External API Dep** (unknown license server behind `FlexNemitrixLicense.exe`), **Security-Sensitive** (spawning external license executable / transmitting secret license key) |

---

## 4. Proposed Architecture

Milestone 6 should be implemented as **five focused Rust domain modules** under `src-tauri/src/` cleanly separated from Milestone 5 (`model_manager.rs`), sharing only genuinely identical transport, locking, progress, crypto, and ZIP/path primitives.

```
commands.rs  (Thin validated Tauri IPC handlers + spawn_blocking + PythonOperationRegistry)
   ├── native_plugins.rs    ──▶ Catalog (12), MediaCore scanner, signed/hashed ZIP/.aex stage, atomic promote + rollback + P-256/Authenticode verify
   ├── companion_apps.rs    ──▶ Catalog (12), read-only safe path/Uninstall discovery, staged installer/zip, allowlisted safe launch
   ├── helper_binaries.rs   ──▶ Catalog (3), managed `tools/` dir, WinHTTP + SHA-256 staging, PE check, bounded `--version` probe
   ├── stt_provisioning.rs  ──▶ Catalog (5), reuses python_environment.rs + python_packages.rs isolated venvs, clean-room prefetch runner
   └── nemitrix_adapter.rs  ──▶ Fail-closed adapter boundary (external signed CLI OR clean-room `/v1/licenses/activate` spec once provided)

Shared Infrastructure Reused (No Duplication):
   • model_manager.rs   : WinHttpStreamTransport, validate_model_download_url, validate_redirect_target, sanitize_model_* helpers
   • python_environment : ManagedResourceLock, reparse checks, remove_dir_no_follow, check_available_disk_space
   • python_packages.rs : Isolated pip runner, bounded log output, sanitize_pip_log_line, AtomicBool cancellation
   • addons.rs / cep_deploy.rs : Bounded ZIP validation, per-file SHA-256 receipt pattern, rollback snapshot pattern
   • crypto_p256.rs     : Windows CNG ECDSA P-256 verification (signed manifests / package authenticity)
   • storage.rs / permissions.rs : Windows local path checks, resolved system executables, `shared_folder_targets()` ("mediacore")
   • commands.rs        : PythonOperationRegistry (targeted operation IDs & isolated cancellation) + MonotonicProgressBridge (`pm-progress`)
```

### 4.1 Component Design Highlights

1. **Signed Manifest & Source Allowlist Model:**
   - Reuse the URL validator from `model_manager.rs` with strict HTTPS-only enforcement and per-subsystem host allowlists (no arbitrary redirects to third-party CDNs unless explicitly allowlisted alongside GitHub CDN `objects.githubusercontent.com` / `release-assets.githubusercontent.com` or approved Cloudflare Worker host).
   - Require a **signed catalog manifest** (verified with `crypto_p256.rs` `FPM-MANIFEST-V1` P-256 envelope or pinned built-in checksums) containing exact version, immutable download URL, `expected_size_bytes`, `expected_sha256`, and expected target relative executable/plug-in subpath. Reject floating `:latest` assets lacking a verifiable digest/manifest.
2. **Authenticity & Verification Before Promotion (`native_plugins`, `companion_apps`, `helper_binaries`):**
   - Unlike AI models, binaries MUST pass:
     1. Exact byte-size + incremental SHA-256 comparison in staging.
     2. Archive validation (`addons.rs` bounded stream + symlink/traversal/reserved-name checks + anti-TOCTOU single handle).
     3. Windows Authenticode verification (`WinVerifyTrust` via clean Windows API wrapper or verified publisher expectation where applicable) **and/or** ECDSA P-256 signed manifest match; unsigned/untrusted executables must be rejected or explicitly flagged if provenance is missing (`InstalledUnverifiedSource` vs `TrustedProvenance` — never upgraded to verified!).
     4. Staging inside `.staging/<op_id>` under `%LOCALAPPDATA%\com.independent.flexproductmanager\...` before atomic promotion.
3. **Cross-Process Locking, Rollback & Receipts:**
   - Use `ManagedResourceLock` (`ExclusiveFileLockHandle`) keyed per resource (`plugin:<id>`, `app:<id>`, `helper:<id>`, `stt:<id>`).
   - Store receipts cleanly:
     - **MediaCore `.aex` Plug-ins:** `.fpm_plugin_receipt.json` inside `MediaCore\Flex Plugins\.receipts\<plugin_id>.json` (avoiding placing stray files inside Adobe's scan tree root where MediaCore inspects subdirectories, or keeping metadata neatly isolated while verifying SHA-256 of the exact `.aex` file) + previous-version snapshot under `%LOCALAPPDATA%\com.independent.flexproductmanager\plugin-rollbacks\<id>\prev\` (mirroring `cep_deploy.rs`).
     - **Helper Binaries:** `%LOCALAPPDATA%\com.independent.flexproductmanager\tools\<tool_id>\` with `.fpm_helper_receipt.json`.
     - **STT Engines:** Extend `python_environment.rs` isolated venv metadata with `.fpm_stt_receipt.json` linking `(env_id, pinned_pip_packages, weight_dir, verified_at_unix)`.
4. **Windows UAC & Shared-Directory Boundaries (MediaCore & Installers):**
   - Read-only MediaCore scans (`scan_native_plugins`) work without privileges.
   - Before installing/updating/removing `.aex` files in `C:\Program Files\Adobe\Common\Plug-ins\7.0\MediaCore\Flex Plugins`, backend runs read-only writability inspection (`permissions::inspect_folder_access`).
   - If non-writable, fail closed with an actionable remediation payload (`requires_acl_or_uac: true`), prompting the user cleanly via the **existing confirmation-gated Permissions UAC flow** — never silently spawning hidden `powershell -Verb RunAs` or modifying `*S-1-5-32-545` permissions without explicit consent. Also prefer standard least-privilege ACLs (`Modify` `(M)` matching existing `permissions.rs`, NOT `FullControl` `(F)` used in reference `.exe`).
   - Never delete unmanaged third-party `.aex` files lacking a valid `.fpm_plugin_receipt.json` unless behind a separate, explicit unmanaged-file confirmation flag that proves path containment inside `MediaCore\Flex Plugins` and blocks reparse points.
5. **Cancellation, Operation Isolation & Progress Events:**
   - Reuse `PythonOperationRegistry::register_targeted_operation` with unique `operation_id` and target keys (`plugin:<id>`, `helper:<id>`, `stt:<id>`, `app:<id>`, `nemitrix:activate`).
   - Reuse `MonotonicProgressBridge` on `"pm-progress"` (`BackendProgressEvent`) with sanitized stage descriptions and byte counters (`got_bytes` / `total_bytes`), canceling child `pip` / WinHTTP transfers cleanly via per-operation `AtomicBool` flags and preserving or safely cleaning staging artifacts.
6. **Frontend Architecture (`AddonsScreen.tsx` & Child Components):**
   - Keep `ModelManagementSection.tsx` and `PythonRuntimesSection.tsx` intact.
   - Add cohesive sibling components (`NativePluginsSection.tsx`, `CompanionAppsSection.tsx`, `HelperBinariesSection.tsx`, `SttEnginesSection.tsx`) and modal confirmation dialogs sharing existing CSS tokens, `StatusPill`, `ProgressBar`, `ItemRow`, and operation-ID progress filtering.
   - Maintain strict separation across dimensions: *Catalog availability*, *Metadata completeness*, *Installed status*, *Receipt/Cryptographic trust*, *Python/Tool runtime readiness*, and *OS compatibility* (e.g., `flex-dial` explicitly `macOS only` on Windows).

---

## 5. Security and Threat Analysis

| Threat Vector | Target Subsystem(s) | Mitigation & Fail-Closed Control |
| --- | --- | --- |
| **Remote Code Execution via Unverified Binary / Script** | `.aex` plug-ins, Companion App setups/exes, Helper binaries, STT Python scripts | Reject downloads lacking BOTH verified HTTPS allowlisted origin AND expected SHA-256 (from signed manifest or pinned catalog). Enforce PE format checks + Authenticode / P-256 signature verification before promotion or launch. Never promote unverified binaries into `MediaCore`, `tools/`, or launchable paths. |
| **Floating `:latest` Supply-Chain Tampering** | `yt-dlp`, `deno`, `latest.json` worker feeds | Forbid hardcoding unpinned `/releases/latest/download/...` URLs without an accompanying signed release manifest or verified SHA-256 checksum resolution step (e.g., querying signed manifest/pinned release asset + official checksum verification). |
| **Over-Broad Shared Folder Privilege Escalation** | MediaCore UAC ACL (`permissions.rs`) | Reference `3.0.4` grants `BUILTIN\Users` AND `Authenticated Users` `FullControl` (`F`) recursively. Clean-room `permissions.rs` already restricts scope to confirmed explicit action and `Modify` (`M`); keep target tightly scoped (`MediaCore\Flex Plugins` preferred where supported or canonical `MediaCore` target) with reparse-point check (`is_metadata_reparse_point`) before ACL changes to block junction-based `Program Files` privilege escalation. |
| **Arbitrary Command Execution via App Launch / Registry Poisoning** | Companion Apps (`app_open`, `app_uninstall`) | Never invoke `cmd.exe /c` or execute arbitrary `UninstallString` / registry strings. Discover only against allowlisted exact filenames (`MapRigs.exe`, `Flex Studio.exe`, etc.), validate canonical local non-UNC non-reparse PE executables, and spawn via `Command::new` / `ShellExecuteW` with fixed safe working directory and zero untrusted arguments. |
| **NTFS Symlink / Junction / Zip-Slip Path Traversal** | MediaCore `.aex`, ZIP extraction, Helper staging, STT weight dirs | Reuse `storage::validate_windows_local_path`, `check_ancestors_and_self_reparse_free`, `addons::validate_entry_safety` (`..`, leading `/`, `:`, reserved device names, Unix symlinks), and single-handle file reads before extraction/promotion. |
| **PyPI Dependency Confusion & Malicious Model Loading** | STT Engines (`qwen3-asr`, `canary`, `indicconformer`, `sravaani`, `moonshine`) | Isolate STT installs inside dedicated managed `venv`s (`python_environment.rs`), use exact pinned package names/versions on an explicit allowlist, run Python scripts with `-I` (isolated mode) where compatible, avoid `trust_remote_code=True` unless explicitly reviewed/approved per engine, and verify HF download integrity (commit SHA + SHA-256 LFS `oid` validation before caching). |
| **Credential & Key Leakage** | Nemitrix `NMX-` keys, Gated HF tokens | **Never** implement plaintext `hf_token.txt` (unlike reference `3.0.4`). Keep gated HF models unavailable unless the user approves Windows Credential Manager (`keyring` / DPAPI) storage. Sanitize `NMX-` keys and bearer/HF tokens from all `pm-progress`, `pm-log`, diagnostic exports, `settings.json`, and subprocess CLI arguments (never pass keys on command lines visible in process listings if avoidable; prefer stdin/env/pipe in secure IPC/adapter). |
| **DLL Search-Order Hijacking on External Launches** | `FlexNemitrixLicense.exe`, Companion apps, Helper probes | Resolve absolute canonical paths inside verified non-writable or managed directories; anchor system commands via `storage::resolve_system_executable`; set safe working directory and `CREATE_NO_WINDOW` for background probes. |

---

## 6. Step-by-Step Implementation Roadmap

Steps are ordered so **offline, local, read-only, and security-foundation work proceeds immediately** without blocking on external servers, while remote/external-contract steps wait cleanly behind explicit gates.

| Step | Scope & Deliverables | External Dependency Gate? |
| --- | --- | --- |
| **Step 1: Local Scanners, Read-Only Catalogs & Unresolved Fail-Closed Domain Models** | Create `native_plugins.rs` (12 entries), `companion_apps.rs` (12 entries, `flex-dial` OS-gated), `helper_binaries.rs` (3 entries), `stt_provisioning.rs` (5 entries), `nemitrix_adapter.rs` (fail-closed state). Implement read-only MediaCore `.aex` scanner, safe allowlisted companion app path/version detector, managed `tools/` scanner + `--version` probes, and `.fpm_*_receipt.json` readers. Remote install actions fail closed for unresolved metadata. | **No** (100% unblocked; runs completely offline using temp fixtures in tests) |
| **Step 2: Local Archive / Staged Install, Rollback & Safe Process Execution Engine** | Implement local/synthetic ZIP & `.aex` staging + atomic MediaCore promotion + rollback + confirmed removal (with writability check); helper binary extraction/validation + removal inside managed `tools/`; allowlisted companion app safe launch; full unit/integration tests with temp MediaCore & synthetic `.aex`/`.exe`/`.zip` fixtures. | **No** (100% unblocked for local/staging/rollback/launch mechanics) |
| **Step 3: Signed Manifest & Verified Remote Acquisition Integration (Plug-ins, Helpers, Apps)** | Wire `model_manager.rs` `WinHttpStreamTransport` + `crypto_p256.rs` signed release manifest verification + optional Authenticode check for remote plug-in `.zip`/`.aex`, pinned helper binaries (`ffmpeg`, `yt-dlp`, `deno`), and companion app installers. Test end-to-end against local synthetic HTTP/HTTPS servers. | **Partial:** Mechanics testable via local synthetic server; **production catalog entries remain disabled until verified signed manifests, URLs, and SHA-256s are approved/supplied.** |
| **Step 4: STT Isolated Venv & Prefetch Provisioning** | Extend `python_environment.rs` & `python_packages.rs` for isolated STT venv creation, pinned wheel verification, clean-room prefetch script execution with progress & cancellation, and weight verification. Keep gated repos (`indicconformer`, `sravaani`) blocked until HF token policy is decided. | **Yes (Partial):** Requires approved Python module pins per STT engine + HF gated token storage decision. |
| **Step 5: Nemitrix License Activation Adapter** | Implement approved `nemitrix_adapter.rs` against either documented HTTP license API (reusing `licensing.rs`/`api_client.rs` ECDSA P-256 offline lease model) OR verified signed `FlexNemitrixLicense.exe` CLI contract. | **Yes:** Strictly blocked on official Nemitrix API/CLI documentation & test vectors. |
| **Step 6: Tauri IPC Integration & Registry Wiring** | Register strongly typed commands in `commands.rs` & `lib.rs` with `spawn_blocking`, input validation, `PythonOperationRegistry` operation ID isolation, targeted cancellation, `MonotonicProgressBridge` events, and sanitized errors. | **Depends on Steps 1–5** (unblocked IPC for Steps 1–2 can land earlier if desired) |
| **Step 7: Frontend `Add-ons` UI Integration & Full Regression Verification** | Add `NativePluginsSection`, `CompanionAppsSection`, `HelperBinariesSection`, `SttEnginesSection`, and `NemitrixActivation` UI inside `AddonsScreen.tsx`, typed `ipc.ts` wrappers, confirmation dialogs, and Vitest/Node UI tests + full Rust/Clippy/Vite/Tauri release build. | **Follows Step 6** |
| **Step 8: Disposable Windows VM Verification Gate** | Validate real MediaCore UAC ACL elevation, After Effects `.aex` loading, real companion installer launches, and full rollback in an isolated Windows VM with snapshot restore. | **Yes:** Requires disposable Windows VM + Adobe After Effects / Creative Cloud MediaCore test install. |

---

## 7. Dependencies and External API Requirements

| Subsystem | Required External Data / Contract / Infrastructure | Can Local Work Proceed First? |
| --- | --- | --- |
| **Adobe Native Plug-ins (12)** | Signed clean-room release manifest (`latest.json` + P-256 signature) providing verified HTTPS URLs, versions, byte sizes, SHA-256 digests, and archive internal paths for all 12 plug-ins (including `flex-preview`, `flex-particles`, `flex-studio-effect`, `flex-studio-warp`, `flex-nemitrix`, and confirmation on `flex-wheel`..`flex-command-console`). | **Yes** — catalog types, MediaCore read-only scanner, staging, atomic swap, rollback, and receipt verification can be built and tested using synthetic local `.zip`/`.aex` fixtures first. |
| **Companion Apps (12)** | Authoritative installer/archive download URLs, SHA-256 hashes, Windows x64/ARM64 installer type (`setup-exe` vs `portable-zip`), quiet/attended install contract, and canonical install directory/registry identifiers. | **Yes** — allowlisted filesystem discovery, PE version reading, and safe launch mechanics can be built and unit-tested offline. |
| **Helper Binaries (`ffmpeg`, `yt-dlp`, `deno`)** | Decision on pinning strategy: static pinned versions with embedded SHA-256s **vs.** signed upstream verification (e.g., official release checksum files/manifests via verified HTTPS origin without trusting unverified redirects). | **Yes** — managed `tools/` directory, bounded `--version` probes, ZIP/binary extraction, and receipt checks require no network. |
| **STT Engines (5)** | Pinned PyPI dependency matrix per engine (including CUDA vs CPU `torch` and `onnxruntime` variants, exact `canary` NeMo/ONNX runtime spec), HF commit SHA + LFS `sha256` manifest policy, and maintainer approval on whether gated HF models (`indicconformer`, `sravaani`) and Credential Manager / DPAPI token storage belong in scope. | **Partial** — catalog model & venv isolation architecture match existing `python_environment.rs`; actual pip installs & model downloads require pinned package lists and HF policy approval. |
| **Nemitrix Activation** | Official Nemitrix license API endpoint schema (or verified `FlexNemitrixLicense.exe` CLI invocation contract, exit codes, output schema, and key format spec). | **No for live activation** — only the fail-closed UI/adapter shell and key format pre-check stub can be built beforehand. |
| **Windows Environment Tests** | Disposable Windows VM with Adobe After Effects / `Program Files\Adobe\Common\Plug-ins\7.0\MediaCore` for live UAC + ACL + `.aex` load verification. | **Yes** — all unit/integration/staging tests use temp directories on the dev host. |

---

## 8. Test and Acceptance Criteria

All tests MUST run inside isolated temporary directories using synthetic fixtures (`.aex` dummy PE headers, synthetic `.zip` packages, dummy companion `.exe` stubs, local `127.0.0.1` HTTP test servers for transfer tests) and **never** modify live Windows Registry keys, Shared CEP/MediaCore ACLs, `Program Files`, or download unverified production binaries on the developer host.

1. **Native Plug-ins (`native_plugins.rs`):**
   - Catalog integrity test verifying all 12 reference IDs, fail-closed unresolved remote states, and exact metadata separation.
   - Read-only MediaCore scanner test detecting `.aex` files, flagging symlinks/junctions (`FILE_ATTRIBUTE_REPARSE_POINT`), and classifying receiptless `.aex` files strictly as `installed_unverified` (never `verified`).
   - Staging & atomic promotion test: valid signed/hashed archive promotes cleanly + writes `.fpm_plugin_receipt.json` + updates snapshot rollback; SHA-256 mismatch, size mismatch, traversal, or tampered signature aborts before touching target MediaCore dir.
   - Unwritable target pre-check test verifying non-writable MediaCore returns structured writability error without spawning UAC or `icacls`.
   - Rollback & confirmed removal test verifying `confirmed: false` refuses, unmanaged files refuse default delete, and rollback restores prior `.aex` byte-for-byte.
2. **Companion Apps (`companion_apps.rs`):**
   - Verify all 12 entries (`flex-dial` explicitly `unsupported_on_windows`).
   - Discovery security test rejecting symlinked `.exe` targets, non-allowlisted executable names, and path traversal in synthetic app roots.
   - Safe launch validation test proving command arguments are never shell-interpreted, `flex-dial` launch refuses on Windows, and missing/tampered binaries refuse execution.
3. **Helper Binaries (`helper_binaries.rs`):**
   - Unpinned / missing SHA-256 download rejection (fail-closed).
   - Synthetic download + SHA-256 match + ZIP extraction (`deno.exe` / single binary `yt-dlp.exe` / `ffmpeg.exe`) inside temp `tools/`, corruption rejection leaving no partial binary promoted, bounded `--version` parsing, and confirmed deletion.
4. **STT Engines (`stt_provisioning.rs`):**
   - Verify all 5 engine definitions, gated flags (`indicconformer`, `sravaani`), and fail-closed rejection when HF token support is disabled/absent or Python venv is unready.
   - Synthetic venv provisioning + cancellation + lock-contention tests reusing `python_environment.rs` and `python_packages.rs` mocks/fixtures.
5. **Nemitrix Adapter (`nemitrix_adapter.rs`):**
   - Verify empty/malformed key rejection, unconfigured/missing tool fail-closed behavior, key redaction in errors/logs, and (once contract approved) mock-server / mock-CLI integration test.
6. **IPC, Concurrency & Frontend Acceptance:**
   - Operation ID isolation, duplicate-operation rejection, targeted cancellation (`cancel_model_operation` vs new `cancel_addon_operation`), `pm-progress` event filtering, confirmation modal coverage, and clean runs of `cargo test`, `cargo clippy`, `npx tsc --noEmit`, `npm run build`, frontend unit tests, and `npx tauri build --no-bundle`.

---

## 9. Risks and Decisions Requiring User Approval

Before Milestone 6 Step 1 begins, the following product, security, and scope decisions require explicit maintainer/user confirmation:

1. **Distribution Authority & Source Metadata:**
   - Will clean-room Milestone 6 target **your own signed clean-room release feed** (`catalog_server_url` + P-256 public key / `https://...` CDN) or should it attempt to resolve specific upstream GitHub / Cloudflare Worker URLs?
   - Note: Without signed manifests and verified SHA-256s/URLs, remote downloads for plug-ins, companion apps, and helper binaries will remain fail-closed (`download_unavailable`) while local scanners/staging can ship in Steps 1–2.
2. **Helper Binary Pinning Policy (`ffmpeg`, `yt-dlp`, `deno`):**
   - Approve whether helper binaries should use **strictly pinned version + SHA-256 releases** bundled/distributed via signed catalog updates (recommended for supply-chain safety) vs. an automated signed-checksum release resolver (e.g., querying pinned official GitHub release tags + `SHA2-256SUMS` over HTTPS).
3. **Code-Signing / Authenticity Policy for `.aex` Plug-ins & Companion Installers:**
   - Should unsigned `.aex` plug-ins/installers verified only by catalog SHA-256 + Ed25519/ECDSA-P256 manifest signature be permitted for installation, or must Windows Authenticode (`WinVerifyTrust`) also be enforced?
4. **Hugging Face Token Storage & Gated STT Models (`indicconformer`, `sravaani`):**
   - Do you approve adding Windows Credential Manager (`keyring` crate / Windows DPAPI) storage in Milestone 6 for Hugging Face tokens (explicitly replacing the insecure `hf_token.txt` pattern seen in the reference binary), OR should gated HF models remain permanently disabled/excluded?
5. **STT Python Dependencies & Disk Budget Policy:**
   - Confirm whether each STT engine should create its own isolated venv (`stt-<engine>`) vs. sharing a caption venv, and approve exact target PyPI version pins before any `pip install` command is enabled.
6. **Nemitrix Licensing Contract:**
   - Confirm whether Nemitrix activation should integrate with a clean-room backend API (`/v1/licenses/activate` with `product_id = "flex-nemitrix"` in `licensing.rs`) or await a documented external `FlexNemitrixLicense.exe` CLI specification. Note that if neither contract is provided, Step 5 must remain deferred/fail-closed.
7. **MediaCore Shared Folder Permission Scope:**
   - Confirm keeping the conservative `BUILTIN\Users:(OI)(CI)M` (`Modify`) ACL grant from existing `permissions.rs` (rather than the reference binary's broader `FullControl` grant to both `Users` and `Authenticated Users`), strictly behind explicit user confirmation and UAC prompt.
8. **Execution Ordering:**
   - Confirm proceeding with **Step 1 (unblocked local scanners, 12+12+3+5 catalog models, receipt inspection, and fail-closed boundaries)** first so Milestone 6 delivers testable inventory immediately while external manifest/API decisions are finalized.

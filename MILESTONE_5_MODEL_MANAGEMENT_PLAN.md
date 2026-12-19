# Milestone 5 Architecture & Implementation Plan: AI Model Management

**Project:** `C:\Users\Admin\Downloads\flex-product-manager` (v0.1.0 — Tauri v2, Rust, React 19, TypeScript, Vite 8, Windows WebView2)  
**Reference Binary (Protected, Unmodified):** `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe`  
**Phase:** Phase 4B — Milestone 5, Step 0 (Architecture Investigation & Planning Only)  
**Constraint Compliance:** No source code, configuration files, packages, environments, registries, ACLs, downloads, or `rea` repository files were modified during this task.

---

## 1. Executive Summary

Milestone 5 adds clean-room **AI Model Management** on top of the completed Milestones 1–4 foundation. Currently, `flex-product-manager` provides:
- Verified CEP deployment, quarantine, rollback, and diagnostics (Milestones 1–3).
- Controlled Python interpreter discovery, isolated virtual environment lifecycle (`.fpm_venv_receipt.json`, `ExclusiveFileLockHandle`, staging promotion), and allowlisted package management across 11 modules and 4 feature groups (Milestone 4, Steps 1–5).
- Local `.zip` package installation and read-only cache folder inspection (`addons.rs::inspect_cache_dirs`), while the `Add-ons → Local Models` view displays a placeholder notice stating that remote AI model downloads are not yet configured.

This plan designs a standalone Rust subsystem (`src-tauri/src/model_manager.rs` with clear internal sub-components for catalog, storage/receipts, streaming HTTPS download/resume, integrity verification, and compatibility readiness) that:
1. Treats all downloaded model weights and catalog responses as untrusted data (never executed).
2. Reuses proven Milestone 3–4 security primitives (`SHGetKnownFolderPath`, `GetDiskFreeSpaceExW`, `ExclusiveFileLockHandle`, canonical containment, reparse-point rejection, WinHTTP TLS + ECDSA P-256 verification, `PythonOperationRegistry` cancellation, `MonotonicProgressBridge` `pm-progress`, and confirmation-gated `Modal` destructive prompts).
3. Cleanly separates **reference-observed UI/IPC structure** from **unknown reference URLs, hashes, sizes, and inference protocols**, refusing to invent metadata.
4. Models **Python runtime readiness**, **module availability**, **model file integrity**, and **feature readiness** as distinct, non-contradictory states.

---

## 2. Reference Behavior Investigation

Evidence is compiled strictly from:
- Phase 1 static inspection findings documented in `architecture_report.md` (non-destructive PE/embedded asset/string inspection without executing or bypassing licensing/auth),
- Cross-checked Phase 3A/4B project records (`PHASE_3A_AUDIT.md`, `PHASE_4B_FEATURE_PARITY_ROADMAP.md`), and
- Current clean-room repository files (`addons.rs`, `models.rs`, `python_manager.rs`, `AddonsScreen.tsx`).

### 2.1 Evidentiary Classification Ledger

| Category | Aspect | Classification | Basis / Source |
|---|---|---|---|
| **UI Surface** | Dedicated `Local Models` filter tab inside `Add-ons` (`All \| Local Models \| Plug-ins \| Flex Apps \| Runtimes & Tools`) with sections for Auto Captions STT engines, Whisper `.pt`, India Languages (HF token), Background Removal, Local AI Image models, and Helper binaries. | **1. Directly observed reference behavior** (static UI/asset inspection) | `architecture_report.md` §3.5; `PHASE_4B_FEATURE_PARITY_ROADMAP.md` §1 |
| **Model Inventory IDs & Labels** | 5 STT engines (`qwen3-asr`, `moonshine`, `canary`, gated `indicconformer`, gated `sravaani`), 10 Whisper models (`turbo`/`large-v3-turbo.pt`, `large`/`large-v3.pt`, `medium`, `medium.en`, `small`, `small.en`, `base`, `base.en`, `tiny`, `tiny.en`), 4 Background Removal ONNX models (`u2net`, `u2netp`, `isnet-general-use`, `silueta`), 2 Image models (`hf:stabilityai/sd-turbo`, `hf:runwayml/stable-diffusion-v1-5`), 3 helper binaries (`bin:ffmpeg`, `bin:yt-dlp`, `bin:deno`). | **1. Directly observed reference behavior** (static UI/IPC asset strings) | `architecture_report.md` §6.2 |
| **Reference IPC Names** | `models_scan`, `model_download`, `model_delete`, `open_models_dir`, `cancel_job`, `stt_scan`, `stt_install`, `stt_remove`, `stt_save_token`, `stt_clear_token`, `stt_choose_folder`. | **1. Directly observed reference behavior** (static `bridge.rs` action list) | `architecture_report.md` §6.1 |
| **Reference Mechanics** | Uses Rust `models.rs` (resumable HTTP `Range` download + SHA-256 verification + per-row `.row-prog` counters), `stt.rs` (per-engine venv + `flex_stt_engines.py --prefetch`), `Show all Whisper sizes` toggle (`AppSettings.show_all_whisper`), and JSON/plaintext config (`~/.flexgui/hf_token.txt`, `stt_engines.json`). | **1. Directly observed reference behavior** (static module/asset findings); **plaintext token storage rejected** in clean-room | `architecture_report.md` §2.1, §4.4, §5 |
| **Cache Directory Layout** | Inspects `.u2net` (`U2NET_HOME`), HuggingFace Hub cache (`%USERPROFILE%\.cache\huggingface\hub`), Whisper `.pt` folder (`<stt_models>/whisper`), and custom STT models folder (`AppSettings.stt_models_dir`). | **2. Documented in project architecture** | `src-tauri/src/addons.rs::inspect_cache_dirs`; `architecture_report.md` §5 |
| **Clean-Room Isolation & Security** | Dedicated managed model root `%LOCALAPPDATA%\com.independent.flexproductmanager\models\`, cross-process `ExclusiveFileLockHandle`, `.fpm_model_receipt.json` with SHA-256/receipt integrity, staged download promotion, explicit `"unverified"` status when hashes/URLs lack trusted verification. | **3. Clean-room implementation recommendations** | Follows Milestone 4 pattern (`python_environment.rs`, `python_packages.rs`) |
| **Upstream URLs, Hashes, Sizes, Inference CLI** | Exact download URLs/mirrors, pinned SHA-256 checksums, exact expected byte sizes, HTTP server `Range`/`ETag` behavior, `--prefetch` flags, offline pack format, remote catalog schema, update feeds, and GPU/VRAM minimums. | **4. Unknown or unverified behavior** | Not exposed without proprietary extraction/network execution or user/API specification |

---

## 3. Verified Facts vs. Unknowns

### Directly Verified in Reference Static Metadata (`architecture_report.md` & Repo)
1. **Model & Runtime Categories:** Auto Captions / STT Engines (5), Whisper Checkpoints (10, `.pt`), Background Removal Weights (4, `.onnx`), Diffusion Image Models (2, Hugging Face repo IDs), and Helper Binaries (3).
2. **Existing Settings Hooks in Clean-Room Codebase:** `AppSettings.show_all_whisper` (`bool`) and `AppSettings.stt_models_dir` (`String`, currently defaulting to `%LOCALAPPDATA%\FlexProductManager\stt_models`) already exist in `src-tauri/src/models.rs`.
3. **Existing Python Module Allowlist (`python_manager.rs`):** `whisper`, `torch`, `moviepy`, `rembg`, `pil` (`PIL`), `onnxruntime`, `diffusers`, `transformers`, `accelerate`, `numpy`, `cv2`; 4 unverified groups (`captions`, `bgremove`, `imagen`, `colour`).
4. **Live-Session Visual Chrome & Error Edge Cases:** Unavailable statically because no authenticated reference runtime session or live screenshots were captured.

### Unknowns (Never Invented)
1. **Exact Source URLs / Mirrors:** Whether Whisper/Rembg/Diffusers download directly from Azure CDN / GitHub Releases / Hugging Face Hub or via a proprietary proxy (`captureflex.in` / workers).
2. **Expected Checksums & Byte Sizes:** Exact SHA-256 digests and exact byte sizes of the reference `.pt`, `.onnx`, or multi-file Diffusers trees.
3. **Server Capabilities:** Whether configured download hosts support byte-range resumption (`Accept-Ranges: bytes`, `206 Partial Content`, strong `ETag` / `Last-Modified`), redirect behavior, or rate limits.
4. **Multi-File Diffusers Layout:** Whether SD Turbo / SD 1.5 download via HF snapshot API, custom tarball mirror, or Python `diffusers` cache layout (`models--*`).
5. **STT Engine Provisioning (`flex_stt_engines.py`) & Gated HF Tokens:** Exact CLI contract of `flex_stt_engines.py`, whether Milestone 5 includes helper executables (`ffmpeg`, `yt-dlp`, `deno`) or defers executables/STT prefetching to a later phase, and exact OS credential storage expectations if gated HF models are supported.
6. **Hardware/GPU Acceleration Rules:** Whether reference auto-detects NVIDIA CUDA / DirectML / CPU-only fallback or enforces minimum RAM/VRAM gates.

---

## 4. Existing Architecture Assessment

A detailed audit of `C:\Users\Admin\Downloads\flex-product-manager` identifies exact reusable primitives and concrete gaps:

| Module | Reusable Primitives | Gaps for Milestone 5 |
|---|---|---|
| `src-tauri/src/storage.rs` | `validate_windows_local_path`, `canonicalize_existing_or_ancestor`, `strip_verbatim_disk_prefix`, `is_windows_reserved_name`, `write_settings`, `load_or_default`, `validate_directory_path`. | `validate_app_settings` must continue validating `stt_models_dir` and must not silently overwrite Milestone 5's managed root. |
| `src-tauri/src/addons.rs` | `validate_package_id`, `compute_file_sha256`, `inspect_cache_dirs`, `ensure_cache_dir`, bounded walk (`MAX_CACHE_WALK_ENTRIES = 5000`, skips symlinks). | Only inspects passive directories (`packages`, `stt_models`, `whisper`, `.u2net`, `huggingface`); lacks per-model receipts, integrity verification, or managed lifecycle. |
| `src-tauri/src/api_client.rs` | `validate_api_base_url` (production HTTPS only; loopback HTTP restricted to `127.0.0.1:<port>` for tests), `validate_api_path`, WinHTTP native FFI (`WINHTTP_FLAG_SECURE`, `WINHTTP_DISABLE_REDIRECTS`, proxy auto-detect). | **Critical limits for models:** Buffers entire response in `Vec<u8>` (`MAX_DOWNLOAD_BYTES = 128 MB`), discards WinHTTP response headers (`headers: Vec::new()`), has no streaming-to-disk, no `Range` / `206` handling, no timeouts/retries, no redirect host allowlisting, and no `AtomicBool` cancellation check inside the `WinHttpReadData` loop. |
| `src-tauri/src/crypto_p256.rs` | Native Windows `bcrypt.dll` ECDSA P-256 SPKI verification + `AppSettings.trusted_public_key_b64`. | Ready to verify signed remote model manifests if external signed catalog JSON is added later. |
| `src-tauri/src/python_environment.rs` | `win_api::known_local_appdata()` (`FOLDERID_LocalAppData`), `win_api::disk_free_space()` (`GetDiskFreeSpaceExW`), `win_api::ExclusiveFileLockHandle` (`CreateFileW` exclusive sharing=0 + `FILE_FLAG_OPEN_REPARSE_POINT`), `check_existing_tree_reparse_free`, `remove_dir_no_follow`, `VenvReceipt` canonical hash pattern (`#[serde(deny_unknown_fields)]`), `unix_now()`, diagnostic JSONL logs. | Lock & root helpers are private/scoped to `python_envs`; extract/share OS primitives or mirror the exact contract for `models/`. |
| `src-tauri/src/python_manager.rs` & `python_packages.rs` | `FEATURE_MODULES` (11), `FEATURE_GROUPS` (4), `EnvironmentPackagesOverview`, `ModuleInstallState`, `PackageHealthStatus`, `verify_environment_packages_in_root`. | Compatibility engine reads environment + modules only; does not yet join with installed model verification state to compute **Feature Readiness**. |
| `src-tauri/src/commands.rs` & `models.rs` | `PythonOperationRegistry` (can be generalized or mirrored into `OperationRegistry`), `MonotonicProgressBridge` (`pm-progress` with `job_id`, `target_id`, `stage`, `pct`, `got_bytes`, `total_bytes`, `done`), `emit_log` (`pm-log`), `PythonCommandError` structured error type, `spawn_blocking` async isolation. | `BackendProgressEvent` already carries byte counters (`got_bytes`, `total_bytes`); commands need a dedicated model operation registry or shared registry so concurrent model download cancellation and Python package cancellation never collide. |
| `src-tauri/tauri.conf.json` | Restrictive WebView2 CSP: `connect-src 'self' ipc: http://ipc.localhost https://ipc.localhost`. | Good: blocks arbitrary frontend `fetch()` downloads, forcing all downloads through Rust. Preserve CSP unchanged. |
| `src/App.tsx` & `src/utils/pythonUi.ts` | `applyProgressEventToRowJobs` (operation-ID-safe row job clearing), `formatIpcError` / `parsePythonCommandError`, `Modal` confirmations, `Toast`, `LogDrawer`, `StatusBar`, `AddonsScreen` tabs (`filter === "models"`). | `applyProgressEventToRowJobs` needs model operation prefixes (e.g. `mdl-dl-`) for `isCancellable...`, and `AddonsScreen` needs a `ModelManagementSection` rendered cleanly under `"models"` / `"all"`. |

---

## 5. Proposed Model Catalog Schema

### 5.1 Design Principles
- **Static Allowlist First, Signed Manifest Compatible:** Core model definitions live in a static allowlist (`ALLOWLISTED_MODELS`) inside `model_manager.rs` (or validated signed catalog JSON loaded later). The frontend can pass **only `model_id`** — never URLs, filenames, destinations, or hashes.
- **Honest Provenance:** Every entry explicitly declares whether its download source and checksum are verified (`metadata_verified: bool`, `integrity_mode`), refusing to fabricate URLs, file sizes, or SHA-256 digests.
- **Scope Boundary Note:** Helper binaries (`ffmpeg`, `yt-dlp`, `deno`) are executable native binaries, not AI weight files; they should carry an explicit `category: "helper_binary"` flag (and remain disabled/deferred unless explicitly approved).

### 5.2 Proposed Schema (`ModelCatalogEntry`)

```rust
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelCategory {
    SpeechToTextEngine,
    WhisperWeight,
    BackgroundRemovalOnnx,
    ImageDiffusion,
    HelperBinary, // Executable; requires explicit policy approval before enabling downloads
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelFileFormat {
    PyTorchPt,
    Onnx,
    SafeTensorsBundle,
    ArchiveZip,
    NativeExecutable,
    Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IntegrityMode {
    VerifiedSha256,        // Static or signed-manifest SHA-256 + expected size known
    SignedManifestPending, // Requires a verified remote/local signed manifest at runtime
    LocalImportOnly,       // User places file locally; no remote download source configured
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelSourceDescriptor {
    pub host: String,              // Exact allowlisted hostname (no wildcards)
    pub https_url: String,         // Must pass validate_https_model_url()
    pub supports_range: Option<bool>, // None until validated via HEAD/Range or source policy
    pub auth_required: bool,       // e.g., gated HF model
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelCompatibilitySpec {
    pub required_python_module_ids: &'static [&'static str], // Allowlisted Step 1 IDs (e.g. ["whisper", "torch"])
    pub optional_python_module_ids: &'static [&'static str],
    pub feature_group_id: Option<&'static str>,              // "captions" | "bgremove" | "imagen" | "colour"
    pub requires_64bit_python: bool,
    pub requires_cuda: Option<bool>,                         // None = unknown / CPU fallback supported
    pub min_ram_mb: Option<u64>,                             // None unless verified
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelCatalogEntry {
    pub id: String,                      // Strict ASCII slug [a-z0-9_-], e.g. "whisper-turbo", "u2net"
    pub reference_id: Option<String>,    // Reference identifier if observed (e.g. "hf:stabilityai/sd-turbo")
    pub display_name: String,
    pub provider: String,                // e.g. "OpenAI (Whisper)", "Daniel Gatis / U2Net", "Stability AI"
    pub description: String,
    pub category: ModelCategory,
    pub supported_features: Vec<String>, // e.g. ["captions"]
    pub format: ModelFileFormat,
    pub primary_filename: String,        // Normalized single filename or bundle folder name (no '/' or '..')
    pub version_or_revision: Option<String>,
    pub expected_size_bytes: Option<u64>,
    pub expected_sha256: Option<String>, // 64 lowercase hex chars ONLY when verified
    pub integrity_mode: IntegrityMode,
    pub metadata_verified: bool,         // False when URL/size/hash remain unverified against reference
    pub source: Option<ModelSourceDescriptor>,
    pub compatibility: ModelCompatibilitySpec,
    pub provenance_note: String,
}
```

### 5.3 Model ID Validation Rule
Reuse/tighten `validate_package_id`:
- Length `1..=64`, ASCII lowercase `a..=z`, `0..=9`, `-`, `_`, cannot start or end with `-`/`_`, reject Windows reserved names (`CON`, `NUL`, `PRN`, `AUX`, `COM1..9`, `LPT1..9`).
- Note: Reference IDs containing colons or slashes (`hf:stabilityai/sd-turbo`, `bin:ffmpeg`) **must never** be used directly as filesystem paths; map them to strict canonical catalog IDs (`hf-stabilityai-sd-turbo`, `bin-ffmpeg`) and store `reference_id` as display/mapping metadata only.

---

## 6. Proposed Model Storage Architecture

### 6.1 Application-Managed Root
Resolve exclusively via Windows `SHGetKnownFolderPath(FOLDERID_LocalAppData)` (matching `python_environment.rs`, not trusting mutable env vars blindly), append `com.independent.flexproductmanager\models`, canonicalize, and validate containment:

```
%LOCALAPPDATA%\com.independent.flexproductmanager\
├── python_envs\                         # Milestone 4 (completely separate!)
└── models\                              # Milestone 5 managed model root
    ├── .locks\
    │   └── <model_id>.lock              # Exclusive Win32 CreateFileW handle (dwShareMode=0)
    ├── .staging\
    │   └── <model_id>.<pid>.<op_seq>\   # Operation-owned download + verification workspace
    │       ├── payload.part             # Resumable partial download file
    │       └── download_state.json      # ETag / Last-Modified / bytes_written / source_url / expected_sha256
    ├── .logs\
    │   └── model_operations.jsonl       # Bounded sanitized diagnostic events (max ~256 KB rotation)
    └── installed\
        └── <model_id>\
            ├── .fpm_model_receipt.json  # Ownership + integrity receipt (#[serde(deny_unknown_fields)])
            └── <primary_filename>       # Verified immutable model artifact (or verified file tree)
```

### 6.2 Legacy & External Cache Handling (`stt_models_dir`, `.u2net`, `huggingface`)
- Keep `addons.rs::inspect_cache_dirs` for read-only visibility of `%USERPROFILE%\.u2net`, `%USERPROFILE%\.cache\huggingface\hub`, and `settings.stt_models_dir`.
- **Never** perform destructive operations (`delete`, `.staging` writes, or receipt mutations) outside canonical `%LOCALAPPDATA%\com.independent.flexproductmanager\models\`.
- If a user already placed verified files in a legacy cache folder, Step 6 can support **read-only discovery** or **confirmed copy/import with SHA-256 verification** into the managed root rather than claiming unmanaged files as managed or deleting arbitrary external folders.

### 6.3 Model Receipt Schema (`.fpm_model_receipt.json`)

Mirror `VenvReceipt` (`python_environment.rs`) with `#[serde(deny_unknown_fields)]`:
- `schema_version: u32` (`1`)
- `format: String` (`"fpm-model-receipt"`)
- `managed_by: String` (`"com.independent.flexproductmanager"`)
- `model_id: String`
- `category: ModelCategory`
- `version_or_revision: Option<String>`
- `installed_at_unix: u64`
- `canonical_model_dir: String`
- `artifact_rel_path: String` (single safe relative path inside `canonical_model_dir`)
- `artifact_size_bytes: u64`
- `artifact_sha256: String` (always computed locally on installed bytes)
- `verification_status: ModelVerificationStatus`:
  - `verified_against_trusted_hash`: SHA-256 matched expected trusted hash (static or signed manifest).
  - `self_hashed_unverified_source`: File downloaded/imported completely with valid local SHA-256 computed, **but no independent trusted checksum existed** (honest classification; never reported as cryptographic provenance verified!).
  - `corrupt_or_tampered`: Local SHA-256/size no longer matches receipt, or receipt HMAC/integrity digest fails.
- `source_url_sanitized: Option<String>` (scheme+host+path, query tokens stripped)
- `receipt_integrity_sha256: String` (canonical field-ordered integrity hash over all fields above, validating schema consistency — while ownership still primarily relies on canonical containment inside `%LOCALAPPDATA%\com.independent.flexproductmanager\models\installed\` + reparse-free tree inspection, **never** trusting receipt filename existence alone).

### 6.4 Path & Reparse-Point Security Rules
Every storage read/write/delete executes:
1. Validate `model_id` strictly (ASCII slug, no reserved Windows device names).
2. Reject UNC (`\\server\share`, `//`), device (`\\.\`, `\\?\`), relative, control chars, NUL, trailing spaces/dots, and `..` traversal (`storage::validate_windows_local_path`).
3. Canonicalize managed root + check all ancestors and directory entries via `check_ancestors_and_self_reparse_free` and `check_existing_tree_reparse_free` (`FILE_ATTRIBUTE_REPARSE_POINT = 0x0400` and `is_symlink()`).
4. Deletion uses non-following recursive removal (`remove_dir_no_follow`) strictly inside `installed\<model_id>\` or `.staging\<owned_dir>\`, requiring explicit `confirmed: true` AND valid containment before touching disk.

---

## 7. Download and Integrity Design

### 7.1 Transport Architecture (WinHTTP Streaming Extension)
Extend WinHTTP FFI (already linked with zero new TLS dependencies in `api_client.rs`, plus `TcpStream` `127.0.0.1` loopback path solely under `#[cfg(test)]` / explicit loopback dev flag) to support a **streaming `ModelDownloadTransfer` engine**:
- **HTTPS-only:** Non-HTTPS URLs rejected before socket/WinHTTP handle creation (`127.0.0.1:<port>` permitted exclusively in automated tests or explicit loopback dev mode).
- **Host Allowlist Check:** Enforce exact hostname match against `ModelSourceDescriptor.host` AND global host allowlist before every request.
- **Controlled Redirects:** Keep `WINHTTP_DISABLE_REDIRECTS` (or inspect `301`/`302`/`307`/`308` manually, revalidating HTTPS scheme + allowlisted redirect host up to max 3 hops — preventing open redirects to `http://`, `file://`, loopback/SSRF, or non-allowlisted domains). Reject redirects if host falls outside allowlist!
- **Bounds & Timeouts:**
  - WinHTTP connect/send/receive timeouts configured explicitly via `WinHttpSetTimeouts` (e.g., connect 15s, read chunk 30s, overall bounded/idle watchdog).
  - Bounded response headers (64 KB) and single read buffer (64 KB fixed stack/heap buffer, **zero whole-file RAM buffering**).
  - Maximum declared file size guardrail (e.g., `expected_size_bytes * 1.05` if known, or category hard ceiling such as 16 GB) preventing unbounded disk exhaustion if server lies about `Content-Length`.

### 7.2 HTTP Range & Resumable Download Protocol
Resumable download must **fail safe** and never append corrupt bytes:
1. Acquire cross-process `ExclusiveFileLockHandle` on `.locks\<model_id>.lock`.
2. Inspect `.staging\<model_id>.state.json` + `.staging\<model_id>.part` (verifying non-reparse regular file):
   - If existing `.part` has `bytes > 0` AND persisted `etag` or `last_modified` + matching `https_url`:
     - Send `Range: bytes=<offset>-` and `If-Range: <etag_or_last_modified>` (or inspect response status + headers strictly).
   - **Strict Server Validation:**
     - If server returns **`206 Partial Content`**: verify `Content-Range: bytes <start>-<end>/<total>` where `<start> == offset`! Verify `ETag` (strong validator, not changed) matches state file. Only then open `.part` for append.
     - If server returns **`200 OK`**: server ignored/does not support `Range` or validator changed — truncate `.part` to `0`, update `download_state.json`, warn user (`supports_range = false`), and stream cleanly from byte 0. **Never** append a `200 OK` response onto an existing partial file!
     - If server returns **`416 Range Not Satisfiable`**: inspect state; if `offset >= expected_size`, verify hash directly or restart cleanly from 0 if mismatch.
     - Record observed `supports_range` in operation result/log so UI never claims resumability unless server returned validated `206` / `Accept-Ranges: bytes`.
3. **Preflight Disk Space Check:**
   - Before writing, call `GetDiskFreeSpaceExW` on canonical `models` root. Require `remaining_bytes_needed + safety_margin` (e.g. `max(512 MB, 10% remaining)`), returning `insufficient_disk_space` (`PythonCommandError`-style recoverable error) before allocating.
4. **Cancellation & Timeout Handling:**
   - Check `cancel_flag.load(Ordering::Acquire)` on every 64 KB read chunk; abort immediately on cancellation, flush `.part` + `download_state.json` cleanly, release lock, emit `pm-progress` (`done: true`), and return `OperationOutcome::Cancelled`.
   - Interrupted `.staging\<model_id>.part` files remain inspectable for manual **Resume** or **Discard Partial Download** (`clean_staging`), never promoted to `installed\`.
5. **Retry Policy:**
   - Bounded transient retries (e.g., max 2–3 attempts with short exponential backoff 1s/3s ONLY on transient network reset/timeout when server supports validated resume or before any bytes written); non-retryable on `401`/`403`/`404`, host mismatch, TLS failure, disk full, cancellation, or checksum mismatch.

### 7.3 Integrity Verification & Atomic Promotion
1. Compute incremental `Sha256` over the complete `.part` file (re-reading from byte 0 if resumed across sessions so `sha256` covers the entire file consistently).
2. Verify size (`actual_size == expected_size_bytes` when known) and SHA-256 (`actual_sha256 == expected_sha256` when `VerifiedSha256`).
   - **On Mismatch:** Refuse promotion, quarantine or delete corrupt `.part` (never promote corrupt weights), record failure diagnostic, preserve any previously installed valid version!
   - **When Trusted Checksum Is Absent (`LocalImportOnly` / unverified source):** Refuse automatic trust claiming; if user explicitly confirms an allowlisted verified-source download lacking pinned SHA-256 (if enabled by policy), mark receipt `self_hashed_unverified_source` — **never** `verified_against_trusted_hash`.
3. Write `.fpm_model_receipt.json` inside staging directory.
4. **Atomic Promotion:**
   - If no prior install exists: rename staging target dir -> `installed\<model_id>\`.
   - If updating/replacing an existing model: move `installed\<model_id>\` -> `installed\.backup.<model_id>.<seq>\`, rename staged dir -> `installed\<model_id>\`, verify promoted receipt + file presence, then remove backup using `remove_dir_no_follow` (if rename fails on Windows due to open file handle lock, roll back backup and return explicit recoverable error).
5. **Verification After Restart / On-Demand (`verify_model` / `scan_models`):**
   - Lightweight metadata check on startup (`scan_models`): checks receipt schema, `receipt_integrity_sha256`, file existence, regular file (no symlink/junction), and byte size (instant!).
   - Deep SHA-256 verification (`verify_model(model_id)`): streams installed artifact through `Sha256` on user demand / pre-inference / after restart recovery and compares against `receipt.artifact_sha256` and catalog `expected_sha256`.

---

## 8. Security Threat Analysis

| Threat Vector | Mitigation in Milestone 5 Architecture |
|---|---|
| **Arbitrary URL / SSRF / Cleartext HTTP** | Frontend sends `model_id` only. Backend resolves URL exclusively from static allowlist / ECDSA-signed manifest, enforces `https://` (`WINHTTP_FLAG_SECURE`), disables auto-redirects, validates every redirect hop against exact host allowlist, and blocks loopback/LAN IPs in production. |
| **Executable Code Execution from Model Downloads** | Model files treated strictly as passive binary blobs. No auto-invocation of downloaded files. `HelperBinary` (`ffmpeg`, `yt-dlp`, `deno`) and `SpeechToTextEngine` (`--prefetch` Python scripts) separated cleanly and gated pending explicit policy decision. |
| **Arbitrary Deletion / Path Traversal** | Delete/cancel/repair commands accept `model_id` only (strict regex `[a-z0-9_-]`, no reserved Windows names), validate canonical containment inside `LOCALAPPDATA\...\models\`, inspect reparse points (`FILE_ATTRIBUTE_REPARSE_POINT`), use `remove_dir_no_follow`, and enforce `confirmed: true` at the Rust boundary. |
| **TOCTOU / Symlink / Junction Swap** | `ExclusiveFileLockHandle` (`CreateFileW` with `dwShareMode=0`, `FILE_FLAG_OPEN_REPARSE_POINT`) held across download/verify/promote/delete. Re-check `check_ancestors_and_self_reparse_free` and `check_existing_tree_reparse_free` immediately prior to promotion/removal. |
| **ZIP / Archive Bomb / Traversal (if bundled model `.zip` supported)** | Reuse `addons.rs` streamed `Read::take` bounded extractor (`validate_entry_safety` rejecting `..`, `:`, reserved names, Unix symlinks) rather than trusting header sizes. |
| **Resume Data Corruption** | Require matching URL + `ETag`/`Last-Modified` validator + exact `HTTP 206` + `Content-Range` start byte equality before appending; otherwise truncate to 0 and restart cleanly. |
| **Corrupt / Tampered Weights Marked Healthy** | SHA-256 + size verified in `.staging` before atomic promotion; receipt records exact `verification_status` (`verified_against_trusted_hash` vs `self_hashed_unverified_source` vs `corrupt_or_tampered`). |
| **Concurrent Multi-Instance Corruption** | Per-`model_id` cross-process OS handle lock in `models\.locks\<model_id>.lock` plus in-process active set + `OperationRegistry` preventing simultaneous download/delete of the same model. |
| **Sensitive Credential / Log Leakage** | No HF token or bearer header persisted in plaintext files or settings JSON; if gated HF support is enabled later, require Windows Credential Manager (`keyring` or DPAPI) and sanitize URLs/headers in `pm-log` and `.jsonl` logs via `sanitize_pip_log_line`-style redaction. |

---

## 9. Python & Model Compatibility Design

### 9.1 Strict State Separation
Preserve the Milestone 4 invariant and extend it cleanly for AI features (`captions`, `bgremove`, `imagen`, `colour`):

1. **Managed Environment Integrity (`EnvironmentStatus` — Milestone 4):**
   - `valid` | `incomplete` | `damaged` | `untrusted`
   - A clean venv with 0 packages is still `valid` (`environment_healthy: true`).
2. **Python Package Module State (`ModuleInstallState` — Milestone 4):**
   - Each of the 11 modules reported independently: `missing` | `installed` | `import_failed` | `incompatible`.
3. **Model Artifact State (`ModelInstallState` — Milestone 5):**
   - `not_installed` — no installed artifact and no partial staging.
   - `partial_resumable` — `.staging` contains incomplete `.part` + valid `download_state.json`.
   - `installed_verified` — artifact present, receipt valid, SHA-256 verified against trusted expected checksum.
   - `installed_unverified_source` — artifact present and self-hashed consistently, **but catalog source lacks trusted reference checksum**.
   - `corrupt` — file missing, size mismatch, SHA-256 mismatch, or invalid receipt.
   - `untrusted` — path/reparse violation or tampered receipt ownership mismatch.
   - `incompatible` — artifact installed but host/Python constraints fail (e.g., 32-bit Python selected for 64-bit-only requirement).
4. **Feature Readiness Matrix (`FeatureReadinessSummary` — Combined View):**
   Evaluating a feature (e.g. `captions` using Whisper `turbo`) checks **all** prerequisites without conflating them:
   - `python_environment_healthy` (`env_status == Valid`)
   - `required_modules_import_ok` (for example `whisper`, `torch`, `moviepy`, `numpy` all `Installed` + `import_ok`)
   - `at_least_one_compatible_model_installed` (model receipt valid and not `corrupt`/`untrusted`/`incompatible`)
   - `hardware_compatibility_status` (check 64-bit OS & Python `arch_bits == 64` for `requires_64bit_python`; check available disk space for inference/weights; report GPU/CUDA as `"not_probed"` or via factual `torch.cuda.is_available()` ONLY when an environment already has verified `torch` — **never** inventing GPU requirements or auto-installing CUDA PyTorch!)

### 9.2 Invariant Rules
- Installing Python `whisper` + `torch` does **NOT** mark `captions` ready if no Whisper model is installed.
- Downloading `u2net.onnx` does **NOT** mark `bgremove` functional unless a managed Python environment has `rembg`, `onnxruntime`, `pil`, `numpy` passing import verification.
- Model download, model verification, Python package installation, model initialization, and future inference remain separate explicit operations.

---

## 10. Frontend Design Proposal

### 10.1 Integration into `AddonsScreen.tsx`
Preserve the existing dark styling (`theme.css`: `--bg`, `--panel`, `--panel2`, `--line`, `--accent`, `.card.flush`, `ItemRow`, `StatusPill`, `TagBadge`, `ProgressBar`) and keep `PythonRuntimesSection.tsx` undisturbed:
- Create `src/components/ModelManagementSection.tsx` rendered inside `AddonsScreen.tsx` when `filter === "all" || filter === "models"`.
- Keep the existing `Cache & Model Directories` card below it (so users still have quick `Open folder` / `Change STT models folder` visibility).

### 10.2 Planned UI Sections in `ModelManagementSection.tsx`
1. **Storage Summary & Readiness Strip:**
   - Displays canonical managed models root (`%LOCALAPPDATA%\com.independent.flexproductmanager\models`), total managed disk usage, free disk space, `Refresh Scan` button, and optional `Clean Orphaned Staging` action.
   - Displays active environment Feature Readiness pills (`Captions`, `Background Removal`, `Image Generation`) showing clearly what is missing (e.g. `"Python Modules Missing"` vs `"No Model Downloaded"` vs `"Ready"`).
2. **Category Sections & Filters:**
   - **Whisper Speech Recognition Models (10):** Default shows recommended sizes (`turbo`, `large`, `medium`, `small`, `base`) + toggles via persisted `AppSettings.show_all_whisper` ("Show all Whisper sizes").
   - **Background Removal ONNX Models (4):** `U²-Net`, `U²-Net Lite`, `IS-Net General`, `Silueta`.
   - **Diffusion Image Models (2):** `SD Turbo`, `Stable Diffusion 1.5` (clearly showing metadata/verification provenance & disk requirement).
   - *(Deferred / Gated placeholders if unapproved in Step 1 decision)*: STT Engines (5) and Helper Binaries (3) shown as explicit `"Not Configured / Source Verification Required"` items rather than fake download buttons.
3. **Per-Model Row (`ItemRow`) UX:**
   - **Pills:** Installation/Integrity pill (`Verified` `ok`, `Self-Hashed (Unverified Source)` `warn`, `Partial (Resume Available)` `warn`, `Corrupt` `bad`, `Source Unconfigured` `neutral`), `Update Available` pill (`accent`) when catalog version > receipt version, plus `Verified Compatibility` / `Modules Missing` tag.
   - **Meta:** Category, file format, verified/expected size or installed byte size, SHA-256 prefix (selectable monospace text), provenance note.
   - **Actions:**
     - `Download` (or `Resume Download` when `partial_resumable`; disabled when `source == null`, `anyCompatible` blocks? allow download with compatibility warning OR disable cleanly; disabled if lock active).
     - `Verify Hash` (re-streams SHA-256 check on installed model).
     - `Update` / `Reinstall` (confirmation modal if overwriting valid existing artifact).
     - `Discard Partial` (clears `.staging` for that `model_id`).
     - `Delete…` (opens confirmation `Modal` naming exact `model_id`, file size freed, and managed folder — never arbitrary paths!).
   - **Progress & Cancellation:** Reuse `.row-prog` + `<ProgressBar />` (displaying byte counters `gotBytes / totalBytes` + percentage) and an inline `Cancel` button routed via `operationId` using `applyProgressEventToRowJobs` isolation.
4. **Empty, Loading & Error States:**
   - Loading: `"Scanning managed models and verifying receipts..."`
   - Empty installed state: `"No managed AI models installed yet. Choose a verified model below to download into isolated application storage."`
   - Recoverable errors: rendered via `formatIpcError` structured `ModelCommandError` (`code`, `message`, `recovery_hint`).

---

## 11. Tauri IPC Proposal

All commands validate inputs authoritatively in Rust (`model_id`, `operation_id`, `confirmed`), run blocking WinHTTP/hashing/FS I/O on `tauri::async_runtime::spawn_blocking`, release locks reliably via RAII, and emit `pm-progress` + sanitized `pm-log` events. Never expose URLs, package args, or deletion paths as IPC arguments.

| Tauri Command | Input Args | Return Type (`Result<T, PythonCommandError>` / `ModelCommandError`) | Purpose |
|---|---|---|---|
| `list_model_catalog` | *(none)* (or `include_all_whisper: Option<bool>`) | `ModelCatalogView` | Returns static/signed allowlisted catalog entries with provenance & verification status. |
| `scan_managed_models` | *(none)* | `ManagedModelsOverview` | Inspects `%LOCALAPPDATA%\...\models\`, validates receipts/sizes/reparse safety, detects `.staging` partials & orphans, returns storage totals. |
| `inspect_managed_model` | `model_id: String` | `ManagedModelStatus` | Deep single-model receipt/path/compatibility inspection. |
| `download_managed_model` | `model_id: String, operation_id: Option<String>` | `ModelDownloadResult` | Acquires cross-process lock, checks disk space, streams HTTPS (with validated `Range` resume), verifies SHA-256 & size, promotes atomically, writes receipt. |
| `cancel_model_operation` | `operation_id: String` | `CancelOperationResult` | Sets `AtomicBool` cancel flag ONLY for matching active model operation ID. |
| `verify_managed_model` | `model_id: String` | `ManagedModelStatus` | Re-computes full streaming SHA-256 on installed file and updates/reports integrity state. |
| `discard_partial_model_download` | `model_id: String, confirmed: bool` | `CleanupResult` | Safely removes owned `.staging` partial data for `model_id` after explicit confirmation. |
| `delete_managed_model` | `model_id: String, confirmed: bool` | `DeleteModelResult` | Confirmation-gated removal strictly inside `models\installed\<model_id>\`; verifies receipt & containment; never deletes external caches. |
| `cleanup_orphaned_model_staging` | `confirmed: bool` | `CleanupResult` | Confirmation-gated removal of orphaned/abandoned `.staging` folders whose owning PID is no longer active and lock is unheld. |
| `evaluate_feature_model_readiness` | `env_id: Option<String>` | `Vec<FeatureReadinessSummary>` | Joins Milestone 4 Python environment/module status with Milestone 5 installed model state cleanly without mutation. |
| `set_show_all_whisper_setting` | `show_all: bool` | `StorageInfo` | Persists existing `AppSettings.show_all_whisper` preference cleanly. |

*(Optional later step only if user approves: `import_local_model_file` using verified dialog + hash check into `installed\<model_id>`, and `save_hf_token` / `clear_hf_token` backed by Windows Credential Manager rather than plaintext files.)*

---

## 12. Detailed Implementation Roadmap

### Step 0 — Architecture Investigation & Planning *(Current Deliverable)*
- Investigate codebase & reference metadata; produce `MILESTONE_5_MODEL_MANAGEMENT_PLAN.md`; confirm architectural scope & decisions.

### Step 1 — Model Catalog & Metadata (`model_catalog` / `model_manager.rs` Foundation)
- **Objective:** Define strict allowlisted catalog types, model ID validation, provenance flags (`IntegrityMode`, `metadata_verified`), compatibility specs, and URL/host validation rules.
- **Files:** `src-tauri/src/model_manager.rs` (new, Step 1 scope), `src-tauri/src/lib.rs` (`pub mod model_manager;`).
- **Security:** Reject arbitrary URLs/IDs, reserved Windows names, non-HTTPS URLs, credentials in URLs, non-allowlisted hosts.
- **Tests:** ID allowlist/reserved name rejection, URL scheme/host validation, catalog lookup, provenance honesty checks (`metadata_verified` false unless verified checksum/URL supplied).
- **Acceptance:** Compiles cleanly; all catalog unit tests pass; no download/filesystem side effects yet.
- **Depends on:** Step 0 approval + User decisions on initial catalog scope & source verification.

### Step 2 — Secure Model Storage, Cross-Process Locking & Receipts
- **Objective:** Implement `%LOCALAPPDATA%\com.independent.flexproductmanager\models\` resolution (`SHGetKnownFolderPath`), disk-space preflight, `ExclusiveFileLockHandle` per `model_id`, `.fpm_model_receipt.json` creation/validation, reparse/symlink protection, orphan staging detection, and confirmation-gated deletion.
- **Files:** `src-tauri/src/model_manager.rs`, shared OS-helper extraction from `src-tauri/src/python_environment.rs` (minimal refactor if clean, keeping all Milestone 4 tests green).
- **Tests:** Canonical containment, UNC/device/traversal rejection, NTFS junction/symlink rejection, receipt tamper detection, two-process lock contention, confirmed vs unconfirmed deletion, orphan staging detection.
- **Acceptance:** Zero deletions outside `models\`; all Milestone 1–4 regressions pass.
- **Depends on:** Step 1.

### Step 3 — Streaming HTTPS Download Manager & Integrity Verification
- **Objective:** Implement WinHTTP streaming downloader + `127.0.0.1` loopback test transport, validated HTTP `Range` / `206` vs `200` fallback, `ETag`/`Last-Modified` mismatch detection, timeout & bounded retry logic, chunked cancellation, incremental `Sha256` verification, corrupt-file rejection, and atomic `.staging` → `installed` promotion.
- **Files:** `src-tauri/src/model_manager.rs`, shared low-level WinHTTP helper or extension in `api_client.rs`.
- **Tests:** Local `TcpListener` synthetic HTTP server tests for full download, `Range` `206` resume, `200 OK` fallback truncation, `ETag` invalidation restart, cancel flag mid-stream, read timeout handling, SHA-256 valid vs mismatch rejection, size limit breach, insufficient disk space, interrupted download recovery.
- **Acceptance:** Handles large multi-MB synthetic streams in constant bounded memory (~64 KB buffer); zero partial files promoted on failure/cancel.
- **Depends on:** Step 2.

### Step 4 — Model Lifecycle Integration, Compatibility Engine & Tauri IPC
- **Objective:** Wire lifecycle commands (`scan`, `inspect`, `download`, `cancel`, `verify`, `delete`, `cleanup_orphaned`), operation cancellation registry, `pm-progress`/`pm-log` emission, `spawn_blocking`, and Feature Readiness evaluation joining `python_environment`/`python_packages` with `model_manager`.
- **Files:** `src-tauri/src/models.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/model_manager.rs`.
- **IPC & Security:** 10–11 new Tauri commands; enforce `confirmed: true` on delete/cleanup; structured `PythonCommandError` (or unified command error) serialization; operation-ID cancellation isolation; sanitized log lines.
- **Tests:** IPC validation, unknown `model_id` rejection, confirmation gate enforcement, progress operation-ID monotonicity, cancellation routing, offline installed-model verification, compatibility matrix (`python_healthy` + `modules_missing` + `model_installed` vs `ready`).
- **Acceptance:** Complete Rust test suite + Clippy pass with zero regressions.
- **Depends on:** Step 3 + Milestone 4 backend.

### Step 5 — Frontend Model Management UI (`Add-ons → Local Models`)
- **Objective:** Add TypeScript interfaces & typed IPC wrappers (`no any`), create `ModelManagementSection.tsx`, integrate into `AddonsScreen.tsx` without disrupting `PythonRuntimesSection.tsx`, wire `pm-progress` byte counters & cancel buttons in `App.tsx`, and persist `show_all_whisper`.
- **Files:** `src/types/app.ts`, `src/services/ipc.ts`, `src/utils/pythonUi.ts` (or `src/utils/modelUi.ts`), `src/components/ModelManagementSection.tsx`, `src/screens/AddonsScreen.tsx`, `src/App.tsx`, `tests/modelUi.test.mjs`.
- **Tests:** Node/SSR UI render + logic tests for loading, empty, partial/resume, corrupt/untrusted warnings, compatibility readiness pills, delete confirmation modal wiring, byte progress + operation-ID cancellation isolation.
- **Acceptance:** `tsc && vite build`, UI tests, `cargo test`, `cargo clippy`, and `tauri build --no-bundle` all pass.
- **Depends on:** Step 4.

### Step 6 — End-to-End Compatibility Verification, Recovery Audit & Final Verification
- **Objective:** Verify full end-to-end interrupted download recovery, restart re-verification, multi-feature readiness transitions (`captions`, `bgremove`, `imagen`, `colour`), Milestone 1–4 regression sweep, and safe non-destructive desktop verification.
- **Tests:** Synthetic end-to-end integration tests across storage + download + receipt + Python readiness + UI states.
- **Acceptance:** Zero regressions across Milestones 1–5; explicit documentation of any remaining unverified external URLs/hashes or CUDA runtime probes.
- **Depends on:** Step 5.

---

## 13. Test Strategy

All 20 scenarios use synthetic files, temporary managed roots, and local ephemeral `127.0.0.1` `TcpListener` HTTP servers (never hitting multi-GB public downloads or real user directories):

1. **Model ID Allowlist Validation:** Reject `../`, `:`, `/`, `\`, spaces, empty, >64 chars, Windows reserved names (`CON`, `NUL`, `COM1`).
2. **URL & Host Rejection:** Reject arbitrary URLs not in catalog, query credential leaks, unknown domains, redirect chains escaping allowlist.
3. **HTTPS Enforcement:** Reject `http://example.com`, `ftp://`, `file://`, `javascript:` (loopback HTTP allowed solely for explicit `#[cfg(test)]` loopback fixture).
4. **Download Cancellation:** Abort active transfer via `AtomicBool`; keep `.part` cleanly in `.staging`; verify `installed\` stays untouched and operation finishes `Cancelled`.
5. **Download Timeout:** Local server stalls mid-body; transfer aborts after bounded timeout and preserves resumable/safe state.
6. **Interrupted Download Recovery:** Simulate abrupt drop; verify `.staging\<id>.part` + `download_state.json` detected on `scan_managed_models`, then resumed cleanly cleanly to promotion.
7. **HTTP Range Support Handling:** Test `206 Partial Content` + matching `ETag` appends accurately; test `200 OK` response truncates/restarts cleanly; test changed `ETag` restarts cleanly; verify mismatched `Content-Range` fails closed.
8. **SHA-256 Verification:** Full streamed hash matches expected 64-hex digest before atomic rename.
9. **Invalid Checksum Detection:** Local server sends altered byte payload; hash check fails, corrupt staging artifact is never promoted, and any pre-existing valid model remains intact.
10. **Insufficient Disk Space:** Preflight rejects when `required_bytes` exceeds mocked/reported available bytes before network transfer starts.
11. **Reparse-Point & Traversal Rejection:** Create Windows NTFS directory junction and symlink inside `models\` and lock path; verify scan/download/verify/delete all refuse safely.
12. **Safe Temporary File Cleanup:** Failed download or `discard_partial` deletes only `.staging\<owned>` without following symlinks or touching sibling staged models.
13. **Atomic Promotion:** Verify staging → `installed\<model_id>\` rename leaves valid receipt + payload; simulate Windows locked target during update and verify rollback preserves previous version.
14. **Model Receipt Validation:** Missing field, unknown field (`deny_unknown_fields`), tampered `artifact_sha256`, path mismatch, or missing payload file flagged explicitly as `corrupt`/`untrusted`.
15. **Cross-Process Locking:** Spawn child helper holding `ExclusiveFileLockHandle` on `<model_id>.lock` and verify second process fails closed immediately with `lock_contended`, succeeding after child exits.
16. **Model Deletion Confirmation:** `delete_managed_model(..., false)` fails closed with `confirmation_required`; `confirmed: true` with invalid/missing receipt or outside path refuses deletion; valid managed model deletes cleanly.
17. **Orphan Detection:** Dead-PID `.staging` dirs and unreceipted folders inside `models\installed\` surfaced distinctly by `scan_managed_models` and cleaned safely via confirmed orphan cleanup.
18. **Python Package / Model Compatibility:** Verify matrix behavior: (a) model verified + Python venv empty → `Modules Missing` (not ready); (b) Python modules verified + model missing → `Model Missing` (not ready); (c) 32-bit Python + 64-bit model → `Incompatible`; (d) all verified → `Ready`.
19. **Offline Model Availability:** Disconnect/no-network mode (`scan_managed_models` + `verify_managed_model` + `evaluate_feature_model_readiness`) works completely offline using existing receipts and files.
20. **Milestone 1–4 Regressions:** All existing Cargo tests (currently 79) + Step 5 UI tests (7) continue passing alongside Milestone 5 suites.

---

## 14. Acceptance Criteria (Milestone 5 Overall)

Milestone 5 is complete only when:
- Managed models live exclusively inside canonical `%LOCALAPPDATA%\com.independent.flexproductmanager\models\`, completely isolated from `python_envs\`.
- Zero arbitrary frontend URLs, pip args, executables, or deletion paths exist in IPC contracts.
- Streamed HTTPS downloads run in bounded RAM, validate `Range`/`ETag` semantics cleanly, support cancellation, verify SHA-256 before atomic promotion, and reject/quarantine corrupt data.
- Receipt validation distinguishes `verified_against_trusted_hash`, `self_hashed_unverified_source`, and `corrupt_or_tampered` honestly.
- Destructive repair/delete/cleanup operations enforce `confirmed: true` in Rust and reject reparse points/outside paths.
- Feature readiness clearly separates environment integrity, Python module status, model verification status, and hardware constraints.
- Full Rust test suite (`cargo test`), `cargo clippy --all-targets`, UI tests, `tsc && vite build`, and `tauri build --no-bundle` all pass cleanly.

---

## 15. Risks & Unresolved Questions

1. **Unverified Source URLs & Checksums:** Without confirmed upstream URLs/hashes or a live signed catalog server, hardcoded third-party CDN URLs/hashes would violate project integrity rules or break silently if upstream assets move.
2. **Large Multi-File Diffusion Models (Diffusers):** `sd-turbo` and `sd-1.5` consist of multiple subdirectory weights/configs (`model_index.json`, `unet/*.safetensors`, `vae/*`, etc.) rather than one `.pt`/`.onnx` file — downloading and verifying multi-file trees requires a file-list manifest per model ID.
3. **Executable Helper Binaries (`ffmpeg`, `yt-dlp`, `deno`) & STT Venv Prefetching:** Downloading executables or running downloaded STT engine Python scripts elevates supply-chain risk compared to passive weight files.
4. **WinHTTP vs `reqwest` Tradeoff:** Existing `api_client.rs` uses native WinHTTP (zero external crate bloat, fast compile, native Windows proxy/TLS store), which cleanly extends to streaming reads + headers; adding `reqwest`+`tokio` would enlarge Cargo deps unnecessarily unless HTTP/2 or custom multipart streaming becomes mandatory.

---

## Decision & Next-Step Handoff

### What Was Verified
- Completed Milestone 1–4 codebase (`addons.rs`, `api_client.rs`, `crypto_p256.rs`, `python_manager.rs`, `python_environment.rs`, `python_packages.rs`, `storage.rs`, `commands.rs`, `models.rs`, `AddonsScreen.tsx`, `App.tsx`, `tauri.conf.json`).
- Existing reusable security primitives (`FOLDERID_LocalAppData`, `GetDiskFreeSpaceExW`, `ExclusiveFileLockHandle`, `check_existing_tree_reparse_free`, `remove_dir_no_follow`, WinHTTP HTTPS FFI, ECDSA P-256 verification, `PythonOperationRegistry`, `pm-progress`/`pm-log`).
- Reference model categories, 24 catalog item identifiers/labels across 5 categories, and reference UI/IPC structure documented from Phase 1 static inspection (`architecture_report.md`, `PHASE_4B_FEATURE_PARITY_ROADMAP.md`).

### What Remains Unknown
- Exact official download URLs, mirrors, expected byte sizes, and SHA-256 digests for the reference models.
- Whether upstream hosts support HTTP `Range` (`206`) + strong `ETag` resumption.
- Whether remote signed model catalog JSON (`RemoteCatalogAdapter` extension) will supply checksums/URLs or whether Milestone 5 starts with offline/verified-source catalog metadata + local verified import/local test server.
- Exact `flex_stt_engines.py` CLI contract, STT engine provisioning scope, helper binary execution policy, and GPU/VRAM runtime detection thresholds.

### What Requires Your Decision Before Step 1
1. **Milestone 5 Catalog Scope:** Which categories should be active in Step 1 (`Whisper 10` + `Background Removal 4 ONNX` + `Image Diffusion 2` weight files only, OR also `Helper Binaries 3` executables and `5 STT Engines`)? *(Recommendation: implement weights catalog first — Whisper `.pt`, Rembg `.onnx`, Image Diffusion metadata — and keep native executable helpers & STT `--prefetch` behind a separate explicit security review step.)*
2. **Download Source & Checksum Authority:** Should Step 1 rely strictly on a **local/signed-manifest-driven catalog** (`integrity_mode: "signed_manifest_pending"` + `"local_import_only"` until you provide/verify pinned URLs & SHA-256 digests or host a catalog server), OR do you have approved official open-source model URLs + SHA-256 digests to pin directly in Step 1?
3. **Storage & Legacy Cache Relationship:** Confirm `%LOCALAPPDATA%\com.independent.flexproductmanager\models\` as the sole managed write root while keeping `AppSettings.stt_models_dir`, `%USERPROFILE%\.u2net`, and `%USERPROFILE%\.cache\huggingface\hub` read-only unless explicitly imported/verified.
4. **Gated Hugging Face Models (`indicconformer`, `sravaani`):** Should HF token storage (via Windows Credential Manager, never plaintext `hf_token.txt`) be deferred until STT engines are scoped, or included in Milestone 5?

### Recommended First Implementation Step
Once you approve this plan and confirm the decisions above, start with **Step 1: Model Catalog & Metadata (`src-tauri/src/model_manager.rs` foundation)** — defining the allowlisted model catalog types, ID/URL validators, compatibility specs, honest `IntegrityMode`/`metadata_verified` provenance flags, and unit tests before creating storage directories or network downloaders in Steps 2–3.

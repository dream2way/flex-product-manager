# Milestone 6 – Step 4A: Reference STT Feature-Parity Audit

**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Reference Binary Audited (Read-Only):** `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe`  
**Audit Date:** 2026-12-17  
**Boundary:** Read-only static & codebase audit only. No packages installed, no model weights downloaded, no settings modified, no registry/ACL/UAC/MediaCore writes, and reference executable / REA repository left untouched.

---

## Evidence Classification Legend

Every claim in this document is labeled by evidence class so facts are never mixed with speculation:
- **[Static – Ref Binary]**: Directly observed in read-only inspection of `Flex-Product-Manager-3.0.4-Windows-x64 (1).exe` (PE SHA-256 `b877b2f73e79d491bd606d1e437dd94e929336d16cdae0e9b759bcfe8ead3cea`, inner PE `FlexProductManager.exe` at file offset `492550` with `.text` / `.rdata` virtual-address pointer resolution).
- **[Static – Existing Clean-Room Code/Docs]**: Directly observed in `C:\Users\Admin\Downloads\flex-product-manager` (`src/`, `src-tauri/src/`, `tests/`, and prior reports).
- **[Runtime – Host Check]**: Directly observed by read-only filesystem checks or running existing baseline unit tests on the host.
- **[Unknown / External]**: Not present inside `Flex-Product-Manager-3.0.4-Windows-x64 (1).exe` or workspace source; requires external documentation, upstream/panel artifact inspection, or explicit user approval before Step 4B implementation.

---

## 1. Reference Feature Inventory

### 1.1 Reference Binary Architecture Overview
- **[Static – Ref Binary]**: `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe` (`3,375,616` bytes, `pe32-plus` x86_64) is a two-stage self-extracting installer stub containing:
  - Embedded `WebView2Loader.dll` at file offset `324288` (`imageBase 0x180000000`).
  - Embedded application PE `FlexProductManager.exe` at file offset `492550` (`imageBase 0x140000000`), built on custom Rust + `tao`/`wry` (`pmpm://localhost/index.html`, `window.__pmEvent`, `window.__pmReply`) rather than Tauri.
  - Note: No Authenticode PE security directory (`security_directory.status = "absent"`).
- **[Runtime – Host Check]**: `%LOCALAPPDATA%\Programs\Flex Product Manager`, `%LOCALAPPDATA%\FlexGUI`, `%USERPROFILE%\.flexgui`, and `%APPDATA%\.flexgui` all do **not** exist on this host. Launching the reference installer `.exe` was intentionally avoided because it extracts `FlexProductManager.exe` + `WebView2Loader.dll` into `%LOCALAPPDATA%\Programs\Flex Product Manager` and mutates installation state.
- **[Unknown / External]**: The reference frontend `index.html` asset served via `pmpm://localhost/index.html` is lazy-initialized in compressed/encoded form inside `main.rs` and was not plaintext-recoverable without running or decompiling the custom binary; therefore, **live UI screenshots and exact HTML DOM selectors of `3.0.4` are unverified at runtime**. However, the entire Rust backend STT IPC surface (`src/bridge.rs`, `src/stt.rs`), catalog structs (`1888304..1888984`), package arrays, environment variables, progress messages, and error strings were directly recovered from `.rdata` and `.text`.

### 1.2 Reference STT Capability Inventory
| Capability | Evidence Status | Description from Reference Binary |
|---|---|---|
| **5-Engine Catalog (`stt_scan`)** | **[Static – Ref Binary]** | Exposes 5 fixed engines (`qwen3-asr`, `moonshine`, `canary`, `indicconformer`, `sravaani`) with `rank`, `label`, `maker`, `figures`, `gated`, `terms_url`, `ready`, `has_token`, `python_ready`, and `models_dir`. |
| **Per-Engine Isolated Python Venv (`stt_install`)** | **[Static – Ref Binary]** | Resolves active Python 3 interpreter (`chosen_python.txt` / discovery); creates isolated venv under `%LOCALAPPDATA%\FlexGUI\envs\<engine_id>` via `<python> -m venv <dir>`, resolving `<venv>\Scripts\python.exe`. |
| **Engine-Specific `pip` Dependency Install** | **[Static – Ref Binary]** | Runs `<venv>\Scripts\python.exe -m pip install --upgrade <packages...>` using 1 of 3 compiled package lists (`qwen`, `moonshine`, `hf`). |
| **Model Weight Prefetch Subprocess (`--prefetch`)** | **[Static – Ref Binary]** | Invokes external helper `<panel_dir>/.../flex_stt_engines.py --engine <engine_id> --prefetch` inside the engine's venv with `HF_HOME`, `FLEX_MOONSHINE_CACHE`, `PYTHONUNBUFFERED=1`, and (if configured) `HF_TOKEN` + `HUGGING_FACE_HUB_TOKEN`. |
| **Cancellation (`cancel_job`)** | **[Static – Ref Binary]** | Registers active STT install jobs under key `stt:<engine_id>`; cancellation aborts pip/prefetch and logs `"CANCELLED"`. |
| **Configurable Models Folder (`stt_choose_folder`)** | **[Static – Ref Binary]** | Opens WinForms `FolderBrowserDialog` (`"Choose folder for Auto Captions local models"`), creates folder if needed, persists `models_dir` in `~/.flexgui/stt_engines.json`, and emits `"Caption models folder set to <path>"`. Default Windows root: `%LOCALAPPDATA%\FlexGUI\stt_models`. |
| **Hugging Face Token Management (`stt_save_token`, `stt_clear_token`)** | **[Static – Ref Binary]** | Saves raw token string to `~/.flexgui/hf_token.txt` (rejects empty token with `"Token is empty."`); clears by removing `hf_token.txt`. Zero `keyring`, DPAPI, or `CredWriteW` calls exist in the reference binary. |
| **Gated Model Enforcement** | **[Static – Ref Binary]** | Blocks `indicconformer` and `sravaani` installation when `hf_token.txt` is empty/missing: `"<label> is a gated Hugging Face model. Accept its terms on Hugging Face and save your HF token first."` |
| **Engine Removal (`stt_remove`)** | **[Static – Ref Binary]** | Deletes downloaded engine weights and updates `stt_engines.json`, reporting `"Removed <label> weights."` |
| **Diagnostics Cross-Link (`fix_scan`)** | **[Static – Ref Binary]** | `src/stt.rs` instructs `"No working Python 3 interpreter found. Check the Fix tab first."` when no base Python 3 interpreter is available. |

---

## 2. Five-Engine Technical Specifications

Decoded from the five contiguous `136`-byte `SttEngineSpec` records at `innerOff = 1888304..1888984` (`VA 0x1401ce230..0x1401ce4c0`) and `.text` dispatch offsets `0x6a12d`, `0x6a49c`, `0x6ab23`:

| # | Engine ID | Tier (`+16`) | Stack (`+32`) | Display Name (`+48`) | Maker (`+64`) | Reference Figures / Size Note (`+80`) | Gated (`+132`) | Repos (`+112`) | Terms URL (`+96`) |
|---|---|---|---|---|---|---|---|---|---|
| 1 | `qwen3-asr` | `top` | `qwen` | `Qwen3-ASR 0.6B` | `Alibaba` | `93.6% accuracy (Open ASR Leaderboard, English) · 30 languages · ~1.9 GB + 1.9 GB aligner` | `false` | `Qwen/Qwen3-ASR-0.6B`, `Qwen/Qwen3-ForcedAligner-0.6B` | `None` |
| 2 | `moonshine` | `top` | `moonshine` | `Moonshine Medium` | `Moonshine AI` | `93.3% accuracy (Open ASR Leaderboard, English) · 10 languages · ~420 MB` | `false` | `&[]` (none in HF slice; fetched by `moonshine-voice`) | `None` |
| 3 | `canary` | `top` | `hf` | `NVIDIA Canary 1B v2` | `NVIDIA` | `92.9% accuracy (Open ASR Leaderboard, English) · 25 European languages · ~4 GB` | `false` | `nvidia/canary-1b-v2` | `None` |
| 4 | `indicconformer` | `india` | `hf` | `AI4Bharat IndicConformer 600M` | `AI4Bharat` | `86.2% Hindi (SraVaani paper) · 22 Indian languages · ~2.4 GB · gated` | `true` | `ai4bharat/indic-conformer-600m-multilingual` | `https://huggingface.co/ai4bharat/indic-conformer-600m-multilingual` |
| 5 | `sravaani` | `india` | `hf` | `SraVaani 1.0` | `IISc · ARTPARK` | `86.0% Hindi, best 17-language average · 63 Indian languages · ~900 MB · gated` | `true` | `ARTPARK-IISc/SraVaani-1.0` | `https://huggingface.co/ARTPARK-IISc/SraVaani-1.0` |

### Per-Engine Deep Dive

#### 2.1 `qwen3-asr` — Qwen3-ASR 0.6B
- **Repos**: `Qwen/Qwen3-ASR-0.6B` + `Qwen/Qwen3-ForcedAligner-0.6B` **[Static – Ref Binary]**.
- **Python & Packages**: Requires base Python 3.x (`python_ready`); venv `%LOCALAPPDATA%\FlexGUI\envs\qwen3-asr`; pip installs `qwen-asr==0.0.6`, `torch`, `transformers==4.57.6`, `accelerate==1.12.0` **[Static – Ref Binary]**. (Exact Python minor version floor e.g. 3.9–3.12 and CPU vs CUDA `torch` wheel index are **[Unknown / External]**.)
- **Storage Locations**:
  - Venv: `%LOCALAPPDATA%\FlexGUI\envs\qwen3-asr\Scripts\python.exe` **[Static – Ref Binary]**.
  - Weights: `<models_dir>` under Hugging Face `HF_HOME` layout (`models--Qwen--Qwen3-ASR-0.6B` / `models--Qwen--Qwen3-ForcedAligner-0.6B` under `hub/` or mirror cache; whether `qwen3-asr` also writes under `<models_dir>\qwen` vs `<models_dir>\hf` inside `flex_stt_engines.py` is **[Unknown / External]** — `.rdata` contains both `qwen` stack tag and `hf` cache directory string).
- **Install & Prefetch Command**: `<venv>\Scripts\python.exe -m pip install --upgrade qwen-asr==0.0.6 torch transformers==4.57.6 accelerate==1.12.0`, followed by `<venv>\Scripts\python.exe <path>/flex_stt_engines.py --engine qwen3-asr --prefetch` **[Static – Ref Binary]**.
- **Removal/Repair**: `stt_remove` deletes cached weights and updates `stt_engines.json`; re-running `stt_install` uses `pip install --upgrade` and `--prefetch` **[Static – Ref Binary]**.
- **Known Limitations**: Large footprint (~3.8 GB combined ASR + ForcedAligner); unpinned `torch` wheel may pull multi-GB CUDA or mismatched CPU builds depending on Python version and PyPI default index.

#### 2.2 `moonshine` — Moonshine Medium
- **Repos**: No Hugging Face repo in static `repos` slice (`&[]`); weights are retrieved by `moonshine-voice` / `flex_stt_engines.py` using `FLEX_MOONSHINE_CACHE` **[Static – Ref Binary]**.
- **Python & Packages**: Venv `%LOCALAPPDATA%\FlexGUI\envs\moonshine`; pip installs `moonshine-voice` (unpinned version in reference) **[Static – Ref Binary]**.
- **Storage Locations**:
  - Venv: `%LOCALAPPDATA%\FlexGUI\envs\moonshine\Scripts\python.exe`.
  - Weights: `<models_dir>\moonshine` via `FLEX_MOONSHINE_CACHE`; `src/stt.rs` strings also reference `mirror--` and macOS `Library/Caches/moonshine_voice` **[Static – Ref Binary]**. Exact model filenames inside `<models_dir>\moonshine` are **[Unknown / External]**.
- **Install & Prefetch Command**: `pip install --upgrade moonshine-voice`, then `flex_stt_engines.py --engine moonshine --prefetch` with `FLEX_MOONSHINE_CACHE` set **[Static – Ref Binary]**.
- **Known Limitations**: Smallest footprint (~420 MB, 10 languages), but `moonshine-voice` version is unpinned in the reference binary and exact weight filenames/hashes are external to `FlexProductManager.exe`.

#### 2.3 `canary` — NVIDIA Canary 1B v2
- **Repos**: `nvidia/canary-1b-v2` **[Static – Ref Binary]**.
- **Python & Packages**: Static pointer verification at `.text+0x6ab23 -> 0x6ab45` proves all `"hf"` stack engines (`canary`, `indicconformer`, `sravaani`) install `PKG_SLICE_A`:
  `torch`, `torchaudio`, `transformers`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub`, `onnxruntime==1.20.1`, `onnx==1.20.1` **[Static – Ref Binary]**.
  Notice `nemo_toolkit` does **not** appear anywhere in the reference binary. How `flex_stt_engines.py` actually loads `nvidia/canary-1b-v2` (whether via ONNX/transformers export or an external helper/NeMo incompatibility) is **[Unknown / External]**.
- **Gated**: `false` **[Static – Ref Binary]**.
- **Storage & Prefetch**: Uses `HF_HOME` (`models--nvidia--canary-1b-v2` under `hub/`), ~4 GB, 25 European languages **[Static – Ref Binary]**.
- **Known Limitations**: Largest single download (~4 GB); multiple unpinned PyPI dependencies in `PKG_SLICE_A`; exact runtime inference code inside `flex_stt_engines.py` cannot be inspected from the PM binary alone.

#### 2.4 `indicconformer` — AI4Bharat IndicConformer 600M
- **Repos**: `ai4bharat/indic-conformer-600m-multilingual` **[Static – Ref Binary]**.
- **Gated**: `true`; `terms_url = https://huggingface.co/ai4bharat/indic-conformer-600m-multilingual`. Installation fails closed unless HF token is saved **[Static – Ref Binary]**.
- **Python & Packages**: Uses `"hf"` stack (`PKG_SLICE_A`: `torch`, `torchaudio`, `transformers`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub`, `onnxruntime==1.20.1`, `onnx==1.20.1`) **[Static – Ref Binary]**.
- **Storage & Prefetch**: Uses `HF_HOME` + `HF_TOKEN` / `HUGGING_FACE_HUB_TOKEN` passed to `flex_stt_engines.py --engine indicconformer --prefetch`, ~2.4 GB across 22 Indian languages **[Static – Ref Binary]**.
- **Known Limitations & Risks**: Gated access requires prior manual license acceptance on Hugging Face; reference binary stores token in plaintext `hf_token.txt`; many AI4Bharat/custom Hugging Face repos historically rely on custom `AutoModel` code (`trust_remote_code=True` risk — **[Unknown / External]** until `flex_stt_engines.py` / repo `config.json` is audited).

#### 2.5 `sravaani` — SraVaani 1.0
- **Repos**: `ARTPARK-IISc/SraVaani-1.0` **[Static – Ref Binary]**.
- **Gated**: `true`; `terms_url = https://huggingface.co/ARTPARK-IISc/SraVaani-1.0`. Installation fails closed unless HF token is saved **[Static – Ref Binary]**.
- **Python & Packages**: Uses `"hf"` stack (`PKG_SLICE_A`) **[Static – Ref Binary]**.
- **Storage & Prefetch**: Uses `HF_HOME` + `HF_TOKEN` / `HUGGING_FACE_HUB_TOKEN` passed to `flex_stt_engines.py --engine sravaani --prefetch`, ~900 MB across 63 Indian languages **[Static – Ref Binary]**.
- **Known Limitations & Risks**: Same gated token and custom-model-code audit concerns as `indicconformer`.

---

## 3. Exact Verified Dependency Versions

Recovered from static `&[&str]` slice tables in `FlexProductManager.exe` `.rdata` (`innerOff = 1886968..1887260`) paired with `.text` dispatch (`0x6a15a`, `0x6a4c3`, `0x6ab45`):

| Stack Tag | Engines | Exact Specifier in Reference Binary | Pinning Status |
|---|---|---|---|
| `qwen` | `qwen3-asr` | `qwen-asr==0.0.6` | **Exact pin verified** **[Static – Ref Binary]** |
| `qwen` | `qwen3-asr` | `torch` | **Unpinned in reference** **[Static – Ref Binary]** |
| `qwen` | `qwen3-asr` | `transformers==4.57.6` | **Exact pin verified** **[Static – Ref Binary]** |
| `qwen` | `qwen3-asr` | `accelerate==1.12.0` | **Exact pin verified** **[Static – Ref Binary]** |
| `moonshine` | `moonshine` | `moonshine-voice` | **Unpinned in reference** **[Static – Ref Binary]** |
| `hf` | `canary`, `indicconformer`, `sravaani` | `torch` | **Unpinned in reference** **[Static – Ref Binary]** |
| `hf` | `canary`, `indicconformer`, `sravaani` | `torchaudio` | **Unpinned in reference** **[Static – Ref Binary]** |
| `hf` | `canary`, `indicconformer`, `sravaani` | `transformers` | **Unpinned in reference** **[Static – Ref Binary]** |
| `hf` | `canary`, `indicconformer`, `sravaani` | `soundfile` | **Unpinned in reference** **[Static – Ref Binary]** |
| `hf` | `canary`, `indicconformer`, `sravaani` | `librosa` | **Unpinned in reference** **[Static – Ref Binary]** |
| `hf` | `canary`, `indicconformer`, `sravaani` | `sentencepiece` | **Unpinned in reference** **[Static – Ref Binary]** |
| `hf` | `canary`, `indicconformer`, `sravaani` | `huggingface_hub` | **Unpinned in reference** **[Static – Ref Binary]** |
| `hf` | `canary`, `indicconformer`, `sravaani` | `onnxruntime==1.20.1` | **Exact pin verified** **[Static – Ref Binary]** |
| `hf` | `canary`, `indicconformer`, `sravaani` | `onnx==1.20.1` | **Exact pin verified** **[Static – Ref Binary]** |

> **Important Security/Compatibility Finding:** Only **5** of the **14** package specifiers across the three stacks are version-pinned in the reference (`qwen-asr==0.0.6`, `transformers==4.57.6`, `accelerate==1.12.0`, `onnxruntime==1.20.1`, `onnx==1.20.1`). The other **9** specifiers (`torch`, `torchaudio`, `transformers` on `hf`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub`, `moonshine-voice`) are unpinned floating names in the reference executable.

---

## 4. UI and Workflow Documentation

### 4.1 Verified Workflow from Reference Backend (`src/bridge.rs` + `src/stt.rs`) **[Static – Ref Binary]**
1. **Discovery (`stt_scan`)**: Returns `{ models_dir, has_token, python_ready, engines: [...] }` where each engine contains `{ rank, id, label, maker, figures, gated, terms_url, ready, installed_at, ... }`.
2. **Models Directory Selection (`stt_choose_folder`)**: Launches Windows `FolderBrowserDialog` titled `"Choose folder for Auto Captions local models"`, creates the directory if valid, persists `models_dir` in `~/.flexgui/stt_engines.json`, and emits `"Caption models folder set to <dir>"`.
3. **Token Entry (`stt_save_token` / `stt_clear_token`)**:
   - Rejects blank token (`"Token is empty."`).
   - Saves to `~/.flexgui/hf_token.txt`, emits `"Saved Hugging Face token."`.
   - `stt_clear_token` deletes `~/.flexgui/hf_token.txt`, emits `"Cleared Hugging Face token."`.
4. **Installation Workflow (`stt_install` with `engine` ID)**:
   - Validates engine ID (`"Unknown caption engine: <id>"`).
   - Emits initial log/status: `"Installing local caption engine <id>..."` (`stt:<id>`).
   - If `gated == true` and token missing: fails immediately (`"<label> is a gated Hugging Face model. Accept its terms on Hugging Face and save your HF token first."`).
   - Checks resolved Python 3 (`"No working Python 3 interpreter found. Check the Fix tab first."`).
   - **Phase 1 (Venv)**: `"Creating Python environment for <label>..."` -> `<python> -m venv <LOCALAPPDATA>\FlexGUI\envs\<id>` -> verifies `<venv>\Scripts\python.exe`.
   - **Phase 2 (Pip)**: `"Installing packages for <label>..."` -> `<venv>\Scripts\python.exe -m pip install --upgrade <stack_packages>`. Supports cancellation (`CANCELLED`), failures emit `"Package install failed for <label>. Check Technical details."`.
   - **Phase 3 (Weight Prefetch)**: `"Downloading model weights for <label>..."` -> spawns `<venv>\Scripts\python.exe <flex_stt_engines.py> --engine <id> --prefetch`. Failures emit `"Weight prefetch failed for <label>. Check Technical details."` or `"Failed to launch prefetch helper: ..."`.
   - **Completion**: Persists `{ installed_at, ready }` to `stt_engines.json`, logs `"<label> installed and ready."` / `"<label> is ready for Auto Captions."`
5. **Cancellation (`cancel_job`)**: Cancels active job `stt:<engine_id>`, emitting `"Cancelling <job>..."` and `"cancelled"`.
6. **Removal (`stt_remove`)**: Removes downloaded weights and updates `stt_engines.json`, reporting `"Removed <label> weights."` (whether `stt_remove` also deletes the venv directory or preserves it is **[Unknown / External]** without runtime/decompilation trace).

### 4.2 Unverified Visual / UI Details **[Unknown / External]**
- Exact DOM layout, card grouping (`top` vs `india` headers), button captions (`Install` vs `Reinstall` vs `Remove` vs `Delete` vs `Terms`), inline token bar placeholder text, and progress bar percentages during `stt_install` inside the reference `index.html` were not directly viewed because the reference installer executable was not run and `index.html` is lazy-loaded/encoded in `FlexProductManager.exe`.
- Existing clean-room Phase 3A/4B docs (`PHASE_3A_AUDIT.md`, `PHASE_4B_FEATURE_PARITY_ROADMAP.md`) confirm the general pattern (flush item rows, `.row-prog` progress bars, inline key input bar with empty validation, segmented filter tabs, and status bar progress + Technical Details drawer).

---

## 5. Reference CLI & Configuration Contracts

| Artifact / Variable | Reference Contract **[Static – Ref Binary]** | Clean-Room Parity & Security Assessment |
|---|---|---|
| **`flex_stt_engines.py` CLI** | Invoked as `<venv_python> <flex_stt_engines.py> --engine <id> --prefetch`. Script itself is **NOT embedded inside `FlexProductManager.exe`**; located dynamically on disk (likely alongside installed Flex CEP panel scripts). | Script source and exact CLI flags/exit codes beyond `--engine <id> --prefetch` are **[Unknown / External]**. Clean-room implementation must provide a clean-room prefetch runner (not copied proprietary script) scoped to an allowlisted engine ID and verified package/download contract. |
| **`~/.flexgui/stt_engines.json`** | JSON tracking `models_dir` and `engines` map (`installed_at`, `ready`). Written cleanly via `.tmp` atomic rename. | In clean-room app, `stt_models_dir` is already validated and persisted in `settings.json` (`storage.rs`), while per-environment state lives in `.fpm_venv_receipt.json` (`python_environment.rs`) and `.fpm_packages_state.json` (`python_packages.rs`). A dedicated clean-room STT provisioning receipt (`.fpm_stt_receipt.json`) fits our existing architecture without polluting `~/.flexgui`. |
| **`~/.flexgui/hf_token.txt`** | Plaintext file storing raw Hugging Face access token. | **SECURITY VIOLATION in reference.** Clean-room app must NEVER store HF tokens in plaintext files or `settings.json`; must use Windows Credential Manager (`keyring`) or DPAPI only after explicit user/security approval. |
| **`HF_HOME`** | Set on prefetch child process environment (under `<models_dir>`, storing HF `hub/models--<org>--<repo>`). | Safe to set on scoped child process once path is canonicalized, local, non-UNC, and reparse-free (`storage::validate_windows_local_path`). |
| **`FLEX_MOONSHINE_CACHE`** | Set on prefetch child process environment (pointing to Moonshine cache dir, storing `moonshine_voice` artifacts). | Safe to set scoped to validated `<stt_models_dir>\stt_engines\moonshine` (or approved subdir). |
| **`PYTHONUNBUFFERED=1`** | Set on prefetch subprocess for live unbuffered stdout/stderr log streaming into Technical Details drawer. | Preserved verbatim in clean-room subprocess runner, paired with bounded byte caps and log line sanitization (`sanitize_pip_log_line` / redaction). |
| **`HF_TOKEN` & `HUGGING_FACE_HUB_TOKEN`** | Both env vars injected into prefetch child process when token exists. | **High secret-leakage hazard if unsanitized:** must NEVER be logged, never echoed on CLI args, injected in child-process env only when gated operation is explicitly confirmed by user, and redacted from all stdout/stderr/error logs. |

---

## 6. Current Implementation Comparison & Feature-by-Feature Parity Matrix

### 6.1 Summary of What Currently Exists in `flex-product-manager` **[Static – Existing Clean-Room Code/Docs]**
- `stt_provisioning.rs`: Defines `STT_ENGINE_CATALOG` (exact 5 engines matching reference IDs, display names, providers, `gated`, `terms_url`, `huggingface_repos`, and partial `reference_package_hints` for `qwen3-asr` and `moonshine`), strict `validate_stt_engine_id`, and read-only `scan_stt_engines_readonly` checking `<stt_models_dir>\stt_engines\<id>` (reparse-safe, bounded `MAX_STT_SCAN_ENTRIES=256`, never marks unverified cache as `ready_for_inference`).
- `python_manager.rs`: Discovers base Python 3 interpreters read-only (`where`, `py.exe`, PEP 514 HKCU/HKLM, `%LOCALAPPDATA%\Programs\Python`), probes `FEATURE_MODULES` (11 Whisper/Rembg/Imagen/Colour modules — **does not probe STT engine packages**).
- `python_environment.rs`: Full isolated venv lifecycle (`create_environment_from_path`, `prepare_repair_environment`, `remove_environment`), cross-process `ManagedResourceLock` (`.locks`), `VenvReceipt` integrity checks, reparse-point checks, and safe `remove_dir_no_follow`. Uses `%LOCALAPPDATA%\com.independent.flexproductmanager\python_envs\<env_id>\` (`default_managed_envs_root()`).
- `python_packages.rs`: Isolated `pip` runner with `AtomicBool` cancellation, `pip install` stdout/stderr streaming + redaction, `.fpm_packages_state.json`, and 300s timeout — **but strictly allowlisted to `FEATURE_MODULES` (11) and `FEATURE_GROUPS` (4), NOT STT engine packages or `--upgrade`/torch index pinning**.
- `model_manager.rs`: Resumable HTTPS WinHTTP downloader with strict host allowlist, `Range` resume, SHA-256 verification, cancellation, progress events, and `.staging`/receipts — **currently scoped to Whisper (10), Rembg (4), and SD (2) catalogs; does NOT handle multi-file HF Hub snapshots or STT engines**.
- `remote_acquisition.rs`: Step 3 `FPM-MANIFEST-V1` ECDSA P-256 signed manifest & verified staging engine for Native Plug-ins, Helper Binaries, and Companion Apps (production disabled).
- `commands.rs` & Frontend (`AddonsScreen.tsx`, `Milestone6DiscoverySections.tsx`, `SettingsScreen.tsx`): Only exposes read-only `scan_stt_engines` in `SttEnginesSection` + `set_stt_models_dir` folder picker/validator in Settings. No STT install, cancel, remove, repair, prefetch, or HF token IPC/UI actions exist yet.

### 6.2 Feature-by-Feature Parity Matrix

| Reference feature | Reference evidence | Current implementation | Missing work | Acceptance test |
|---|---|---|---|---|
| **5-Engine Catalog Metadata (`qwen3-asr`, `moonshine`, `canary`, `indicconformer`, `sravaani`)** | `SttEngineSpec` table @ `.rdata` `1888304..1888984`; IDs, tiers, labels, makers, figures, `gated`, `terms_url`, `repos` | `STT_ENGINE_CATALOG` in `stt_provisioning.rs` has all 5 engines, `gated`, `terms_url`, `huggingface_repos`; missing `canary`/`indicconformer`/`sravaani` package hints (`reference_package_hints: &[]`) | Add verified package matrix (`PKG_SLICE_A` hints) + pinned version policy & tier/language metadata cleanly | Unit test asserts all 5 engine IDs, tiers, repos, terms URLs, and non-empty verified/hinted package specs |
| **Read-Only Cache & Readiness Discovery (`stt_scan`)** | Scans Python readiness, token presence, `models_dir`, per-engine venv & cache presence | `scan_stt_engines_readonly` + `commands::scan_stt_engines` + `SttEnginesSection.tsx` (strict read-only discovery; counts files in `<stt_models_dir>\stt_engines\<id>`) | Inspect per-engine managed venv receipt (`stt_<id>`) + clean-room STT provisioning receipt + HF/Moonshine cache layout detection without trusting unverified files | Test missing dirs, unverified manual cache (`ExistingCacheDetectedUnverified`), valid provisioned receipt (`Ready`), reparse-point skip |
| **Per-Engine Isolated Python Venv Lifecycle (`stt_install` venv phase)** | `<python> -m venv %LOCALAPPDATA%\FlexGUI\envs\<id>` -> `Scripts\python.exe` | `python_environment.rs` implements `create_environment_from_path`, `repair`, `remove`, `.fpm_venv_receipt.json`, `ManagedResourceLock` (not wired to STT engines) | Bind deterministic per-engine env IDs (`stt-qwen3-asr`, `stt-moonshine`, `stt-canary`, `stt-indicconformer`, `stt-sravaani`) with compatibility & base Python checks | Test per-engine venv creation, lock contention rejection, base Python invalidation/mismatch, and clean cleanup on failure |
| **Engine Dependency Installation (`pip install`)** | `PKG_SLICE_C` (`qwen`), `PKG_SLICE_B` (`moonshine`), `PKG_SLICE_A` (`canary`/`indicconformer`/`sravaani`) | `python_packages.rs` has hardened pip runner + streaming + `AtomicBool` cancel, restricted to 11 `FEATURE_MODULES` | Define pinned STT package allowlist + conflict rules, extend pip runner / STT provisioner for STT engine stacks with offline wheelhouse test support | Offline wheelhouse / mock pip test verifies exact args per engine, forbids unallowlisted packages, and tests failure rollback |
| **Model Weight Prefetch Execution (`flex_stt_engines.py --engine <id> --prefetch`)** | External `flex_stt_engines.py` invoked in venv with `HF_HOME`, `FLEX_MOONSHINE_CACHE`, `PYTHONUNBUFFERED=1`, `HF_TOKEN` | **Not implemented** (`flex_stt_engines.py` absent by design; `model_manager.rs` only covers Whisper/Rembg/SD) | Design clean-room bounded prefetch runner (explicit consent modal, pinned revisions/checksums or signed manifest, unbuffered output, strict env sanitization) | Synthetic loopback/local mock prefetch test verifies env vars (`PYTHONUNBUFFERED=1`, `HF_HOME`, `FLEX_MOONSHINE_CACHE`), timeout, cancel, and receipt write |
| **Live Progress, Streaming Logs & Cancellation (`cancel_job`)** | Job `stt:<id>`, 3 distinct stages (venv/pip/prefetch), Technical Details stream, cancel aborts run | `PythonOperationRegistry` + `pm-progress` + `pm-log` exist for Python packages & models, not for STT | Route STT operations through `PythonOperationRegistry` (`kind: "stt_provisioning"`) with per-engine lock, progress events, and cancel propagation | Concurrent STT + sibling job isolation test; cancel during pip and cancel during prefetch leave no corrupt `Ready` receipt |
| **STT Models Folder Selection & Persistence (`stt_choose_folder`)** | WinForms picker (`"Choose folder for Auto Captions local models"`), persisted in `stt_engines.json` | `SettingsScreen.tsx` + `commands::pick_directory` + `set_stt_models_dir` validate & persist `settings.stt_models_dir` | Add direct `Change Folder` / `Open Folder` shortcut in STT section calling existing validated `pick_directory` + `set_stt_models_dir` | Test traversal/UNC/reparse rejection and persistence sync between Settings and Add-ons |
| **HF Token Management (`stt_save_token`, `stt_clear_token`) & Gated Access Gate** | Plaintext `~/.flexgui/hf_token.txt`; blocks gated engines unless token saved | **Intentionally disabled**: `indicconformer`/`sravaani` show `GatedAccessUnavailable`; `hf_token` storage not implemented | After explicit security approval: integrate Windows Credential Manager (`keyring`) or DPAPI vault + save/clear UI + terms-acceptance confirmation checkbox | Test gated engine blocked without token, token never appears in `settings.json`/logs/files, clear token immediately re-locks gated install |
| **Engine Removal & Repair (`stt_remove`)** | Removes engine weights (`Removed <label> weights.`); re-install repairs via `--upgrade` | **Not implemented** (read-only discovery only; `remove_environment` and `prepare_repair_environment` exist in `python_environment.rs`) | Add confirmed `remove_stt_engine` (removes weights + optionally venv inside managed roots using `remove_dir_no_follow`) and `repair_stt_engine` reusing `prepare_repair_environment` | Test unconfirmed rejection, reparse-safe removal inside managed root only, preserved sibling engines, and repair after corrupted venv/cache |
| **UI States, Gated Badges & Actions (`AddonsScreen` / `SttEnginesSection`)** | Engine cards, gated terms links, HF token bar, Install/Remove/Cancel controls, Fix link on missing Python | `SttEnginesSection.tsx` renders all 5 engines cleanly read-only (`Provisioning Disabled`, `Gated`, `Existing Cache - Unverified`) | Wire confirmed Install, Cancel, Remove, Repair, Terms link (`open_url` allowlisted), HF token status/clear/save (if approved), and `Fix` link on missing Python | Frontend component tests covering ready, installing (progress+cancel), missing Python warning, gated locked vs unlocked, and error retry |

---

## 7. Security & Compatibility Risks

1. **CRITICAL — Plaintext Credential Storage in Reference (`hf_token.txt`)**:
   - The reference stores Hugging Face tokens in plaintext at `~/.flexgui/hf_token.txt` with zero OS encryption (`keyring`/`CredWriteW`/`CryptProtectData` absent).
   - **Requirement**: Never implement `hf_token.txt`. Gated engines (`indicconformer`, `sravaani`) must stay disabled until Windows Credential Manager (`keyring`) or DPAPI storage is explicitly approved and implemented, with strict redaction of `HF_TOKEN` / `HUGGING_FACE_HUB_TOKEN` in `LogDrawer` and logs.
2. **HIGH — Unpinned PyPI Packages & Dependency Confusion (`PKG_SLICE_A` / `moonshine` / `torch`)**:
   - 9 of 14 reference packages lack version pins (`torch`, `torchaudio`, `transformers` in `hf`, `moonshine-voice`, etc.). Running unpinned `pip install --upgrade` exposes builds to breaking API changes (e.g., `transformers` v5 vs `qwen-asr==0.0.6` pinned to `transformers==4.57.6`), NumPy 2.x ABI breaks, or >2.5 GB unexpected CUDA vs CPU `torch` wheel downloads.
   - **Requirement**: Keep 1 isolated venv **per engine** (note how `qwen3-asr` pins `transformers==4.57.6` while `hf` stack leaves `transformers` unpinned — sharing one venv guarantees version conflict!). Determine exact pinned versions & PyPI CPU/CUDA index policy before enabling Step 4B.
3. **HIGH — Arbitrary Python Code Execution (`trust_remote_code=True` & Unverified HF Downloads)**:
   - Custom Hugging Face ASR repositories (such as `ai4bharat/indic-conformer-600m-multilingual`, `ARTPARK-IISc/SraVaani-1.0`, or `qwen_asr`) may execute repository Python modules if `trust_remote_code=True` is passed to `transformers.AutoModel`, and Hugging Face cache snapshots without pinned commit SHAs / LFS SHA-256 checks violate Milestone 6 supply-chain guarantees.
   - **Requirement**: Never enable `trust_remote_code=True` without an explicit per-engine security review; prefer native `huggingface_hub` commit/LFS SHA-256 verification and safe weight formats (`.safetensors` / `.onnx`, avoiding unsafe `pickle` deserialization where possible).
4. **MEDIUM — External `flex_stt_engines.py` Trust Boundary**:
   - `FlexProductManager.exe` assumes an external `flex_stt_engines.py` exists from a separately installed Flex panel. If an unverified or tampered file in a CEP directory were executed by `python.exe`, that would be arbitrary code execution.
   - **Requirement**: Our clean-room app must NOT execute arbitrary `.py` scripts from writable third-party/CEP directories; model prefetching must be implemented in Rust (reusing `model_manager.rs`/`remote_acquisition.rs`) or an application-owned embedded/verified clean-room helper.
5. **MEDIUM — Windows Path Length, Disk Exhaustion & Multi-Engine Footprint**:
   - Installing all 5 engines requires ~11.5 GB of weights (`3.8 + 0.42 + 4.0 + 2.4 + 0.9` GB) plus ~3–10 GB across 5 PyTorch/ONNX virtual environments. Windows MAX_PATH (260 chars) can also break deep Hugging Face cache / venv paths if a user selects a deep custom `stt_models_dir`.
   - **Requirement**: Enforce `check_available_disk_space` margins before starting both venv creation and model prefetch, and keep subdirectories compact (`<stt_models_dir>\stt_engines\<id>`).
6. **MEDIUM — Canary Runtime Stack Uncertainty**:
   - Reference binary bundles `torch`, `transformers`, `onnxruntime==1.20.1`, `onnx==1.20.1` (without `nemo_toolkit`) for `canary`, `indicconformer`, and `sravaani`. Without `flex_stt_engines.py`, we do not know whether upstream `nvidia/canary-1b-v2` works cleanly with `transformers`/`onnxruntime` or expects converted ONNX exports or NeMo.

---

## 8. Step 4B Implementation Roadmap (Do Not Execute Yet)

1. **Stage 1 — Provisioning Spec & Locked Dependency Matrix (`stt_provisioning.rs`)**:
   - Require resolved & tested version pins (plus CPU vs CUDA torch policy) for all 5 engines before flipping `provisioning_enabled` on any engine.
   - Reuse per-engine deterministic env IDs (`stt-qwen3-asr`, `stt-moonshine`, `stt-canary`, `stt-indicconformer`, `stt-sravaani`) inside `python_environment.rs` (one venv per engine).
2. **Stage 2 — Extend `python_packages.rs` & Operation Registry (`commands.rs`)**:
   - Support validated pinned package lists per STT engine behind explicit confirmation, streaming progress (`pm-progress`), sanitized logs (`pm-log`), and `AtomicBool` cancellation (`cancel_stt_operation` via `PythonOperationRegistry`).
3. **Stage 3 — Clean-Room Prefetch Engine (`model_manager.rs` / `stt_provisioning.rs`)**:
   - Implement Rust-driven HTTPS prefetch (reusing `WinHttpStreamTransport`, host allowlist, disk checks, staging, and `.fpm_stt_receipt.json`) or strictly controlled embedded clean-room helper without `trust_remote_code=True`, never launching scripts from untrusted folders.
   - Implement confirmed `remove_stt_engine` (deleting weights + optionally venv via `remove_dir_no_follow`) and `repair_stt_engine`.
4. **Stage 4 — Gated Hugging Face Credential Vault (Approval-Gated)**:
   - Only after explicit approval of `keyring` (Windows Credential Manager) or DPAPI design, add `save_hf_token` / `clear_hf_token` / `has_hf_token` status commands with zero plaintext persistence, zero log leakage, and explicit user attestation of terms acceptance.
5. **Stage 5 — Add-ons UI & End-to-End Verification (`SttEnginesSection.tsx` + `tests/`)**:
   - Add per-engine Install / Cancel / Repair / Remove actions (behind confirmation where destructive/multi-GB), folder Open/Change links, Missing Python -> Fix link, gated Terms link + HF token controls (only when Stage 4 approved), and synthetic unit + UI tests.

---

## 9. Acceptance Tests Required for Step 4B

| Feature Area | Required Automated & Integration Verification |
|---|---|
| **Catalog & Policy Gate** | Assert 5 engines, gated flags (`indicconformer`, `sravaani`), unpinned/unapproved stacks fail closed, and zero auto-execution without consent. |
| **Venv Isolation & Lifecycle** | Test creating `stt-qwen3-asr` and `stt-moonshine` side-by-side without conflict; verify `ManagedResourceLock` contention, reparse rejection, repair recovery, and `remove_dir_no_follow` deletion. |
| **Dependency Install (`pip`)** | Offline wheelhouse / fake-pip subprocess test verifying exact engine package arguments, `PYTHONUNBUFFERED=1`, cancellation mid-install leaving clean non-ready state, and zero arbitrary package injection. |
| **Prefetch Staging & Integrity** | Local synthetic HTTP/HF loopback test verifying `HF_HOME` / `FLEX_MOONSHINE_CACHE` isolation, byte-cap/disk-space enforcement, hash verification, timeout, cancel cleanup, and `.fpm_stt_receipt.json` creation only after full pass. |
| **Gated HF Token & Redaction** | Test gated engines rejected when token absent; verify simulated token is never written to `settings.json`, receipts, temp files, or emitted in any `pm-log` / error string even on HTTP 401/403 failures. |
| **Removal & Repair** | Test `remove` requires confirmation, never deletes outside canonicalized `stt_models_dir` / `python_envs`, preserves sibling engines, and resets `ready_for_inference` to `false`. |
| **Frontend UI (`milestone6Ui.test.mjs`)** | Test all engine UI states (not provisioned, installing % + cancel button, ready + remove/repair, missing Python link to Fix, gated locked + terms link, scan error retry). |

---

## 10. Explicit Unresolved Items Requiring External Documentation or User Approval

1. **Missing `flex_stt_engines.py` Implementation**:
   - `flex_stt_engines.py` is **not** inside `Flex-Product-Manager-3.0.4-Windows-x64 (1).exe`. Exact prefetch logic, expected weight filenames inside `<models_dir>/hf`, `<models_dir>/qwen`, `<models_dir>/moonshine`, and whether the reference relies on `trust_remote_code=True` or pre-converted ONNX exports for `canary` / `indicconformer` / `sravaani` are **unknown**.
2. **Unpinned PyPI Packages & PyTorch Variant Policy**:
   - 9 of 14 package specs in the reference (`torch`, `torchaudio`, `transformers` on `hf`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub`, `moonshine-voice`) are unpinned. User/release approval is needed on pinned versions, Python 3.x minor version compatibility (e.g., 3.10–3.12), and CPU vs CUDA wheel policy before Step 4B can enable `pip install`.
3. **Hugging Face Token Storage & Gated Models Approval**:
   - Requires explicit user approval to add Windows Credential Manager (`keyring` crate) or Windows DPAPI vault support before enabling `indicconformer`, `sravaani`, or HF token save/clear UI.
4. **Upstream Model Artifact Integrity Pins**:
   - HF repo commit SHAs and LFS file SHA-256 digests + byte sizes for the 5 engines are not embedded in the reference binary and must be supplied via signed manifest (`FPM-MANIFEST-V1`) or approved immutable HF revision policy.
5. **Reference Live UI Screenshots**:
   - Reference installer was not executed to avoid modifying `%LOCALAPPDATA%\Programs\Flex Product Manager`, Start Menu, or ARP registry keys; exact visual chrome/button copy of the reference STT UI remains unverified unless reference screenshots or an already-installed sandbox is supplied.

---

## 11. Read-Only Verification Baseline Executed During Step 4A

No source code or settings files were modified during Step 4A. Read-only checks run on the current repository:
- **Frontend Unit Test Suite** (`node --test tests\*.test.mjs`): **21 passed, 0 failed** (`milestone6Ui.test.mjs`, `modelUi.test.mjs`, `pythonUi.test.mjs`).
- **STT Provisioning Rust Tests** (`cargo test stt_provisioning::tests`): **6 passed, 0 failed** (139 other tests filtered out).
- **Host Reference Path Check** (`Test-Path` across `%LOCALAPPDATA%\Programs\Flex Product Manager`, `%LOCALAPPDATA%\FlexGUI`, `%USERPROFILE%\.flexgui`, `%APPDATA%\.flexgui`): all confirmed **false** (uninstalled/clean).

**Step 4A audit complete. Waiting for explicit approval and resolution of Section 10 open decisions before starting Step 4B.**

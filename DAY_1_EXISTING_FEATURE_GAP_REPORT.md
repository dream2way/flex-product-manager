# Day 1 — Existing Implementation Gap Report (Video-to-Subtitle & Audio Extraction)

**Date:** 2026-12-18  
**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Audit Method:** Direct read-only inspection of `src/screens/`, `src/components/`, `src/services/ipc.ts`, `src/types/app.ts`, `src/App.tsx`, `src-tauri/src/lib.rs`, `src-tauri/src/commands.rs`, `src-tauri/src/stt_provisioning.rs`, `src-tauri/src/model_manager.rs`, `src-tauri/src/helper_binaries.rs`, `src-tauri/src/python_manager.rs`, `src-tauri/src/python_environment.rs`, `src-tauri/src/python_packages.rs`, `src-tauri/src/remote_acquisition.rs`, `src-tauri/src/addons.rs`, `src-tauri/src/storage.rs`, and host runtime checks.

---

## 1. Summary Classification Table

| Capability | Classification | Existing Evidence in Codebase | Exact Gap Remaining |
|---|---|---|---|
| **FFmpeg Discovery (`bin:ffmpeg`)** | **COMPLETE** *(Read-only scan)* / **BLOCKED** *(Remote manifest)* | `helper_binaries.rs` (`HELPER_BINARY_CATALOG[0]`), `commands::scan_helper_binaries`, `HelperBinariesSection.tsx` scan `%LOCALAPPDATA%\com.independent.flexproductmanager\tools`, verify PE + non-reparse, and probe `ffmpeg.exe -version` with 3s timeout. | `tools/` does not exist on host; `ffmpeg` is not installed on host; `bin:ffmpeg` has `source_url: None` & `expected_sha256: None` (`UnavailableUnresolvedSource`); `remote_acquisition.rs` staging is not wired to IPC. |
| **FFmpeg Execution & Audio Extraction** | **MISSING** | Zero commands or helper functions in `src-tauri/src/` invoke `ffmpeg.exe` for media conversion or audio extraction (`Select-String` returned 0 hits for `extract_audio` across `src/` & `src-tauri/src/`). | Clean-room Rust extractor using verified local `ffmpeg.exe`, fixed safe args, `CREATE_NO_WINDOW`, bounded stderr, timeout, `AtomicBool` cancel, temp staging, atomic promote, collision-resistant `.wav` naming. |
| **Video File Selection & Validation** | **MISSING** | Only `.zip` and backup `.json` file dialogs exist (`pick_zip_file`, `pick_backup_json_file` in `commands.rs`). | Native Windows file picker (`pick_video_file`), local path & reparse-point safety checks reusing `storage.rs`/`panels.rs`, supported video extension/non-empty regular file validation. |
| **Audio File Inspection** | **MISSING** | No WAV/audio metadata parser exists in Rust or TypeScript. | Pure-Rust RIFF/WAV (`fmt ` + `data`) header parser returning verified sample rate, channels, bit depth, PCM format, byte size, and duration without external dependencies. |
| **Python Manager (`captions` group & venvs)** | **COMPLETE** *(Engine)* / **PARTIAL** *(Pins)* | `python_manager.rs` defines `FEATURE_GROUPS[0]` `"captions"` (`whisper`, `torch`, `moviepy`, `numpy`) with `package_mappings_verified: false`; `python_environment.rs` + `python_packages.rs` + 15 IPC commands + `PythonRuntimesSection.tsx` work cleanly. | `package_mappings_verified` is `false`; host `%LOCALAPPDATA%\...\python_envs` is empty (`False`); no PyPI wheel pins finalized for `captions`. |
| **STT Engines & Model Readiness Inventory** | **COMPLETE** *(Fail-closed scaffolding)* / **BLOCKED** *(Inference weights/pins/legal)* | `stt_provisioning.rs` + 8 IPC commands + `SttEnginesSection.tsx` inspect all 5 STT engines across 7 readiness dimensions; `model_manager.rs` + 11 IPC commands + `ModelManagementSection.tsx` catalog 10 Whisper `.pt` models. | All 5 STT engines have `provisioning_enabled: false` & `package_pins_verified: false`; all 16 models are `SignedManifestPending`; gated HF vault unapproved; `Hima-ASR-ONNX` legally **Pending clarification** (`MILESTONE_6_STEP_4D_6`). |
| **Speech-to-Text Inference Execution** | **MISSING / BLOCKED** | `CLEANROOM_STT_RUNNER_SCRIPT` in `stt_provisioning.rs:57-81` only supports `prefetch_download` and `offline_verification` JSON echo; no transcription runner exists. | Clean-room inference orchestration that checks real model/runtime readiness (never simulating output!), preserves extracted audio when no STT model is usable, and supports clean failure/cancellation when a verified runtime is wired. |
| **Subtitle Generation & Validation (SRT / VTT)** | **MISSING** | Zero subtitle types, SRT/VTT serializers, or timestamp validators in `src-tauri/src/` or `src/` (only UI component prop `HeroBannerProps.subtitle` matched string search). | Timestamped segment model (`start_ms`, `end_ms`, `text`), strict chronological/non-empty validation, deterministic `.srt` and `.vtt` formatting preserving Tamil Unicode (`U+0B80–U+0BFF`), English tokens, and digits. |
| **Subtitle Preview, Editing & Atomic Export** | **MISSING** | No UI component for video/audio/subtitle workflow in `src/screens/` or `src/components/`. | Non-invasive section inside `AddonsScreen` using existing `.card`/`.item-row`/`.inline-bar`/`ProgressBar` styles + `PythonOperationRegistry` + shared `StatusBar`/`LogDrawer` (no duplicate sidebar tab or status bar). |
| **Progress Streaming & Cancellation** | **COMPLETE** *(Infrastructure)* / **MISSING** *(Media jobs)* | `PythonOperationRegistry`, `MonotonicProgressBridge`, `pm-progress`, `pm-log`, `StatusBar.tsx`, `LogDrawer.tsx` handle Python & Model cancellation cleanly. | Register media extraction/transcription jobs in `PythonOperationRegistry` using distinct target keys (e.g. `media:extract`, `media:transcribe`). |
| **Tamil / Tanglish / English / Numeric Contract** | **BLOCKED** *(Runtime + Legal + Policy)* | Audited thoroughly in `MILESTONE_6_STEP_4D_4`, `4D_5`, `4D_6` (`ada-stt-tamil-74m` validated in scratch only as `ConditionalCandidate` with weak Tanglish/English/digits). | Subtitle layer can preserve Tamil Unicode NFC + English + digits cleanly today; actual ASR generation of code-switched Tamil/English & numeric ITN remains blocked on approved STT runtime/legal decisions. |

---

## 2. Files Inspected & Verified Host State

- **Frontend (`src/`):** `App.tsx`, `Sidebar.tsx`, `StatusBar.tsx`, `LogDrawer.tsx`, `ProgressBar.tsx`, `AddonsScreen.tsx`, `Milestone6DiscoverySections.tsx`, `ModelManagementSection.tsx`, `PythonRuntimesSection.tsx`, `services/ipc.ts`, `types/app.ts`, `utils/milestone6Ui.ts`.
- **Rust Backend (`src-tauri/src/`):** `lib.rs`, `commands.rs`, `helper_binaries.rs`, `stt_provisioning.rs`, `model_manager.rs`, `python_manager.rs`, `python_environment.rs`, `python_packages.rs`, `remote_acquisition.rs`, `storage.rs`.
- **Host Checks Verified Read-Only:**
  - `where.exe ffmpeg`: not found on host `PATH`.
  - `%LOCALAPPDATA%\com.independent.flexproductmanager\tools`: `False` (absent).
  - `%LOCALAPPDATA%\com.independent.flexproductmanager\python_envs`: `False` (absent).
  - `%LOCALAPPDATA%\com.independent.flexproductmanager\stt_models`: `False` (absent).
  - Host Python `C:\Users\Admin\AppData\Local\Programs\Python\Python312\python.exe`: untouched (13 packages baseline).

---

## 3. Day 1 Actionable Plan (Strictly Honest, Zero Fake Behavior)

Do **not** recreate `helper_binaries.rs`, `stt_provisioning.rs`, `model_manager.rs`, or `python_*`. Build only the missing clean-room media/subtitle vertical slice cleanly on top of them:

1. **`src-tauri/src/media_subtitles.rs` (new cohesive module):**
   - Path/format validation for video inputs reusing `storage::validate_windows_local_path`, `panels::is_metadata_reparse_point`, `python_environment::check_ancestors_and_self_reparse_free`.
   - Managed `bin:ffmpeg` lookup reusing `helper_binaries::validate_and_probe_managed_ffmpeg` + fail-closed message if `ffmpeg.exe` is not provisioned in managed `tools/` (never executes unverified binaries outside managed root in production, while keeping an explicit binary-path injection point for unit tests).
   - Safe `ffmpeg.exe` audio extraction (`-vn -acodec pcm_s16le -ar 16000 -ac 1`, `CREATE_NO_WINDOW`, no shell, bounded stderr, timeout, `AtomicBool` cancellation, temp staging + cleanup, collision-resistant `<stem>.audio[-N].wav` naming, never overwrites source video).
   - Pure-Rust RIFF/WAV header parser verifying extracted audio metadata (`sample_rate_hz`, `channels`, `bits_per_sample`, `data_bytes`, `duration_seconds`).
   - Honest STT readiness inspector querying `stt_provisioning` + `model_manager` + `python_environment` (`usable: false` when no runtime/model is ready, preserving extracted audio), plus strict fail-closed `transcribe_extracted_audio_with_runner` boundary supporting `AtomicBool` cancellation and validated JSON segments.
   - Deterministic SRT & WebVTT generator, timestamp ordering/overlap validator, UTF-8 / Tamil Unicode (`U+0B80–U+0BFF`) + English + digit preservation, and atomic collision-resistant exporter.
2. **Minimal Tauri IPC & Operation Registry integration (`src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`).**
3. **Clean-room UI inside `AddonsScreen` (`src/components/MediaSubtitleWorkflowSection.tsx` + minimal `App.tsx` / `ipc.ts` / `types/app.ts` wiring)** reusing existing dark theme cards, `ProgressBar`, `StatusBar`, and `LogDrawer`.
4. **Comprehensive Rust & Frontend unit tests** covering all 11 scenarios requested in Part 5.

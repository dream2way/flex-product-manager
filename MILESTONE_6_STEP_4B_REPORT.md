# Milestone 6 – Step 4B: STT Provisioning Foundation Report

**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Date:** 2026-12-18  
**Scope:** Clean-room backend foundation for reference-compatible STT engine provisioning across all 5 engines (`qwen3-asr`, `moonshine`, `canary`, `indicconformer`, `sravaani`), preserving Step 4A audit findings and strict fail-closed security boundaries.

---

## 1. Changed Files

1. **[stt_provisioning.rs](file:///C:/Users/Admin/Downloads/flex-product-manager/src-tauri/src/stt_provisioning.rs)**
   - Preserved existing `STT_ENGINE_CATALOG` and read-only `scan_stt_engines_readonly` / `SttDiscoveryReport` compatibility.
   - Added Step 4B structured specifications (`STT_ENGINE_SPECIFICATIONS`, `SttEngineSpecification`, `SttEngineStack`, `SttEngineTier`, `SttPackageRequirement`) for all 5 engines with deterministic internal environment IDs (`stt-qwen3-asr`, `stt-moonshine`, `stt-canary`, `stt-indicconformer`, `stt-sravaani`).
   - Added strict dependency & PyTorch policy validation (`evaluate_engine_dependencies`, `check_compute_backend_policy`, `build_stt_pip_install_args`, `validate_stt_pip_command_args`).
   - Added dedicated per-engine virtual environment lifecycle wrappers (`create_stt_engine_environment_in_root`, `create_stt_engine_environment_from_path_in_root`, `inspect_stt_engine_environment_in_root`, `repair_stt_engine_environment_in_root`, `remove_stt_engine_environment_in_root`).
   - Added gated `install_stt_dependencies_in_root` (production fail-closed) and `install_stt_dependencies_with_spec_in_root` (supporting offline wheelhouse / synthetic pinned test specs, `ensurepip`, `PYTHONUNBUFFERED=1`, `AtomicBool` cancellation, timeouts, and `probe_installed_distributions` verification).
   - Added clean-room isolated runner (`run_cleanroom_stt_runner` / `run_cleanroom_stt_runner_with_user_env` executing compiled-in `-I -c` verification with explicit `SttRunnerMode::PrefetchDownload` vs. `SttRunnerMode::OfflineVerification`, `HF_HOME` or `FLEX_MOONSHINE_CACHE`, `FPM_TRUST_REMOTE_CODE=0`, bounded stdout/stderr, explicit timeout, and cancellation — zero external script execution, zero shell execution).
   - Enforced `HF_HUB_OFFLINE=1` only in `OfflineVerification` mode; in `PrefetchDownload` mode `HF_HUB_OFFLINE` is stripped (`HF_HUB_OFFLINE=1` is never set), ambient/user overrides of protected policy keys (`STT_SCRUBBED_POLICY_ENV_VARS`, `HF_*`, `FPM_*`, `PIP_*`, `PYTHON*`, `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`, etc.) are rejected fail-closed, and HTTPS downloads occur only through the approved `HttpStreamTransport` mechanism (`WinHttpStreamTransport` in production, `TestLoopbackTransport` in tests).
   - Added verified staging, atomic promotion, receipt integrity, and removal under `%LOCALAPPDATA%\com.independent.flexproductmanager\stt_models` (`default_managed_stt_root`, `prefetch_stt_engine_in_roots`, `prefetch_stt_engine_with_spec_in_roots`, `inspect_stt_engine_receipt_in_root`, `remove_stt_engine_models_in_root`, `inspect_stt_engine_provisioning_in_roots`, `SttProvisioningReceipt` with `FPM-STT-RECEIPT-V1` domain-separated SHA-256).
   - Added `SttCredentialProvider` trait and `DisabledSttCredentialProvider` (fail-closed) plus `sanitize_stt_log_text` redacting `hf_...` tokens, `HF_TOKEN=...`, `HUGGING_FACE_HUB_TOKEN=...`, URL credentials/queries, and user paths.
   - Added 9 new Step 4B / 4B.1 unit and synthetic-integration tests alongside the 6 existing Step 1 tests.

2. **[python_environment.rs](file:///C:/Users/Admin/Downloads/flex-product-manager/src-tauri/src/python_environment.rs)**
   - Parameterized `create_environment_core` with `explicit_env_id: Option<&str>` and added `create_named_environment_from_interpreter_in_root` and `create_named_environment_from_path_in_root` so STT engines use deterministic, validated environment IDs without touching general-purpose environments or duplicating atomic staging/lock/receipt logic.

3. **[python_packages.rs](file:///C:/Users/Admin/Downloads/flex-product-manager/src-tauri/src/python_packages.rs)**
   - Exposed existing isolated subprocess and pip helpers (`SubprocessStatus`, `run_streaming_python_subprocess`, `run_streaming_python_subprocess_with_env`, `run_streaming_python_subprocess_with_env_policy`, `ensure_pip_bootstrapped_in_venv`, `check_venv_pip_and_ssl`, `probe_installed_distributions`) as `pub(crate)` for reuse by `stt_provisioning.rs`, supporting explicit per-invocation `env_remove` policy scrubbing.

4. **[remote_acquisition.rs](file:///C:/Users/Admin/Downloads/flex-product-manager/src-tauri/src/remote_acquisition.rs)**
   - Extracted `pub(crate) struct VerifiedStreamSpec` and `pub(crate) fn stream_verified_https_spec_to_file` from `stream_https_payload_to_file` so `stt_provisioning.rs` reuses the exact HTTPS-only, approved-host, redirect-validated, size-checked, incremental SHA-256, cancellable streaming transfer engine.

---

## 2. Five-Engine Matrix & Unresolved Package Pins

All 5 engines preserve Step 4A IDs, display names, repos, stack tags, and gated flags:

| Engine ID | Env ID | Stack | Gated | Verified Pinned Packages (Step 4A) | Unresolved / Unpinned Packages (Installation Blocked) |
|---|---|---|---|---|---|
| `qwen3-asr` | `stt-qwen3-asr` | `qwen` (`HF_HOME`) | `false` | `qwen-asr==0.0.6`, `transformers==4.57.6`, `accelerate==1.12.0` | `torch` |
| `moonshine` | `stt-moonshine` | `moonshine` (`FLEX_MOONSHINE_CACHE`) | `false` | *(none)* | `moonshine-voice` |
| `canary` | `stt-canary` | `hf` (`HF_HOME`) | `false` | `onnxruntime==1.20.1`, `onnx==1.20.1` | `torch`, `torchaudio`, `transformers`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub` |
| `indicconformer` | `stt-indicconformer` | `hf` (`HF_HOME`) | `true` | `onnxruntime==1.20.1`, `onnx==1.20.1` | `torch`, `torchaudio`, `transformers`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub` |
| `sravaani` | `stt-sravaani` | `hf` (`HF_HOME`) | `true` | `onnxruntime==1.20.1`, `onnx==1.20.1` | `torch`, `torchaudio`, `transformers`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub` |

- **Dependency Policy**: All 5 production engines currently evaluate to `SttDependencyVerificationState::DependencyUnverified` because 9 of 14 package specifiers remain unpinned. Production `install_stt_dependencies_in_root` fails closed with `DependencyUnverified` (or `GatedAccessUnavailable` for gated engines). `--upgrade`, `-U`, `--index-url`, `--extra-index-url`, arbitrary flags, and unallowlisted packages are rejected.
- **PyTorch Policy**: `SttTorchPolicy::CpuOnlyBaseline` is enforced (`SttComputeBackend::Cuda` and `+cu...` / `cuda` / `rocm` wheel tags fail closed with `UnsupportedComputeBackend`).

---

## 3. Security Boundaries Maintained

- **No production multi-GB downloads**: Verified model filenames, revisions, HTTPS URLs, and SHA-256 digests are not invented. Production `prefetch_stt_engine_in_roots` fails closed with `DependencyUnverified` / `MetadataPending` (and `GatedAccessUnavailable` for gated engines).
- **Gated engines remain unavailable**: `indicconformer` and `sravaani` fail closed across environment creation, dependency installation, and prefetch via `DisabledSttCredentialProvider`. No plaintext `hf_token.txt` or `settings.json` token fields were added.
- **No `trust_remote_code=True`**: `validate_prefetch_metadata` rejects `trust_remote_code: true`, and `run_cleanroom_stt_runner` enforces `FPM_TRUST_REMOTE_CODE=0`.
- **No external script execution**: `flex_stt_engines.py` is not copied or invoked from disk; the clean-room runner executes only a compiled-in `-I -c` verification operation inside the engine's isolated venv.
- **Reparse-point, lock, and containment checks**: All managed roots, staging directories, wheel directories, and promoted engine directories enforce reparse-point rejection, canonical containment under `%LOCALAPPDATA%\com.independent.flexproductmanager\`, `ManagedResourceLock` cross-process locking, and `remove_dir_no_follow`.
- **Reference executable & REA untouched**: No writes to `Flex-Product-Manager-3.0.4-Windows-x64 (1).exe`, `rea`, Adobe MediaCore, Windows registry, ACLs, or UAC.

---

## 4. Verification Results (Run After Final Step 4B.1 Code Edit)

1. **Full Rust Test Suite (`cargo test --manifest-path src-tauri/Cargo.toml`)**:
   - **154 passed, 0 failed, 0 ignored** (`src/lib.rs`: 154 unit tests; `src/main.rs`: 0; doc-tests: 0).
   - Includes **15 tests in `stt_provisioning::tests`** (6 existing Step 1 tests + 8 Step 4B tests + Step 4B.1 test `step4b1_runner_network_modes_policy_override_cancel_timeout_and_no_partial_promotion` verifying `PrefetchDownload` omits `HF_HUB_OFFLINE=1`, `OfflineVerification` enforces `HF_HUB_OFFLINE=1`, user-supplied env vars cannot override mode/trust/proxy/endpoint policy, gated engines fail closed, cancellation/timeout work in both modes, and runner timeout during prefetch leaves zero partial promotion).
   - All network & package tests used local `TcpListener` + `TestLoopbackTransport` and offline synthetic `.whl` archives — **zero real PyPI installs or production model downloads** occurred.
2. **Clippy (`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets`)**:
   - Exited with code **0** (**0 warnings** across `stt_provisioning.rs`, `python_environment.rs`, `python_packages.rs`, `remote_acquisition.rs`; 17 pre-existing lib / 21 lib-test warnings remain in untouched Milestone 1–5 files).
3. **TypeScript Check & Vite Production Build (`npx.cmd tsc --noEmit` & `npm.cmd run build`)**:
   - Exited with code **0** (48 modules transformed, `dist/` built).
4. **Frontend Unit Tests (`node --test tests\*.test.mjs`)**:
   - **21 passed, 0 failed, 0 skipped**.
5. **Tauri Release Build (`npx.cmd tauri build --no-bundle`)**:
   - Exited with code **0**, producing `C:\Users\Admin\Downloads\flex-product-manager\src-tauri\target\release\flex-product-manager.exe`.

---

## 5. Remaining Work (Step 4C / Future Approval-Gated Phases)

1. **Resolve and pin the 9 unpinned package versions** (and CPU vs. CUDA PyTorch compatibility matrix) before enabling real `pip install` for `qwen3-asr`, `moonshine`, or `canary`.
2. **Supply verified model artifact metadata / signed manifests** (`FPM-MANIFEST-V1` or pinned Hugging Face commit revisions + file sizes + SHA-256 digests) and implement multi-file HF Hub / Moonshine weight retrieval if approved.
3. **Credential Manager / DPAPI storage approval** before enabling `indicconformer`, `sravaani`, or Hugging Face token IPC/UI.
4. **Tauri IPC commands & Add-ons UI action controls** (Install / Cancel / Repair / Remove / Folder shortcuts / Terms links) once the steps above are approved.

Stopping after Step 4B and waiting for explicit approval before Step 4C.

# Milestone 6 – Step 4C: STT Provisioning IPC & Frontend Integration Report

**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Date:** 2026-12-18  
**Scope:** Clean-room Tauri IPC commands and Add-ons → STT frontend integration built directly on the completed Milestone 6 Step 4B / 4B.1 backend foundation, strictly preserving fail-closed dependency verification and gated Hugging Face protections.

---

## 1. Files Changed

### Backend (Rust / Tauri)
1. **[stt_provisioning.rs](file:///C:/Users/Admin/Downloads/flex-product-manager/src-tauri/src/stt_provisioning.rs)**
   - Added Step 4C multi-dimensional readiness enums and status/action structs:
     - `SttEnvironmentIntegrityState` (`missing`, `valid`, `incomplete`, `damaged`, `untrusted`)
     - `SttPackageInstallState` (`not_installed`, `verified`, `incomplete`, `failed`)
     - `SttModelDownloadState` (`not_downloaded`, `metadata_pending`, `interrupted`, `downloaded`, `failed`)
     - `SttModelIntegrityState` (`missing`, `verified`, `invalid`, `corrupt`)
     - `SttGatedAccessState` (`not_required`, `unavailable_gated`)
     - `SttActionOutcomeKind` (`completed`, `blocked_dependency_unverified`, `blocked_gated_access`, `blocked_metadata_pending`, `cancelled`, `timed_out`, `failed`)
     - `SttEngineProvisioningStatus`, `SttProvisioningInventoryReport`, `SttProvisionActionResult`, `SttPrefetchActionResult`, `SttRemoveEngineResult`
   - Added read-only multi-dimensional inventory and single-engine inspection functions (`inspect_stt_provisioning_inventory_in_roots`, `inspect_stt_engine_status_in_roots`) that inspect venv integrity, package pin status, `.staging/<engine_id>-*` interrupted downloads, verified receipts, and compute independent readiness & action-permission flags (`package_install_allowed`, `prefetch_allowed`, `repair_allowed`, `remove_allowed`, `engine_ready`).
   - Added orchestrators (`provision_stt_engine_action_in_roots`, `prefetch_stt_engine_action_in_roots`, `remove_stt_engine_all_in_roots`) enforcing `DisabledSttCredentialProvider`, strict engine-ID allowlists, fail-closed `DependencyUnverified` / `GatedAccessUnavailable` / `MetadataPending` blocking, CPU-only baseline validation, isolated venv provisioning, and atomic model cleanup.
2. **[commands.rs](file:///C:/Users/Admin/Downloads/flex-product-manager/src-tauri/src/commands.rs)**
   - Added `SttOperationStatusView` and extended `PythonOperationRegistry` with `stt_history`, `record_stt_outcome`, and `get_stt_operation_status` while reusing `register_targeted_operation` (`stt-prov`, `stt-pre`, `stt-rep`, `stt-rem` with `operation_kind = "stt_operation"` and target key `stt:<engine_id>`) to prevent duplicate concurrent operations on the same engine and isolate cancellation by job ID and operation kind.
   - Added `stt_error_to_command_error` (applying `sanitize_stt_log_text` before surfacing errors).
   - Implemented 8 Step 4C Tauri commands and their unit-testable `#[cfg(test)]` core helpers, plus unit test `step4_m6_step4c_stt_ipc_inventory_fail_closed_isolation_and_confirmation`.
3. **[lib.rs](file:///C:/Users/Admin/Downloads/flex-product-manager/src-tauri/src/lib.rs)**
   - Registered all 8 Step 4C STT commands inside `tauri::generate_handler![]`.

### Frontend (TypeScript / React) & Tests
4. **[app.ts](file:///C:/Users/Admin/Downloads/flex-product-manager/src/types/app.ts)**
   - Added Step 4C TypeScript types: `SttEngineTier`, `SttEngineStack`, `SttTorchPolicy`, `SttEnvironmentIntegrityState`, `SttDependencyVerificationState`, `SttPackageInstallState`, `SttModelDownloadState`, `SttModelIntegrityState`, `SttGatedAccessState`, `SttActionOutcomeKind`, `SttInstalledDependencyRecord`, `SttVerifiedArtifactRecord`, `SttProvisioningReceipt`, `SttEngineProvisioningStatus`, `SttProvisioningInventoryReport`, `SttProvisionActionResult`, `SttPrefetchActionResult`, `SttRemoveEngineResult`, `SttOperationStatusView`.
5. **[ipc.ts](file:///C:/Users/Admin/Downloads/flex-product-manager/src/services/ipc.ts)**
   - Added `BROWSER_PREVIEW_STT_PROVISIONING_SPECS`, `buildBrowserPreviewSttProvisioningInventory()`, strict client-side `assertAllowlistedSttEngineId`, confirmation checks, operation-ID checks, and all 8 typed Step 4C IPC wrappers.
6. **[milestone6Ui.ts](file:///C:/Users/Admin/Downloads/flex-product-manager/src/utils/milestone6Ui.ts)**
   - Added `buildNextSttOperationId` and badge formatters (`sttEnvIntegrityBadge`, `sttDepVerificationBadge`, `sttPackageInstallBadge`, `sttModelDownloadBadge`, `sttModelIntegrityBadge`, `sttGatedAccessBadge`).
7. **[Toast.tsx](file:///C:/Users/Admin/Downloads/flex-product-manager/src/components/Toast.tsx)**
   - Added `Escape`-key dismissal and `aria-labelledby` (`useId()`) heading linkage to `Modal` for accessible confirmation dialogs.
8. **[Milestone6DiscoverySections.tsx](file:///C:/Users/Admin/Downloads/flex-product-manager/src/components/Milestone6DiscoverySections.tsx)**
   - Extended `SttEnginesSection` with optional Step 4C props (`provisioningState`, `activeSttOperations`, `lastSttOutcomes`, `rowJobs`, and action callbacks) while preserving the exact Step 2 read-only view when `provisioningState` is omitted.
9. **[AddonsScreen.tsx](file:///C:/Users/Admin/Downloads/flex-product-manager/src/screens/AddonsScreen.tsx)**
   - Added and forwarded Step 4C STT provisioning props into `<SttEnginesSection />`.
10. **[App.tsx](file:///C:/Users/Admin/Downloads/flex-product-manager/src/App.tsx)**
    - Wired `sttProvisioningState`, `activeSttOperations`, `lastSttOutcomes`, `pm-progress` job-ID event updates, startup/refresh/`handleSelectPython`/`handleSaveSttDir` scans, `Check Status`, `Provision`, `Prefetch Weights`, confirmation-modal `Repair Env` / `Remove`, and `Cancel` handlers into `<AddonsScreen />`.
11. **[milestone6Ui.test.mjs](file:///C:/Users/Admin/Downloads/flex-product-manager/tests/milestone6Ui.test.mjs)**
    - Added Step 4C Tests 10–13 alongside existing Milestone 6 Tests 1–9.

---

## 2. Backend Tauri Commands Added

All blocking operations run inside `tauri::async_runtime::spawn_blocking`, revalidate inputs on the Rust side, use the existing `ManagedResourceLock` + `PythonOperationRegistry`, emit sanitized `pm-progress` events via `MonotonicProgressBridge`, and sanitize logs/errors via `sanitize_stt_log_text`:

1. `inspect_stt_provisioning_inventory` — Read-only snapshot of all 5 STT engines, managed STT root, managed Python venv root, and active base Python validation state.
2. `inspect_stt_engine_status(engine_id)` — Read-only inspection of one allowlisted STT engine.
3. `provision_stt_engine(engine_id, operation_id?)` — Provisions an eligible engine's isolated venv & pinned packages; returns structured fail-closed outcomes (`blocked_dependency_unverified` / `blocked_gated_access`) without executing `pip` or modifying environments when ineligible.
4. `prefetch_stt_engine_weights(engine_id, operation_id?)` — Prefetches verified model artifacts via `WinHttpStreamTransport`; returns fail-closed outcomes (`blocked_dependency_unverified` / `blocked_gated_access` / `blocked_metadata_pending`) unless dependencies, gated access, and model metadata are verified.
5. `repair_stt_engine_environment(engine_id, confirmed, override_base_python?, operation_id?)` — Confirmation-gated staged replacement repair of an engine's isolated Python venv (`stt-<engine_id>`).
6. `remove_stt_engine_environment(engine_id, confirmed, operation_id?)` — Confirmation-gated removal of an engine's isolated venv and managed model directory (never touches general-purpose Python environments).
7. `cancel_stt_operation(operation_id)` — Cancels only operations registered with `operation_kind = "stt_operation"` matching `operation_id`.
8. `get_stt_operation_status(operation_id)` — Returns live or recently completed `SttOperationStatusView`.

---

## 3. Frontend Components Changed

- **`SttEnginesSection`** ([Milestone6DiscoverySections.tsx](file:///C:/Users/Admin/Downloads/flex-product-manager/src/components/Milestone6DiscoverySections.tsx)):
  - Displays all 5 engine cards with explicit 7-dimension readiness pills (`Env`, `Pins`, `Packages`, `Weights`, `Integrity`, `Access`, plus `Ready` / `Not Ready`).
  - Displays `Torch: CPU-only baseline`, pinned vs. unresolved package lists, gated terms links, sanitized diagnostics/issues, and recovery hints.
  - Renders `Check Status` always; renders `Provision`, `Prefetch Weights`, `Repair Env`, and `Remove` **only when** the backend report flags `package_install_allowed`, `prefetch_allowed`, `repair_allowed`, or `remove_allowed` (and disables mutating controls in browser preview or while an active operation runs).
  - Renders `<ProgressBar />` (`role="status"`, `aria-live="polite"`) and per-job `Cancel` button when an engine operation is active.
  - Preserves existing `Refresh` / `Retry Scan` and `role="alert"` error handling.
- **`Modal`** ([Toast.tsx](file:///C:/Users/Admin/Downloads/flex-product-manager/src/components/Toast.tsx)) + **Confirmation Modals** ([App.tsx](file:///C:/Users/Admin/Downloads/flex-product-manager/src/App.tsx)):
  - Explicit confirmation modals with `Escape` key closing and `aria-labelledby` guard both `Repair Env` and `Remove`.
- **`AddonsScreen`** & **`App`**:
  - Connects discovery + provisioning inventory + live progress + operation outcomes cleanly inside Add-ons → STT Engines.

---

## 4. Five-Engine Availability Matrix (Current Fail-Closed State)

| Engine ID | Display Name | Env ID | Stack / Gated | Verified Pins | Unresolved Pins | Backend & UI Action Permissions |
|---|---|---|---|---|---|---|
| `qwen3-asr` | Qwen3-ASR 0.6B | `stt-qwen3-asr` | `qwen` / `false` | `qwen-asr==0.0.6`, `transformers==4.57.6`, `accelerate==1.12.0` | `torch` | **Env/Pkg**: `dependency_unverified` · **Ready**: `false` · Functional `Provision` / `Prefetch Weights` suppressed |
| `moonshine` | Moonshine Medium | `stt-moonshine` | `moonshine` / `false` | *(none)* | `moonshine-voice` | **Env/Pkg**: `dependency_unverified` · **Ready**: `false` · Functional `Provision` / `Prefetch Weights` suppressed |
| `canary` | NVIDIA Canary 1B v2 | `stt-canary` | `hf` / `false` | `onnxruntime==1.20.1`, `onnx==1.20.1` | `torch`, `torchaudio`, `transformers`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub` | **Env/Pkg**: `dependency_unverified` · **Ready**: `false` · Functional `Provision` / `Prefetch Weights` suppressed |
| `indicconformer` | AI4Bharat IndicConformer 600M | `stt-indicconformer` | `hf` / `true` | `onnxruntime==1.20.1`, `onnx==1.20.1` | `torch`, `torchaudio`, `transformers`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub` | **Access**: `unavailable_gated` · **Env/Pkg**: `dependency_unverified` · **Ready**: `false` · Fail-closed (`BlockedGatedAccess`) |
| `sravaani` | SraVaani 1.0 | `stt-sravaani` | `hf` / `true` | `onnxruntime==1.20.1`, `onnx==1.20.1` | `torch`, `torchaudio`, `transformers`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub` | **Access**: `unavailable_gated` · **Env/Pkg**: `dependency_unverified` · **Ready**: `false` · Fail-closed (`BlockedGatedAccess`) |

---

## 5. Dependency Restrictions & Security Controls Preserved

- **No invented pins, URLs, or model hashes**: Unpinned packages remain in `dependency_unverified`; model artifacts without verified repository/revision/SHA-256 metadata remain in `metadata_pending`.
- **No `pip install --upgrade` or custom indexes**: `DefaultPyPi` is blocked for unverified specs; custom flags/indexes are rejected fail-closed.
- **CPU-only baseline enforced**: `SttTorchPolicy::CpuOnlyBaseline` (`SttComputeBackend::Cuda` and `+cu*` wheel tags rejected).
- **`SttRunnerMode` separation preserved**: `PrefetchDownload` strips `HF_HUB_OFFLINE` and permits HTTPS only through `HttpStreamTransport` (`WinHttpStreamTransport` in production, `TestLoopbackTransport` in tests); `OfflineVerification` enforces `HF_HUB_OFFLINE=1`; protected env vars cannot be overridden by callers.
- **Trust & process safety preserved**: `FPM_TRUST_REMOTE_CODE=0`, isolated `-I -c` Python runner (no `flex_stt_engines.py` disk execution, no shell execution), bounded output, explicit timeouts, job-ID-isolated `AtomicBool` cancellation, atomic staging + SHA-256 verification before promotion, `ManagedResourceLock` + target lock keys, reparse-point rejection.
- **Gated HF fail-closed**: `DisabledSttCredentialProvider` rejects `indicconformer` and `sravaani`; zero plaintext token files, zero `settings.json` token fields, zero token-input UI or credential IPC, and `sanitize_stt_log_text` redacts `hf_*` / token assignments from logs and errors.
- **Clean-room boundary preserved**: Reference executable and REA repository were not modified; zero writes to registry, ACLs, UAC, or Adobe MediaCore.

---

## 6. Verification Results (Run After Final Code Edit)

### Automated Checks (All Passing)
1. **TypeScript Type Check (`npx.cmd tsc --noEmit`)**:
   - **Passed** (exit code `0`, 0 errors).
2. **Vite Production Build (`npm.cmd run build`)**:
   - **Passed** (exit code `0`, `tsc && vite build`, 48 modules transformed into `dist/`).
3. **Frontend Unit & SSR Tests (`node --test tests\*.test.mjs`)**:
   - **25 passed, 0 failed, 0 skipped** across `tests/milestone6Ui.test.mjs` (Tests 1–13), `tests/modelManagementUi.test.mjs`, and `tests/pythonUi.test.mjs`.
   - Step 4C Tests 10–13 verify: 5-engine rendering, all readiness dimensions, suppression of functional `Provision`/`Prefetch Weights` buttons on `dependency_unverified` and `unavailable_gated` engines, conditional rendering + progress/cancel isolation, error/retry alerts, IPC wrapper engine allowlist / confirmation / op-ID validation, browser-preview gating, exact Tauri command dispatch, and `App.tsx` + `AddonsScreen` wiring.
4. **Clippy Lint Check (`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets`)**:
   - **Passed** (exit code `0`, **0 warnings** in `stt_provisioning.rs`, `commands.rs`, `lib.rs`, `python_environment.rs`, `python_packages.rs`, and `remote_acquisition.rs`; 17 pre-existing warnings in untouched Milestone 1–5 modules / 21 in `lib test`).
5. **Full Rust Test Suite (`cargo test --manifest-path src-tauri/Cargo.toml`)**:
   - **155 passed, 0 failed, 0 ignored** (`src/lib.rs`: 155 unit tests; `src/main.rs`: 0; doc-tests: 0). *Note: executed outside sandbox (`BypassSandbox: true`) after the sandboxed run hit MSVC `link.exe` unavailable; all test fixtures use isolated temporary directories and synthetic loopback transports with zero real PyPI installs or model downloads.*
   - Includes `commands::tests::step4_m6_step4c_stt_ipc_inventory_fail_closed_isolation_and_confirmation` and all 15 `stt_provisioning::tests` unit/integration tests.
6. **Tauri Release Build (`npx.cmd tauri build --no-bundle`)**:
   - **Passed** (exit code `0`, `Finished release profile [optimized] target(s) in 58.46s`). *Note: executed outside sandbox (`BypassSandbox: true`) after the sandboxed run hit MSVC `link.exe` unavailable.*
   - Produced: `C:\Users\Admin\Downloads\flex-product-manager\src-tauri\target\release\flex-product-manager.exe`.

### Live Desktop E2E Testing Status
- **Not performed**: Live Windows WebView2 interactive E2E clicking through the running `flex-product-manager.exe` window was **not** run in this step. Automated verification above covers Rust unit/integration tests (`cargo test`), static typing/linting (`tsc`, `clippy`), SSR component & mocked IPC tests (`node --test`), Vite bundling, and full native Tauri release compilation.

---

## 7. Known Limitations

- All 5 engines currently cannot run real package installation or model downloads in production because 9 dependency pins (`torch`, `torchaudio`, `transformers` unpinned for `hf` stack, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub`, `moonshine-voice`) and verified model file manifests/revisions/SHA-256 checksums are unresolved, and CUDA vs. CPU wheel compatibility for STT stacks has not been verified.
- Gated Hugging Face engines (`indicconformer`, `sravaani`) remain strictly disabled (`unavailable_gated`) because Windows Credential Manager / DPAPI storage is intentionally omitted in Step 4C.
- Live runtime execution against Windows WebView2 UI controls remains unverified at runtime.

---

## 8. Remaining Work for Step 4D (Pending Explicit Review & Approval)

1. Verify and explicitly approve exact package version pins and PyTorch compute/wheel index compatibility matrices for each non-gated engine (`qwen3-asr`, `moonshine`, `canary`).
2. Establish signed/verified model artifact manifests (exact repository revisions, file lists, byte sizes, and SHA-256 checksums) for eligible engines before enabling production downloads.
3. Explicitly review and approve Windows Credential Manager / DPAPI token storage + gated Hugging Face workflow (`indicconformer`, `sravaani`) when ready.
4. Perform live Windows WebView2 E2E verification of the Add-ons → STT flow, repair/removal dialogs, cancellation, and progress reporting against approved test fixtures.
5. Do **not** activate Nemitrix, helper binary installers, or native plug-in installers under STT scope; keep subsequent steps independently reviewed and gated.

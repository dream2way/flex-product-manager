# Milestone 6 – Step 2 Report: Read-only IPC & Add-ons UI Integration

**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Scope:** Read-only Tauri IPC integration, TypeScript types & wrappers, Add-ons UI integration, unit/SSR verification, and release build verification for Milestone 6 Step 2.  
**Target Binary:** `C:\Users\Admin\Downloads\flex-product-manager\src-tauri\target\release\flex-product-manager.exe`  
**Protected Targets:** `C:\Users\Admin\Downloads\rea` (`git status --short` empty, exit code `0`) and `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe` remain unmodified.  
**Strict Exclusions Preserved:** No installation/removal workflows, production downloads, remote manifests/feeds, STT provisioning, pip installs, Hugging Face token storage, Nemitrix activation, MediaCore writes, or Windows registry/ACL/UAC changes were added. All Milestone 1–5 functionality remains intact.

---

## 1. Changed & Added Files

### Rust Backend (`src-tauri/`)
- [`src-tauri/src/commands.rs`](src-tauri/src/commands.rs):
  - `validate_helper_probe_timeout`, `scan_native_plugins_core`, `scan_companion_apps_core`, `scan_helper_binaries_core`, `scan_stt_engines_core`, and Tauri commands `scan_native_plugins`, `scan_companion_apps`, `scan_helper_binaries`, `scan_stt_engines`.
  - Runs filesystem scans and bounded version probes via `tauri::async_runtime::spawn_blocking`.
  - Revalidates `probe_timeout_ms` (`100..=15000` ms) both before `spawn_blocking` and inside `scan_helper_binaries_core`.
  - Preserves `PythonCommandError` structured error conventions and `sanitize_model_log_text` redaction.
  - Does not expose arbitrary filesystem paths or executable arguments via IPC, does not emit sensitive filesystem paths to logs, does not mutate `settings.json` or create directories, and preserves existing `AppSettings` schema.
  - Includes unit test `step4_m6_step2_readonly_discovery_cores_validate_args_and_preserve_side_effects`.
- [`src-tauri/src/lib.rs`](src-tauri/src/lib.rs):
  - Registers `commands::scan_native_plugins`, `commands::scan_companion_apps`, `commands::scan_helper_binaries`, and `commands::scan_stt_engines` in `tauri::generate_handler!`.

### Frontend Types, IPC & UI (`src/`)
- [`src/types/app.ts`](src/types/app.ts):
  - Exact TypeScript interfaces and snake_case string-literal union types matching the Rust serializable structs/enums in `native_plugins.rs`, `companion_apps.rs`, `helper_binaries.rs`, and `stt_provisioning.rs`:
    - `NativePluginInstallKind`, `BinaryAuthenticityStatus`, `NativePluginInstallState`, `DetectedAexArtifact`, `NativePluginDiscoveryStatus`, `NativePluginsScanReport`
    - `CompanionAppAvailability`, `CompanionAppInstallState`, `CompanionAppDiscoveryStatus`, `CompanionAppsScanReport`
    - `HelperBinaryInstallState`, `HelperBinaryDiscoveryStatus`, `HelperBinariesScanReport`
    - `SttEngineDiscoveryState`, `SttEngineDiscoveryStatus`, `SttDiscoveryReport`
- [`src/services/ipc.ts`](src/services/ipc.ts):
  - Typed wrappers: `scanNativePlugins()`, `scanCompanionApps()`, `scanHelperBinaries(probeTimeoutMs)`, `scanSttEngines()`.
  - Client-side validation in `scanHelperBinaries` enforcing integer `100..=15000` ms when `probeTimeoutMs !== null`.
  - Clearly separated browser-preview fallback builders (`buildBrowserPreviewNativePluginsReport`, `buildBrowserPreviewCompanionAppsReport`, `buildBrowserPreviewHelperBinariesReport`, `buildBrowserPreviewSttEnginesReport`) marked with `browser-preview` paths and `BROWSER_PREVIEW_DISCOVERY_WARNING`, reporting all items as not installed / unavailable / unsupported rather than fake installations.
- [`src/utils/milestone6Ui.ts`](src/utils/milestone6Ui.ts):
  - Exact Rust enum badge mappings (`Installed – Unverified`, `Invalid Binary`, `Not Installed`, `Unsupported Platform`, `Gated – Unavailable`, `Provisioning Disabled`, `Existing Cache – Unverified`, `Probe Timed Out`, `Scan Failed`) with fail-closed `default` fallbacks (`Unknown Status`, never silently mapping unknown states to Installed).
  - Single-flight scan deduplication helpers (`runSingleFlightScan`, `executeSubsystemScan`).
- [`src/components/Milestone6DiscoverySections.tsx`](src/components/Milestone6DiscoverySections.tsx):
  - Four strictly read-only sections: `NativePluginsSection`, `CompanionAppsSection`, `HelperBinariesSection`, `SttEnginesSection`.
  - Disambiguated accessible `Refresh` / `Retry Scan` / `Retry` buttons (`aria-label` containing visible text + section title), loading indicators (`Scanning…`, disabled controls), `role="alert"` error callouts, `Browser Preview` badge when preview paths are present, scanner warnings callout, read-only unmanaged `.aex` summary, and read-only gated Hugging Face terms metadata.
  - Zero install, download, delete, repair, activation, or launch buttons inside any Milestone 6 section.
- [`src/screens/AddonsScreen.tsx`](src/screens/AddonsScreen.tsx):
  - Exposes all four sections under the `All` filter and relevant category filters (`Local Packages`, `External Downloads`, `Local Models`, `Python & Runtimes`) while keeping all Milestone 1–5 sections intact.
- [`src/App.tsx`](src/App.tsx):
  - Manages independent subsystem state (`nativePluginsState`, `companionAppsState`, `helperBinariesState`, `sttEnginesState`) and per-subsystem `useRef` single-flight deduplication locks.
  - Fires all four scans independently on startup, on `Refresh Inventory`, and refreshes STT discovery when `stt_models_dir` changes in Settings, ensuring scanning one subsystem never blocks the other sections.

### Frontend Tests (`tests/`)
- [`tests/milestone6Ui.test.mjs`](tests/milestone6Ui.test.mjs):
  - Added 9 Node test cases covering every Milestone 6 scanner state, empty catalog / missing directory, unsupported platform (`flex-dial`), gated STT engines, invalid binaries, probe timeouts, scan errors & retry, loading state & single-flight duplicate refresh prevention, browser-preview vs. real Tauri IPC invocation, and read-only control verification across `AddonsScreen` and `App.tsx`.

---

## 2. Registered Read-Only IPC Commands

| Command | Arguments | Return Type | Blocking / Isolation | Validation & Security |
| --- | --- | --- | --- | --- |
| `scan_native_plugins` | None | `Result<NativePluginsScanReport, PythonCommandError>` | `tauri::async_runtime::spawn_blocking` | Uses canonical `%ProgramFiles%\Adobe\Common\Plug-ins\7.0\MediaCore\Flex Plugins`; bounded depth (`<= 1`, `<= 256` entries); rejects reparse points; never creates dirs. |
| `scan_companion_apps` | None | `Result<CompanionAppsScanReport, PythonCommandError>` | `tauri::async_runtime::spawn_blocking` | Scans only standard Windows app roots (`%ProgramFiles%`, `%ProgramFiles(x86)%`, `%LOCALAPPDATA%\Programs`); bounded depth (`<= 2`, `<= 1024` entries); allowlisted `.exe` names only; never executes companion apps. |
| `scan_helper_binaries` | `probe_timeout_ms: Option<u64>` | `Result<HelperBinariesScanReport, PythonCommandError>` | `tauri::async_runtime::spawn_blocking` | Validates `probe_timeout_ms` in `100..=15000` ms before spawning; scans only `%LOCALAPPDATA%\com.independent.flexproductmanager\tools`; PE-validates before fixed-arg `--version`/`-version` probe (`CREATE_NO_WINDOW`). |
| `scan_stt_engines` | None (`AppHandle`) | `Result<SttDiscoveryReport, PythonCommandError>` | `tauri::async_runtime::spawn_blocking` | Reads `settings.stt_models_dir` read-only via `storage::load_or_default`; rejects traversal/UNC/reparse paths; never creates dirs, venvs, or reads HF credentials. |

---

## 3. UI Behavior Summary

- **Adobe Native Plug-ins:** Lists all 12 catalog plug-ins with display name, `plugin_id`, install kind, license-key indicator, detected version and byte size when present, safe `install_path` when detected, authenticity/provenance notes, unmanaged `.aex` summary, and scanner warnings.
- **Companion Flex Apps:** Lists all 12 catalog apps with display name, `app_id`, expected Windows `.exe`, `Unsupported Platform` + `macOS Only` for `flex-dial`, PE validity/authenticity/provenance state, version/size/path when detected, and scanner warnings.
- **Helper Binaries:** Lists `bin:ffmpeg`, `bin:yt-dlp`, `bin:deno` with feature relationship, probe version output, `Probe Timed Out` when subprocess probe exceeds timeout, `Invalid Binary` for invalid PE/reparse targets, size/path, and scanner warnings.
- **STT Engines:** Lists all 5 STT engines (`qwen3-asr`, `moonshine`, `canary`, `indicconformer`, `sravaani`) with provider, HF repository metadata, `Gated – Unavailable` + terms metadata for gated engines, `Provisioning Disabled` / `Existing Cache – Unverified` without ever marking `Installed` or `Ready`, and displays cache path only when `cache_dir_exists` is true.
- **Refresh, Loading, Error & Deduplication:** Each section has independent `Refresh` / `Retry Scan` controls, disables buttons while scanning, renders `Scan Failed` + `role="alert"` + `Retry` on IPC errors, and deduplicates simultaneous refresh calls per subsystem via `runSingleFlightScan`.

---

## 4. Verification Results

All checks below were executed after the final source edit:

| Check | Command | Outcome | Observed Result |
| --- | --- | --- | --- |
| Frontend Unit & SSR Tests | `node --test tests/milestone6Ui.test.mjs tests/modelUi.test.mjs tests/pythonUi.test.mjs` | **Passed** | **21 passed, 0 failed** (9 new Milestone 6 tests + 7 Milestone 5 tests + 5 Milestone 4 tests). |
| TypeScript Check | `npx tsc --noEmit` | **Passed** | Exit code `0`, 0 errors. |
| Vite Production Build | `npm run build` | **Passed** | `tsc && vite build` succeeded; 48 modules transformed; `dist/` built cleanly in `334ms` (and `229ms` during `tauri build`). |
| Rust Unit & Integration Suite | `cargo test` (in `src-tauri/`) | **Passed** | **140 passed, 0 failed, 0 ignored** (including `step4_m6_step2_readonly_discovery_cores_validate_args_and_preserve_side_effects` and all Step 1 scanner suites). |
| Clippy (All Targets) | `cargo clippy --all-targets` | **Passed (0 warnings in Milestone 6 files)** | Exit code `0`; **0 warnings** in `commands.rs`, `lib.rs`, `native_plugins.rs`, `companion_apps.rs`, `helper_binaries.rs`, and `stt_provisioning.rs`. Note: `cargo clippy --all-targets -- -D warnings` failed with 20 pre-existing lint errors in untouched Milestone 1–5 files (`addons.rs`, `cep_deploy.rs`, `crypto_p256.rs`, `panels.rs`, `python_packages.rs`, `storage.rs`) under Rust `1.100.0`, which were preserved untouched to protect Milestone 1–5 behavior. |
| Tauri Release Build | `npx tauri build --no-bundle` | **Passed** | Release binary built cleanly at `src-tauri/target/release/flex-product-manager.exe` in `55.19s`. |
| REA Repository Verification | `git status --short` (in `C:\Users\Admin\Downloads\rea`) | **Passed** | Empty output (0 changes). |

### Live E2E Status
- **Not Executed:** No automated Windows WebView interaction test suite exists in the repository for this step, and live desktop WebView E2E was not run. Only Rust unit/integration tests, frontend unit/SSR tests, TypeScript checks, Clippy, Vite production build, and Tauri release binary compilation were executed.

---

## 5. Unresolved Issues & Notes

1. **Pre-existing Milestone 1–5 Clippy Lints (`-D warnings`):** Under Rust `1.100.0`, `cargo clippy --all-targets -- -D warnings` fails on 20 pre-existing lint items in untouched Milestone 1–5 modules (`addons.rs`, `cep_deploy.rs`, `crypto_p256.rs`, `panels.rs`, `python_packages.rs`, `storage.rs`), while all Milestone 6 modules and IPC wiring have 0 Clippy warnings.
2. **Unverified Upstream Catalog Metadata (Preserved Fail-Closed):** As established in Step 0 and Step 1, upstream distribution URLs, signed release manifests, expected SHA-256 digests, byte sizes, STT Python dependency pins, gated Hugging Face auth policy, and the Nemitrix license contract remain unresolved and intentionally disabled in Step 2.
3. **Live WebView Runtime Verification:** Interactive WebView2 smoke verification of `flex-product-manager.exe` on Windows remains pending until/unless live UI testing is requested.

**Stopping after Step 2. Awaiting explicit approval before Step 3.**

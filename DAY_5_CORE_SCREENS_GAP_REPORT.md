# DAY 5 — Core Screens Feature Parity Gap Report (Home, Panels & Fix)

**Date:** 2026-12-19  
**Project:** `C:\Users\Admin\Downloads\flex-product-manager` (`v0.1.0`, Tauri v2 + Rust + React 19 + TypeScript + Vite 8)  
**Reference Target:** `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe`  
**Audit Posture:** Pre-implementation source-to-matrix verification across Home, Panels, and Fix before modifying any Day 5 code.

---

## 1. Existing Implementation Inventory

### 1.1 Home (`src/screens/HomeScreen.tsx`, `src-tauri/src/catalog.rs`, `src-tauri/src/licensing.rs`, `src-tauri/src/cep_deploy.rs`, `src/services/ipc.ts`, `src/App.tsx`)
- **Local Catalog CRUD & SemVer Detection (`COMPLETE`):** `LocalCatalogService` (`catalog.json`), `upsert_catalog_product`, `remove_catalog_product`, `is_version_newer`, CEP/local-package matching, `+ Add catalog entry` / `Edit` / `Remove` UI.
- **Remote Catalog Adapter (`PARTIAL / BLOCKED`):** `RemoteCatalogAdapter` (`sync_remote_catalog`, `compare_installed_with_server` helper in `catalog.rs` for `/v1/catalog/compare`), fail-closed when no server URL / trusted P-256 public key is configured.
- **Offline License Activation & Leases (`COMPLETE` clean-room / `BLOCKED` prod keys):** `licensing.rs` (`activate_product_license`, `refresh_product_lease`, `deactivate_product_license`), `crypto_p256.rs` (Windows CNG P-256), `device.rs` (`MachineGuid` SHA-256 binding), `lease_clock.json` anti-rollback, inline key bar in `HomeScreen.tsx`.
- **CEP Deployment Pipeline (`PARTIAL`):** `cep_deploy.rs` (`deploy_cep_package_to_root`, `rollback_cep_in_root`, `uninstall_managed_cep_dir`) + `commands.rs::deploy_cep_product` ALREADY support `local_zip_path`, rollback snapshots, `.fpm_receipt.json` verification, and User/Shared CEP scope enforcement. However:
  - `HomeScreen.tsx` has **no** `"Deploy from local .zip..."` button or file-picker/validation/confirmation flow, so offline local `.zip` deployment is unreachable from Home UI.
  - `cep_deploy::deploy_cep_package_to_root` does not explicitly enforce a `.zip` file extension (rejecting `.flexbundle` / non-`.zip`) or non-zero/bounded file-size check before opening the archive.
- **Home Summary Tiles (`PARTIAL`):** `HomeScreen.tsx` renders 3 tiles (`Adobe CEP Extensions` -> `panels`, `Python Runtime & Fix` -> `fix`, `Permissions & Packages` -> `addons` `"all"`), which do **not** match the three reference computer-summary concepts (**Python Runtime**, **Permissions**, **Local AI Models**), omit live `PermissionsSnapshot` / `ManagedModelsScanReport` / `PythonDiscovery` / `ManagedPythonEnvironmentSummary` state, and do not deep-link directly to `permissions` or `addons` (`"models"`).
- **Home Frontend Tests (`NOT IMPLEMENTED`):** No `tests/homeUi.test.mjs` exists.

### 1.2 Panels (`src/screens/PanelsScreen.tsx`, `src-tauri/src/panels.rs`, `src-tauri/src/cep_deploy.rs`, `src-tauri/src/commands.rs`, `src/services/ipc.ts`)
- **CEP Discovery & Maker Filtering (`COMPLETE`):** `panels.rs` scans User (`%APPDATA%\Adobe\CEP\extensions`) and Shared (`%ProgramFiles(x86)%\Common Files\Adobe\CEP\extensions`), parses `CSXS/manifest.xml` (`quick-xml`), skips reparse points/junctions safely, classifies `Flex` vs `Other makers`, verifies `.fpm_receipt.json` + `rollback_available`, and reads `HKCU\Software\Adobe\CSXS.9..14` `PlayerDebugMode`.
- **Managed Panel Uninstall (`COMPLETE` clean-room / `UNVERIFIED` VM shared UAC):** `PanelsScreen.tsx` exposes `Details` and receipt-verified `Uninstall` (`uninstall_cep_panel`), refusing unmanaged/tampered/reparse folders.
- **Inline Rollback (`PARTIAL`):** `PanelsScreen.tsx` shows a `rollback ready` tag badge, and `App.tsx` already implements `handleRequestRollbackCep` -> `rollbackCepProduct`, **but `PanelsScreen` does not pass or render an inline `Rollback` action button or rollback progress/error state**, and `commands.rs::rollback_cep_product` does not emit `pm-progress` events.
- **CEP Debug Quick Control (`PARTIAL`):** `PanelsScreen.tsx` displays `CEP Debug Mode: On/Off` (treating `scanResult === null` as `Off` instead of `Unknown`) and provides **no** inline quick toggle button calling the existing confirmation-gated `apply_csxs_debug_registry` flow.
- **Per-Panel Enable/Disable (`UNVERIFIED / BLOCKED`):** Reference `3.0.4` static analysis (`PHASE_4B_FEATURE_PARITY_ROADMAP.md` §1, §3.4) documents only `panels_scan` and `panel_uninstall`. No authoritative reference convention (`.disabled` rename vs quarantine) exists.
- **Panels Frontend Tests (`NOT IMPLEMENTED`):** No `tests/panelsUi.test.mjs` exists.

### 1.3 Fix (`src/screens/FixScreen.tsx`, `src-tauri/src/diagnostics.rs`, `src-tauri/src/python_manager.rs`, `src-tauri/src/python_environment.rs`, `src-tauri/src/python_packages.rs`, `src-tauri/src/commands.rs`, `src/types/app.ts`)
- **CEP & System Diagnostics (`COMPLETE` clean-room):** `diagnostics.rs` checks `CSXS.9..14` `PlayerDebugMode`, CEP root writability & reparse points, duplicate `ExtensionBundleId` groups, `CSXS/manifest.xml` + `MainPath` integrity, `.fpm_receipt.json` status, quarantined CEP backups, bounded CEP log tail inspection (`20` files / `64 KB` / `flex.log` note), and AI models folder presence.
- **Confirmed Remediation (`COMPLETE` code / `UNVERIFIED` VM):** `enable_csxs_debug_from_fix`, `quarantine_duplicate_cep`, `restore_quarantined_cep`, `rollback_cep_product`, `apply_cep_remediation_plan` (`verified_resolved` post-scan verification), and `export_report_to_desktop`.
- **Managed Python Feature-Module Readiness (`PARTIAL`):**
  - `python_manager.rs` defines the 11 reference feature modules (`whisper`, `torch`, `moviepy`, `rembg`, `PIL`, `onnxruntime`, `diffusers`, `transformers`, `accelerate`, `numpy`, `cv2`) and 4 feature groups (`captions`, `bgremove`, `imagen`, `colour`, all with `package_mappings_verified: false`).
  - `python_packages.rs` provides isolated `-I` environment package inspection (`list_environment_packages_in_root` / `verify_environment_packages_in_root`).
  - **Gap:** `diagnostics.rs` (`DiagnosticsSnapshot`) only runs basic `pip`/`ssl` interpreter checks and does **not** integrate managed environment & 11 feature-module readiness states (`Ready`, `Missing`, `VersionMismatch`, `EnvironmentUnavailable`, `MappingUnverified`, `InspectionFailed`) or `package_mappings_verified` into Fix diagnostics; `FixScreen.tsx` does not display the 11 feature modules or 4 group verification states; and `App.tsx::refreshDiagnostics` does not refresh `pythonPackagesOverview`.
- **Open Python Download Action (`NOT IMPLEMENTED`):** When no Python 3 interpreter is found, `FixScreen.tsx` shows a text-only empty state with no `"Open Python Download"` action and no allowlisted Rust URL opener for `https://www.python.org/downloads/windows/`.
- **Actionable Diagnostics Presentation & Post-Action Verification (`PARTIAL`):**
  - `FixScreen.tsx` does not clearly surface severity + fixability + blocked reason on each check item, misses direct action links on some `issue` rows (e.g., `cep_roots` issue -> Permissions, `python_runtime` invalid path -> Clear selection, `cep_duplicates` -> explicit copy-selection prompt), and individual Fix actions (`enableCsxsDebugFromFix`, `quarantineDuplicateCep`, `restoreQuarantinedCep`, `rollbackCepProduct`) only show a toast rather than surfacing post-scan verification status in Fix.
- **Fix Frontend Tests (`NOT IMPLEMENTED`):** No `tests/fixUi.test.mjs` exists.

---

## 2. Reference Parity Evidence & Confirmed vs Unverified Behavior

| Area | Confirmed Reference / Clean-Room Evidence | Unverified / Blocked (Do NOT Speculate or Fabricate) |
|---|---|---|
| **Home — Local CEP `.zip` Deploy** | Clean-room `cep_deploy.rs` + `commands.rs::deploy_cep_product` (`local_zip_path`) + `pick_zip_file` + `validate_package_zip` already implemented. | `.flexbundle` (`FXB2` ChaCha20-Poly1305) & `.flex_pm_receipt.json` remain **BLOCKED** (`Rule 15`). Production remote catalog/license APIs remain **BLOCKED** without server URL & P-256 key. |
| **Home — 3 Computer Summary Tiles** | Reference `3.0.4` summary tiles documented in `PHASE_4B_FEATURE_PARITY_ROADMAP.md` (§1 line 37, §3.3 line 110): `Python Runtime` (`-> Fix`), `Permissions` (`-> Permissions`), `Local AI Models` (`-> Add-ons > Local Models`). | Self-update banner (`pm_check_update` / `pm_self_update`) remains **BLOCKED** on external update feed. |
| **Home — `compare_catalog_versions`** | `catalog.rs::compare_installed_with_server` (`/v1/catalog/compare`) and `is_version_newer` already drive `CatalogSnapshot.products[].update_available`. No extra IPC command is required by the Home workflow. | Live remote `/v1/catalog/compare` server remains **BLOCKED** without production server contract. |
| **Panels — Inline Rollback & Debug Control** | `PanelsScreen` already receives `rollback_available`, `receipt_product_id`, `receipt_status`, `cep_debug_enabled`, `cep_debug_keys`; `apply_csxs_debug_registry` & `rollback_cep_product` exist in `commands.rs`. | Shared CEP (`Program Files (x86)`) live uninstall/rollback & HKCU `CSXS.9..14` live write remain **UNVERIFIED** pending disposable Windows VM run. |
| **Panels — Per-Panel Enable/Disable** | `panels_scan` & `panel_uninstall` are confirmed in `3.0.4`. | **UNVERIFIED / BLOCKED:** No reference evidence exists for per-panel disable/enable or `.disabled` folder renaming. Will NOT invent speculative `.disabled` renaming or silent quarantine. |
| **Fix — Python Feature Modules** | 11 modules (`whisper`, `torch`, `moviepy`, `rembg`, `PIL`, `onnxruntime`, `diffusers`, `transformers`, `accelerate`, `numpy`, `cv2`) and 4 groups (`captions`, `bgremove`, `imagen`, `colour`) exist in `python_manager.rs`. | All 4 feature groups currently have `package_mappings_verified: false` (reference PyPI pins & CUDA rules unverified). Must be reported honestly as `MappingUnverified`. |
| **Fix — `Open Python Download`** | Reference Fix offers `Open Python Download` when Python 3 is missing (`FINAL_PARITY_MASTER_MATRIX.md` §80). Allowlisted target: `https://www.python.org/downloads/windows/`. | Auto-downloading/running Python installers is out of scope; opens allowlisted URL only after confirmation. |
| **Fix — `flex.log` & `secure_core.bin`** | Bounded read-only CEP log tail inspection (`20` files / `64 KB`) + `.fpm_receipt.json` verification implemented in `diagnostics.rs`. | Proprietary `flex.log` crash signatures and `secure_core.bin` verification remain **UNVERIFIED / BLOCKED** without authoritative specs. |

---

## 3. Planned Changes (Day 5)

1. **Rust Backend (`src-tauri/src/`):**
   - `cep_deploy.rs`: Enforce strict `.zip` extension check (explicitly rejecting `.flexbundle` and non-`.zip`) and bounded non-zero archive file-size check (`1..=MAX_ZIP_UNCOMPRESSED_BYTES`) inside `deploy_cep_package_to_root`, with focused unit tests.
   - `commands.rs` & `lib.rs`:
     - Add `emit_progress` to `rollback_cep_product` (`"cep-rollback"`).
     - Add `open_python_download(app, confirmed)` command backed by `permissions::open_official_python_download(confirmed)` using hardcoded `https://www.python.org/downloads/windows/` (no frontend URL parameter accepted).
     - Wire managed Python environments root into `diagnostics::run_read_only_diagnostics_with_context`.
   - `diagnostics.rs`:
     - Add `PythonFeatureReadinessState` (`ready`, `missing`, `version_mismatch`, `environment_unavailable`, `mapping_unverified`, `inspection_failed`), `PythonFeatureModuleReadiness`, `PythonFeatureGroupReadiness`, `PythonFeatureReadinessReport`, and `python_feature_readiness` on `DiagnosticsSnapshot`.
     - Populate via `analyze_python_feature_readiness_in_root` reusing `python_environment` & `python_packages` (isolated `-I` probe only, respecting `package_mappings_verified`, never auto-installing, never assuming packages exist just because a venv exists).
     - Add a `DiagnosticItem` (`python_feature_modules`) summarizing readiness/issues honestly without breaking clean-host expectations.
     - Add focused Rust tests for all readiness states, `MappingUnverified` preservation, `EnvironmentUnavailable`, `InspectionFailed`, and `open_official_python_download` confirmation/allowlist behavior.
2. **Frontend Types & IPC (`src/types/app.ts`, `src/services/ipc.ts`):**
   - Add TypeScript interfaces for `PythonFeatureReadinessState`, `PythonFeatureModuleReadiness`, `PythonFeatureGroupReadiness`, `PythonFeatureReadinessReport`, `FixVerificationSummary`, and extend `DiagnosticsSnapshot` + browser preview fallback.
   - Add `openPythonDownload(confirmed: boolean)` IPC wrapper (enforcing `confirmed === true`).
   - Support `cep-rollback` cancellation/progress mapping cleanly if needed.
3. **Home Screen (`src/screens/HomeScreen.tsx`, `src/App.tsx`):**
   - Add `"Deploy from local .zip..."` button + scope selector (`user` / `shared`) with native picker (`pickZipFile`), pre-confirmation validation (`validatePackageZip`, `.zip` & `cep-panel` kind checks, destructive replacement detection against `cepPanels`), duplicate-click guard, progress display (`rowJobs`), and post-deploy refresh (`refreshHomeAndPanels` + `runSystemDiagnostics`).
   - Realign the 3 `"This computer"` summary tiles to **Python Runtime** (`-> fix`), **Permissions** (`-> permissions`), and **Local AI Models** (`-> addons` `"models"`) using live backend state and honest unavailable/blocked messaging.
4. **Panels Screen (`src/screens/PanelsScreen.tsx`, `src/App.tsx`):**
   - Display `CEP Debug Mode: Enabled / Disabled / Unknown` accurately (using `scanResult === null || cep_debug_keys.length === 0` for `Unknown`) and add an inline confirmation-gated `Enable Debug Mode…` / `Disable Debug Mode…` button invoking `handleRequestToggleCsxsRegistry`.
   - Expose inline `Rollback…` button ONLY on eligible managed panels (`!is_backup && !is_reparse_point && rollback_available && receipt_product_id && (receipt_status === "verified" || receipt_status === "local_integrity_ok")`), displaying panel identity/version, progress (`ProgressBar`), error display, and post-rollback refresh.
   - Keep unmanaged panels restricted (no `Uninstall` / `Rollback`) and do NOT implement speculative `.disabled` renaming.
5. **Fix Screen (`src/screens/FixScreen.tsx`, `src/App.tsx`):**
   - Integrate and render **Python Feature-Module Readiness** (selected/active managed env status, 4 feature groups with explicit `MappingUnverified` / `package_mappings_verified` state, and all 11 feature modules with `Ready`, `Missing`, `VersionMismatch`, `EnvironmentUnavailable`, `MappingUnverified`, `InspectionFailed` pills).
   - Expose `"Open Python Download"` ONLY when Python 3 is actually missing, behind a confirmation modal showing `https://www.python.org/downloads/windows/`.
   - Enhance diagnostic check rows to clearly display severity, fixability (`Fixable` vs `Manual / Blocked`), blocked reason when not auto-fixable, exact available action button (including `cep_roots` -> Permissions, `python_runtime` invalid -> Clear selection, `Open Python Download` when missing, `cep_duplicates` -> Select copy below), and post-remediation verification summaries based strictly on post-remediation re-scans (`verified_resolved`).
6. **Tests (`tests/`):**
   - Add `tests/homeUi.test.mjs`, `tests/panelsUi.test.mjs`, and `tests/fixUi.test.mjs`, keeping all existing 39 frontend tests and all Rust tests passing without weakening assertions.

---

## 4. Security Considerations

- **No `.flexbundle` / FXB2 Claims:** Only clean-room `.zip` / `.fpmpkg.zip` CEP packages with `manifest.json` (`kind: "cep-panel"`) + matching `CSXS/manifest.xml` are accepted; `.flexbundle` is explicitly rejected.
- **No Arbitrary URLs:** `open_python_download` accepts zero URL parameters from React and launches only the compile-time constant `https://www.python.org/downloads/windows/` after explicit confirmation.
- **No Arbitrary Registry Writes or Auto-Elevation:** Panels quick debug control reuses `apply_csxs_debug_registry` (`HKCU\Software\Adobe\CSXS.9..14`, `"0"`/`"1"`, `confirmed: true` modal gate).
- **No Unmanaged Panel Mutation:** Inline rollback & uninstall in Panels remain strictly gated on `.fpm_receipt.json` verification, canonical CEP root containment, and reparse-point checks.
- **No Speculative Disable Convention:** Per-panel enable/disable is documented as `UNVERIFIED / BLOCKED` rather than inventing `.disabled` folder renaming.
- **No Auto-Install or Arbitrary Python Execution:** Fix Python feature-module readiness uses only isolated `-I` bounded inspection (`python_packages::list_environment_packages_in_root`), honors `package_mappings_verified: false`, and never runs `pip install` during diagnostics.

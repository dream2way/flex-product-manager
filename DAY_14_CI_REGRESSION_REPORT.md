# Day 14 CI Regression Validation Report

**Date:** 2026-12-19  
**Host Environment:** Windows local workstation (standard non-admin sandbox for compilation & tests; `BypassSandbox` used only for GitHub API read, `cargo update`, `cargo fetch`)

---

## 1. Tests Executed & Observed Local Results (After Final Code Edits)

| Check | Exact Command | Exit Code | Passed / Failed / Not Run | Notes |
|---|---|---|---|---|
| **Workflow YAML** | `PyYAML` `yaml.safe_load` + 40-hex SHA regex | `0` | **PASS (`4/4` pinned)** | Verified all 19 workflow steps |
| **TypeScript** | `npx.cmd tsc --noEmit` | `0` | **PASS** | `0` type errors |
| **Vite Build** | `npm.cmd run build` | `0` | **PASS** | Built `51` modules in `514ms` |
| **Node Suite** | `node --test .\tests\*.test.mjs` | `0` | **PASS (`70 / 70`)** | `0` failed, `0` skipped |
| **Cargo Check** | `cargo check --manifest-path .\src-tauri\Cargo.toml` | `0` | **PASS** | Clean compile with `quick-xml 0.42.0` & `zip 9.10.0` |
| **Cargo Clippy** | `cargo clippy --manifest-path .\src-tauri\Cargo.toml --all-targets` | `0` | **PASS (`0` errors)** | Pre-existing warnings only (`0` deprecation warnings) |
| **Cargo Tests** | `cargo test --manifest-path .\src-tauri\Cargo.toml -- --test-threads=1` | `1` | **163 PASS / 12 FAIL (`0` ignored)** (`147.48s`) | `storage::tests::rejects_unc_device_traversal_and_reserved_paths` **PASSED**; only the `12` local non-admin sandbox `mklink /J` & `%LOCALAPPDATA%` tests failed (all `12` passed on `windows-2022`) |
| **Cargo Format** | `cargo fmt --manifest-path .\src-tauri\Cargo.toml -- --check` | `1` | **766 diff markers (`22` legacy files)** | Baseline legacy formatting debt preserved intentionally |
| **Tauri Build** | `npx.cmd tauri build --no-bundle` | `0` | **PASS (`1m 31s`)** | Release profile `1m 20s`; rebuilt EXE cleanly |

---

## 2. Newly Built Local Release Binary Verification

- **Path:** `C:\Users\Admin\Downloads\flex-product-manager\src-tauri\target\release\flex-product-manager.exe`
- **Size:** `17,313,280` bytes (increased from `17,110,528` bytes due to updated `zip 9.10.0` / `quick-xml 0.42.0` deps)
- **SHA-256:** `EE6B6B03AAF4A628F287A30DE98B9D113C3809AEA4355B32692A9A82AC3CD225`
- **Timestamp:** `2026-12-19T14:03:20.9596891+05:30`
- **File / Product Version:** `0.1.0` / `0.1.0`
- **Authenticode:** `NotSigned`

---

## 3. Tests Not Run, Environment Limitations & Remaining Risks

- **Tests Not Run:** Live GitHub Actions `windows-2022` rerun (`cargo audit` on `zip 9.10.0`, Cache v2 restore, all `175` Rust tests on CI, rebuilt MSI/NSIS bundle), `VM-E2E-01`..`13`, and `INS-01`..`08`.
- **Note on Transient Test Run:** On the first full `cargo test` invocation after edits, `helper_binaries::tests::day2_full_install_update_rollback_tamper_removal_and_day1_integration` hit a one-off Windows file-lock (`promotion_failed` vs `invalid_binary`), then passed cleanly in isolation (`2.31s`) and in the clean rerun (`163 PASS / 12 sandbox FAIL`).
- **Remaining Risks:** Live `windows-2022` rerun required to confirm green `cargo test` (`175/175`) and zero RustSec advisories (`cargo-audit`).

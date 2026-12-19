# Day 14 CI Failure Root-Cause Report — Run `50461062538`

**Repository:** `https://github.com/dream2way/flex-product-manager`  
**Workflow / Commit:** `Day 13 Windows Release Validation` / `e788a6da59f19168a739a11a42a22d24bbf0bcb9`  
**Job:** `Windows x64 Validation & Packaging` (ID `155700525961`, `windows-2022`)  
**Retrieved Evidence:** `ci-reports/day13-github-actions-full.log` (`1,064,749` bytes, `12,827` lines), `ci-reports/day13-annotations.json`, and artifact ZIP `flex-product-manager-day13-windows-x64` (`16,153,181` bytes, ZIP SHA-256 `95ae99db85038a5468bed21b045db7b1d19b4c26d4273c5d1a3fa6c50ff5791f` — verified match).

---

## 1. Confirmed Facts vs Root-Cause Analysis

### Confirmed Facts from Retrieved Logs & Artifact
- **Runner environment (`runner-environment.txt`):** Microsoft Windows Server 2022 Datacenter (`10.0.20348`, `AMD64`), Visual Studio Enterprise 2022, Node `v26.14.0`, npm `11.21.3`, `rustc 1.100.1`, `cargo 1.100.1`, `tauri-cli 2.13.1`, WiX Toolset `v3.14` (`candle.exe` / `light.exe`), NSIS (`makensis.exe`), WebView2 `131.0.2903.86`, `signtool.exe: NOT FOUND`.
- **Passing build/test steps on `windows-2022`:** `Checkout repository`, `Setup Node.js 26.14.0` (Node 26.14.0 downloaded cleanly), `Setup Rust 1.100.1`, `npm ci`, `tsc`, `vite build`, `node --test .\tests\*.test.mjs` (`70/70`), `cargo check`, `cargo clippy`, `tauri build --no-bundle`, `tauri build --bundles msi,nsis` (built `.msi` and `-setup.exe`), and `Upload CI reports and unsigned artifacts`.
- **Downloaded & verified artifact binaries (NOT executed, verified `NotSigned`):**
  - `binaries/flex-product-manager.exe`: `17,110,528` bytes, SHA-256 `A6BE908E2282668D2722033ED011D4C0D786CAEF6D82008E8DA7EBAF38523D74`, `NotSigned`
  - `installers/Flex Product Manager_0.1.0_x64_en-US.msi`: `5,996,544` bytes, SHA-256 `289C2B77114E27B4B4975D079100166AD938280A5C14DD4C11BB9526521FD46A`, `NotSigned`
  - `installers/Flex Product Manager_0.1.0_x64-setup.exe`: `4,370,959` bytes, SHA-256 `C5E4F032F6EEC51A239515881F57A763D7FB3DF57B111BDD0AEFE7BBCCC52AB6`, `NotSigned`
- **All 4 GitHub Error Annotations (`Process completed with exit code 1`):**
  1. **Log L11859 (`Cargo fmt check`, step `13`):** Exited `1` due to `547,334` bytes of pre-existing `rustfmt` diffs across `22` untouched legacy Rust files (masked from step failure by `continue-on-error: true`, still emitted `##[error]`).
  2. **Log L12243 (`Cargo unit tests`, step `14`):** `174 passed; 1 failed` (`149.84s`). Note: **all `12` host sandbox tests passed on `windows-2022`!** The single failure was **`storage::tests::rejects_unc_device_traversal_and_reserved_paths`** (`src\storage.rs:1123:13`: `expected validate_directory_path to reject 'C:\Temp\.\sub'`).
  3. **Log L12264 (`Dependency audit`, step `15`):** `npm audit` reached the npm registry online (`exit 0`, `0` vulnerabilities across `64` deps). `cargo install cargo-audit --locked` succeeded and reached RustSec online, exiting `1` with **`8` real RustSec advisories**:
     - `quick-xml 0.37.5`: `RUSTSEC-2026-0194`, `RUSTSEC-2026-0195` (patched `>=0.41.0`)
     - `zip 2.6.1`: `RUSTSEC-2026-0367`, `RUSTSEC-2026-0368`, `RUSTSEC-2026-0369`, `RUSTSEC-2026-0429`, `RUSTSEC-2026-0545` (patched `>=9.0.0`), `RUSTSEC-2026-0548` (patched `>=9.0.5`)
  4. **Log L12812 (`Enforce mandatory validation gates`, step `20`):** Failed cleanly (`Mandatory CI gates failed: cargo tests`) because step `14` failed.

### Warning Root Causes
- **Cache HTTP 400 (`L118`, step `3`):** `actions/setup-node@1e60f620b9541d16bece96c5465dc8ee9832be0b` (`v4.0.3`) attempted cache restore against GitHub's retired Cache Service v1 endpoint (`Failed to restore: Cache service responded with 400`). Validation continued cleanly via full `npm ci`.
- **Node.js 20 Deprecation (`L12827`):** `actions/checkout` (`v4.2.2`), `actions/setup-node` (`v4.0.3`), and `actions/upload-artifact` (`v4.3.1`) targeted Node 20 and were forced onto Node 24 by the runner.

### Root Cause of `storage::tests::rejects_unc_device_traversal_and_reserved_paths`
In Rust's `std::path::Path::components()`, internal `.` (`CurDir`) path segments (such as `C:\Temp\.\sub`) are normalized away before component iteration. Consequently, `validate_windows_local_path("C:\\Temp\\.\\sub")` returned `Ok(...)`, delegating validation to `validate_directory_path`'s parent-writability check on `C:\`.
- On the local developer sandbox, `C:\` is non-writable (`valid: false`), **masking the missing rejection**.
- On `windows-2022` (`runneradmin`), `C:\` is writable (`valid: true`), **exposing the genuine defect in `validate_windows_local_path`**.

---

## 2. Summary of Changes & Execution Matrix

- **Changes Made:** Fixed `validate_windows_local_path` in `src-tauri\src\storage.rs`; upgraded `quick-xml` (`0.42`) and `zip` (`9.10`) in `src-tauri\Cargo.toml` + `Cargo.lock` with API updates in `panels.rs`, `addons.rs`, `cep_deploy.rs`, `remote_acquisition.rs`; upgraded pinned Node 24 action SHAs in `.github\workflows\day13-windows-release-validation.yml`.
- **Tests Executed:** Local `tsc`, `vite build`, `node --test`, `cargo check`, `cargo clippy`, `cargo test -- --test-threads=1`, `cargo fmt --check`, and `tauri build --no-bundle` (`DAY_14_CI_REGRESSION_REPORT.md`).
- **Tests Not Run:** Live rerun of GitHub Actions workflow (`awaiting manual push`), `VM-E2E-01`..`13`, and `INS-01`..`08`.
- **Environment Limitations & Remaining Risks:** `12` host sandbox tests require Windows junction/LOCALAPPDATA privileges only present on the Windows CI runner or VM; downloaded CI `.msi`/`.exe` remain `NotSigned`; live production contracts remain fail-closed.

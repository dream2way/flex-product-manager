# Day 14 CI & Source Remediation Report

**Date:** 2026-12-19  
**Scope:** Remediations strictly justified by Day 13 CI run `50461062538` logs & `cargo-audit.json`  
**No History Rewritten:** Base commit `e788a6d` preserved intact.

---

## 1. Confirmed Facts & Root-Cause Summary

1. `validate_windows_local_path("C:\\Temp\\.\\sub")` failed to reject embedded `.` segments because Rust `Path::components()` normalizes them away; `windows-2022` writable `C:\` exposed the defect.
2. `cargo-audit` reported `8` real RustSec vulnerabilities across `quick-xml 0.37.5` (`RUSTSEC-2026-0194`, `RUSTSEC-2026-0195`) and `zip 2.6.1` (`RUSTSEC-2026-0367`, `0368`, `0369`, `0429`, `0545`, `0548`).
3. Pinned Node 20 actions (`checkout v4.2.2`, `setup-node v4.0.3`, `upload-artifact v4.3.1`) triggered Cache Service v1 HTTP 400 and Node 20 deprecation warnings.

---

## 2. Changes Made

| File | Change | Justification |
|---|---|---|
| `src-tauri\src\storage.rs` | Reject literal `.` and `..` segments in raw path remainder `trimmed[3..]` inside `validate_windows_local_path`; expand `rejects_unc_device_traversal_and_reserved_paths` assertions to directly verify `validate_windows_local_path(...).is_err()` and `C:/Temp/./sub`, `C:\Temp\.`, `C:\Temp\..` | Fixes confirmed path-normalization defect exposed on CI without altering valid path behavior |
| `src-tauri\Cargo.toml` & `Cargo.lock` | Upgrade direct `quick-xml` `"0.37"` -> `"0.42"` (unifying on `0.42.0` already in `Cargo.lock`) and `zip` `"2.6"` -> `"9.10"` (`zip v9.10.0`) | Eliminates all `8` RustSec CVEs reported by CI `cargo-audit` |
| `src-tauri\src\panels.rs` | Adapt XML reader calls in `parse_csxs_manifest` for `quick-xml 0.42.0` `&str` API and `normalized_value(quick_xml::XmlVersion::Implicit1_0)` (clearing deprecated `unescape_value`) | Required API compatibility for patched `quick-xml 0.42.0` |
| `src-tauri\src\addons.rs`, `cep_deploy.rs`, `remote_acquisition.rs` | Propagate `Result<Cow<'_, str>, ZipError>` from `entry.name()` cleanly as structured validation errors | Required API compatibility for patched `zip 9.10.0` (which enforces entry UTF-8 / header consistency for `RUSTSEC-2026-0548`) |
| `.github\workflows\day13-windows-release-validation.yml` | Upgrade `actions/checkout` -> `v7.0.1` (`3d3c42e5aac5ba805825da76410c181273ba90b1`), `actions/setup-node` -> `v7.2.0` (`8fccf151e3ba8038c300f83b40c8fd1e94f9c5ce`, `cache-dependency-path: "package-lock.json"`), `actions/upload-artifact` -> `v7.0.2` (`cf430e030ddbb5b0abf93d22962f4752f3646cd9`); capture `$cargoAuditExit` explicitly while keeping `continue-on-error: true` transparent | Uses verified `node24` / Cache v2 releases; removes deprecation warnings and Cache v1 HTTP 400; preserves `dtolnay/rust-toolchain@d915a31d3cb64096b97269d1c7dd6373c82e7d31` and honest `cargo fmt --check` |

---

## 3. Tests Executed, Passed, Failed, Not Run, Limitations & Risks

- **Tests Executed / Passed:** `tsc` (`0`), `vite build` (`0`), `node --test` (`70/70`), `cargo check` (`0`), `cargo clippy --all-targets` (`0` errors), `tauri build --no-bundle` (`0`), and `163/175` Rust tests (`storage::tests::rejects_unc_device_traversal_and_reserved_paths` and `helper_binaries::tests::day2_full_install_update_rollback_tamper_removal_and_day1_integration` both passed).
- **Tests Failed:** Only the `12` pre-existing non-admin host sandbox Rust tests (`11` `mklink /J` + `1` `%LOCALAPPDATA%`), all `12` of which passed cleanly on CI `windows-2022`. `cargo fmt --check` exits `1` strictly on the `22` legacy files (`766` diff markers preserved intentionally).
- **Tests Not Run:** Remote CI rerun (`requires manual git push`), live `cargo-audit` against `Cargo.lock` (`offline locally`), `VM-E2E-01`..`13`, and `INS-01`..`08`.
- **Remaining Risks / Limitations:** Cache behavior and zero `cargo-audit` vulnerabilities on `zip 9.10.0` / `quick-xml 0.42.0` must be confirmed in the live GitHub Actions rerun; `NotSigned` binaries require certificate provisioning before distribution.

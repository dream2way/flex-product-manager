# Day 10 — Build Reproducibility & Dependency Report

**Project:** `C:\Users\Admin\Downloads\flex-product-manager` (`v0.1.0`)  
**Audit Date:** 2026-12-19

---

## 1. Observed Build Environment

| Component | Exact Observed Value |
|---|---|
| **Operating System** | `Windows 10 Pro` `26H2` (`Build 26300.10251`, `x64`) |
| **MSVC Compiler** | `Microsoft (R) C/C++ Optimizing Compiler Version 19.52.37032 for x64` (via Visual Studio 18 `vcvars64.bat`) |
| **Rust Toolchain** | `rustc 1.100.1 (20ddd0171 2026-11-25)` (`host: x86_64-pc-windows-msvc`, `LLVM 23.1.5`) |
| **Cargo** | `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| **Node.js / npm** | `v26.14.0` / `11.21.3` |
| **Tauri CLI** | `tauri-cli 2.13.1` (`@tauri-apps/cli ^2.13.1`) |
| **Vite** | `vite 8.4.4` |
| **WebView2 Runtime (Host)** | `159.0.4402.55` |
| **Build Context Env Requirement** | Requires `call "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat"` for `cl.exe` / Windows SDK linking |

---

## 2. Build & Validation Commands Executed (Day 10 Clean Run)

| Command | Exit Code | Duration | Exact Outcome |
|---|---|---|---|
| `npx.cmd tsc --noEmit` | `0` | — | **PASS** (`0` TS errors) |
| `npm.cmd run build` | `0` | `484ms` | **PASS** (`51` modules transformed -> `dist/`) |
| `node --test .\tests\*.test.mjs` | `0` | `2.88s` | **PASS** (**70 / 70 passed**, `15` suites, `0` failed) |
| `cargo check --manifest-path .\src-tauri\Cargo.toml` | `0` | `3.65s` | **PASS** |
| `cargo clippy --manifest-path .\src-tauri\Cargo.toml --all-targets` | `0` | `1.21s` | **PASS** (`0` errors; `17` lib / `21` lib-test pre-existing warnings in untouched modules) |
| `cargo test --manifest-path .\src-tauri\Cargo.toml -- --test-threads=1` | `1` | `148.61s` | **163 passed, 12 failed** out of `175` (all `12` match pre-existing host sandbox restrictions: `11` `mklink /J` `Access is denied` + `1` `%LOCALAPPDATA%` read-only) |
| `npx.cmd tauri build --no-bundle` | `0` | `1m 21s` | **PASS** (produced `src-tauri\target\release\flex-product-manager.exe`) |

---

## 3. Release Artifact Metadata & Day 9 -> Day 10 Hash Comparison

| Build | Timestamp | Size (Bytes) | SHA-256 | Authenticode |
|---|---|---|---|---|
| **Day 9 Final Build** | `2026-12-19T12:07:30+05:30` | `17,110,528` | `6121F30936FC57248EE9597489BB5B6C98A057E10C4A6CE592EFFB3F62D10993` | `NotSigned` |
| **Day 10 Final Build** | `2026-12-19T12:22:25+05:30` | `17,110,528` | `439021ED76B79025232AB4073C18F8EA9E8B062567B8F79EEE989D01570529D5` | `NotSigned` |

### Why Hash Changed & Reproducibility Limitations
1. Even with zero source edits between Day 9 and Day 10, the output `.exe` byte-size remained identical (`17,110,528` bytes) while the SHA-256 changed (`6121F309...` -> `439021ED...`).
2. **Root Cause:** Standard Windows MSVC PE/COFF outputs embed non-deterministic build timestamps, debug PDB age/GUID identifiers, and incremental Cargo/LLVM metadata (`cl.exe` / `link.exe` without `/Brepro` deterministic timestamp pinning across all Rust/MSVC link units).
3. Therefore, **bit-for-bit binary reproducibility is NOT claimed**; functional build reproducibility across the Day 9 -> Day 10 configuration succeeds reliably (`--no-bundle` exit `0`).
4. **Installer Directory (`src-tauri\target\release\bundle\`):** Does not exist (`BundleFileCount: 0`); **MSI: NOT GENERATED**, **NSIS: NOT GENERATED**.

---

## 4. Dependency & Supply-Chain Audit

- **npm Dependencies (`package.json` & `package-lock.json`):**
  - Lockfile v3 with **`64` resolved packages**, exact React `19.3.1`, `@tauri-apps/api ^2.13.0`, `@tauri-apps/cli ^2.13.1`, `vite ^8.4.4`, `typescript ^5.8.3`, `@fontsource/inter ^5.3.2`.
  - Zero `"*"` wildcard, `git+`, `http://`, or `file:` dependencies.
  - Single package with `hasInstallScript`: `node_modules/fsevents` (macOS-only optional watcher dependency, inactive on Windows).
  - **Audit Limitation:** `npm audit --json` failed offline (`getaddrinfo ENOTFOUND registry.npmjs.org`); `npm audit --offline` reports `0 vulnerabilities` only because the offline environment lacks a synced remote advisory cache.
- **Rust Dependencies (`src-tauri/Cargo.toml` & `src-tauri/Cargo.lock`):**
  - `Cargo.lock` resolves **`390` packages** from exact pinned versions; direct dependencies (`tauri 2`, `serde 1`, `serde_json 1`, `winreg 0.56`, `quick-xml 0.37`, `sha2 0.10`, `hex 0.4`, `zip 2.6` minimal deflate, `tauri-build 2`) contain zero wildcards, zero git overrides, and zero external build shell invocations (`src-tauri/build.rs` calls `tauri_build::build()` only).
  - **Audit Limitation:** `cargo-audit` is not installed on the host and offline sandbox blocks fetching RustSec advisory feeds.

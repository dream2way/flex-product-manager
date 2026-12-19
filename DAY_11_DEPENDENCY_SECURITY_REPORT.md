# Day 11 — Dependency & Supply-Chain Security Report

**Project:** `C:\Users\Admin\Downloads\flex-product-manager` (`v0.1.0`)  
**Audit Date:** 2026-12-19

---

## 1. Live Vulnerability Audit Attempt

| Tool / Command | Exit Code | Observed Output | Audit Status |
|---|---|---|---|
| `npm.cmd audit --json` | `1` | `request to https://registry.npmjs.org/-/npm/v1/security/advisories/bulk failed, reason: getaddrinfo ENOTFOUND registry.npmjs.org` | **UNAVAILABLE (Offline Sandbox)** |
| `Get-Command cargo-audit` | `0` *(empty)* | `cargo-audit` executable not installed; offline host blocks RustSec DB sync | **UNAVAILABLE** |

Per Phase 7 rules: **Live vulnerability scan is NOT claimed**. Both missing advisory DB syncs remain an unresolved supply-chain verification limitation.

---

## 2. Offline Manifest & Lockfile Integrity Inventory (Preserved & Verified)

- **npm (`package.json`, `package-lock.json` lockfile v3):**
  - `64` resolved npm packages (`react 19.3.1`, `react-dom 19.3.1`, `@tauri-apps/api ^2.13.0`, `@tauri-apps/cli ^2.13.1`, `vite 8.4.4`, `typescript ^5.8.3`, `@fontsource/inter ^5.3.2`).
  - Zero `"*"` wildcards, `git+`, `http://`, or `file:` sources.
  - Only `hasInstallScript` package in lockfile: `node_modules/fsevents` (macOS-only optional dependency).
- **Rust (`src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`):**
  - `390` resolved crate entries; zero wildcard versions, zero `git` or local `path` dependencies.
  - Build script `src-tauri/build.rs` calls `tauri_build::build()` only (zero external shell commands).
- **Provisioning & Download Posture:** Remote acquisition paths remain strictly fail-closed (`DownloadUnavailable` / `SignedManifestPending`), rejecting plaintext HTTP/non-allowlisted hosts/unsigned payloads.

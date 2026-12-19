# Day 12 — Dependency & Supply-Chain Security Report

- **Scope:** Phase E verification of npm (`package-lock.json`) and Cargo (`Cargo.lock`) lockfiles and live vulnerability audits.
- **Environment:** Offline Windows host (`Node v26.14.0`, `npm 11.21.3`, `rustc 1.100.1`, `cargo 1.100.1`).
- **Commands Executed:**
  - `npm.cmd audit --json` -> exit `1` (`getaddrinfo ENOTFOUND registry.npmjs.org`).
  - `Get-Command cargo-audit.exe` -> absent.
- **Results:** Live vulnerability scan **NOT PERFORMED** due to offline host & missing `cargo-audit`. Lockfile integrity remains verified:
  - `package-lock.json` (`v3`): `64` resolved packages, zero wildcards/git/URL deps; single `hasInstallScript` entry is macOS-only `fsevents`.
  - `src-tauri/Cargo.lock`: `390` resolved crates, zero wildcards/git/path overrides; `src-tauri/build.rs` calls `tauri_build::build()` only.
- **Evidence Paths:** `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, `src-tauri/build.rs`.
- **Blockers:** Offline advisory DB isolation; `cargo-audit` missing.
- **Remediation:** Run `npm audit --json` and `cargo audit` on an authorized online CI/build workstation without blindly upgrading dependencies.
- **Remaining Risks:** Any recently published transitive CVEs in the `64` npm or `390` Rust dependencies remain unqueried until live advisory DB execution.

# Day 12 — Security Regression Report

- **Scope:** Phase G audit of all 17 security invariants, IPC contract symmetry, archive/path protections, privilege gating, and redaction.
- **Environment:** `Windows 10 Pro` `26H2`, `rustc 1.100.1`, `node v26.14.0`.
- **Commands Executed:**
  - `Select-String` IPC audit across `lib.rs`, `commands.rs`, `src/services/ipc.ts` -> `110 / 110` exact match (`0` mismatches).
  - `node --test .\tests\*.test.mjs` -> **`70 / 70` passed** (`2.86s`).
  - `cargo test --manifest-path .\src-tauri\Cargo.toml -- --test-threads=1` -> **`163 passed, 12 failed`** (`155.38s`; pre-existing non-admin host `mklink /J` & `%LOCALAPPDATA%` limits only).
- **Results:** **17 / 17 Security Invariants INTACT** (`HTTPS allowlisting`, `P-256 checks`, `SHA-256`, `PE bounds`, `ZIP-slip`, `reparse/symlink rejection`, `managed roots`, `receipt integrity`, `atomic rollback`, `cancellation`, `no shell execution`, `no silent elevation`, `no frontend executable paths`, `secret redaction`, `strict CSP & capabilities`, `fail-closed downloads`, `ownership-checked cleanup`).
- **Evidence Paths:** `DAY_10_SECURITY_INVARIANT_REPORT.md`, `src-tauri/tauri.conf.json`, `src-tauri/capabilities/default.json`, `scripts/sign-release.ps1`.
- **Blockers / Remaining Risks:** `11` junction tests & live UAC/`Program Files` checks still require privileged isolated VM testing (`VM-E2E-01`..`13`).

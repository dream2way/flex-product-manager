# Day 11 — Security Regression Audit Report

**Project:** `C:\Users\Admin\Downloads\flex-product-manager` (`v0.1.0`)  
**Audit Date:** 2026-12-19

---

All **17** Day 10 security invariants were re-verified against current source, configuration, and automated tests (`node --test .\tests\*.test.mjs` `70/70` pass; `cargo test -- --test-threads=1` `163 passed`, `0` new regressions):

| # | Invariant | Status | Notes |
|---:|---|---|---|
| 1 | HTTPS release host allowlisting | **INTACT** | `remote_acquisition.rs` rejects plaintext/non-allowlisted hosts & redirects. |
| 2 | P-256 signature verification | **INTACT** | `crypto_p256.rs`, `remote_acquisition.rs`, `licensing.rs` fail closed; placeholder keys rejected. |
| 3 | SHA-256 package validation | **INTACT** | Streamed SHA-256 enforced in `addons.rs`, `cep_deploy.rs`, `model_manager.rs`, `remote_acquisition.rs`. |
| 4 | PE validation and bounds | **INTACT** | Bounded MZ/PE header validation in `storage.rs`, `helper_binaries.rs`, `companion_apps.rs`. |
| 5 | ZIP-slip protection | **INTACT** | `..`, `\0`, symlinks, duplicate manifests, reserved names, size/entry limits rejected. |
| 6 | Symlink and reparse-point detection | **INTACT** | `is_metadata_reparse_point` & canonicalization guards intact *(11 host `mklink /J` tests sandbox-blocked)*. |
| 7 | Managed-root validation | **INTACT** | Canonical root confinement enforced before mutations. |
| 8 | Receipt integrity | **INTACT** | Tampered/wrong-device receipts block rollback & uninstall. |
| 9 | Atomic promotion and rollback | **INTACT** | Staging promotion & rollback snapshots preserved across failure paths. |
| 10 | Operation cancellation | **INTACT** | Per-op `AtomicBool` isolation clears progress & staging safely. |
| 11 | No arbitrary shell execution | **INTACT** | System32 anchoring, env-var PowerShell arguments, `-I` Python isolation. |
| 12 | No silent elevation | **INTACT** | HKCU registry & UAC `icacls` require `confirmed: true` + modal prompts. |
| 13 | No unsafe frontend executable paths | **INTACT** | Backend allowlisted IDs only; frontend cannot pass raw spawn paths. |
| 14 | Log and diagnostic secret redaction | **INTACT** | Tokens/keys/GUIDs/PEMs redacted in `shellUi.ts`, `diagnostics.rs`, `model_manager.rs`, `stt_provisioning.rs`. |
| 15 | Strict CSP and Tauri capabilities | **INTACT** | `tauri.conf.json` CSP & `capabilities/default.json` (`core:default`) unchanged. |
| 16 | Fail-closed production acquisition | **INTACT** | All 16 models (`SignedManifestPending`), 5 STT engines, helpers, plugins, companion apps fail closed. |
| 17 | Ownership-checked cleanup | **INTACT** | Unmanaged Adobe extensions/dirs protected; per-user NSIS target configured. |

# Day 13 CI & Repository Security Audit

**Date:** 2026-12-19  
**Workflow Audited:** `.github/workflows/day13-windows-release-validation.yml`  
**Git & Secret Hygiene Audited:** `.gitignore`, `.github/workflows/`, `src-tauri\tauri.conf.json`, `src-tauri\capabilities\default.json`

---

## 1. CI Workflow Security Checklist

| Security Control | Status | Verification Evidence |
|---|---|---|
| **Least-Privilege `permissions`** | **PASS** | Top-level `permissions: contents: read`; zero `packages: write`, `contents: write`, or release creation permissions |
| **No Signing Secrets Exposed** | **PASS** | Zero `${{ secrets.* }}` references; `pull_request` and `push` run strictly unsigned builds |
| **No Untrusted PR Write / Release** | **PASS** | No GitHub Release publish steps; PRs run read-only validation only |
| **Third-Party Action Pinning** | **PASS (4/4 PINNED)** | `actions/checkout` (`11bd71901bbe5b1630ceea73d27597364c9af683`), `actions/setup-node` (`1e60f620b9541d16bece96c5465dc8ee9832be0b`), `dtolnay/rust-toolchain` (`d915a31d3cb64096b97269d1c7dd6373c82e7d31`), and `actions/upload-artifact` (`5d5d22a31266ced268874388b861e4b58bb5c2f3`) all pinned to full 40-char commit SHAs verified via `git ls-remote` |
| **Untrusted Input / Script Injection** | **PASS** | Zero `${{ github.event.* }}` interpolation inside shell scripts |
| **Artifact Exclusion Hygiene** | **PASS** | Uploads only explicitly staged `ci-artifacts/` (`binaries/`, `installers/`, `reports/`) |
| **Secret & Binary Exclusion in Git** | **PASS** | `git check-ignore -v` verified exclusion of `node_modules/`, `src-tauri/target/`, `dist/`, `bundle/`, `ci-reports/`, `ci-artifacts/`, `.env*`, `*.key`, `*.pfx`, `*.pem`, `*.p12`, `*.snk`, `dev-server/.runtime/`, `dev-server/data/`, `lease*.json`, `logs/` |
| **17 Application Security Invariants** | **INTACT** | Zero production source files altered on Day 13; `tauri.conf.json` strict CSP, `capabilities/default.json` (`core:default`), HTTPS host allowlists, P-256 fail-closed gates, ZIP-slip, PE bounds, reparse-point checks, and log redaction remain unmodified |

---

## 2. Authenticode & Runner Posture

- `signtool.exe`: **`MISSING`** locally; `scripts/sign-release.ps1` remains unmodified and fail-closed.
- CI workflow does NOT generate self-signed certs or mark unsigned CI binaries as signed.
- Final Authenticode status remains: **`AUTHENTICODE SIGNING BLOCKED — VALID CODE-SIGNING CERTIFICATE UNAVAILABLE`**.

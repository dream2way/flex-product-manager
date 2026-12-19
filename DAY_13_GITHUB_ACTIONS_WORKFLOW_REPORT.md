# Day 13 GitHub Actions Workflow Report

**Workflow File:** `.github/workflows/day13-windows-release-validation.yml`  
**YAML Parser Check:** `PyYAML` (`yaml.safe_load`) -> **`YAML VALID`** (`19` steps in job `windows-validation`)  
**Remote Execution Status:** **`NOT RUN`** (awaiting user authentication and `git push -u origin main`)

---

## 1. Repository & Git Hygiene Preparation

- Git initialized locally (`git version 2.56.1.windows.2`) on branch **`main`**.
- Remote configured: `origin = https://github.com/dream2way/flex-product-manager.git`.
- `gh.exe` CLI: **`MISSING`** locally.
- `.gitignore` verified via `git check-ignore -v`:
  - Excludes `node_modules/`, `dist/`, `bundle/`, `src-tauri/target/`, `ci-reports/`, `ci-artifacts/`, `.env`, `.env.*`, `*.pem`, `*.key`, `*.pfx`, `*.p12`, `*.snk`, `dev-server/.runtime/`, `dev-server/data/`, `leases/`, `lease.json`, `lease_clock.json`, `logs/`, `*.log`, `*.tmp`, `.cache/`.
  - Preserves `tests/fixtures/windows-vm/`, test scripts (`tests/*.test.mjs`), source code, configuration, and Markdown reports.

---

## 2. Workflow Specification Summary

| Setting | Value |
|---|---|
| **Workflow Name** | `Day 13 Windows Release Validation` |
| **Triggers** | `workflow_dispatch`, `push` (`main`), `pull_request` (`main`) |
| **Top-Level Permissions** | `contents: read` (no write permissions, no release creation, no signing secrets) |
| **Runner** | `windows-2022` (`timeout-minutes: 60`) |
| **Node.js Baseline** | `"26.14.0"` (`cache: "npm"`) — matches local host `v26.14.0` |
| **Rust Baseline** | `"1.100.1"`, target `x86_64-pc-windows-msvc`, components `clippy, rustfmt` — matches local host `1.100.1` |
| **Step Isolation Strategy** | Independent checks run with `if: always()` so later evidence still executes; final `Enforce mandatory validation gates` fails job if `npm ci`, `tsc`, `vite build`, `node tests`, `cargo check`, `cargo clippy`, `cargo tests`, or `tauri build --no-bundle` fails |
| **Non-Blocking / Conditional Steps** | `cargo fmt --check` (`continue-on-error: true`, documents pre-existing legacy formatting debt); `npm audit` & `cargo-audit` (captures JSON/logs cleanly); `tauri_bundle` (checks real `candle.exe`/`light.exe`/`makensis.exe` paths before building) |
| **Artifact Bundle** | Uploads `ci-artifacts/` (`binaries/`, `installers/`, `reports/`) to `flex-product-manager-day13-windows-x64` (`retention-days: 14`) |

---

## 3. GitHub Action Pinning Verification

| Action | Version / Ref | Pinning Identifier Used | Verification Notes |
|---|---|---|---|
| `actions/checkout` | `v4.2.2` | `11bd71901bbe5b1630ceea73d27597364c9af683` | Full 40-char commit SHA verified via `search_web` |
| `actions/setup-node` | `v4.0.3` | `1e60f620b9541d16bece96c5465dc8ee9832be0b` | Full 40-char commit SHA verified via `search_web` |
| `actions/upload-artifact` | `v4.3.1` | `5d5d22a31266ced268874388b861e4b58bb5c2f3` | Full 40-char commit SHA verified via `search_web` |
| `dtolnay/rust-toolchain` | `master` (`refs/heads/master`) | `d915a31d3cb64096b97269d1c7dd6373c82e7d31` | Full 40-char commit SHA verified directly against `https://github.com/dtolnay/rust-toolchain.git` via `git ls-remote` (`4/4` actions pinned) |

> Note on runner toolchains: If `actions/setup-node` on GitHub-hosted `windows-2022` reports Node `26.14.0` or `rustup` reports Rust `1.100.1` unavailable from official manifests at CI runtime, the runner failure log will record the exact runner limitation per Phase B policy.

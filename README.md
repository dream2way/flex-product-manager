# Flex Product Manager

Clean-room Tauri v2 + Rust + React 19 + TypeScript + Vite 8 desktop application targeting observable Windows parity workflows for Flex Product Manager (`0.1.0`).

## Stack

- **Desktop shell & backend:** Tauri v2 (`src-tauri`, Rust `1.100.1`, `x86_64-pc-windows-msvc`)
- **Frontend:** React 19, TypeScript, Vite 8 (`src/`)
- **CI workflow:** [day13-windows-release-validation.yml](.github/workflows/day13-windows-release-validation.yml) (`windows-2022`)

## Local Validation Commands

```powershell
npx.cmd tsc --noEmit
npm.cmd run build
node --test .\tests\*.test.mjs
cargo check --manifest-path .\src-tauri\Cargo.toml
cargo clippy --manifest-path .\src-tauri\Cargo.toml --all-targets
cargo test --manifest-path .\src-tauri\Cargo.toml -- --test-threads=1
npx.cmd tauri build --no-bundle
```

> Note: Release builds remain **READY FOR LOCAL TESTING ONLY** while external production keys, signed manifests, Authenticode certificates, installer builds, and disposable Windows VM validation remain pending. See `DAY_13_COMPLETION_REPORT.md` and `FINAL_RELEASE_READINESS_REPORT.md`.

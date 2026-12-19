# Day 12 — Authenticode Signing Readiness Report

- **Scope:** Phase D verification of `signtool.exe`, Windows certificate stores, `scripts/sign-release.ps1`, and target binary signatures.
- **Environment:** `Windows 10 Pro` x64, Windows Kits SDK `10.0.26100.0`, offline build host.
- **Commands Executed:**
  - `Get-ChildItem Cert:\CurrentUser\My, Cert:\LocalMachine\My` -> `0` certificates found.
  - `Get-AuthenticodeSignature src-tauri\target\release\flex-product-manager.exe` -> `NotSigned`.
- **Results:** **`AUTHENTICODE SIGNING BLOCKED — VALID CODE-SIGNING CERTIFICATE UNAVAILABLE`**. Fail-closed checks in `scripts/sign-release.ps1` remain unmodified (EKU `1.3.6.1.5.5.7.3.3`, validity window, private key, chain trust, SHA-256 `/fd sha256 /td sha256`, HTTPS RFC-3161 TSA, post-sign `signtool verify /pa /v`).
- **Evidence Paths:** `scripts/sign-release.ps1`, `C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\signtool.exe`.
- **Blockers:** No legitimate EV/OV Code Signing certificate installed and external RFC-3161 TSA unreachable offline.
- **Remediation:** Provision trusted Code Signing cert + approved `https://` RFC-3161 timestamp endpoint and run `scripts/sign-release.ps1` on release `.exe` / `.msi` / `-setup.exe`.
- **Remaining Risks:** Unsigned binary triggers Windows SmartScreen warnings outside local development testing.

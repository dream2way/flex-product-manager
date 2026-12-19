# Day 9 — Authenticode Signing Readiness Report

**Project:** `C:\Users\Admin\Downloads\flex-product-manager` (`v0.1.0`)  
**Audit Date:** 2026-12-19  
**Signing Status:** **`AUTHENTICODE SIGNING BLOCKED — VALID CODE-SIGNING CERTIFICATE UNAVAILABLE`**

---

## 1. Signing Tools Available

- **`signtool.exe`:** **Present**  
  - Path: `C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\signtool.exe` (`Windows Kits 10` SDK x64)
- **PowerShell Authenticode Inspection (`Get-AuthenticodeSignature`):** Available natively on Windows 10 x64.

---

## 2. Certificate Store Audit (Public Metadata Only; Private Keys Untouched)

Checked `Cert:\CurrentUser\My` and `Cert:\LocalMachine\My` read-only for certificates carrying the Code Signing Enhanced Key Usage OID (`1.3.6.1.5.5.7.3.3`):

- `Cert:\CurrentUser\My`: **0 certificates found**
- `Cert:\LocalMachine\My`: **0 certificates found**
- **Validity Window / Chain Trust / Private Key Access:** No code-signing certificate present to evaluate.
- **Self-Signed Workaround Policy:** Intentionally **not** created (self-signed certificates cannot substitute for production EV/OV Authenticode trust).

---

## 3. Timestamp & Signing Integration Script (`scripts/sign-release.ps1`)

Implemented reusable PowerShell signing helper [`scripts/sign-release.ps1`](file:///C:/Users/Admin/Downloads/flex-product-manager/scripts/sign-release.ps1):

1. Validates target artifact exists as a regular file.
2. Enforces non-empty explicit `-CertificateThumbprint` (40–64 hex characters) and fails closed if missing (`0` matches) or ambiguous (`>1` matches).
3. Enforces approved `https://` RFC-3161 `-TimestampUrl` (`/tr <url> /td sha256`) and SHA-256 file digest (`/fd sha256`).
4. Verifies `HasPrivateKey`, certificate time window (`NotBefore .. NotAfter`), Code Signing EKU (`1.3.6.1.5.5.7.3.3`), and `X509Chain` trust before invoking `signtool.exe`.
5. Runs post-sign `signtool verify /pa /v` + `Get-AuthenticodeSignature` check (`Status == Valid`) and fails non-zero if verification fails.
6. Never exports or prints private keys.

### Fail-Closed Smoke Test Executed
- Executed: `powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\sign-release.ps1 -ArtifactPath .\src-tauri\target\release\flex-product-manager.exe -CertificateThumbprint 0000000000000000000000000000000000000000 -TimestampUrl https://timestamp.digicert.com`
- Exit code: `1`
- Observed output: `AUTHENTICODE SIGNING BLOCKED: No certificate matching thumbprint '0000000000000000000000000000000000000000' in Cert:\CurrentUser\My.`

---

## 4. Signature Verification Results on Current Build Artifact

- Target: `src-tauri\target\release\flex-product-manager.exe` (`SHA-256: 6121F30936FC57248EE9597489BB5B6C98A057E10C4A6CE592EFFB3F62D10993`)
- `Get-AuthenticodeSignature` Status: **`NotSigned`**

---

## 5. Exact Blockers

1. **No trusted Code Signing certificate** provisioned in `Cert:\CurrentUser\My` or `Cert:\LocalMachine\My` (OV/EV certificate or HSM/Cloud KMS signing integration pending).
2. **Offline timestamp service reachability:** Host sandbox blocks outbound HTTPS to RFC-3161 timestamp authorities.

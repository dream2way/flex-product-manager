# Phase 4B Milestone 2 Report — Independent Product Catalog, Licensing & CEP Deployment

**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Milestone:** Phase 4B — Milestone 2 (Product Catalog, Device Identity, Licensing, Offline Leases & Clean-Room CEP Deployment)  
**Target Binary:** `C:\Users\Admin\Downloads\flex-product-manager\src-tauri\target\release\flex-product-manager.exe`  
**Authentication Exclusion:** Login, registration, Google OAuth, Email OTP, and user account sessions remain intentionally excluded.  
**Protected Targets:** `C:\Users\Admin\Downloads\rea` (`git status --short` empty) and `C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe` remain unmodified.

---

## 1. Architecture Overview

Milestone 2 introduces an independent, clean-room client-server catalog, hardware-bound licensing, offline lease verification, and CEP extension deployment pipeline while extending rather than duplicating existing Phase 1–4B Milestone 1 modules:

- **Local Development Catalog & License API ([dev-server/server.mjs](dev-server/server.mjs))**:
  - Standalone Node.js (`node:http`, `node:crypto`, `node:zlib`, zero external dependencies) API bound strictly to `127.0.0.1` (`port = 8787` default or ephemeral `0` in tests).
  - Generates ephemeral/dev ECDSA `prime256v1` (`P-256`) keys and a per-session random 32-byte hex `Authorization: Bearer <token>` inside gitignored `dev-server/.runtime/`.
  - Enforces strict `Host: 127.0.0.1:<port>` checking (DNS rebinding defense), rejects browser `Origin`/`Referer` headers (CSRF defense), and compares bearer tokens via `crypto.timingSafeEqual`.
- **Rust HTTP/HTTPS Client ([src-tauri/src/api_client.rs](src-tauri/src/api_client.rs))**:
  - All API requests run inside Rust (preserving the restrictive WebView2 CSP in `tauri.conf.json`).
  - `validate_api_base_url` requires `https://` for remote endpoints and permits plaintext `http://` **only** for explicit loopback `127.0.0.1:<port>` (rejecting `localhost`, credentials, query strings, and non-HTTP/HTTPS schemes).
  - Uses bounded `TcpStream` HTTP/1.1 for `127.0.0.1:<port>` and native Windows `WinHTTP` (`winhttp.dll` with redirects disabled) for `https://`.
- **Catalog Sync & Versioning ([src-tauri/src/catalog.rs](src-tauri/src/catalog.rs))**:
  - `RemoteCatalogAdapter` stays fail-closed when `catalog_server_url` is unset and synchronizes validated server catalog metadata (`remote_catalog_cache.json`) merged with `catalog.json`.
  - Tracks product availability, compatibility (`os_targets`, `min_app_version`, `adobe_hosts`), version history (`versions[]`), and SemVer update comparisons.
- **Hardware Device Identification ([src-tauri/src/device.rs](src-tauri/src/device.rs))**:
  - Reads `HKLM\SOFTWARE\Microsoft\Cryptography\MachineGuid` strictly read-only (`KEY_READ | KEY_WOW64_64KEY`).
  - Computes an in-memory one-way SHA-256 binding hash (`fpm-device-v1:<guid>`) and non-reversible display mask (`FPM-<8HEX>-<4HEX>`); the raw `MachineGuid` is never logged, stored, or serialized.
- **ECDSA P-256 Verification & Offline Leases ([src-tauri/src/crypto_p256.rs](src-tauri/src/crypto_p256.rs), [src-tauri/src/licensing.rs](src-tauri/src/licensing.rs))**:
  - Uses Windows CNG (`bcrypt.dll`, `BCRYPT_ECDSA_P256_ALGORITHM`) to verify 64-byte IEEE P1363 `(r || s)` SHA-256 signatures against an uncompressed 91-byte P-256 SPKI **public** verification key. No private keys exist in desktop source or binaries.
  - Persists server-signed leases under `app_config_dir()/leases/<product_id>/lease.json` and detects OS clock rewinds via monotonic `lease_clock.json`.
- **Clean-Room CEP Deployment & Receipts ([src-tauri/src/cep_deploy.rs](src-tauri/src/cep_deploy.rs), [src-tauri/src/panels.rs](src-tauri/src/panels.rs))**:
  - Deploys clean-room `.fpmpkg.zip` bundles (reusing `addons.rs` streamed ZIP limits, symlink rejection, and anti-TOCTOU single-handle validation) into User CEP by default (requiring explicit `allow_shared_scope: true` and write checks for Shared CEP).
  - Snapshots previous versions prior to replacement, writes `.fpm_receipt.json` with per-file SHA-256 integrity hashes + optional server P-256 package signature + `device_binding_hash`, and verifies `.fpm_receipt.json` before permitting rollback or uninstall.

---

## 2. Independent Catalog & License API Contracts (`/v1/*`)

| Method & Path | Auth / Headers | Request Schema | Response Schema |
|---|---|---|---|
| `GET /v1/health` | `Host: 127.0.0.1:<port>`, `Authorization: Bearer <token>`, no `Origin`/`Referer` | None | `{ ok, api_version, public_key_spki_b64, server_time_unix }` |
| `GET /v1/catalog` | Bearer + Host guard | None | `{ schema_version, catalog_version, synced_at_unix, products: [...], catalog_signature_b64 }` |
| `GET /v1/catalog/:productId` | Bearer + Host guard | None | `{ id, initials, name, description, category, bundle_id, install_dir_name, host, latest_version, available, requires_license, compatibility, versions[] }` |
| `POST /v1/catalog/compare` | Bearer + Host guard + JSON | `{ installed: [{ product_id, installed_version }] }` | `{ comparisons: [{ product_id, latest_version, installed_version, status }] }` |
| `GET /v1/packages/:productId/:version` | Bearer + Host guard | None | `.fpmpkg.zip` bytes + `X-Package-Sha256` & `X-Package-Signature-B64` |
| `POST /v1/licenses/activate` | Bearer + Host guard + JSON | `{ license_key, product_id, device_binding_hash }` | Signed `OfflineLeaseRecord` (`schema_version`, `lease_id`, `product_id`, `license_key_masked`, `device_binding_hash`, `issued_at_unix`, `expires_at_unix`, `revoked`, `max_devices`, `active_devices`, `signature_alg`, `signature_b64`) |
| `POST /v1/licenses/refresh` | Bearer + Host guard + JSON | `{ license_key, product_id, device_binding_hash, lease_id? }` | Signed refreshed `OfflineLeaseRecord` (or HTTP `403`/`404` causing fail-closed local removal) |
| `POST /v1/licenses/deactivate` | Bearer + Host guard + JSON | `{ license_key, device_binding_hash }` | `{ deactivated, active_devices, max_devices }` |

---

## 3. License Model & Offline Lease Security

1. **Public-Key Only Client**: Only ECDSA P-256 public SPKI keys exist in desktop code (`PINNED_FALLBACK_PUBLIC_KEY_B64`) or explicit user-pinned settings (`AppSettings.trusted_public_key_b64`, NEVER auto-accepted over HTTP). Private keys live exclusively server-side (`dev-server/.runtime/dev-signing-private.pem`, gitignored via [.gitignore](.gitignore)).
2. **Fail-Closed Verification (`verify_lease_at_time`)**: Rejects missing leases, malformed JSON/schemas, mismatched `product_id`, untrusted/corrupted ECDSA P-256 signatures, modified lease payloads, mismatched `device_binding_hash`, `revoked == true`, expired `expires_at_unix`, and detected clock rollbacks.
3. **Session Token Hygiene**: Per-session bearer tokens are held strictly in Rust Tauri managed memory (`RuntimeApiSession`) and never persisted to `settings.json` or emitted in logs.
4. **Documented Clock Rollback Limitation**: Pure-software `lease_clock.json` detects system clock rewinds while the file persists on disk, but cannot prevent a local administrator with OS write privileges from deleting `lease_clock.json` while simultaneously rewinding the OS clock; tamper-resistant local time requires hardware TPM counters or online verification.

---

## 4. Clean-Room `.fpmpkg.zip` & `.fpm_receipt.json` Format (Evidence Gap Disclosure)

- **Unavailable Reference Evidence**: Proprietary `FXB2` (`.flexbundle`) container internals and `.flex_pm_receipt.json` exact field/key schemas were not available inside the workspace (`architecture_report.md` sits outside the permitted workspace boundary and cannot be inspected). No compatibility with proprietary `FXB2` bundles is claimed.
- **Independent Clean-Room `.fpmpkg.zip`**: Standard ZIP archive validated with `addons.rs` single-handle open + streamed decompression bounds (`2,000` entries max, `64 MB`/entry, `256 MB` total, `256 KB` `manifest.json`, no symlinks, no `..`/device-name paths), requiring `"kind": "cep-panel"`, matching `CSXS/manifest.xml` `ExtensionBundleId`, and verifying `FPM-PKG-V1\n<id>\n<version>\n<bundle_id>\n<sha256>` P-256 signatures for remote deployments.
- **Clean-Room `.fpm_receipt.json`**: Written atomically inside the deployed extension root with `schema_version`, `format: "fpm-receipt-v1"`, `product_id`, `bundle_id`, `install_dir_name`, `version`, `package_sha256`, `device_binding_hash`, `scope`, optional `server_package_signature_b64`, and per-file `file_hashes`. Both rollback and uninstall verify the receipt beforehand and refuse unmanaged folders or paths outside canonicalized CEP roots.

---

## 5. Automated Test & Build Results

All checks below ran after the final edit and passed with exit code `0`:

| Check | Command | Exit Code | Observed Result |
|---|---|---|---|
| Node dev API security & contract test | `node --test C:\Users\Admin\Downloads\flex-product-manager\dev-server\server.test.mjs` | `0` | **1 passed; 0 failed** (tested DNS rebinding `403`, `Origin` CSRF `403`, missing token `401`, `/v1/catalog`, `/v1/catalog/compare`, `.fpmpkg.zip` SHA-256, ECDSA P-256 activation, 1-device limit `409`, revoked `403`, expired `403`) |
| Rust unit & security suite | `cargo test --manifest-path C:\Users\Admin\Downloads\flex-product-manager\src-tauri\Cargo.toml` | `0` | **37 passed; 0 failed; 0 ignored** (added `api_client` URL/TCP tests, `catalog` sync/merge test, `device` MachineGuid hash non-leak tests, `crypto_p256` CNG verification/tamper tests, `licensing` 7-scenario offline lease test suite, and `cep_deploy` deploy/tamper/rollback/uninstall tests) |
| TypeScript & Vite production build | `npx tsc --noEmit && npm run build` | `0` | **0 TypeScript errors**; `42 modules transformed`; `dist/assets/index-BZ6O2M_i.js` (`309.53 kB`) + `dist/assets/index-xAc9rHEL.css` (`22.63 kB`) + Inter WOFF2/WOFF |
| Tauri release build | `npx tauri build --no-bundle` | `0` | Built `src-tauri\target\release\flex-product-manager.exe` cleanly |

### End-to-End Live Binary + Local API Run (`flex-product-manager.exe` + `dev-server/server.mjs`)
Executed via Windows UI Automation with full pre/post backup & restore of `%APPDATA%`, `%LOCALAPPDATA%`, `%APPDATA%\Adobe\CEP\extensions`, and `dev-server/.runtime`:
- Verified `Settings` displayed masked read-only hardware binding (`FPM-3B1A4A81-5A68`) and `LogDrawer` logged `status=verified (raw MachineGuid not logged)`.
- Configured `http://127.0.0.1:8787`, per-session bearer token (confirmed NOT leaked into `settings.json`), and pinned P-256 public key -> clicked `Sync Catalog` -> synchronized 2 products (`2026.12.17`).
- On `Home`, activated `FLEX-DEMO-1111-2222-3333` (`cep-sample-panel`) -> observed `Lease active` badge and `leases\cep-sample-panel\lease.json` written on disk.
- Clicked `Deploy v1.2.0` → confirmed `Deploy to User CEP` → verified `%APPDATA%\Adobe\CEP\extensions\com.independent.samplepanel` and `.fpm_receipt.json` created.
- On `Panels`, observed `Receipt verified` pill and clicked `Uninstall` → confirmed `Uninstall CEP Panel` → verified managed folder cleanly deleted.

---

## 6. Remaining Limitations

1. **Production Server Deployment**: Remote `https://` integration uses OS WinHTTP TLS validation and awaits an external production catalog/licensing host URL (no external server was queried or assumed).
2. **Shared CEP UAC / Registry VM Matrix**: Shared (`Program Files (x86)`) deployment respects Phase 4A confirmation boundaries and requires writable ACLs / prior VM-tested UAC elevation.
3. **Authentication Deferred**: User login, Google OAuth, and Email OTP remain excluded per Milestone 2 instructions.

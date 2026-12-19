# Milestone 6 – Step 3 Completion Report

**Phase 4B – Signed Manifest & Verified Remote Acquisition Foundation**

## 1. Summary

Implemented the Step 3 signed-manifest verification (`FPM-MANIFEST-V1`) and verified staging/acquisition foundation in Rust for:
- **Adobe Native Plug-ins** (`AddonSubsystem::NativePlugin`)
- **Helper Binaries** (`AddonSubsystem::HelperBinary`)
- **Companion Apps** (`AddonSubsystem::CompanionApp`)

Production downloads remain **disabled** (`RemoteAcquisitionAvailability::DownloadUnavailable`) because no authoritative production release manifests, approved HTTPS hosts, or trusted production ECDSA P-256 public key have been supplied. No Adobe MediaCore writes, no downloaded binary execution, no Windows registry/ACL/UAC changes, and no modifications to `C:\Users\Admin\Downloads\rea` or the proprietary reference executable were performed.

---

## 2. Changed & Added Files

| File | Role in Step 3 |
|---|---|
| `src-tauri/src/remote_acquisition.rs` | Added Step 3 signed-manifest parser/verifier, production fail-closed policy guard, verified HTTP acquisition & staging engine, acquisition receipt persistence, and 5 unit/synthetic-loopback tests. |
| `src-tauri/src/model_manager.rs` | Exposed existing validated URL/path/error/HTTP streaming primitives (`pub(crate)` visibility on `is_disallowed_host_literal`, `join_safe_rel_path`, `ensure_non_reparse_subdir`, `parse_strict_u64`, `ModelDownloadError::new`/`with_partial`, `OpenedHttpStream`, `HttpStreamTransport`, `WinHttpStreamTransport`, and `#[cfg(test)] TestLoopbackTransport`) so `remote_acquisition.rs` reuses them with zero duplicate HTTP or crypto code. |
| `src-tauri/src/lib.rs` | Registered `pub mod remote_acquisition;`. |
| `MILESTONE_6_STEP_3_REPORT.md` | This completion report. |

No frontend files (`.ts`, `.tsx`) were modified in Step 3.

---

## 3. Reused Infrastructure (Zero Duplicate HTTP or Crypto)

`src-tauri/src/remote_acquisition.rs` directly reuses existing hardened modules:
- **HTTP Streaming & URL/Redirect Security (`model_manager.rs`)**: `HttpStreamTransport`, `WinHttpStreamTransport`, `OpenedHttpStream`, `validate_model_download_url`, `validate_redirect_target`, `validate_sha256_hex`, `validate_safe_relative_artifact_path`, `is_disallowed_host_literal`, `join_safe_rel_path`, `ensure_non_reparse_subdir`, `ModelDownloadConfig`, and `#[cfg(test)] TestLoopbackTransport`.
- **Signature Verification (`crypto_p256.rs`)**: `parse_p256_spki_b64_to_xy`, `verify_p256_sha256_signature`, and `#[cfg(test)] EphemeralP256TestKey`.
- **Bounded Archive Safety (`addons.rs`)**: `validate_entry_safety`, `copy_bounded_stream`, `MAX_ZIP_ENTRIES`, `MAX_ZIP_ENTRY_BYTES`, `MAX_ZIP_UNCOMPRESSED_BYTES`.
- **Staging Locks, Path Safety & Hashing (`python_environment.rs`, `panels.rs`, `storage.rs`)**: `ManagedResourceLock`, `validate_managed_root_for`, `ensure_inside_managed_root_for`, `check_available_disk_space`, `check_existing_tree_reparse_free`, `remove_dir_no_follow`, `compute_file_sha256`, `is_metadata_reparse_point`, and `inspect_pe_file_readonly`.

---

## 4. Signed Manifest Schema (`FPM-MANIFEST-V1`)

### Structures (`src-tauri/src/remote_acquisition.rs`)
All schema structs use `#[serde(deny_unknown_fields)]`:
- `SignedAddonManifestCatalog`: `schema_version: u32`, `entries: Vec<SignedAddonArtifactManifest>`.
- `SignedAddonArtifactManifest`:
  - `schema_version: u32` (must equal `SIGNED_MANIFEST_SCHEMA_VERSION = 1`)
  - `subsystem: AddonSubsystem` (`native_plugin` | `helper_binary` | `companion_app`)
  - `resource_id: String` (must exist in the corresponding Step 1 catalog: `native_plugins::lookup_native_plugin`, `helper_binaries::lookup_helper_binary`, or `companion_apps::lookup_companion_app`; macOS-only `flex-dial` fails closed with `AcquisitionErrorKind::UnsupportedPlatform`)
  - `version: String` (1–64 safe characters, no surrounding whitespace, no `..`)
  - `download_url: String` (HTTPS-only, validated against explicit approved hosts via `validate_model_download_url`; `/latest/` and `/latest.json` floating URLs rejected)
  - `payload_kind: AcquisitionPayloadKind` (`direct_binary` | `zip_archive`)
  - `expected_size_bytes: u64` (`> 0` and `<= max_artifact_size_bytes`)
  - `expected_sha256: String` (strict 64-char hex SHA-256)
  - `expected_relative_path: String` (safe relative path; `.aex` for `NativePlugin`, exact catalog `executable_name` for `HelperBinary`, `.exe` for `CompanionApp`)
  - `signature: ManifestSignatureMetadata`:
    - `format`: must be `"FPM-MANIFEST-V1"`
    - `algorithm`: must be `"ECDSA-P256-SHA256"`
    - `key_id`: 1–64 safe characters (`[A-Za-z0-9._:-]`)
    - `signature_b64`: non-empty base64 DER-encoded ECDSA P-256 signature

### Canonical Signing Payload (`canonical_signed_manifest_message`)
12 newline-delimited fields verified with `crypto_p256::verify_p256_sha256_signature`:
```text
FPM-MANIFEST-V1
<schema_version>
<subsystem>
<resource_id>
<version>
<download_url>
<payload_kind>
<expected_size_bytes>
<expected_sha256_lowercase>
<expected_relative_path>
<signature.algorithm>
<signature.key_id>
```

Catalog verification (`verify_signed_manifest_catalog`) additionally enforces duplicate `(subsystem, resource_id)` and duplicate raw `resource_id` rejection.

---

## 5. Production Trust Boundaries & Fail-Closed Confirmation

- **Production configuration remains unconfigured**:
  - `PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64: Option<&str> = None`
  - `PRODUCTION_APPROVED_RELEASE_HOSTS: &[&str] = &[]`
- **Explicit availability state**:
  - `production_acquisition_policy_status()` returns `RemoteAcquisitionAvailability::DownloadUnavailable` with `production_downloads_enabled: false`, `trusted_manifest_public_key_configured: false`, `approved_release_hosts_configured: false`, and `authenticode_verification_enforced: false`.
- **Fail-closed production entrypoint**:
  - `acquire_production_addon_with_manifest(...)` delegates to `WinHttpStreamTransport` using `PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64` and `PRODUCTION_APPROVED_RELEASE_HOSTS`, immediately rejecting with `AcquisitionErrorKind::DownloadUnavailable` before creating directories or opening any network socket.
- **Step 1 catalogs remain unresolved**:
  - Synthetic and policy tests verify every item in `native_plugins::list_native_plugin_catalog()`, `helper_binaries::list_helper_binary_catalog()`, and `companion_apps::list_companion_app_catalog()` still has `source_url == None`, `expected_sha256 == None`, and `publisher_authenticity_verified == false`.
- **No guessed keys or reference binary URLs**:
  - Zero production public keys, release URLs, or proprietary reference binary strings were added as trusted sources. Tests generate ephemeral keys at runtime via `crypto_p256::EphemeralP256TestKey::generate()`.

---

## 6. Verified Staging Engine

`acquire_with_signed_manifest_and_transport_in_root` enforces:
1. **Fail-closed manifest, catalog ID, platform, URL, and P-256 signature validation** before touching disk or network.
2. **Managed root & concurrency lock**: validates managed root, checks reparse-point safety, acquires per-resource `ManagedResourceLock`, checks free disk space.
3. **Bounded HTTPS transfer**: streams over `HttpStreamTransport` (`WinHttpStreamTransport` in production, `TestLoopbackTransport` in synthetic tests) with bounded timeouts, atomic `AtomicBool` cancellation checks, strict redirect validation (`validate_redirect_target` rejecting unapproved redirect hosts, non-HTTPS, and localhost/private IPs), exact byte-count check (`SizeMismatch` on mismatch or truncation), incremental SHA-256 verification (`IntegrityMismatch` on mismatch), and artifact size caps.
4. **Payload & archive verification inside `<managed_root>\.staging\<unique_dir>`**:
   - `DirectBinary`: reparse-free regular file check + `inspect_pe_file_readonly`.
   - `ZipArchive`: checks reparse-free path, enforces `MAX_ZIP_ENTRIES`, `MAX_ZIP_ENTRY_BYTES`, `MAX_ZIP_UNCOMPRESSED_BYTES`, `validate_entry_safety` (rejecting traversal `../` and Unix symlink entries), duplicate member rejection, `ensure_inside_managed_root_for`, required `expected_relative_path` presence, and `inspect_pe_file_readonly` on the extracted target.
5. **Receipt & rollback-preserving promotion**:
   - Writes `.fpm_acquisition_receipt.json` (`fpm-acquisition-receipt-v1`) recording `manifest_signature_verified: true`, `authenticode_verified: false`, and hashes before promoting atomically into `<managed_root>\verified\<subsystem>\<lock_safe_id>\`.
   - When `replace_existing_confirmed` is true, moves the existing verified directory to a `.backup.*` directory before promotion and restores it automatically on rename failure.
   - `StagingWorkspaceGuard` removes the staging directory (`remove_dir_no_follow`) on any error so no partial/failed artifacts remain or get promoted.
   - Never launches downloaded executables/installers and never writes to Adobe MediaCore.

---

## 7. Unresolved Authenticity Policy

- **Windows Authenticode (`WinVerifyTrust`) is NOT implemented or enforced anywhere in `flex-product-manager`.**
- SHA-256 verification proves transfer integrity against the manifest hash, and ECDSA P-256 (`FPM-MANIFEST-V1`) proves manifest authenticity against a configured release signing key, but publisher Authenticode verification on Windows PE binaries/installers remains unimplemented (`authenticode_verification_enforced: false` / `authenticode_verified: false`).
- Per Step 3 rules, Authenticode enforcement is explicitly reported as **unresolved** and must not be claimed as enforced.

---

## 8. Verification Results

> **Important distinction:** All network acquisition tests in Step 3 used **local synthetic loopback TCP listeners + `TestLoopbackTransport` + `EphemeralP256TestKey`**, and an explicit `WinHttpStreamTransport` rejection check on unsafe `127.0.0.1` URLs before any socket I/O. **Zero real production downloads were executed**, and production downloads remain disabled.

### 8.1 Full Rust Test Suite (`cargo test`)
- Command: `cargo test` (in `src-tauri`)
- Result: **Command exited with code 0 — 145 passed, 0 failed, 0 ignored** (unit tests in `src/lib.rs`, 0 tests in `src/main.rs`, 0 doc-tests).
- Step 3 tests in `remote_acquisition::tests` (5/5 passed):
  1. `production_catalog_and_policy_remain_disabled_fail_closed` — verifies `DownloadUnavailable`, `production_downloads_enabled == false`, `authenticode_verification_enforced == false`, unresolved Step 1 catalogs, and zero directory creation on production call.
  2. `manifest_signature_schema_host_and_url_validation_fail_closed` — tests valid signed manifest, invalid public key / invalid signature, modified version/SHA-256 after signing, unknown schema version, missing JSON fields, unknown resource ID, macOS-only `flex-dial` rejection, unapproved host, HTTP URL rejection, floating `/latest/` URL rejection, unsafe archive paths, helper filename mismatch, wrong `.aex` extension, and duplicate manifest catalog IDs.
  3. `synthetic_https_acquisition_succeeds_across_all_three_subsystems_without_touching_mediacore` — synthetic loopback HTTPS acquisition for `NativePlugin` (`flex-preview` `.aex` inside ZIP), `HelperBinary` (`bin:yt-dlp` `.exe`), and `CompanionApp` (`flex-sync` `.exe`), verifying staging cleanup, promotion into `<managed_root>\verified\...`, receipt contents, and zero writes outside the managed temp root.
  4. `synthetic_redirects_size_sha256_truncation_cancel_timeout_and_zip_attacks_fail_without_promotion` — tests redirect to unapproved host, byte size mismatch, SHA-256 mismatch, truncated transfer, cancellation during download, timeout during download, raw ZIP path traversal (`../evil.aex`), ZIP Unix symlink entry (`ZipWriter::add_symlink`), missing expected archive member, and invalid non-PE extracted binary; confirms empty staging and zero promotions after every failure.
  5. `failed_replacement_preserves_existing_verified_artifact_and_winhttp_rejects_unsafe_urls` — tests rollback preservation of verified `v1` when tampered `v2` replacement fails, plus `WinHttpStreamTransport` fail-closed rejection before network I/O.

### 8.2 Clippy (`cargo clippy --all-targets`)
- Command: `cargo clippy --all-targets` (in `src-tauri`)
- Result: **Command exited with code 0** (`flex-product-manager` lib + test targets).
- `remote_acquisition.rs` and `model_manager.rs`: **0 warnings**.
- Pre-existing warnings remain unchanged in untouched Milestone 1–5 modules (16 lib / 20 lib+test total pre-existing warnings reported across `addons.rs`, `cep_deploy.rs`, `crypto_p256.rs`, `panels.rs`, `python_packages.rs`, `storage.rs`).

### 8.3 Vite Production Build (`npm run build`)
- Command: `npm run build` (runs `tsc && vite build`)
- Result: **Command exited with code 0** (`✓ 48 modules transformed`, `✓ built in 296ms`).

### 8.4 Tauri Release Binary Build (`npx.cmd tauri build --no-bundle`)
- Command: `npx.cmd tauri build --no-bundle`
- Result: **Command exited with code 0** (`Finished release profile [optimized] target(s) in 55.63s`).
- Output binary: `C:\Users\Admin\Downloads\flex-product-manager\src-tauri\target\release\flex-product-manager.exe`.

### 8.5 External Repositories
- `C:\Users\Admin\Downloads\rea`: `git status --short` returned empty output (exit code 0, completely untouched).

---

## 9. Confirmation & Next Gate

- Production manifests, production release hosts, and production verification public key remain **unconfigured**, and production remote downloads remain **disabled** (`download_unavailable`).
- Milestone 6 Step 3 stops here. **Waiting for explicit user approval before starting Step 4.**

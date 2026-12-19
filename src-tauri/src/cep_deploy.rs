use crate::addons::{
    self, ProgressCb, MAX_MANIFEST_BYTES, MAX_ZIP_ENTRIES, MAX_ZIP_ENTRY_BYTES,
    MAX_ZIP_UNCOMPRESSED_BYTES,
};
use crate::api_client;
use crate::crypto_p256;
use crate::licensing;
use crate::panels;
use crate::storage;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use zip::ZipArchive;

pub const RECEIPT_FILENAME: &str = ".fpm_receipt.json";
pub const RECEIPT_SCHEMA_VERSION: u32 = 1;
pub const CLEAN_ROOM_PACKAGE_FORMAT: &str = "fpmpkg-zip-v1";
pub const CLEAN_ROOM_RECEIPT_FORMAT: &str = "fpm-receipt-v1";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FpmInstallationReceipt {
    pub schema_version: u32,
    pub format: String,
    pub product_id: String,
    pub bundle_id: String,
    pub install_dir_name: String,
    pub version: String,
    pub package_sha256: String,
    pub device_binding_hash: String,
    pub installed_at_unix: u64,
    pub scope: String,
    #[serde(default)]
    pub server_package_signature_b64: Option<String>,
    /// Per-file SHA-256 inventory of deployed extension files (excluding .fpm_receipt.json)
    #[serde(default)]
    pub file_hashes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ReceiptVerificationResult {
    /// "verified" | "local_integrity_ok" | "unverified" | "tampered" | "wrong_device" | "untrusted_signature"
    pub status: String,
    pub valid_for_management: bool,
    pub product_id: Option<String>,
    pub version: Option<String>,
    pub rollback_available: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CepDeployResult {
    pub product_id: String,
    pub bundle_id: String,
    pub version: String,
    pub scope: String,
    pub install_path: String,
    pub receipt_status: String,
    pub rollback_created: bool,
    pub package_sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CepUninstallResult {
    pub target_path: String,
    pub product_id: Option<String>,
    pub scope: String,
    pub removed: bool,
    pub message: String,
}

pub fn validate_cep_folder_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 96 {
        return Err("CEP installation folder name must be 1-96 characters.".to_string());
    }
    if trimmed.starts_with('.') || trimmed.ends_with('.') || trimmed.contains("..") {
        return Err("CEP installation folder name contains unsafe dot/traversal segments.".to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    {
        return Err(
            "CEP folder name may contain only ASCII letters, digits, '.', '-', and '_'."
                .to_string(),
        );
    }
    if storage::is_windows_reserved_name(trimmed) {
        return Err(format!(
            "CEP folder name '{}' is a reserved Windows device name.",
            trimmed
        ));
    }
    Ok(trimmed.to_string())
}

pub fn rollbacks_root_dir(local_data_dir: &Path) -> PathBuf {
    local_data_dir.join("cep-rollbacks")
}

pub fn rollback_snapshot_dir(local_data_dir: &Path, product_id: &str) -> Result<PathBuf, String> {
    addons::validate_package_id(product_id)?;
    Ok(rollbacks_root_dir(local_data_dir).join(product_id).join("prev"))
}

pub fn rollback_available_for_product(local_data_dir: &Path, product_id: &str) -> bool {
    rollback_snapshot_dir(local_data_dir, product_id)
        .map(|d| d.join(RECEIPT_FILENAME).is_file() || d.join("CSXS").join("manifest.xml").is_file())
        .unwrap_or(false)
}

pub fn canonical_package_sig_message(
    product_id: &str,
    version: &str,
    bundle_id: &str,
    sha256: &str,
) -> String {
    format!("FPM-PKG-V1\n{}\n{}\n{}\n{}", product_id, version, bundle_id, sha256)
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn hash_file_sha256(path: &Path) -> Result<String, String> {
    let mut f = File::open(path)
        .map_err(|e| format!("Failed opening {} for hashing: {}", path.display(), e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 32768];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("Failed reading {}: {}", path.display(), e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn collect_relative_hashes_impl(
    root: &Path,
    include_receipt: bool,
) -> Result<BTreeMap<String, String>, String> {
    let mut hashes = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let rd = fs::read_dir(&dir)
            .map_err(|e| format!("Failed listing {}: {}", dir.display(), e))?;
        for entry in rd.flatten() {
            let p = entry.path();
            let meta = fs::symlink_metadata(&p)
                .map_err(|e| format!("Failed stating {}: {}", p.display(), e))?;
            if panels::is_metadata_reparse_point(&meta) {
                return Err(format!(
                    "Windows reparse point/junction detected inside extension folder: {}",
                    p.display()
                ));
            }
            if meta.is_dir() {
                stack.push(p);
            } else if meta.is_file() {
                if !include_receipt && entry.file_name() == RECEIPT_FILENAME {
                    continue;
                }
                let rel = p
                    .strip_prefix(root)
                    .map_err(|e| format!("Relative path error: {}", e))?
                    .to_string_lossy()
                    .replace('\\', "/");
                let digest = hash_file_sha256(&p)?;
                hashes.insert(rel, digest);
            }
        }
    }

    Ok(hashes)
}

fn collect_relative_file_hashes(
    root: &Path,
) -> Result<BTreeMap<String, String>, String> {
    collect_relative_hashes_impl(root, false)
}

pub fn collect_all_relative_hashes(
    root: &Path,
) -> Result<BTreeMap<String, String>, String> {
    collect_relative_hashes_impl(root, true)
}

fn copy_dir_recursive_no_symlinks(src: &Path, dst: &Path) -> Result<(), String> {
    let src_meta = fs::symlink_metadata(src)
        .map_err(|e| format!("Failed stating {}: {}", src.display(), e))?;
    if panels::is_metadata_reparse_point(&src_meta) || !src_meta.is_dir() {
        return Err(format!(
            "Refusing reparse point/non-directory during CEP copy: {}",
            src.display()
        ));
    }
    fs::create_dir_all(dst)
        .map_err(|e| format!("Failed creating {}: {}", dst.display(), e))?;
    let rd = fs::read_dir(src)
        .map_err(|e| format!("Failed reading {}: {}", src.display(), e))?;
    for entry in rd.flatten() {
        let src_p = entry.path();
        let meta = fs::symlink_metadata(&src_p)
            .map_err(|e| format!("Failed stating {}: {}", src_p.display(), e))?;
        if panels::is_metadata_reparse_point(&meta) {
            return Err(format!("Refusing reparse point/junction during CEP copy: {}", src_p.display()));
        }
        let dst_p = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_recursive_no_symlinks(&src_p, &dst_p)?;
        } else if meta.is_file() {
            fs::copy(&src_p, &dst_p)
                .map_err(|e| format!("Failed copying {} to {}: {}", src_p.display(), dst_p.display(), e))?;
        }
    }
    Ok(())
}

pub fn verify_cep_receipt(
    ext_dir: &Path,
    local_data_dir: Option<&Path>,
    current_device_hash: Option<&str>,
    custom_public_key_b64: Option<&str>,
) -> ReceiptVerificationResult {
    let receipt_path = ext_dir.join(RECEIPT_FILENAME);
    if !receipt_path.is_file() {
        return ReceiptVerificationResult {
            status: "unverified".to_string(),
            valid_for_management: false,
            product_id: None,
            version: None,
            rollback_available: false,
            note: "No clean-room .fpm_receipt.json found (unmanaged extension).".to_string(),
        };
    }

    let Ok(raw) = fs::read_to_string(&receipt_path) else {
        return ReceiptVerificationResult {
            status: "tampered".to_string(),
            valid_for_management: false,
            product_id: None,
            version: None,
            rollback_available: false,
            note: "Unable to read .fpm_receipt.json.".to_string(),
        };
    };

    let Ok(receipt) = serde_json::from_str::<FpmInstallationReceipt>(raw.trim_start_matches('\u{feff}'))
    else {
        return ReceiptVerificationResult {
            status: "tampered".to_string(),
            valid_for_management: false,
            product_id: None,
            version: None,
            rollback_available: false,
            note: "Malformed .fpm_receipt.json receipt schema.".to_string(),
        };
    };

    if receipt.schema_version != RECEIPT_SCHEMA_VERSION
        || receipt.format != CLEAN_ROOM_RECEIPT_FORMAT
        || addons::validate_package_id(&receipt.product_id).is_err()
        || validate_cep_folder_name(&receipt.install_dir_name).is_err()
    {
        return ReceiptVerificationResult {
            status: "tampered".to_string(),
            valid_for_management: false,
            product_id: None,
            version: None,
            rollback_available: false,
            note: "Receipt schema, format identifier, or package identifier failed validation."
                .to_string(),
        };
    }

    let rollback_available = local_data_dir
        .map(|d| rollback_available_for_product(d, &receipt.product_id))
        .unwrap_or(false);

    // Check CSXS/manifest.xml identity matches receipt
    let csxs_path = ext_dir.join("CSXS").join("manifest.xml");
    let Ok(csxs_xml) = fs::read_to_string(&csxs_path) else {
        return ReceiptVerificationResult {
            status: "tampered".to_string(),
            valid_for_management: false,
            product_id: Some(receipt.product_id),
            version: Some(receipt.version),
            rollback_available,
            note: "CSXS/manifest.xml missing from managed installation.".to_string(),
        };
    };
    let Ok(csxs_parsed) = panels::parse_csxs_manifest(&csxs_xml) else {
        return ReceiptVerificationResult {
            status: "tampered".to_string(),
            valid_for_management: false,
            product_id: Some(receipt.product_id),
            version: Some(receipt.version),
            rollback_available,
            note: "CSXS/manifest.xml is corrupted.".to_string(),
        };
    };
    if csxs_parsed.bundle_id.as_deref() != Some(receipt.bundle_id.as_str())
        || csxs_parsed.version.as_deref() != Some(receipt.version.as_str())
    {
        return ReceiptVerificationResult {
            status: "tampered".to_string(),
            valid_for_management: false,
            product_id: Some(receipt.product_id),
            version: Some(receipt.version),
            rollback_available,
            note: "CSXS/manifest.xml bundle ID or version mismatches installation receipt."
                .to_string(),
        };
    }

    // Recompute deployed file hashes to detect post-install file tampering
    let Ok(actual_hashes) = collect_relative_file_hashes(ext_dir) else {
        return ReceiptVerificationResult {
            status: "tampered".to_string(),
            valid_for_management: false,
            product_id: Some(receipt.product_id),
            version: Some(receipt.version),
            rollback_available,
            note: "Failed verifying installed file integrity (symlink or unreadable file)."
                .to_string(),
        };
    };

    if actual_hashes != receipt.file_hashes || receipt.file_hashes.is_empty() {
        return ReceiptVerificationResult {
            status: "tampered".to_string(),
            valid_for_management: false,
            product_id: Some(receipt.product_id),
            version: Some(receipt.version),
            rollback_available,
            note: "Installed extension files do not match .fpm_receipt.json SHA-256 hashes."
                .to_string(),
        };
    }

    // Check hardware device binding
    let device_ok = current_device_hash
        .map(|cur| !cur.is_empty() && cur.eq_ignore_ascii_case(&receipt.device_binding_hash))
        .unwrap_or(false);
    if !device_ok {
        return ReceiptVerificationResult {
            status: "wrong_device".to_string(),
            valid_for_management: false,
            product_id: Some(receipt.product_id),
            version: Some(receipt.version),
            rollback_available,
            note: "Receipt device binding does not match this Windows installation.".to_string(),
        };
    }

    // Verify optional ECDSA P-256 server package signature
    if let Some(sig_b64) = &receipt.server_package_signature_b64 {
        let pk = licensing::effective_public_key(custom_public_key_b64);
        let msg = canonical_package_sig_message(
            &receipt.product_id,
            &receipt.version,
            &receipt.bundle_id,
            &receipt.package_sha256,
        );
        match crypto_p256::verify_p256_sha256_signature(pk, msg.as_bytes(), sig_b64) {
            Ok(true) => {
                return ReceiptVerificationResult {
                    status: "verified".to_string(),
                    valid_for_management: true,
                    product_id: Some(receipt.product_id),
                    version: Some(receipt.version),
                    rollback_available,
                    note: "Signed .fpm_receipt.json & file SHA-256 hashes verified.".to_string(),
                };
            }
            _ => {
                return ReceiptVerificationResult {
                    status: "untrusted_signature".to_string(),
                    valid_for_management: false,
                    product_id: Some(receipt.product_id),
                    version: Some(receipt.version),
                    rollback_available,
                    note: "Server P-256 package signature did not verify against pinned public key."
                        .to_string(),
                };
            }
        }
    }

    ReceiptVerificationResult {
        status: "local_integrity_ok".to_string(),
        valid_for_management: true,
        product_id: Some(receipt.product_id),
        version: Some(receipt.version),
        rollback_available,
        note: "Local .fpm_receipt.json file hashes and device binding verified (unsigned local .fpmpkg.zip)."
            .to_string(),
    }
}

pub fn select_cep_target_root(
    scope: &str,
    allow_shared_scope: bool,
) -> Result<(String, PathBuf), String> {
    let norm = scope.trim().to_ascii_lowercase();
    let target_scope = if norm.is_empty() || norm == "user" {
        "user"
    } else if norm == "shared" {
        if !allow_shared_scope {
            return Err(
                "Shared CEP deployment requires explicit confirmation for privileged shared folder access."
                    .to_string(),
            );
        }
        "shared"
    } else {
        return Err(format!("Unsupported CEP installation scope '{}'.", scope));
    };

    let roots = panels::default_cep_roots();
    let (_, root_path) = roots
        .into_iter()
        .find(|(s, _)| s == target_scope)
        .ok_or_else(|| format!("Unable to locate {} Adobe CEP root directory.", target_scope))?;

    Ok((target_scope.to_string(), root_path))
}

pub fn validate_cep_zip_archive_path_and_size(zip_path: &Path, size_bytes: u64) -> Result<(), String> {
    let ext = zip_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "flexbundle" {
        return Err(
            "Unsupported archive format '.flexbundle' (FXB2): only clean-room .zip / .fpmpkg.zip CEP packages are supported."
                .to_string(),
        );
    }
    if ext != "zip" {
        return Err(format!(
            "Unsupported CEP package extension '.{}': select a .zip or .fpmpkg.zip package.",
            ext
        ));
    }
    if size_bytes == 0 {
        return Err("CEP package archive is empty (0 bytes).".to_string());
    }
    if size_bytes > MAX_ZIP_UNCOMPRESSED_BYTES {
        return Err(format!(
            "CEP package archive exceeds {} MB safety limit.",
            MAX_ZIP_UNCOMPRESSED_BYTES / (1024 * 1024)
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn deploy_cep_package_to_root(
    cep_root: &Path,
    scope: &str,
    local_data_dir: &Path,
    zip_path: &Path,
    expected_sha256: Option<&str>,
    server_signature_b64: Option<&str>,
    trusted_public_key_b64: Option<&str>,
    device_binding_hash: &str,
    confirmed: bool,
    mut progress_cb: Option<ProgressCb<'_>>,
) -> Result<CepDeployResult, String> {
    if !confirmed {
        return Err("Explicit confirmation is required before deploying a CEP package.".to_string());
    }
    if device_binding_hash.trim().is_empty() {
        return Err("Hardware device binding hash is required before deploying managed CEP packages.".to_string());
    }

    let path_str = zip_path.to_string_lossy().to_string();
    let validated_zip = storage::validate_windows_local_path(&path_str)?;
    let meta = fs::symlink_metadata(&validated_zip)
        .map_err(|_| format!("Package archive does not exist: {}", validated_zip.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("Package archive must be a regular non-symlink file.".to_string());
    }
    validate_cep_zip_archive_path_and_size(&validated_zip, meta.len())?;

    // Open once across validation & extraction (prevents TOCTOU swaps)
    let mut file = File::open(&validated_zip)
        .map_err(|e| format!("Failed opening {}: {}", validated_zip.display(), e))?;
    let val = addons::validate_open_zip_file(
        &mut file,
        &path_str,
        expected_sha256,
        Some(meta.len()),
        &mut progress_cb,
    );
    if !val.valid {
        return Err(val.error.unwrap_or_else(|| "Package validation failed.".to_string()));
    }
    let manifest = val
        .manifest
        .ok_or_else(|| "Package archive missing manifest.json.".to_string())?;
    addons::validate_package_id(&manifest.id)?;
    if manifest.kind != "cep-panel" {
        return Err(format!(
            "Package kind '{}' is not a clean-room CEP panel ('cep-panel' required).",
            manifest.kind
        ));
    }

    let bundle_id = manifest
        .bundle_id
        .clone()
        .unwrap_or_else(|| manifest.id.clone());
    let install_dir_name = validate_cep_folder_name(
        manifest
            .install_dir_name
            .as_deref()
            .unwrap_or(&bundle_id),
    )?;

    if let Some(sig_b64) = server_signature_b64 {
        let pk = licensing::effective_public_key(trusted_public_key_b64);
        let msg = canonical_package_sig_message(
            &manifest.id,
            &manifest.version,
            &bundle_id,
            &val.sha256,
        );
        let sig_ok = crypto_p256::verify_p256_sha256_signature(pk, msg.as_bytes(), sig_b64)?;
        if !sig_ok {
            return Err(
                "Remote CEP package failed ECDSA P-256 signature verification; aborting deployment."
                    .to_string(),
            );
        }
    }

    // Validate & prepare CEP root (must be writable non-symlink directory)
    let root_validated = storage::validate_windows_local_path(&cep_root.to_string_lossy())?;
    if !root_validated.exists() {
        if scope == "shared" {
            return Err(format!(
                "Shared CEP root {} does not exist or is read-only. Grant permissions or install in User CEP scope.",
                root_validated.display()
            ));
        }
        fs::create_dir_all(&root_validated)
            .map_err(|e| format!("Failed creating CEP folder {}: {}", root_validated.display(), e))?;
    }
    if let Ok(m) = fs::symlink_metadata(&root_validated) {
        if m.file_type().is_symlink() || !m.is_dir() {
            return Err("CEP extensions root cannot be a symbolic link or file.".to_string());
        }
    }
    let dir_check = storage::validate_directory_path(&root_validated.to_string_lossy());
    if !dir_check.writable {
        return Err(format!(
            "Target {} CEP directory '{}' is not writable by current user.",
            scope,
            root_validated.display()
        ));
    }

    let canon_root = storage::canonicalize_existing_or_ancestor(&root_validated)?;
    let staging = canon_root.join(format!(".fpm-staging-{}", manifest.id));
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    fs::create_dir_all(&staging)
        .map_err(|e| format!("Failed creating CEP staging dir {}: {}", staging.display(), e))?;

    let total_expected = val.total_uncompressed_bytes;
    let extract_res: Result<(), String> = (|| {
        file.seek(SeekFrom::Start(0))
            .map_err(|e| format!("Failed rewinding archive: {}", e))?;
        let mut archive = ZipArchive::new(&mut file)
            .map_err(|e| format!("Failed opening archive: {}", e))?;
        if archive.len() == 0 || archive.len() > MAX_ZIP_ENTRIES {
            return Err("Archive entry count violates limits.".to_string());
        }
        let mut extracted_bytes = 0u64;
        for idx in 0..archive.len() {
            let mut entry = archive
                .by_index(idx)
                .map_err(|e| format!("Archive read failure #{}: {}", idx, e))?;
            let raw_name = entry
                .name()
                .map_err(|e| format!("Invalid archive entry name #{}: {}", idx, e))?
                .to_string();
            let rel = addons::validate_entry_safety(&entry)?;
            let out_path = staging.join(&rel);
            if entry.is_dir() {
                fs::create_dir_all(&out_path)
                    .map_err(|e| format!("Failed creating {}: {}", out_path.display(), e))?;
            } else {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("Failed creating parent {}: {}", parent.display(), e))?;
                }
                let mut out = File::create(&out_path)
                    .map_err(|e| format!("Failed creating {}: {}", out_path.display(), e))?;
                let remaining = MAX_ZIP_UNCOMPRESSED_BYTES.saturating_sub(extracted_bytes);
                let limit = if rel == Path::new("manifest.json") {
                    MAX_MANIFEST_BYTES
                } else {
                    MAX_ZIP_ENTRY_BYTES
                };
                let copied =
                    addons::copy_bounded_stream(&mut entry, &mut out, limit, remaining, &raw_name)?;
                extracted_bytes = extracted_bytes.saturating_add(copied);
                let pct = if total_expected > 0 {
                    70 + (((extracted_bytes.min(total_expected) as f64 / total_expected as f64)
                        * 22.0)
                        .round() as u8)
                } else {
                    88
                };
                addons::notify_progress(
                    &mut progress_cb,
                    &format!("Deploying {}...", rel.to_string_lossy()),
                    pct.min(92),
                    Some(extracted_bytes),
                    Some(total_expected),
                );
            }
        }
        Ok(())
    })();

    if let Err(err) = extract_res {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }

    // Verify internal CSXS/manifest.xml matches manifest.json bundle metadata
    let csxs_manifest_path = staging.join("CSXS").join("manifest.xml");
    if !csxs_manifest_path.is_file() {
        let _ = fs::remove_dir_all(&staging);
        return Err("CEP package archive is missing required CSXS/manifest.xml.".to_string());
    }
    let csxs_xml = match fs::read_to_string(&csxs_manifest_path) {
        Ok(x) => x,
        Err(e) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("Failed reading extracted CSXS/manifest.xml: {}", e));
        }
    };
    let parsed_csxs = match panels::parse_csxs_manifest(&csxs_xml) {
        Ok(p) => p,
        Err(e) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("Invalid CSXS/manifest.xml: {}", e));
        }
    };
    if parsed_csxs.bundle_id.as_deref() != Some(bundle_id.as_str()) {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "CSXS ExtensionBundleId ({:?}) does not match package manifest bundle_id ('{}').",
            parsed_csxs.bundle_id, bundle_id
        ));
    }

    // Hash all staged files cleanly and stamp .fpm_receipt.json
    let file_hashes = match collect_relative_file_hashes(&staging) {
        Ok(h) => h,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(err);
        }
    };
    let receipt = FpmInstallationReceipt {
        schema_version: RECEIPT_SCHEMA_VERSION,
        format: CLEAN_ROOM_RECEIPT_FORMAT.to_string(),
        product_id: manifest.id.clone(),
        bundle_id: bundle_id.clone(),
        install_dir_name: install_dir_name.clone(),
        version: manifest.version.clone(),
        package_sha256: val.sha256.clone(),
        device_binding_hash: device_binding_hash.to_string(),
        installed_at_unix: unix_now(),
        scope: scope.to_string(),
        server_package_signature_b64: server_signature_b64.map(str::to_string),
        file_hashes,
    };
    let receipt_json = serde_json::to_string_pretty(&receipt)
        .map_err(|e| format!("Failed serializing .fpm_receipt.json: {}", e))?;
    if let Err(e) = fs::write(staging.join(RECEIPT_FILENAME), receipt_json) {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("Failed writing .fpm_receipt.json: {}", e));
    }

    let final_dir = canon_root.join(&install_dir_name);
    if let Ok(m) = fs::symlink_metadata(&final_dir) {
        if m.file_type().is_symlink() {
            let _ = fs::remove_dir_all(&staging);
            return Err("Refusing to deploy over a symbolic link CEP folder.".to_string());
        }
    }

    // Snapshot previous installation for rollback if present
    let snap_dir = rollback_snapshot_dir(local_data_dir, &manifest.id)?;
    let mut rollback_created = false;
    if final_dir.is_dir() {
        let snap_tmp = snap_dir.with_file_name("prev.tmp");
        if snap_tmp.exists() {
            let _ = fs::remove_dir_all(&snap_tmp);
        }
        if let Err(err) = copy_dir_recursive_no_symlinks(&final_dir, &snap_tmp) {
            let _ = fs::remove_dir_all(&snap_tmp);
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("Failed creating rollback snapshot: {}", err));
        }
        if snap_dir.exists() {
            let _ = fs::remove_dir_all(&snap_dir);
        }
        if let Err(err) = fs::rename(&snap_tmp, &snap_dir) {
            let _ = fs::remove_dir_all(&snap_tmp);
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("Failed finalizing rollback snapshot: {}", err));
        }
        rollback_created = true;

        if let Err(err) = fs::remove_dir_all(&final_dir) {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("Failed removing previous CEP version for replacement: {}", err));
        }
    }

    if let Err(err) = fs::rename(&staging, &final_dir) {
        // Attempt automatic rollback recovery if replacement rename fails
        if rollback_created && snap_dir.is_dir() {
            let _ = copy_dir_recursive_no_symlinks(&snap_dir, &final_dir);
        }
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "Failed moving staged CEP extension into {}: {}",
            final_dir.display(),
            err
        ));
    }

    let receipt_ver = verify_cep_receipt(
        &final_dir,
        Some(local_data_dir),
        Some(device_binding_hash),
        trusted_public_key_b64,
    );

    Ok(CepDeployResult {
        product_id: manifest.id,
        bundle_id,
        version: manifest.version,
        scope: scope.to_string(),
        install_path: final_dir.to_string_lossy().to_string(),
        receipt_status: receipt_ver.status,
        rollback_created,
        package_sha256: val.sha256,
    })
}

pub fn rollback_cep_in_root(
    cep_root: &Path,
    scope: &str,
    local_data_dir: &Path,
    install_dir_name: &str,
    product_id: &str,
    device_binding_hash: &str,
    trusted_public_key_b64: Option<&str>,
    confirmed: bool,
) -> Result<CepDeployResult, String> {
    if !confirmed {
        return Err("Explicit confirmation is required before rolling back a CEP package.".to_string());
    }
    addons::validate_package_id(product_id)?;
    let folder = validate_cep_folder_name(install_dir_name)?;

    let canon_root = storage::canonicalize_existing_or_ancestor(cep_root)?;
    let target_dir = canon_root.join(&folder);
    if !target_dir.is_dir() {
        return Err("No active CEP installation folder found to roll back.".to_string());
    }

    // Verify receipt before rollback!
    let receipt_check = verify_cep_receipt(
        &target_dir,
        Some(local_data_dir),
        Some(device_binding_hash),
        trusted_public_key_b64,
    );
    if !receipt_check.valid_for_management
        || receipt_check.product_id.as_deref() != Some(product_id)
    {
        return Err(format!(
            "Refusing rollback: installation receipt verification failed ({}).",
            receipt_check.note
        ));
    }

    let snap_dir = rollback_snapshot_dir(local_data_dir, product_id)?;
    if !snap_dir.is_dir() {
        return Err(format!("No previous rollback snapshot exists for '{}'.", product_id));
    }

    let staging = canon_root.join(format!(".fpm-rollback-stage-{}", product_id));
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    copy_dir_recursive_no_symlinks(&snap_dir, &staging)?;

    // Parse restored manifest info cleanly
    let csxs_xml = fs::read_to_string(staging.join("CSXS").join("manifest.xml"))
        .map_err(|e| format!("Rollback snapshot missing CSXS/manifest.xml: {}", e))?;
    let parsed_csxs = panels::parse_csxs_manifest(&csxs_xml)?;
    let version = parsed_csxs.version.unwrap_or_else(|| "0.0.0".to_string());
    let bundle_id = parsed_csxs.bundle_id.unwrap_or_else(|| folder.clone());

    fs::remove_dir_all(&target_dir)
        .map_err(|e| format!("Failed removing current version for rollback: {}", e))?;
    fs::rename(&staging, &target_dir)
        .map_err(|e| format!("Failed restoring rollback snapshot: {}", e))?;
    let _ = fs::remove_dir_all(&snap_dir);

    let after = verify_cep_receipt(
        &target_dir,
        Some(local_data_dir),
        Some(device_binding_hash),
        trusted_public_key_b64,
    );

    Ok(CepDeployResult {
        product_id: product_id.to_string(),
        bundle_id,
        version,
        scope: scope.to_string(),
        install_path: target_dir.to_string_lossy().to_string(),
        receipt_status: after.status,
        rollback_created: false,
        package_sha256: String::new(),
    })
}

pub fn uninstall_managed_cep_dir(
    allowed_roots: &[(String, PathBuf)],
    target_path: &Path,
    device_binding_hash: Option<&str>,
    trusted_public_key_b64: Option<&str>,
    confirmed: bool,
) -> Result<CepUninstallResult, String> {
    if !confirmed {
        return Err("Explicit confirmation is required before uninstalling a CEP extension.".to_string());
    }

    let raw = target_path.to_string_lossy().to_string();
    let validated = storage::validate_windows_local_path(&raw)?;
    let meta = fs::symlink_metadata(&validated)
        .map_err(|_| format!("CEP extension folder does not exist: {}", validated.display()))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err("Refusing uninstall: target is a symbolic link or not a directory.".to_string());
    }
    let canon_target = storage::canonicalize_existing_or_ancestor(&validated)?;

    let mut matched_scope: Option<String> = None;
    for (scope, root) in allowed_roots {
        if !root.is_dir() {
            continue;
        }
        let Ok(canon_root) = storage::canonicalize_existing_or_ancestor(root) else {
            continue;
        };
        if canon_target.parent() == Some(canon_root.as_path()) && canon_target != canon_root {
            matched_scope = Some(scope.clone());
            break;
        }
    }

    let scope = matched_scope.ok_or_else(|| {
        "Refusing uninstall: target folder is not a direct child of a verified Adobe CEP root."
            .to_string()
    })?;

    // Mandatory requirement: verify installation receipt before uninstalling!
    let receipt_ver = verify_cep_receipt(
        &canon_target,
        None,
        device_binding_hash,
        trusted_public_key_b64,
    );
    if !receipt_ver.valid_for_management {
        return Err(format!(
            "Refusing uninstall: managed .fpm_receipt.json verification failed ({}).",
            receipt_ver.note
        ));
    }

    fs::remove_dir_all(&canon_target).map_err(|e| {
        format!(
            "Failed removing managed CEP folder {}: {}",
            canon_target.display(),
            e
        )
    })?;

    Ok(CepUninstallResult {
        target_path: canon_target.to_string_lossy().to_string(),
        product_id: receipt_ver.product_id,
        scope,
        removed: true,
        message: "Verified receipt and removed managed CEP extension folder cleanly.".to_string(),
    })
}

pub fn deploy_from_server_version(
    endpoint_url: &str,
    package_url: &str,
    expected_sha256: &str,
    package_sig_b64: Option<&str>,
    session_token: Option<&str>,
    trusted_public_key_b64: Option<&str>,
    cep_root: &Path,
    scope: &str,
    local_data_dir: &Path,
    device_binding_hash: &str,
    confirmed: bool,
    mut progress_cb: Option<ProgressCb<'_>>,
) -> Result<CepDeployResult, String> {
    if !confirmed {
        return Err("Explicit confirmation is required before downloading and deploying a CEP package.".to_string());
    }
    let endpoint = api_client::validate_api_base_url(endpoint_url)?;
    addons::notify_progress(
        &mut progress_cb,
        "Downloading signed .fpmpkg.zip package...",
        15,
        None,
        None,
    );
    let resp = api_client::http_download_bytes(&endpoint, package_url, session_token)?;
    let downloads_dir = local_data_dir.join("downloads");
    fs::create_dir_all(&downloads_dir)
        .map_err(|e| format!("Failed creating downloads dir {}: {}", downloads_dir.display(), e))?;
    let tmp_zip = downloads_dir.join(format!("cep-download-{}.fpmpkg.zip", std::process::id()));
    fs::write(&tmp_zip, &resp.body)
        .map_err(|e| format!("Failed writing downloaded archive: {}", e))?;

    let sig_header = package_sig_b64
        .map(str::to_string)
        .or_else(|| resp.header("x-package-signature-b64").map(str::to_string));

    let res = deploy_cep_package_to_root(
        cep_root,
        scope,
        local_data_dir,
        &tmp_zip,
        Some(expected_sha256),
        sig_header.as_deref(),
        trusted_public_key_b64,
        device_binding_hash,
        confirmed,
        progress_cb,
    );
    let _ = fs::remove_file(&tmp_zip);
    res
}

// ---------------------------------------------------------------------------
// Milestone 3 Step 2: Duplicate CEP Grouping, Quarantine Backup & Restore
// ---------------------------------------------------------------------------

pub const QUARANTINE_SCHEMA_VERSION: u32 = 1;
const QUARANTINE_DIRNAME: &str = "cep-quarantine";
const QUARANTINE_META_FILENAME: &str = "quarantine_meta.json";
const QUARANTINE_PAYLOAD_DIRNAME: &str = "payload";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DuplicateCopyInfo {
    pub target_key: String,
    pub bundle_id: String,
    pub name: String,
    pub scope: String,
    pub folder_name: String,
    pub version: String,
    pub install_path: String,
    pub receipt_status: String,
    pub writable: bool,
    pub is_reparse_point: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DuplicateCepGroup {
    pub bundle_id: String,
    pub copies: Vec<DuplicateCopyInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct QuarantineMetadata {
    pub schema_version: u32,
    pub quarantine_id: String,
    pub bundle_id: String,
    pub name: String,
    pub version: String,
    pub original_scope: String,
    pub install_dir_name: String,
    pub original_path: String,
    pub receipt_status: String,
    pub quarantined_at_unix: u64,
    pub file_hashes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct QuarantineEntrySummary {
    pub quarantine_id: String,
    pub bundle_id: String,
    pub name: String,
    pub version: String,
    pub original_scope: String,
    pub install_dir_name: String,
    pub original_path: String,
    pub receipt_status: String,
    pub quarantined_at_unix: u64,
    pub file_count: usize,
    pub integrity_ok: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct QuarantineActionResult {
    pub quarantine_id: String,
    pub bundle_id: String,
    pub original_path: String,
    pub original_scope: String,
    pub file_count: usize,
    pub quarantine_dir: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreQuarantineResult {
    pub quarantine_id: String,
    pub bundle_id: String,
    pub restored_path: String,
    pub scope: String,
    pub file_count: usize,
    pub message: String,
}

pub fn quarantine_root_dir(local_data_dir: &Path) -> PathBuf {
    local_data_dir.join(QUARANTINE_DIRNAME)
}

fn dir_writable_non_reparse(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if panels::is_metadata_reparse_point(&meta) || !meta.is_dir() {
        return false;
    }
    let probe = path.join(format!(".__fpm_q_probe_{}.tmp", std::process::id()));
    match fs::OpenOptions::new().create_new(true).write(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Identifies active duplicate CEP extensions grouped by lowercase `ExtensionBundleId`.
/// Excludes `.bak`, `.backup`, and `.old` folders (`is_backup`), never selects a winner automatically.
pub fn find_duplicate_cep_groups(
    panels_list: &[panels::CepExtensionInfo],
    scanned_roots: &[panels::ScannedRootInfo],
) -> Vec<DuplicateCepGroup> {
    let mut by_bundle: BTreeMap<String, Vec<DuplicateCopyInfo>> = BTreeMap::new();

    for p in panels_list {
        if p.is_backup {
            continue;
        }
        let bid_key = p.bundle_id.trim().to_ascii_lowercase();
        if bid_key.is_empty() {
            continue;
        }
        let root_writable = scanned_roots
            .iter()
            .find(|r| r.scope == p.scope && r.exists && !r.is_reparse_point)
            .map(|r| r.writable)
            .unwrap_or_else(|| {
                Path::new(&p.install_path)
                    .parent()
                    .map(dir_writable_non_reparse)
                    .unwrap_or(false)
            });
        let writable = !p.is_reparse_point
            && root_writable
            && dir_writable_non_reparse(Path::new(&p.install_path));

        by_bundle.entry(bid_key).or_default().push(DuplicateCopyInfo {
            target_key: p.target_key.clone(),
            bundle_id: p.bundle_id.clone(),
            name: p.name.clone(),
            scope: p.scope.clone(),
            folder_name: p.folder_name.clone(),
            version: p.version.clone(),
            install_path: p.install_path.clone(),
            receipt_status: p.receipt_status.clone(),
            writable,
            is_reparse_point: p.is_reparse_point,
        });
    }

    by_bundle
        .into_iter()
        .filter(|(_, copies)| copies.len() > 1)
        .map(|(_, copies)| {
            let display_bid = copies[0].bundle_id.clone();
            DuplicateCepGroup {
                bundle_id: display_bid,
                copies,
            }
        })
        .collect()
}

fn validate_direct_cep_child_target(
    allowed_roots: &[(String, PathBuf)],
    target_path: &Path,
) -> Result<(String, PathBuf, PathBuf, String), String> {
    let raw = target_path.to_string_lossy().to_string();
    let validated = storage::validate_windows_local_path(&raw)?;
    let meta = fs::symlink_metadata(&validated)
        .map_err(|_| format!("CEP extension folder does not exist: {}", validated.display()))?;
    if panels::is_metadata_reparse_point(&meta) {
        return Err(
            "Refusing CEP operation: target folder is a Windows reparse point/junction."
                .to_string(),
        );
    }
    if !meta.is_dir() {
        return Err(format!(
            "Refusing CEP operation: target '{}' is not a directory.",
            validated.display()
        ));
    }

    let folder_name = validated
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Target CEP path has no folder name.".to_string())?;
    let safe_folder = validate_cep_folder_name(folder_name)?;

    let canon_target = storage::canonicalize_existing_or_ancestor(&validated)?;
    for (scope, root) in allowed_roots {
        let Ok(root_meta) = fs::symlink_metadata(root) else {
            continue;
        };
        if panels::is_metadata_reparse_point(&root_meta) || !root_meta.is_dir() {
            continue;
        }
        let Ok(canon_root) = storage::canonicalize_existing_or_ancestor(root) else {
            continue;
        };
        if canon_target.parent() == Some(canon_root.as_path()) && canon_target != canon_root {
            return Ok((scope.clone(), canon_root, canon_target, safe_folder));
        }
    }

    Err("Target folder is not a verified direct child of an allowed Adobe CEP root.".to_string())
}

fn make_quarantine_id(folder_name: &str, now_unix: u64) -> String {
    let sanitized: String = folder_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(32)
        .collect();
    let trimmed = sanitized.trim_matches('.').trim_matches('_');
    let base = if trimmed.is_empty() || storage::is_windows_reserved_name(trimmed) {
        "cep_copy"
    } else {
        trimmed
    };
    let seq_seed = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!("q_{}_{}_{}", now_unix, seq_seed, base)
}

#[allow(clippy::too_many_arguments)]
fn quarantine_cep_internal<FCheck, FRemove>(
    allowed_roots: &[(String, PathBuf)],
    local_data_dir: &Path,
    target_path: &Path,
    device_binding_hash: Option<&str>,
    trusted_public_key_b64: Option<&str>,
    confirmed: bool,
    mut progress_cb: Option<ProgressCb<'_>>,
    root_writable_fn: FCheck,
    remove_source_fn: FRemove,
) -> Result<QuarantineActionResult, String>
where
    FCheck: Fn(&Path) -> bool,
    FRemove: Fn(&Path) -> Result<(), String>,
{
    if !confirmed {
        return Err(
            "Explicit user confirmation is required before quarantining a CEP extension folder."
                .to_string(),
        );
    }

    let local_data_validated =
        storage::validate_windows_local_path(&local_data_dir.to_string_lossy())?;
    let (scope, canon_root, canon_target, install_dir_name) =
        validate_direct_cep_child_target(allowed_roots, target_path)?;

    if !root_writable_fn(&canon_root) || !root_writable_fn(&canon_target) {
        return Err(format!(
            "Target {} CEP folder or root is not writable by the current user (grant write permission via UAC in Permissions first).",
            scope
        ));
    }

    // Read metadata accurately before copying; never treat tampered/wrong-device/untrusted as verified.
    let receipt_ver = verify_cep_receipt(
        &canon_target,
        Some(&local_data_validated),
        device_binding_hash,
        trusted_public_key_b64,
    );
    let csxs_manifest_path = canon_target.join("CSXS").join("manifest.xml");
    let parsed_csxs = fs::read_to_string(&csxs_manifest_path)
        .ok()
        .and_then(|xml| panels::parse_csxs_manifest(&xml).ok())
        .unwrap_or_default();
    let bundle_id = parsed_csxs
        .bundle_id
        .unwrap_or_else(|| install_dir_name.clone());
    let name = parsed_csxs
        .bundle_name
        .unwrap_or_else(|| install_dir_name.clone());
    let version = parsed_csxs.version.unwrap_or_else(|| "unknown".to_string());

    addons::notify_progress(
        &mut progress_cb,
        "Computing source file SHA-256 hashes...",
        15,
        None,
        None,
    );
    let src_hashes = collect_all_relative_hashes(&canon_target)?;
    let now_unix = unix_now();
    let mut quarantine_id = make_quarantine_id(&install_dir_name, now_unix);
    let q_root = quarantine_root_dir(&local_data_validated);
    if let Ok(m) = fs::symlink_metadata(&q_root) {
        if panels::is_metadata_reparse_point(&m) || !m.is_dir() {
            return Err("Quarantine storage root is a reparse point or non-directory.".to_string());
        }
    }
    fs::create_dir_all(&q_root)
        .map_err(|e| format!("Failed creating quarantine dir {}: {}", q_root.display(), e))?;

    let mut suffix = 1u32;
    while q_root.join(&quarantine_id).exists() {
        quarantine_id = format!("{}_{}", make_quarantine_id(&install_dir_name, now_unix), suffix);
        suffix += 1;
    }
    addons::validate_package_id(&quarantine_id)?;

    let staging_dir = q_root.join(format!(".staging-{}", quarantine_id));
    if staging_dir.exists() {
        let _ = fs::remove_dir_all(&staging_dir);
    }
    let staging_payload = staging_dir.join(QUARANTINE_PAYLOAD_DIRNAME);

    addons::notify_progress(
        &mut progress_cb,
        "Copying selected CEP copy into quarantine...",
        45,
        None,
        None,
    );
    if let Err(err) = copy_dir_recursive_no_symlinks(&canon_target, &staging_payload) {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(err);
    }

    addons::notify_progress(
        &mut progress_cb,
        "Verifying quarantine backup SHA-256 integrity...",
        70,
        None,
        None,
    );
    let backup_hashes = match collect_all_relative_hashes(&staging_payload) {
        Ok(h) => h,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(format!("Quarantine backup verification failed: {}", err));
        }
    };
    if backup_hashes != src_hashes {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(
            "Quarantine backup hash verification mismatch against source folder; original untouched."
                .to_string(),
        );
    }

    let metadata = QuarantineMetadata {
        schema_version: QUARANTINE_SCHEMA_VERSION,
        quarantine_id: quarantine_id.clone(),
        bundle_id: bundle_id.clone(),
        name,
        version,
        original_scope: scope.clone(),
        install_dir_name,
        original_path: canon_target.to_string_lossy().to_string(),
        receipt_status: receipt_ver.status,
        quarantined_at_unix: now_unix,
        file_hashes: backup_hashes,
    };
    let meta_json = serde_json::to_string_pretty(&metadata)
        .map_err(|e| format!("Failed serializing quarantine metadata: {}", e))?;
    if let Err(err) = fs::write(staging_dir.join(QUARANTINE_META_FILENAME), meta_json) {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(format!("Failed writing quarantine metadata: {}", err));
    }

    let final_q_dir = q_root.join(&quarantine_id);
    if let Err(err) = fs::rename(&staging_dir, &final_q_dir) {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(format!("Failed committing quarantine backup: {}", err));
    }

    // Revalidate source path right before mutation!
    let revalidated = validate_direct_cep_child_target(allowed_roots, target_path);
    if let Err(err) = revalidated {
        let _ = fs::remove_dir_all(&final_q_dir);
        return Err(format!(
            "Source folder changed or failed pre-removal revalidation: {}",
            err
        ));
    }
    let (_, _, reval_canon, _) = revalidated.unwrap();
    if reval_canon != canon_target {
        let _ = fs::remove_dir_all(&final_q_dir);
        return Err("Source canonical path changed between backup and removal.".to_string());
    }

    addons::notify_progress(
        &mut progress_cb,
        "Removing duplicated copy after verified backup...",
        88,
        None,
        None,
    );
    if let Err(rem_err) = remove_source_fn(&canon_target) {
        // Attempt safe rollback/consistency handling: never leave partial silent loss or report Ok.
        let orig_still_intact = canon_target.is_dir()
            && collect_all_relative_hashes(&canon_target)
                .map(|h| h == src_hashes)
                .unwrap_or(false);
        if orig_still_intact {
            // Original completely intact -> clean up redundant quarantine backup.
            let _ = fs::remove_dir_all(&final_q_dir);
            return Err(format!(
                "Failed removing source duplicate CEP folder (original remains completely intact): {}",
                rem_err
            ));
        }
        // Original partially deleted or altered -> attempt restoring intact copy from quarantine payload
        // or preserve verified quarantine backup explicitly on disk.
        let backup_payload = final_q_dir.join(QUARANTINE_PAYLOAD_DIRNAME);
        let rollback_stage = canon_root.join(format!(".fpm-partial-recover-{}", quarantine_id));
        if copy_dir_recursive_no_symlinks(&backup_payload, &rollback_stage).is_ok() {
            let _ = fs::remove_dir_all(&canon_target);
            if fs::rename(&rollback_stage, &canon_target).is_ok() {
                let _ = fs::remove_dir_all(&final_q_dir);
                return Err(format!(
                    "Partial removal failed ('{}'); restored original CEP folder cleanly from verified quarantine.",
                    rem_err
                ));
            }
            let _ = fs::remove_dir_all(&rollback_stage);
        }
        return Err(format!(
            "Partial removal failure ('{}'). Verified quarantine backup is preserved at {}.",
            rem_err,
            final_q_dir.display()
        ));
    }

    Ok(QuarantineActionResult {
        quarantine_id,
        bundle_id,
        original_path: canon_target.to_string_lossy().to_string(),
        original_scope: scope,
        file_count: src_hashes.len(),
        quarantine_dir: final_q_dir.to_string_lossy().to_string(),
        message: "Verified file hashes and moved duplicate CEP folder into recoverable quarantine."
            .to_string(),
    })
}

pub fn quarantine_cep_extension(
    allowed_roots: &[(String, PathBuf)],
    local_data_dir: &Path,
    target_path: &Path,
    device_binding_hash: Option<&str>,
    trusted_public_key_b64: Option<&str>,
    confirmed: bool,
    progress_cb: Option<ProgressCb<'_>>,
) -> Result<QuarantineActionResult, String> {
    quarantine_cep_internal(
        allowed_roots,
        local_data_dir,
        target_path,
        device_binding_hash,
        trusted_public_key_b64,
        confirmed,
        progress_cb,
        dir_writable_non_reparse,
        |p| {
            fs::remove_dir_all(p)
                .map_err(|e| format!("Failed removing CEP folder {}: {}", p.display(), e))
        },
    )
}

pub fn list_quarantined_ceps(local_data_dir: &Path) -> Vec<QuarantineEntrySummary> {
    let q_root = quarantine_root_dir(local_data_dir);
    let Ok(meta_root) = fs::symlink_metadata(&q_root) else {
        return Vec::new();
    };
    if panels::is_metadata_reparse_point(&meta_root) || !meta_root.is_dir() {
        return Vec::new();
    }

    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(&q_root) {
        for entry in rd.flatten() {
            let dir = entry.path();
            let dir_name = entry.file_name().to_string_lossy().to_string();
            if dir_name.starts_with('.') || addons::validate_package_id(&dir_name).is_err() {
                continue;
            }
            let Ok(d_meta) = fs::symlink_metadata(&dir) else {
                continue;
            };
            if panels::is_metadata_reparse_point(&d_meta) || !d_meta.is_dir() {
                continue;
            }
            let meta_path = dir.join(QUARANTINE_META_FILENAME);
            let payload_dir = dir.join(QUARANTINE_PAYLOAD_DIRNAME);
            let Ok(raw) = fs::read_to_string(&meta_path) else {
                continue;
            };
            let Ok(meta) = serde_json::from_str::<QuarantineMetadata>(raw.trim_start_matches('\u{feff}')) else {
                continue;
            };
            if meta.schema_version != QUARANTINE_SCHEMA_VERSION || meta.quarantine_id != dir_name {
                continue;
            }
            let integrity_ok = payload_dir.is_dir()
                && collect_all_relative_hashes(&payload_dir)
                    .map(|actual| actual == meta.file_hashes)
                    .unwrap_or(false);
            out.push(QuarantineEntrySummary {
                quarantine_id: meta.quarantine_id,
                bundle_id: meta.bundle_id,
                name: meta.name,
                version: meta.version,
                original_scope: meta.original_scope,
                install_dir_name: meta.install_dir_name,
                original_path: meta.original_path,
                receipt_status: meta.receipt_status,
                quarantined_at_unix: meta.quarantined_at_unix,
                file_count: meta.file_hashes.len(),
                integrity_ok,
            });
        }
    }
    out.sort_by(|a, b| b.quarantined_at_unix.cmp(&a.quarantined_at_unix));
    out
}

pub fn restore_quarantined_cep_in_roots(
    allowed_roots: &[(String, PathBuf)],
    local_data_dir: &Path,
    quarantine_id: &str,
    confirmed: bool,
    mut progress_cb: Option<ProgressCb<'_>>,
) -> Result<RestoreQuarantineResult, String> {
    restore_quarantined_cep_internal(
        allowed_roots,
        local_data_dir,
        quarantine_id,
        confirmed,
        &mut progress_cb,
        dir_writable_non_reparse,
    )
}

fn restore_quarantined_cep_internal<FCheck>(
    allowed_roots: &[(String, PathBuf)],
    local_data_dir: &Path,
    quarantine_id: &str,
    confirmed: bool,
    progress_cb: &mut Option<ProgressCb<'_>>,
    root_writable_fn: FCheck,
) -> Result<RestoreQuarantineResult, String>
where
    FCheck: Fn(&Path) -> bool,
{
    if !confirmed {
        return Err(
            "Explicit confirmation is required before restoring a quarantined CEP extension."
                .to_string(),
        );
    }

    let qid = quarantine_id.trim();
    addons::validate_package_id(qid)?;
    let local_data_validated =
        storage::validate_windows_local_path(&local_data_dir.to_string_lossy())?;
    let q_dir = quarantine_root_dir(&local_data_validated).join(qid);

    let q_meta_fs = fs::symlink_metadata(&q_dir)
        .map_err(|_| format!("Quarantine entry '{}' does not exist.", qid))?;
    if panels::is_metadata_reparse_point(&q_meta_fs) || !q_meta_fs.is_dir() {
        return Err("Quarantine entry is a reparse point or invalid directory.".to_string());
    }

    let meta_file = q_dir.join(QUARANTINE_META_FILENAME);
    let payload_dir = q_dir.join(QUARANTINE_PAYLOAD_DIRNAME);
    if !meta_file.is_file() || !payload_dir.is_dir() {
        return Err("Quarantine backup is incomplete (missing metadata or payload).".to_string());
    }
    let meta_file_fs = fs::symlink_metadata(&meta_file)
        .map_err(|e| format!("Failed inspecting metadata file: {}", e))?;
    let payload_fs = fs::symlink_metadata(&payload_dir)
        .map_err(|e| format!("Failed inspecting payload dir: {}", e))?;
    if panels::is_metadata_reparse_point(&meta_file_fs) || panels::is_metadata_reparse_point(&payload_fs) {
        return Err("Refusing restore: quarantine metadata or payload is a reparse point.".to_string());
    }

    let raw_meta = fs::read_to_string(&meta_file)
        .map_err(|e| format!("Failed reading quarantine_meta.json: {}", e))?;
    let meta: QuarantineMetadata =
        serde_json::from_str(raw_meta.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("Malformed quarantine_meta.json: {}", e))?;

    if meta.schema_version != QUARANTINE_SCHEMA_VERSION || meta.quarantine_id != qid {
        return Err("Quarantine metadata schema version or identifier mismatch.".to_string());
    }

    let folder = validate_cep_folder_name(&meta.install_dir_name)?;
    let _ = storage::validate_windows_local_path(&meta.original_path)?;

    let (_, target_root_raw) = allowed_roots
        .iter()
        .find(|(s, _)| s == &meta.original_scope)
        .ok_or_else(|| {
            format!(
                "Quarantine scope '{}' does not match any allowed Adobe CEP root.",
                meta.original_scope
            )
        })?;
    let target_root_valid =
        storage::validate_windows_local_path(&target_root_raw.to_string_lossy())?;
    let root_fs = fs::symlink_metadata(&target_root_valid).map_err(|_| {
        format!(
            "Target {} CEP root '{}' does not exist.",
            meta.original_scope,
            target_root_valid.display()
        )
    })?;
    if panels::is_metadata_reparse_point(&root_fs) || !root_fs.is_dir() {
        return Err("Target CEP root is a reparse point or not a directory.".to_string());
    }
    if !root_writable_fn(&target_root_valid) {
        return Err(format!(
            "Target {} CEP root '{}' is read-only for the current user.",
            meta.original_scope,
            target_root_valid.display()
        ));
    }
    let canon_root = storage::canonicalize_existing_or_ancestor(&target_root_valid)?;

    // Check canonical original_path consistency with root
    let expected_dest = canon_root.join(&folder);
    let expected_norm = expected_dest.to_string_lossy().to_ascii_lowercase();
    let recorded_norm = storage::strip_verbatim_disk_prefix(Path::new(&meta.original_path))?
        .to_string_lossy()
        .to_ascii_lowercase();
    if expected_norm != recorded_norm {
        return Err("Quarantine original_path does not match verified canonical CEP root.".to_string());
    }

    // Refuse occupied destination (never overwrite existing extension or reparse point).
    if fs::symlink_metadata(&expected_dest).is_ok() || expected_dest.exists() {
        return Err(format!(
            "Destination '{}' is already occupied; restore refuses to overwrite existing extensions.",
            expected_dest.display()
        ));
    }

    addons::notify_progress(
        progress_cb,
        "Verifying quarantine backup SHA-256 hashes before restore...",
        30,
        None,
        None,
    );
    let actual_payload_hashes = collect_all_relative_hashes(&payload_dir)?;
    if actual_payload_hashes != meta.file_hashes {
        return Err(
            "Quarantine backup integrity check failed (files missing or modified); refusing restore."
                .to_string(),
        );
    }

    let staging = canon_root.join(format!(".fpm-restore-{}", qid));
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    addons::notify_progress(
        progress_cb,
        "Restoring CEP extension to staging folder...",
        65,
        None,
        None,
    );
    if let Err(err) = copy_dir_recursive_no_symlinks(&payload_dir, &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }

    let staged_hashes = match collect_all_relative_hashes(&staging) {
        Ok(h) => h,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(err);
        }
    };
    if staged_hashes != meta.file_hashes {
        let _ = fs::remove_dir_all(&staging);
        return Err("Staged restore verification hash mismatch; aborted cleanly.".to_string());
    }

    // Revalidate root and unoccupied destination immediately before rename
    if fs::symlink_metadata(&expected_dest).is_ok() || expected_dest.exists() {
        let _ = fs::remove_dir_all(&staging);
        return Err("Destination became occupied before final restore commit.".to_string());
    }
    let root_recheck = fs::symlink_metadata(&canon_root)
        .map(|m| !panels::is_metadata_reparse_point(&m) && m.is_dir())
        .unwrap_or(false);
    if !root_recheck || !root_writable_fn(&canon_root) {
        let _ = fs::remove_dir_all(&staging);
        return Err("Target CEP root failed pre-commit writability/reparse revalidation.".to_string());
    }

    fs::rename(&staging, &expected_dest).map_err(|e| {
        let _ = fs::remove_dir_all(&staging);
        format!("Failed committing restored extension {}: {}", expected_dest.display(), e)
    })?;

    let post_hashes = collect_all_relative_hashes(&expected_dest)?;
    if post_hashes != meta.file_hashes {
        return Err("Post-restore file verification mismatch; manual inspection required.".to_string());
    }

    let _ = fs::remove_dir_all(&q_dir);

    Ok(RestoreQuarantineResult {
        quarantine_id: qid.to_string(),
        bundle_id: meta.bundle_id,
        restored_path: expected_dest.to_string_lossy().to_string(),
        scope: meta.original_scope,
        file_count: meta.file_hashes.len(),
        message: "Restored quarantined CEP extension and verified all file hashes.".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::addons::PackageManifest;
    use crate::crypto_p256::test_support::EphemeralP256TestKey;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn build_cep_fpmpkg_zip(
        path: &Path,
        product_id: &str,
        bundle_id: &str,
        version: &str,
        kp: Option<&EphemeralP256TestKey>,
    ) -> (String, Option<String>) {
        let f = File::create(path).unwrap();
        let mut w = zip::ZipWriter::new(f);
        let opts = SimpleFileOptions::default();

        let manifest = PackageManifest {
            id: product_id.to_string(),
            name: "Clean Room Panel".to_string(),
            version: version.to_string(),
            description: "Test CEP".to_string(),
            kind: "cep-panel".to_string(),
            host: Some("After Effects".to_string()),
            entry_point: Some("client/index.html".to_string()),
            bundle_id: Some(bundle_id.to_string()),
            install_dir_name: Some(bundle_id.to_string()),
            format: Some(CLEAN_ROOM_PACKAGE_FORMAT.to_string()),
        };
        w.start_file("manifest.json", opts).unwrap();
        w.write_all(serde_json::to_string_pretty(&manifest).unwrap().as_bytes())
            .unwrap();

        let csxs = format!(
            r#"<ExtensionManifest ExtensionBundleId="{}" ExtensionBundleVersion="{}" ExtensionBundleName="Clean Room Panel"><ExecutionEnvironment><HostList><Host Name="AEFT" Version="1.0"/></HostList></ExecutionEnvironment></ExtensionManifest>"#,
            bundle_id, version
        );
        w.start_file("CSXS/manifest.xml", opts).unwrap();
        w.write_all(csxs.as_bytes()).unwrap();

        w.start_file("client/index.html", opts).unwrap();
        w.write_all(format!("<html>v{}</html>", version).as_bytes())
            .unwrap();
        w.finish().unwrap();

        let sha = addons::compute_file_sha256(path).unwrap();
        let sig = kp.map(|k| {
            let msg = canonical_package_sig_message(product_id, version, bundle_id, &sha);
            k.sign(msg.as_bytes())
        });
        (sha, sig)
    }

    #[test]
    fn deploys_verifies_receipt_rolls_back_and_uninstalls_managed_cep() {
        let base = std::env::temp_dir().join(format!("fpm_cep_deploy_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let cep_root = base.join("cep_user");
        let local_data = base.join("local_data");
        let z1 = base.join("v1.fpmpkg.zip");
        let z2 = base.join("v2.fpmpkg.zip");
        fs::create_dir_all(&base).unwrap();

        let kp = EphemeralP256TestKey::generate();
        let dev_hash = "d".repeat(64);
        let pid = "cep-sample-panel";
        let bid = "com.independent.samplepanel";

        let (sha1, sig1) = build_cep_fpmpkg_zip(&z1, pid, bid, "1.0.0", Some(&kp));
        let (sha2, sig2) = build_cep_fpmpkg_zip(&z2, pid, bid, "1.2.0", Some(&kp));

        // Unconfirmed deploy fails closed
        assert!(deploy_cep_package_to_root(
            &cep_root,
            "user",
            &local_data,
            &z1,
            Some(&sha1),
            sig1.as_deref(),
            Some(&kp.public_spki_b64),
            &dev_hash,
            false,
            None,
        )
        .is_err());

        // Deploy v1.0.0
        let d1 = deploy_cep_package_to_root(
            &cep_root,
            "user",
            &local_data,
            &z1,
            Some(&sha1),
            sig1.as_deref(),
            Some(&kp.public_spki_b64),
            &dev_hash,
            true,
            None,
        )
        .expect("deploy v1");
        assert_eq!(d1.version, "1.0.0");
        assert_eq!(d1.receipt_status, "verified");
        assert!(!d1.rollback_created);

        // Deploy v1.2.0 (creates rollback snapshot of v1.0.0)
        let d2 = deploy_cep_package_to_root(
            &cep_root,
            "user",
            &local_data,
            &z2,
            Some(&sha2),
            sig2.as_deref(),
            Some(&kp.public_spki_b64),
            &dev_hash,
            true,
            None,
        )
        .expect("deploy v2");
        assert_eq!(d2.version, "1.2.0");
        assert!(d2.rollback_created);

        // File tampering breaks receipt verification and blocks rollback/uninstall
        let client_file = PathBuf::from(&d2.install_path).join("client").join("index.html");
        let original_html = fs::read(&client_file).unwrap();
        fs::write(&client_file, b"TAMPERED").unwrap();
        let tampered = verify_cep_receipt(
            Path::new(&d2.install_path),
            Some(&local_data),
            Some(&dev_hash),
            Some(&kp.public_spki_b64),
        );
        assert_eq!(tampered.status, "tampered");
        assert!(!tampered.valid_for_management);
        assert!(rollback_cep_in_root(
            &cep_root,
            "user",
            &local_data,
            bid,
            pid,
            &dev_hash,
            Some(&kp.public_spki_b64),
            true,
        )
        .is_err());

        // Restore valid file & perform confirmed rollback to v1.0.0
        fs::write(&client_file, &original_html).unwrap();
        let rb = rollback_cep_in_root(
            &cep_root,
            "user",
            &local_data,
            bid,
            pid,
            &dev_hash,
            Some(&kp.public_spki_b64),
            true,
        )
        .expect("rollback to v1.0.0");
        assert_eq!(rb.version, "1.0.0");
        assert_eq!(rb.receipt_status, "verified");

        // Uninstall rejects unmanaged third-party panel without .fpm_receipt.json
        let unmanaged = cep_root.join("com.thirdparty.panel");
        fs::create_dir_all(unmanaged.join("CSXS")).unwrap();
        let roots = vec![("user".to_string(), cep_root.clone())];
        assert!(uninstall_managed_cep_dir(
            &roots,
            &unmanaged,
            Some(&dev_hash),
            Some(&kp.public_spki_b64),
            true
        )
        .is_err());
        assert!(unmanaged.is_dir());

        // Uninstall rejects path outside CEP roots even if confirmed
        let outside = base.join("outside_dir");
        fs::create_dir_all(&outside).unwrap();
        assert!(uninstall_managed_cep_dir(
            &roots,
            &outside,
            Some(&dev_hash),
            Some(&kp.public_spki_b64),
            true
        )
        .is_err());

        // Confirmed uninstall of managed panel with valid receipt succeeds
        let uninst = uninstall_managed_cep_dir(
            &roots,
            Path::new(&rb.install_path),
            Some(&dev_hash),
            Some(&kp.public_spki_b64),
            true,
        )
        .expect("uninstall managed cep");
        assert!(uninst.removed);
        assert!(!Path::new(&rb.install_path).exists());

        let _ = fs::remove_dir_all(&base);
    }

    fn create_unmanaged_cep(dir: &Path, bundle_id: &str, name: &str, version: &str) {
        fs::create_dir_all(dir.join("CSXS")).unwrap();
        fs::create_dir_all(dir.join("client")).unwrap();
        fs::write(
            dir.join("CSXS").join("manifest.xml"),
            format!(
                r#"<ExtensionManifest ExtensionBundleId="{}" ExtensionBundleVersion="{}" ExtensionBundleName="{}"><ExecutionEnvironment><HostList><Host Name="AEFT" Version="1.0"/></HostList></ExecutionEnvironment></ExtensionManifest>"#,
                bundle_id, version, name
            ),
        )
        .unwrap();
        fs::write(
            dir.join("client").join("index.html"),
            format!("<html><body>{} v{}</body></html>", name, version),
        )
        .unwrap();
    }

    #[test]
    fn duplicate_detection_across_roots_excludes_backups_and_preserves_metadata() {
        let base = std::env::temp_dir().join(format!("fpm_dup_grp_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let user_root = base.join("user_cep");
        let shared_root = base.join("shared_cep");
        let local_data = base.join("local_data");

        create_unmanaged_cep(
            &user_root.join("com.third.panel"),
            "com.third.panel",
            "Third Panel",
            "1.0.0",
        );
        create_unmanaged_cep(
            &shared_root.join("com.third.panel"),
            "com.third.panel",
            "Third Panel",
            "2.0.0",
        );
        // Excluded backup folders must not trigger duplicate group
        create_unmanaged_cep(
            &user_root.join("com.unique.panel.bak"),
            "com.unique.panel",
            "Unique Bak",
            "0.9.0",
        );
        create_unmanaged_cep(
            &user_root.join("com.unique.panel.old"),
            "com.unique.panel",
            "Unique Old",
            "0.8.0",
        );
        create_unmanaged_cep(
            &user_root.join("com.unique.panel.backup"),
            "com.unique.panel",
            "Unique Backup",
            "0.7.0",
        );
        create_unmanaged_cep(
            &user_root.join("com.unique.panel"),
            "com.unique.panel",
            "Unique Active",
            "1.0.0",
        );

        let roots = vec![
            ("user".to_string(), user_root.clone()),
            ("shared".to_string(), shared_root.clone()),
        ];
        let (scanned, root_infos) =
            panels::scan_cep_roots_with_receipts(&roots, Some(&local_data), None, None);
        let groups = find_duplicate_cep_groups(&scanned, &root_infos);

        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].bundle_id, "com.third.panel");
        assert_eq!(groups[0].copies.len(), 2);
        let user_copy = groups[0].copies.iter().find(|c| c.scope == "user").unwrap();
        let shared_copy = groups[0].copies.iter().find(|c| c.scope == "shared").unwrap();
        assert_eq!(user_copy.version, "1.0.0");
        assert_eq!(shared_copy.version, "2.0.0");
        assert_eq!(user_copy.receipt_status, "unverified");
        assert!(user_copy.writable);
        assert!(!user_copy.is_reparse_point);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn quarantine_and_restore_enforce_confirmation_path_safety_and_junction_rejection() {
        let base = std::env::temp_dir().join(format!("fpm_q_sec_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let user_root = base.join("user_cep");
        let shared_root = base.join("shared_cep");
        let local_data = base.join("local_data");
        let outside_dir = base.join("outside_folder");
        let junc_target = base.join("junction_target");

        fs::create_dir_all(&user_root).unwrap();
        fs::create_dir_all(&shared_root).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();
        create_unmanaged_cep(&junc_target, "com.junc.dup", "Junction Dup", "1.0.0");
        create_unmanaged_cep(&user_root.join("com.third.dup"), "com.third.dup", "Dup", "1.0.0");
        create_unmanaged_cep(&shared_root.join("com.third.dup"), "com.third.dup", "Dup", "1.1.0");

        let roots = vec![
            ("user".to_string(), user_root.clone()),
            ("shared".to_string(), shared_root.clone()),
        ];

        // Unconfirmed quarantine fails closed
        assert!(quarantine_cep_extension(
            &roots,
            &local_data,
            &user_root.join("com.third.dup"),
            None,
            None,
            false,
            None,
        )
        .is_err());

        // Traversal / UNC / reserved device names / outside-root targets all fail closed even when confirmed
        for bad in [
            outside_dir,
            PathBuf::from("\\\\server\\share\\cep"),
            PathBuf::from("\\\\.\\C:\\Temp"),
            user_root.join("..").join("outside_folder"),
            user_root.join("CON"),
        ] {
            assert!(
                quarantine_cep_extension(&roots, &local_data, &bad, None, None, true, None)
                    .is_err(),
                "expected quarantine to reject '{}'",
                bad.display()
            );
        }

        // NTFS junction inside CEP root is rejected
        let junction_path = user_root.join("com.junc.dup");
        let cmd_exe = storage::resolve_system_executable("cmd").unwrap();
        let st = std::process::Command::new(cmd_exe)
            .args([
                "/C",
                "mklink",
                "/J",
                &junction_path.to_string_lossy(),
                &junc_target.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(st.success());
        assert!(quarantine_cep_extension(
            &roots,
            &local_data,
            &junction_path,
            None,
            None,
            true,
            None,
        )
        .is_err());
        let _ = fs::remove_dir(&junction_path);

        // Quarantining user copy resolves duplicates on re-scan cleanly
        let q_res = quarantine_cep_extension(
            &roots,
            &local_data,
            &user_root.join("com.third.dup"),
            None,
            None,
            true,
            None,
        )
        .expect("confirmed quarantine user copy");
        assert!(!user_root.join("com.third.dup").exists());
        assert!(shared_root.join("com.third.dup").exists());

        let (post_q_panels, post_q_roots) =
            panels::scan_cep_roots_with_receipts(&roots, Some(&local_data), None, None);
        assert_eq!(find_duplicate_cep_groups(&post_q_panels, &post_q_roots).len(), 0);

        let entries = list_quarantined_ceps(&local_data);
        assert_eq!(entries.len(), 1);
        assert!(entries[0].integrity_ok);
        assert_eq!(entries[0].receipt_status, "unverified");

        // Unconfirmed restore fails closed
        assert!(
            restore_quarantined_cep_in_roots(&roots, &local_data, &q_res.quarantine_id, false, None)
                .is_err()
        );

        // Tampering quarantine backup file fails restore closed
        let payload_html = PathBuf::from(&q_res.quarantine_dir)
            .join(QUARANTINE_PAYLOAD_DIRNAME)
            .join("client")
            .join("index.html");
        let orig_html = fs::read(&payload_html).unwrap();
        fs::write(&payload_html, b"TAMPERED_BACKUP").unwrap();
        assert!(!list_quarantined_ceps(&local_data)[0].integrity_ok);
        assert!(
            restore_quarantined_cep_in_roots(&roots, &local_data, &q_res.quarantine_id, true, None)
                .is_err()
        );
        fs::write(&payload_html, &orig_html).unwrap();

        // Restore rejects occupied destination (never overwrites)
        create_unmanaged_cep(
            &user_root.join("com.third.dup"),
            "com.third.dup",
            "Existing Occupying Folder",
            "9.9.9",
        );
        assert!(
            restore_quarantined_cep_in_roots(&roots, &local_data, &q_res.quarantine_id, true, None)
                .is_err()
        );
        fs::remove_dir_all(user_root.join("com.third.dup")).unwrap();

        // Successful confirmed restore restores exact folder & duplicate re-scan detects 1 group again
        let rest_res =
            restore_quarantined_cep_in_roots(&roots, &local_data, &q_res.quarantine_id, true, None)
                .expect("restore quarantined copy");
        assert!(Path::new(&rest_res.restored_path).is_dir());
        assert!(list_quarantined_ceps(&local_data).is_empty());

        let (post_r_panels, post_r_roots) =
            panels::scan_cep_roots_with_receipts(&roots, Some(&local_data), None, None);
        assert_eq!(find_duplicate_cep_groups(&post_r_panels, &post_r_roots).len(), 1);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn quarantine_handles_managed_readonly_shared_and_partial_failure_recovery() {
        let base = std::env::temp_dir().join(format!("fpm_q_edge_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let user_root = base.join("user_cep");
        let shared_root = base.join("shared_cep");
        let local_data = base.join("local_data");
        fs::create_dir_all(&shared_root).unwrap();

        let kp = EphemeralP256TestKey::generate();
        let dev_hash = "e".repeat(64);
        let pid = "cep-sample-panel";
        let bid = "com.independent.samplepanel";
        let zip_path = base.join("pkg.fpmpkg.zip");
        let (sha, sig) = build_cep_fpmpkg_zip(&zip_path, pid, bid, "1.0.0", Some(&kp));

        let d = deploy_cep_package_to_root(
            &user_root,
            "user",
            &local_data,
            &zip_path,
            Some(&sha),
            sig.as_deref(),
            Some(&kp.public_spki_b64),
            &dev_hash,
            true,
            None,
        )
        .unwrap();
        let managed_dir = PathBuf::from(&d.install_path);
        create_unmanaged_cep(&shared_root.join(bid), bid, "Shared Copy", "1.0.0");

        let roots = vec![
            ("user".to_string(), user_root.clone()),
            ("shared".to_string(), shared_root.clone()),
        ];

        // Read-only Shared CEP root fails closed before any mutation
        let ro_res = quarantine_cep_internal(
            &roots,
            &local_data,
            &shared_root.join(bid),
            Some(&dev_hash),
            Some(&kp.public_spki_b64),
            true,
            None,
            |_| false,
            |_| panic!("should not attempt removal on read-only root"),
        );
        assert!(ro_res.is_err());
        assert!(shared_root.join(bid).is_dir());

        // Partial delete failure during quarantine restores original or returns explicit Err (never Ok)
        let partial_res = quarantine_cep_internal(
            &roots,
            &local_data,
            &managed_dir,
            Some(&dev_hash),
            Some(&kp.public_spki_b64),
            true,
            None,
            dir_writable_non_reparse,
            |dir| {
                // Simulate deleting one file then failing mid-delete
                let _ = fs::remove_file(dir.join("client").join("index.html"));
                Err("Simulated sharing violation mid-delete".to_string())
            },
        );
        assert!(partial_res.is_err());
        // Recovery restored original client/index.html cleanly with valid receipt
        assert!(managed_dir.join("client").join("index.html").is_file());
        let after_partial = verify_cep_receipt(
            &managed_dir,
            Some(&local_data),
            Some(&dev_hash),
            Some(&kp.public_spki_b64),
        );
        assert_eq!(after_partial.status, "verified");

        // Confirmed quarantine of valid managed copy preserves verified receipt status cleanly
        let ok_q = quarantine_cep_extension(
            &roots,
            &local_data,
            &managed_dir,
            Some(&dev_hash),
            Some(&kp.public_spki_b64),
            true,
            None,
        )
        .expect("managed quarantine ok");
        let list = list_quarantined_ceps(&local_data);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].receipt_status, "verified");
        assert!(list[0].integrity_ok);
        assert!(!managed_dir.exists());

        // Restore verified managed copy and confirm receipt still verifies
        let _ =
            restore_quarantined_cep_in_roots(&roots, &local_data, &ok_q.quarantine_id, true, None)
                .expect("restore managed ok");
        let after_restore = verify_cep_receipt(
            &managed_dir,
            Some(&local_data),
            Some(&dev_hash),
            Some(&kp.public_spki_b64),
        );
        assert_eq!(after_restore.status, "verified");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_unsupported_extension_flexbundle_and_empty_zip_on_deploy() {
        let base = std::env::temp_dir().join(format!("fpm_cep_ext_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let cep_root = base.join("cep_user");
        let local_data = base.join("local_data");
        fs::create_dir_all(&base).unwrap();

        let dev_hash = "e".repeat(64);
        let flexbundle = base.join("panel.flexbundle");
        let exe_file = base.join("panel.exe");
        let empty_zip = base.join("empty.zip");
        fs::write(&flexbundle, b"FXB2placeholder").unwrap();
        fs::write(&exe_file, b"MZfake").unwrap();
        fs::write(&empty_zip, b"").unwrap();

        let err_fxb = deploy_cep_package_to_root(
            &cep_root,
            "user",
            &local_data,
            &flexbundle,
            None,
            None,
            None,
            &dev_hash,
            true,
            None,
        )
        .unwrap_err();
        assert!(err_fxb.contains(".flexbundle"));

        let err_exe = deploy_cep_package_to_root(
            &cep_root,
            "user",
            &local_data,
            &exe_file,
            None,
            None,
            None,
            &dev_hash,
            true,
            None,
        )
        .unwrap_err();
        assert!(err_exe.contains("Unsupported CEP package extension"));

        let err_empty = deploy_cep_package_to_root(
            &cep_root,
            "user",
            &local_data,
            &empty_zip,
            None,
            None,
            None,
            &dev_hash,
            true,
            None,
        )
        .unwrap_err();
        assert!(err_empty.contains("empty"));

        assert!(validate_cep_zip_archive_path_and_size(Path::new("C:\\a\\p.fpmpkg.zip"), 1024).is_ok());
        assert!(validate_cep_zip_archive_path_and_size(
            Path::new("C:\\a\\huge.zip"),
            MAX_ZIP_UNCOMPRESSED_BYTES + 1
        )
        .is_err());

        let _ = fs::remove_dir_all(&base);
    }
}

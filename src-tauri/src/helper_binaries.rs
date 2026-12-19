use crate::model_manager::{
    sanitize_model_log_text, HttpStreamTransport, IntegrityMode, ModelAvailability,
    ModelDownloadConfig, ModelLogCb, ModelMetadataStatus, ModelProgressCb, ModelProvenance,
};
use crate::native_plugins::BinaryAuthenticityStatus;
use crate::panels::is_metadata_reparse_point;
use crate::python_environment::{
    check_ancestors_and_self_reparse_free, check_existing_tree_reparse_free, compute_file_sha256,
    ensure_inside_managed_root_for, next_staging_seq, remove_dir_no_follow,
    resolve_windows_local_appdata, unix_now, validate_managed_root_for, ManagedResourceLock,
    APP_IDENTIFIER,
};
use crate::python_manager::run_bounded_command_with_timeout;
use crate::remote_acquisition::{
    self, acquire_local_with_signed_manifest_in_root,
    acquire_with_signed_manifest_and_transport_in_root, parse_signed_manifest_json,
    production_acquisition_policy_status, AcquisitionError, AcquisitionErrorKind,
    AcquisitionTransferRequest, AddonSubsystem, ProductionAcquisitionPolicyStatus,
    SignedAddonArtifactManifest, VerifiedAcquisitionResult, SIGNED_MANIFEST_FORMAT,
    SIGNED_MANIFEST_SIGNATURE_ALG,
};
use crate::storage::{inspect_pe_file_readonly, is_windows_reserved_name};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

pub const HELPER_BINARY_CATALOG_SCHEMA_VERSION: u32 = 1;
pub const HELPER_RECEIPT_SCHEMA_VERSION: u32 = 1;
pub const HELPER_RECEIPT_FORMAT: &str = "fpm-helper-receipt-v1";
pub const HELPER_RECEIPT_FILENAME: &str = ".fpm_helper_receipt.json";
pub const HELPER_ROLLBACK_SUBDIR: &str = ".rollback";
pub const HELPER_ACQ_STAGE_SUBDIR: &str = ".acq_stage";
const MAX_HELPER_RECEIPT_BYTES: u64 = 128 * 1024;
pub const TOOLS_DIRNAME: &str = "tools";
pub const MAX_HELPER_HASH_BYTES: u64 = 512 * 1024 * 1024;
pub const DEFAULT_HELPER_PROBE_TIMEOUT_MS: u64 = 3_000;
pub const MIN_HELPER_PROBE_TIMEOUT_MS: u64 = 100;
pub const MAX_HELPER_PROBE_TIMEOUT_MS: u64 = 15_000;
const MAX_VERSION_SUMMARY_CHARS: usize = 120;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HelperBinaryInstallState {
    NotInstalled,
    InstalledVerified,
    InstalledUnverified,
    InstalledInvalidBinary,
    ProbeTimedOut,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct HelperBinaryReceipt {
    pub schema_version: u32,
    pub format: String,
    pub helper_id: String,
    pub executable_name: String,
    pub version: String,
    pub payload_sha256: String,
    pub target_file_sha256: String,
    pub sanitized_source_url: String,
    pub manifest_format: String,
    pub manifest_algorithm: String,
    pub manifest_key_id: String,
    pub manifest_signature_verified: bool,
    pub authenticode_verified: bool,
    pub promoted_at_unix: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HelperOperationError {
    pub code: String,
    pub message: String,
    pub hint: Option<String>,
}

impl fmt::Display for HelperOperationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl HelperOperationError {
    pub fn new(
        code: impl Into<String>,
        message: impl Into<String>,
        hint: Option<String>,
    ) -> Self {
        Self {
            code: code.into(),
            message: sanitize_model_log_text(&message.into()),
            hint: hint.map(|h| sanitize_model_log_text(&h)),
        }
    }

    pub fn from_acquisition(err: AcquisitionError) -> Self {
        let code = match err.kind {
            AcquisitionErrorKind::DownloadUnavailable => "download_unavailable",
            AcquisitionErrorKind::InvalidManifest => "invalid_manifest",
            AcquisitionErrorKind::InvalidSignature => "invalid_signature",
            AcquisitionErrorKind::UnsupportedPlatform => "unsupported_platform",
            AcquisitionErrorKind::ValidationRejected => "invalid_input",
            AcquisitionErrorKind::LockContended => "lock_contended",
            AcquisitionErrorKind::InsufficientDiskSpace => "insufficient_disk_space",
            AcquisitionErrorKind::RedirectRejected => "redirect_rejected",
            AcquisitionErrorKind::HttpError(_) | AcquisitionErrorKind::NetworkError => {
                "network_error"
            }
            AcquisitionErrorKind::SizeMismatch => "size_mismatch",
            AcquisitionErrorKind::IntegrityMismatch => "integrity_mismatch",
            AcquisitionErrorKind::InvalidArchive => "invalid_archive",
            AcquisitionErrorKind::InvalidBinary => "invalid_binary",
            AcquisitionErrorKind::Cancelled => "operation_cancelled",
            AcquisitionErrorKind::TimedOut => "operation_timed_out",
            AcquisitionErrorKind::PromotionFailed => "promotion_failed",
        };
        let hint = match err.kind {
            AcquisitionErrorKind::DownloadUnavailable => Some(
                "Helper binary downloads require configured trusted ECDSA P-256 public key, approved HTTPS hosts, and signed FPM-MANIFEST-V1 release metadata."
                    .to_string(),
            ),
            AcquisitionErrorKind::IntegrityMismatch => Some(
                "Downloaded file digest did not match signed manifest SHA-256; staging was cleaned up."
                    .to_string(),
            ),
            _ => None,
        };
        Self::new(code, err.message, hint)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HelperBinaryCatalogEntry {
    pub id: &'static str,
    pub slug: &'static str,
    pub display_name: &'static str,
    pub executable_name: &'static str,
    pub version_args: &'static [&'static str],
    pub feature_relationship: &'static str,
    pub expected_version: Option<&'static str>,
    pub expected_size_bytes: Option<u64>,
    pub expected_sha256: Option<&'static str>,
    pub source_url: Option<&'static str>,
    pub provenance: ModelProvenance,
    pub metadata_status: ModelMetadataStatus,
    pub integrity_mode: IntegrityMode,
    pub availability: ModelAvailability,
    pub publisher_authenticity_verified: bool,
    pub notes: &'static str,
}

pub const HELPER_BINARY_CATALOG: [HelperBinaryCatalogEntry; 3] = [
    HelperBinaryCatalogEntry {
        id: "bin:ffmpeg",
        slug: "ffmpeg",
        display_name: "FFmpeg",
        executable_name: "ffmpeg.exe",
        version_args: &["-version"],
        feature_relationship: "Audio extraction for Auto Captions and post-download transcode",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name ffmpeg.exe confirmed; pinned clean-room URL, version, size, and SHA-256 digest remain unresolved.",
    },
    HelperBinaryCatalogEntry {
        id: "bin:yt-dlp",
        slug: "yt-dlp",
        display_name: "yt-dlp",
        executable_name: "yt-dlp.exe",
        version_args: &["--version"],
        feature_relationship: "Media downloader behind Editor / Reference tab",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name yt-dlp.exe confirmed; floating latest URLs are disallowed without pinned release digest/signed manifest.",
    },
    HelperBinaryCatalogEntry {
        id: "bin:deno",
        slug: "deno",
        display_name: "Deno",
        executable_name: "deno.exe",
        version_args: &["--version"],
        feature_relationship: "JavaScript runtime required by yt-dlp for YouTube extraction",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name deno.exe confirmed; floating latest archive URLs are disallowed without pinned release digest/signed manifest.",
    },
];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HelperBinaryDiscoveryStatus {
    pub helper_id: String,
    pub display_name: String,
    pub executable_name: String,
    pub feature_relationship: String,
    pub install_state: HelperBinaryInstallState,
    pub installed: bool,
    pub install_path: Option<String>,
    pub detected_version_output: Option<String>,
    pub installed_version: Option<String>,
    pub latest_verified_version: Option<String>,
    pub update_available: bool,
    pub rollback_available: bool,
    pub blocked_reason: Option<String>,
    pub install_allowed: bool,
    pub update_allowed: bool,
    pub remove_allowed: bool,
    pub probe_exit_code: Option<i32>,
    pub probe_timed_out: bool,
    pub size_bytes: Option<u64>,
    pub sha256: Option<String>,
    pub authenticity_status: Option<BinaryAuthenticityStatus>,
    pub publisher_authenticity_verified: bool,
    pub receipt: Option<HelperBinaryReceipt>,
    pub availability: ModelAvailability,
    pub provenance: ModelProvenance,
    pub diagnostic_note: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HelperBinariesScanReport {
    pub schema_version: u32,
    pub tools_root: String,
    pub root_exists: bool,
    pub probe_timeout_ms: u64,
    pub acquisition_policy: ProductionAcquisitionPolicyStatus,
    pub helpers: Vec<HelperBinaryDiscoveryStatus>,
    pub scan_warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HelperProvisionResult {
    pub operation_id: String,
    pub helper_id: String,
    pub action: String,
    pub previous_version: Option<String>,
    pub installed_version: String,
    pub rollback_preserved: bool,
    pub status: HelperBinaryDiscoveryStatus,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HelperRemoveResult {
    pub helper_id: String,
    pub removed: bool,
    pub rollback_cleared: bool,
    pub status: HelperBinaryDiscoveryStatus,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct HelperRollbackResult {
    pub helper_id: String,
    pub restored_version: String,
    pub status: HelperBinaryDiscoveryStatus,
    pub message: String,
}

pub fn list_helper_binary_catalog() -> &'static [HelperBinaryCatalogEntry] {
    &HELPER_BINARY_CATALOG
}

pub fn validate_helper_binary_id(raw_id: &str) -> Result<String, String> {
    let trimmed = raw_id.trim();
    if trimmed != raw_id || trimmed.is_empty() {
        return Err("Helper binary identifier cannot be empty or padded with whitespace.".to_string());
    }
    if trimmed.contains("..") || trimmed.contains('\\') || trimmed.contains('/') {
        return Err("Helper binary identifier contains disallowed path characters.".to_string());
    }
    if HELPER_BINARY_CATALOG.iter().any(|e| e.id == trimmed) {
        Ok(trimmed.to_string())
    } else {
        Err(format!(
            "Unknown helper binary identifier '{}': rejected by Milestone 6 allowlist.",
            trimmed
        ))
    }
}

pub fn lookup_helper_binary(helper_id: &str) -> Result<&'static HelperBinaryCatalogEntry, String> {
    let id = validate_helper_binary_id(helper_id)?;
    HELPER_BINARY_CATALOG
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| format!("Unknown helper binary '{}'.", id))
}

pub fn validate_helper_binary_catalog_entries(
    entries: &[HelperBinaryCatalogEntry],
) -> Result<(), String> {
    let mut seen_ids = HashSet::new();
    let mut seen_exes = HashSet::new();

    for entry in entries {
        if !entry.id.starts_with("bin:") || entry.id.contains("..") || entry.id.contains('/') || entry.id.contains('\\') {
            return Err(format!("Helper binary '{}' has invalid ID format.", entry.id));
        }
        if !seen_ids.insert(entry.id.to_ascii_lowercase()) {
            return Err(format!("Duplicate helper binary ID '{}'.", entry.id));
        }
        let exe = entry.executable_name.trim();
        if exe.is_empty()
            || exe.contains('\\')
            || exe.contains('/')
            || exe.contains("..")
            || !exe.to_ascii_lowercase().ends_with(".exe")
            || is_windows_reserved_name(exe)
        {
            return Err(format!(
                "Helper binary '{}' declares unsafe executable name '{}'.",
                entry.id, entry.executable_name
            ));
        }
        if !seen_exes.insert(exe.to_ascii_lowercase()) {
            return Err(format!(
                "Duplicate helper executable '{}' in catalog.",
                exe
            ));
        }
        if entry.version_args.is_empty() {
            return Err(format!(
                "Helper binary '{}' must define fixed read-only version arguments.",
                entry.id
            ));
        }
        if (entry.expected_sha256.is_none() || entry.source_url.is_none())
            && (entry.publisher_authenticity_verified
                || entry.provenance == ModelProvenance::VerifiedTrusted
                || entry.metadata_status == ModelMetadataStatus::Verified
                || entry.availability == ModelAvailability::VerifiedSourceReady)
        {
            return Err(format!(
                "Helper binary '{}' claims verified provenance or availability without verified source/checksum.",
                entry.id
            ));
        }
    }
    Ok(())
}

pub fn default_managed_tools_root() -> Result<PathBuf, String> {
    let local_appdata = resolve_windows_local_appdata()?;
    Ok(local_appdata.join(APP_IDENTIFIER).join(TOOLS_DIRNAME))
}

fn sanitize_probe_version_line(raw_stdout: &str, raw_stderr: &str) -> Option<String> {
    let line = raw_stdout
        .lines()
        .chain(raw_stderr.lines())
        .map(str::trim)
        .find(|l| !l.is_empty())?;
    let sanitized = sanitize_model_log_text(line);
    let truncated: String = sanitized.chars().take(MAX_VERSION_SUMMARY_CHARS).collect();
    let final_str = truncated.trim();
    if final_str.is_empty() {
        None
    } else {
        Some(final_str.to_string())
    }
}

fn find_allowlisted_helper_path(
    canon_root: &Path,
    entry: &HelperBinaryCatalogEntry,
) -> Result<Option<PathBuf>, String> {
    let candidates = [
        canon_root.join(entry.executable_name),
        canon_root.join(entry.slug).join(entry.executable_name),
    ];

    for cand in candidates {
        if !cand.exists() {
            continue;
        }
        let canon = ensure_inside_managed_root_for(canon_root, &cand, "helper binary")?;
        let meta = fs::symlink_metadata(&canon).map_err(|e| {
            format!(
                "Failed inspecting helper binary '{}': {}",
                canon.display(),
                e
            )
        })?;
        if is_metadata_reparse_point(&meta) || !meta.is_file() {
            return Err(format!(
                "Rejected reparse point or non-regular file for helper '{}': {}",
                entry.id,
                canon.display()
            ));
        }
        let fname = canon
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if !fname.eq_ignore_ascii_case(entry.executable_name) {
            return Err(format!(
                "Canonicalized helper filename '{}' does not match expected '{}'.",
                fname, entry.executable_name
            ));
        }
        return Ok(Some(canon));
    }

    Ok(None)
}

fn read_verified_helper_receipt(
    exe_path: &Path,
    entry: &HelperBinaryCatalogEntry,
    actual_sha256: Option<&str>,
) -> Result<Option<HelperBinaryReceipt>, String> {
    let Some(parent) = exe_path.parent() else {
        return Ok(None);
    };
    let receipt_path = parent.join(HELPER_RECEIPT_FILENAME);
    let meta = match fs::symlink_metadata(&receipt_path) {
        Ok(m) => m,
        Err(_) => return Ok(None),
    };
    if is_metadata_reparse_point(&meta) || !meta.is_file() || meta.len() > MAX_HELPER_RECEIPT_BYTES {
        return Err("Helper receipt is a reparse point, non-file, or exceeds maximum size.".to_string());
    }
    let raw = fs::read_to_string(&receipt_path)
        .map_err(|e| format!("Failed reading helper receipt: {}", e))?;
    let receipt: HelperBinaryReceipt = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Malformed helper receipt JSON: {}", e))?;

    if receipt.schema_version != HELPER_RECEIPT_SCHEMA_VERSION
        || receipt.format != HELPER_RECEIPT_FORMAT
        || receipt.helper_id != entry.id
        || !receipt.executable_name.eq_ignore_ascii_case(entry.executable_name)
        || receipt.manifest_format != SIGNED_MANIFEST_FORMAT
        || receipt.manifest_algorithm != SIGNED_MANIFEST_SIGNATURE_ALG
        || !receipt.manifest_signature_verified
    {
        return Err("Helper receipt metadata failed schema or signature policy validation.".to_string());
    }

    match actual_sha256 {
        Some(sha) if sha.eq_ignore_ascii_case(&receipt.target_file_sha256) => Ok(Some(receipt)),
        Some(_) => Err("Helper binary SHA-256 mismatch against installed receipt; tampering or corruption detected.".to_string()),
        None => Err("Unable to verify helper binary SHA-256 against installed receipt.".to_string()),
    }
}

fn has_valid_rollback_snapshot(canon_root: &Path, entry: &HelperBinaryCatalogEntry) -> bool {
    let prev_dir = canon_root
        .join(HELPER_ROLLBACK_SUBDIR)
        .join(entry.slug)
        .join("prev");
    if !prev_dir.is_dir() {
        return false;
    }
    let exe_path = prev_dir.join(entry.executable_name);
    let Ok(meta) = fs::symlink_metadata(&exe_path) else {
        return false;
    };
    if is_metadata_reparse_point(&meta) || !meta.is_file() {
        return false;
    }
    let Ok(sha) = compute_file_sha256(&exe_path) else {
        return false;
    };
    matches!(read_verified_helper_receipt(&exe_path, entry, Some(&sha)), Ok(Some(_)))
}

fn path_or_rollback_removable(canon_root: &Path, entry: &HelperBinaryCatalogEntry) -> bool {
    canon_root.join(entry.executable_name).exists()
        || canon_root.join(entry.slug).exists()
        || canon_root.join(HELPER_ROLLBACK_SUBDIR).join(entry.slug).exists()
}

pub fn scan_helper_binaries_in_root(
    tools_root: &Path,
    probe_timeout_ms: Option<u64>,
) -> Result<HelperBinariesScanReport, String> {
    let canon_root = validate_managed_root_for(tools_root, false, "helper binary")?;
    let root_exists = canon_root.is_dir();

    let timeout_ms = probe_timeout_ms
        .unwrap_or(DEFAULT_HELPER_PROBE_TIMEOUT_MS)
        .clamp(MIN_HELPER_PROBE_TIMEOUT_MS, MAX_HELPER_PROBE_TIMEOUT_MS);
    let timeout = Duration::from_millis(timeout_ms);
    let acquisition_policy = production_acquisition_policy_status();
    let blocked_reason_default = if acquisition_policy.production_downloads_enabled {
        None
    } else {
        Some(acquisition_policy.reason.clone())
    };

    let mut helpers = Vec::with_capacity(HELPER_BINARY_CATALOG.len());
    let mut scan_warnings = Vec::new();

    for entry in &HELPER_BINARY_CATALOG {
        let latest_verified_version = entry.expected_version.map(str::to_string);
        let rollback_available = root_exists && has_valid_rollback_snapshot(&canon_root, entry);
        let removable_on_disk = root_exists && path_or_rollback_removable(&canon_root, entry);

        if !root_exists {
            helpers.push(HelperBinaryDiscoveryStatus {
                helper_id: entry.id.to_string(),
                display_name: entry.display_name.to_string(),
                executable_name: entry.executable_name.to_string(),
                feature_relationship: entry.feature_relationship.to_string(),
                install_state: HelperBinaryInstallState::NotInstalled,
                installed: false,
                install_path: None,
                detected_version_output: None,
                installed_version: None,
                latest_verified_version,
                update_available: false,
                rollback_available: false,
                blocked_reason: blocked_reason_default.clone(),
                install_allowed: acquisition_policy.production_downloads_enabled,
                update_allowed: false,
                remove_allowed: false,
                probe_exit_code: None,
                probe_timed_out: false,
                size_bytes: None,
                sha256: None,
                authenticity_status: None,
                publisher_authenticity_verified: false,
                receipt: None,
                availability: entry.availability,
                provenance: entry.provenance,
                diagnostic_note: "Managed tools directory does not exist; binary not installed and remote download metadata remains unresolved.".to_string(),
            });
            continue;
        }

        let found_opt = match find_allowlisted_helper_path(&canon_root, entry) {
            Ok(opt) => opt,
            Err(err) => {
                let msg = sanitize_model_log_text(&err);
                scan_warnings.push(msg.clone());
                helpers.push(HelperBinaryDiscoveryStatus {
                    helper_id: entry.id.to_string(),
                    display_name: entry.display_name.to_string(),
                    executable_name: entry.executable_name.to_string(),
                    feature_relationship: entry.feature_relationship.to_string(),
                    install_state: HelperBinaryInstallState::InstalledInvalidBinary,
                    installed: false,
                    install_path: None,
                    detected_version_output: None,
                    installed_version: None,
                    latest_verified_version,
                    update_available: false,
                    rollback_available,
                    blocked_reason: blocked_reason_default.clone(),
                    install_allowed: acquisition_policy.production_downloads_enabled,
                    update_allowed: false,
                    remove_allowed: removable_on_disk,
                    probe_exit_code: None,
                    probe_timed_out: false,
                    size_bytes: None,
                    sha256: None,
                    authenticity_status: Some(BinaryAuthenticityStatus::InvalidOrCorrupt),
                    publisher_authenticity_verified: false,
                    receipt: None,
                    availability: entry.availability,
                    provenance: entry.provenance,
                    diagnostic_note: msg,
                });
                continue;
            }
        };

        let Some(canon_exe) = found_opt else {
            helpers.push(HelperBinaryDiscoveryStatus {
                helper_id: entry.id.to_string(),
                display_name: entry.display_name.to_string(),
                executable_name: entry.executable_name.to_string(),
                feature_relationship: entry.feature_relationship.to_string(),
                install_state: HelperBinaryInstallState::NotInstalled,
                installed: false,
                install_path: None,
                detected_version_output: None,
                installed_version: None,
                latest_verified_version,
                update_available: false,
                rollback_available,
                blocked_reason: blocked_reason_default.clone(),
                install_allowed: acquisition_policy.production_downloads_enabled,
                update_allowed: false,
                remove_allowed: removable_on_disk,
                probe_exit_code: None,
                probe_timed_out: false,
                size_bytes: None,
                sha256: None,
                authenticity_status: None,
                publisher_authenticity_verified: false,
                receipt: None,
                availability: entry.availability,
                provenance: entry.provenance,
                diagnostic_note: "Helper binary not detected in managed tools directory; automated download remains disabled until pinned release SHA-256 metadata is supplied.".to_string(),
            });
            continue;
        };

        let size_bytes = fs::symlink_metadata(&canon_exe).map(|m| m.len()).unwrap_or(0);
        let pe = inspect_pe_file_readonly(&canon_exe);
        let sha256 = if size_bytes <= MAX_HELPER_HASH_BYTES {
            compute_file_sha256(&canon_exe).ok()
        } else {
            None
        };

        if !pe.pe_valid {
            helpers.push(HelperBinaryDiscoveryStatus {
                helper_id: entry.id.to_string(),
                display_name: entry.display_name.to_string(),
                executable_name: entry.executable_name.to_string(),
                feature_relationship: entry.feature_relationship.to_string(),
                install_state: HelperBinaryInstallState::InstalledInvalidBinary,
                installed: false,
                install_path: Some(canon_exe.to_string_lossy().to_string()),
                detected_version_output: None,
                installed_version: None,
                latest_verified_version,
                update_available: false,
                rollback_available,
                blocked_reason: blocked_reason_default.clone(),
                install_allowed: acquisition_policy.production_downloads_enabled,
                update_allowed: false,
                remove_allowed: removable_on_disk,
                probe_exit_code: None,
                probe_timed_out: false,
                size_bytes: Some(size_bytes),
                sha256,
                authenticity_status: Some(BinaryAuthenticityStatus::InvalidOrCorrupt),
                publisher_authenticity_verified: false,
                receipt: None,
                availability: entry.availability,
                provenance: entry.provenance,
                diagnostic_note: format!(
                    "Invalid PE executable (not invoked): {}",
                    pe.error.as_deref().unwrap_or("PE header check failed")
                ),
            });
            continue;
        }

        let verified_receipt = match read_verified_helper_receipt(&canon_exe, entry, sha256.as_deref()) {
            Ok(opt) => opt,
            Err(receipt_err) => {
                helpers.push(HelperBinaryDiscoveryStatus {
                    helper_id: entry.id.to_string(),
                    display_name: entry.display_name.to_string(),
                    executable_name: entry.executable_name.to_string(),
                    feature_relationship: entry.feature_relationship.to_string(),
                    install_state: HelperBinaryInstallState::InstalledInvalidBinary,
                    installed: false,
                    install_path: Some(canon_exe.to_string_lossy().to_string()),
                    detected_version_output: None,
                    installed_version: None,
                    latest_verified_version,
                    update_available: false,
                    rollback_available,
                    blocked_reason: blocked_reason_default.clone(),
                    install_allowed: acquisition_policy.production_downloads_enabled,
                    update_allowed: false,
                    remove_allowed: removable_on_disk,
                    probe_exit_code: None,
                    probe_timed_out: false,
                    size_bytes: Some(size_bytes),
                    sha256,
                    authenticity_status: Some(BinaryAuthenticityStatus::InvalidOrCorrupt),
                    publisher_authenticity_verified: false,
                    receipt: None,
                    availability: entry.availability,
                    provenance: entry.provenance,
                    diagnostic_note: receipt_err,
                });
                continue;
            }
        };

        // Bounded isolated subprocess probe using verified canonical path and fixed args.
        match run_bounded_command_with_timeout(&canon_exe, entry.version_args, timeout, true) {
            Ok((code, stdout, stderr)) => {
                let ver_line = sanitize_probe_version_line(&stdout, &stderr);
                let installed_version = verified_receipt
                    .as_ref()
                    .map(|r| r.version.clone())
                    .or_else(|| ver_line.clone());
                let update_available = matches!(
                    (&installed_version, &latest_verified_version),
                    (Some(inst), Some(latest)) if inst != latest
                );
                let (install_state, authenticity_status, provenance, diagnostic_note) =
                    if verified_receipt.is_some() {
                        (
                            HelperBinaryInstallState::InstalledVerified,
                            Some(BinaryAuthenticityStatus::TrustedSignedProvenance),
                            ModelProvenance::VerifiedTrusted,
                            "Verified against signed manifest receipt and local SHA-256; Authenticode publisher verification unresolved.".to_string(),
                        )
                    } else {
                        (
                            HelperBinaryInstallState::InstalledUnverified,
                            Some(BinaryAuthenticityStatus::UnverifiedLocalHashOnly),
                            entry.provenance,
                            "Detected and probed inside managed tools dir; local SHA-256 computed, publisher authenticity not verified.".to_string(),
                        )
                    };
                helpers.push(HelperBinaryDiscoveryStatus {
                    helper_id: entry.id.to_string(),
                    display_name: entry.display_name.to_string(),
                    executable_name: entry.executable_name.to_string(),
                    feature_relationship: entry.feature_relationship.to_string(),
                    install_state,
                    installed: true,
                    install_path: Some(canon_exe.to_string_lossy().to_string()),
                    detected_version_output: ver_line,
                    installed_version,
                    latest_verified_version,
                    update_available,
                    rollback_available,
                    blocked_reason: blocked_reason_default.clone(),
                    install_allowed: false,
                    update_allowed: update_available && acquisition_policy.production_downloads_enabled,
                    remove_allowed: true,
                    probe_exit_code: Some(code),
                    probe_timed_out: false,
                    size_bytes: Some(size_bytes),
                    sha256,
                    authenticity_status,
                    publisher_authenticity_verified: false,
                    receipt: verified_receipt,
                    availability: entry.availability,
                    provenance,
                    diagnostic_note,
                });
            }
            Err(err) => {
                let timed_out = err.to_ascii_lowercase().contains("timed out");
                helpers.push(HelperBinaryDiscoveryStatus {
                    helper_id: entry.id.to_string(),
                    display_name: entry.display_name.to_string(),
                    executable_name: entry.executable_name.to_string(),
                    feature_relationship: entry.feature_relationship.to_string(),
                    install_state: if timed_out {
                        HelperBinaryInstallState::ProbeTimedOut
                    } else {
                        HelperBinaryInstallState::InstalledInvalidBinary
                    },
                    installed: false,
                    install_path: Some(canon_exe.to_string_lossy().to_string()),
                    detected_version_output: None,
                    installed_version: verified_receipt.as_ref().map(|r| r.version.clone()),
                    latest_verified_version,
                    update_available: false,
                    rollback_available,
                    blocked_reason: blocked_reason_default.clone(),
                    install_allowed: acquisition_policy.production_downloads_enabled,
                    update_allowed: false,
                    remove_allowed: true,
                    probe_exit_code: None,
                    probe_timed_out: timed_out,
                    size_bytes: Some(size_bytes),
                    sha256,
                    authenticity_status: Some(BinaryAuthenticityStatus::UnverifiedLocalHashOnly),
                    publisher_authenticity_verified: false,
                    receipt: verified_receipt,
                    availability: entry.availability,
                    provenance: entry.provenance,
                    diagnostic_note: sanitize_model_log_text(&err),
                });
            }
        }
    }

    Ok(HelperBinariesScanReport {
        schema_version: HELPER_BINARY_CATALOG_SCHEMA_VERSION,
        tools_root: canon_root.to_string_lossy().to_string(),
        root_exists,
        probe_timeout_ms: timeout_ms,
        acquisition_policy,
        helpers,
        scan_warnings,
    })
}

fn copy_file_atomic(src: &Path, dest: &Path) -> Result<(), HelperOperationError> {
    let mut reader = File::open(src).map_err(|e| {
        HelperOperationError::new(
            "promotion_failed",
            format!("Failed opening staged binary '{}': {}", src.display(), e),
            None,
        )
    })?;
    let mut writer = File::create(dest).map_err(|e| {
        HelperOperationError::new(
            "promotion_failed",
            format!("Failed creating target binary '{}': {}", dest.display(), e),
            None,
        )
    })?;
    std::io::copy(&mut reader, &mut writer).map_err(|e| {
        HelperOperationError::new(
            "promotion_failed",
            format!("Failed copying staged binary: {}", e),
            None,
        )
    })?;
    writer.sync_all().map_err(|e| {
        HelperOperationError::new(
            "promotion_failed",
            format!("Failed flushing promoted binary: {}", e),
            None,
        )
    })?;
    Ok(())
}

fn write_helper_receipt_file(
    dir: &Path,
    receipt: &HelperBinaryReceipt,
) -> Result<(), HelperOperationError> {
    let path = dir.join(HELPER_RECEIPT_FILENAME);
    let json = serde_json::to_string_pretty(receipt).map_err(|e| {
        HelperOperationError::new(
            "promotion_failed",
            format!("Failed serializing helper receipt: {}", e),
            None,
        )
    })?;
    let mut file = File::create(&path).map_err(|e| {
        HelperOperationError::new(
            "promotion_failed",
            format!("Failed writing helper receipt: {}", e),
            None,
        )
    })?;
    file.write_all(json.as_bytes()).map_err(|e| {
        HelperOperationError::new(
            "promotion_failed",
            format!("Failed flushing helper receipt payload: {}", e),
            None,
        )
    })?;
    file.sync_all().map_err(|e| {
        HelperOperationError::new(
            "promotion_failed",
            format!("Failed syncing helper receipt: {}", e),
            None,
        )
    })?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn install_helper_binary_with_transport_in_root<'a, 'p, 'l>(
    tools_root: &Path,
    helper_id: &str,
    operation_id: &str,
    manifest_json: &str,
    trusted_public_key_b64: Option<&'a str>,
    approved_hosts: &'a [&'a str],
    config: &'a ModelDownloadConfig,
    transport: &dyn HttpStreamTransport,
    cancel_flag: Option<&'a AtomicBool>,
    progress_cb: Option<ModelProgressCb<'p>>,
    log_cb: Option<ModelLogCb<'l>>,
) -> Result<HelperProvisionResult, HelperOperationError> {
    let entry = lookup_helper_binary(helper_id)
        .map_err(|e| HelperOperationError::new("invalid_input", e, None))?;
    let manifest: SignedAddonArtifactManifest = parse_signed_manifest_json(manifest_json)
        .map_err(HelperOperationError::from_acquisition)?;

    if manifest.subsystem != AddonSubsystem::HelperBinary || manifest.resource_id != entry.id {
        return Err(HelperOperationError::new(
            "invalid_manifest",
            format!(
                "Manifest target ({}/{}) does not match requested helper '{}'.",
                manifest.subsystem.as_str(),
                manifest.resource_id,
                entry.id
            ),
            None,
        ));
    }

    let canon_root = validate_managed_root_for(tools_root, true, "helper binary")
        .map_err(|e| HelperOperationError::new("invalid_input", e, None))?;
    let pre_scan = scan_helper_binaries_in_root(&canon_root, None)
        .map_err(|e| HelperOperationError::new("internal_error", e, None))?;
    let prev_status = pre_scan
        .helpers
        .into_iter()
        .find(|h| h.helper_id == entry.id);
    let previous_version = prev_status.as_ref().and_then(|s| s.installed_version.clone());
    let is_update = prev_status.as_ref().is_some_and(|s| s.installed);

    let acq_root = canon_root.join(HELPER_ACQ_STAGE_SUBDIR);
    let acq_cfg = ModelDownloadConfig {
        replace_existing_confirmed: true,
        ..config.clone()
    };

    let acq = acquire_with_signed_manifest_and_transport_in_root(
        AcquisitionTransferRequest {
            managed_root: &acq_root,
            manifest: &manifest,
            trusted_public_key_b64,
            approved_hosts,
            config: &acq_cfg,
            cancel_flag,
            progress_cb,
            log_cb,
        },
        transport,
    )
    .map_err(HelperOperationError::from_acquisition)?;

    promote_and_verify_staged_helper(
        &canon_root,
        entry,
        operation_id,
        previous_version,
        is_update,
        acq,
    )
}

/// Verifies and imports a local helper package (`.zip` archive or `.exe`) using a signed
/// `FPM-MANIFEST-V1` manifest and explicit ECDSA P-256 trusted verification public key.
#[allow(clippy::too_many_arguments)]
pub fn import_local_helper_package_with_key_in_root<'a, 'p, 'l>(
    tools_root: &Path,
    helper_id: &str,
    operation_id: &str,
    local_package_path: &str,
    manifest_json: &str,
    trusted_public_key_b64: Option<&'a str>,
    config: &'a ModelDownloadConfig,
    cancel_flag: Option<&'a AtomicBool>,
    progress_cb: Option<ModelProgressCb<'p>>,
    log_cb: Option<ModelLogCb<'l>>,
) -> Result<HelperProvisionResult, HelperOperationError> {
    let entry = lookup_helper_binary(helper_id)
        .map_err(|e| HelperOperationError::new("invalid_input", e, None))?;
    let manifest: SignedAddonArtifactManifest = parse_signed_manifest_json(manifest_json)
        .map_err(HelperOperationError::from_acquisition)?;

    if manifest.subsystem != AddonSubsystem::HelperBinary || manifest.resource_id != entry.id {
        return Err(HelperOperationError::new(
            "invalid_manifest",
            format!(
                "Manifest target ({}/{}) does not match requested helper '{}'.",
                manifest.subsystem.as_str(),
                manifest.resource_id,
                entry.id
            ),
            None,
        ));
    }

    let canon_root = validate_managed_root_for(tools_root, true, "helper binary")
        .map_err(|e| HelperOperationError::new("invalid_input", e, None))?;
    let pre_scan = scan_helper_binaries_in_root(&canon_root, None)
        .map_err(|e| HelperOperationError::new("internal_error", e, None))?;
    let prev_status = pre_scan
        .helpers
        .into_iter()
        .find(|h| h.helper_id == entry.id);
    let previous_version = prev_status.as_ref().and_then(|s| s.installed_version.clone());
    let is_update = prev_status.as_ref().is_some_and(|s| s.installed);

    let acq_root = canon_root.join(HELPER_ACQ_STAGE_SUBDIR);
    let acq_cfg = ModelDownloadConfig {
        replace_existing_confirmed: true,
        ..config.clone()
    };

    let acq = acquire_local_with_signed_manifest_in_root(
        &acq_root,
        local_package_path,
        &manifest,
        trusted_public_key_b64,
        &acq_cfg,
        cancel_flag,
        progress_cb,
        log_cb,
    )
    .map_err(HelperOperationError::from_acquisition)?;

    promote_and_verify_staged_helper(
        &canon_root,
        entry,
        operation_id,
        previous_version,
        is_update,
        acq,
    )
}

/// Fail-closed production entrypoint for importing a verified local helper `.zip` or `.exe`.
/// Requires the compiled trusted ECDSA P-256 verification public key and a matching
/// signed `FPM-MANIFEST-V1` manifest; refuses all unverified local binaries cleanly.
pub fn import_local_helper_package_in_root(
    tools_root: &Path,
    helper_id: &str,
    operation_id: &str,
    local_package_path: &str,
    manifest_json: &str,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<ModelProgressCb<'_>>,
    log_cb: Option<ModelLogCb<'_>>,
) -> Result<HelperProvisionResult, HelperOperationError> {
    let trusted_pk = remote_acquisition::PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if trusted_pk.is_none() {
        return Err(HelperOperationError::new(
            "download_unavailable",
            "Trusted ECDSA P-256 verification public key is not configured; local helper packages cannot be cryptographically verified.",
            Some(
                "Provision the trusted ECDSA P-256 release verification key and a matching signed FPM-MANIFEST-V1 manifest before importing FFmpeg locally."
                    .to_string(),
            ),
        ));
    }
    import_local_helper_package_with_key_in_root(
        tools_root,
        helper_id,
        operation_id,
        local_package_path,
        manifest_json,
        trusted_pk,
        &ModelDownloadConfig::default(),
        cancel_flag,
        progress_cb,
        log_cb,
    )
}

fn promote_and_verify_staged_helper(
    canon_root: &Path,
    entry: &HelperBinaryCatalogEntry,
    operation_id: &str,
    previous_version: Option<String>,
    is_update: bool,
    acq: VerifiedAcquisitionResult,
) -> Result<HelperProvisionResult, HelperOperationError> {
    let lock_key = format!("helper-live-{}", entry.slug);
    let _lock = ManagedResourceLock::acquire_with_validated_id(canon_root, &lock_key, "helper")
        .map_err(|e| HelperOperationError::new("lock_contended", e, None))?;

    let live_dir = canon_root.join(entry.slug);
    let next_dir = canon_root.join(format!(
        ".{}.next.{}.{}",
        entry.slug,
        std::process::id(),
        next_staging_seq()
    ));
    fs::create_dir_all(&next_dir).map_err(|e| {
        HelperOperationError::new(
            "promotion_failed",
            format!("Failed creating helper staging directory: {}", e),
            None,
        )
    })?;

    let cleanup_next = |p: &Path| {
        let _ = remove_dir_no_follow(p);
    };

    let staged_exe = Path::new(&acq.target_file_path);
    let next_exe = next_dir.join(entry.executable_name);
    if let Err(err) = copy_file_atomic(staged_exe, &next_exe) {
        cleanup_next(&next_dir);
        return Err(err);
    }

    let receipt = HelperBinaryReceipt {
        schema_version: HELPER_RECEIPT_SCHEMA_VERSION,
        format: HELPER_RECEIPT_FORMAT.to_string(),
        helper_id: entry.id.to_string(),
        executable_name: entry.executable_name.to_string(),
        version: acq.version.clone(),
        payload_sha256: acq.payload_sha256.clone(),
        target_file_sha256: acq.target_file_sha256.clone(),
        sanitized_source_url: acq.sanitized_source_url.clone(),
        manifest_format: acq.receipt.manifest_format,
        manifest_algorithm: acq.receipt.manifest_algorithm,
        manifest_key_id: acq.receipt.manifest_key_id,
        manifest_signature_verified: acq.manifest_signature_verified,
        authenticode_verified: acq.authenticode_verified,
        promoted_at_unix: unix_now(),
    };
    if let Err(err) = write_helper_receipt_file(&next_dir, &receipt) {
        cleanup_next(&next_dir);
        return Err(err);
    }

    let mut rollback_preserved = false;
    let rollback_slug_root = canon_root.join(HELPER_ROLLBACK_SUBDIR).join(entry.slug);
    let rollback_prev = rollback_slug_root.join("prev");
    let temp_backup = canon_root.join(format!(
        ".{}.prev.{}.{}",
        entry.slug,
        std::process::id(),
        next_staging_seq()
    ));

    let had_live_dir = fs::symlink_metadata(&live_dir).is_ok();
    if had_live_dir {
        check_existing_tree_reparse_free(&live_dir).map_err(|e| {
            cleanup_next(&next_dir);
            HelperOperationError::new("promotion_failed", e, None)
        })?;
        fs::rename(&live_dir, &temp_backup).map_err(|e| {
            cleanup_next(&next_dir);
            HelperOperationError::new(
                "promotion_failed",
                format!("Unable to preserve previous helper directory: {}", e),
                None,
            )
        })?;
    }

    if let Err(rename_err) = fs::rename(&next_dir, &live_dir) {
        cleanup_next(&next_dir);
        if had_live_dir {
            let _ = fs::rename(&temp_backup, &live_dir);
        }
        return Err(HelperOperationError::new(
            "promotion_failed",
            format!("Atomic helper promotion failed: {}", rename_err),
            None,
        ));
    }

    if had_live_dir {
        if fs::create_dir_all(&rollback_slug_root).is_ok() {
            if rollback_prev.exists() {
                let _ = remove_dir_no_follow(&rollback_prev);
            }
            if fs::rename(&temp_backup, &rollback_prev).is_ok() {
                rollback_preserved = true;
            } else {
                let _ = remove_dir_no_follow(&temp_backup);
            }
        } else {
            let _ = remove_dir_no_follow(&temp_backup);
        }
    }

    let post_scan = scan_helper_binaries_in_root(canon_root, None)
        .map_err(|e| HelperOperationError::new("internal_error", e, None))?;
    let status = post_scan
        .helpers
        .into_iter()
        .find(|h| h.helper_id == entry.id)
        .ok_or_else(|| {
            HelperOperationError::new(
                "internal_error",
                "Post-install helper scan omitted target entry.",
                None,
            )
        })?;

    if !status.installed || status.probe_exit_code != Some(0) {
        if rollback_preserved && rollback_prev.exists() {
            let _ = remove_dir_no_follow(&live_dir);
            let _ = fs::rename(&rollback_prev, &live_dir);
        }
        return Err(HelperOperationError::new(
            "invalid_binary",
            format!(
                "Promoted binary for '{}' failed verification probe (exit {:?}): {}",
                entry.display_name, status.probe_exit_code, status.diagnostic_note
            ),
            None,
        ));
    }

    let action = if is_update { "update" } else { "install" }.to_string();
    let message = format!(
        "{} {} v{} into managed tools directory.",
        if is_update { "Updated" } else { "Installed" },
        entry.display_name,
        acq.version
    );

    Ok(HelperProvisionResult {
        operation_id: operation_id.to_string(),
        helper_id: entry.id.to_string(),
        action,
        previous_version,
        installed_version: acq.version,
        rollback_preserved,
        status,
        message,
    })
}

pub fn install_helper_binary_in_root(
    tools_root: &Path,
    helper_id: &str,
    operation_id: &str,
    manifest_json: &str,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<ModelProgressCb<'_>>,
    log_cb: Option<ModelLogCb<'_>>,
) -> Result<HelperProvisionResult, HelperOperationError> {
    let policy = production_acquisition_policy_status();
    if !policy.production_downloads_enabled {
        return Err(HelperOperationError::new(
            "download_unavailable",
            policy.reason,
            Some(
                "Trusted ECDSA P-256 public key, approved HTTPS hosts, and signed FPM-MANIFEST-V1 metadata are required before downloading helpers."
                    .to_string(),
            ),
        ));
    }
    let transport = crate::model_manager::WinHttpStreamTransport;
    install_helper_binary_with_transport_in_root(
        tools_root,
        helper_id,
        operation_id,
        manifest_json,
        remote_acquisition::PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64,
        remote_acquisition::PRODUCTION_APPROVED_RELEASE_HOSTS,
        &ModelDownloadConfig::default(),
        &transport,
        cancel_flag,
        progress_cb,
        log_cb,
    )
}

pub fn rollback_helper_binary_in_root(
    tools_root: &Path,
    helper_id: &str,
    confirmed: bool,
) -> Result<HelperRollbackResult, HelperOperationError> {
    if !confirmed {
        return Err(HelperOperationError::new(
            "confirmation_required",
            "Explicit user confirmation is required before rolling back a managed helper binary.",
            None,
        ));
    }
    let entry = lookup_helper_binary(helper_id)
        .map_err(|e| HelperOperationError::new("invalid_input", e, None))?;
    let canon_root = validate_managed_root_for(tools_root, false, "helper binary")
        .map_err(|e| HelperOperationError::new("invalid_input", e, None))?;
    if !has_valid_rollback_snapshot(&canon_root, entry) {
        return Err(HelperOperationError::new(
            "invalid_input",
            format!("No verified rollback snapshot exists for '{}'.", entry.display_name),
            None,
        ));
    }

    let lock_key = format!("helper-live-{}", entry.slug);
    let _lock = ManagedResourceLock::acquire_with_validated_id(&canon_root, &lock_key, "helper")
        .map_err(|e| HelperOperationError::new("lock_contended", e, None))?;

    let live_dir = canon_root.join(entry.slug);
    let rollback_prev = canon_root
        .join(HELPER_ROLLBACK_SUBDIR)
        .join(entry.slug)
        .join("prev");
    let exe_prev = rollback_prev.join(entry.executable_name);
    let sha = compute_file_sha256(&exe_prev)
        .map_err(|e| HelperOperationError::new("integrity_mismatch", e, None))?;
    let receipt = read_verified_helper_receipt(&exe_prev, entry, Some(&sha))
        .map_err(|e| HelperOperationError::new("integrity_mismatch", e, None))?
        .ok_or_else(|| {
            HelperOperationError::new("invalid_input", "Rollback receipt missing.", None)
        })?;

    let temp_swap = canon_root.join(format!(
        ".{}.cur.{}.{}",
        entry.slug,
        std::process::id(),
        next_staging_seq()
    ));
    let had_live = fs::symlink_metadata(&live_dir).is_ok();
    if had_live {
        check_existing_tree_reparse_free(&live_dir)
            .map_err(|e| HelperOperationError::new("promotion_failed", e, None))?;
        fs::rename(&live_dir, &temp_swap).map_err(|e| {
            HelperOperationError::new(
                "promotion_failed",
                format!("Failed moving current helper version during rollback: {}", e),
                None,
            )
        })?;
    }
    if let Err(e) = fs::rename(&rollback_prev, &live_dir) {
        if had_live {
            let _ = fs::rename(&temp_swap, &live_dir);
        }
        return Err(HelperOperationError::new(
            "promotion_failed",
            format!("Failed restoring rollback snapshot: {}", e),
            None,
        ));
    }
    if had_live {
        let _ = remove_dir_no_follow(&temp_swap);
    }

    let post_scan = scan_helper_binaries_in_root(&canon_root, None)
        .map_err(|e| HelperOperationError::new("internal_error", e, None))?;
    let status = post_scan
        .helpers
        .into_iter()
        .find(|h| h.helper_id == entry.id)
        .ok_or_else(|| {
            HelperOperationError::new(
                "internal_error",
                "Post-rollback scan omitted target helper.",
                None,
            )
        })?;

    let restored_version = receipt.version;
    Ok(HelperRollbackResult {
        helper_id: entry.id.to_string(),
        restored_version: restored_version.clone(),
        status,
        message: format!(
            "Restored {} v{} from verified rollback snapshot.",
            entry.display_name, restored_version
        ),
    })
}

pub fn remove_helper_binary_in_root(
    tools_root: &Path,
    helper_id: &str,
    confirmed: bool,
) -> Result<HelperRemoveResult, HelperOperationError> {
    if !confirmed {
        return Err(HelperOperationError::new(
            "confirmation_required",
            "Explicit confirmation is required before removing a managed helper binary.",
            None,
        ));
    }
    let entry = lookup_helper_binary(helper_id)
        .map_err(|e| HelperOperationError::new("invalid_input", e, None))?;
    let canon_root = validate_managed_root_for(tools_root, false, "helper binary")
        .map_err(|e| HelperOperationError::new("invalid_input", e, None))?;
    if !canon_root.is_dir() {
        let scan = scan_helper_binaries_in_root(&canon_root, None)
            .map_err(|e| HelperOperationError::new("internal_error", e, None))?;
        let status = scan
            .helpers
            .into_iter()
            .find(|h| h.helper_id == entry.id)
            .unwrap();
        return Ok(HelperRemoveResult {
            helper_id: entry.id.to_string(),
            removed: false,
            rollback_cleared: false,
            status,
            message: format!("{} is not installed.", entry.display_name),
        });
    }

    let lock_key = format!("helper-live-{}", entry.slug);
    let _lock = ManagedResourceLock::acquire_with_validated_id(&canon_root, &lock_key, "helper")
        .map_err(|e| HelperOperationError::new("lock_contended", e, None))?;

    let mut removed = false;
    let slug_dir = canon_root.join(entry.slug);
    if let Ok(meta) = fs::symlink_metadata(&slug_dir) {
        if is_metadata_reparse_point(&meta) {
            return Err(HelperOperationError::new(
                "invalid_input",
                format!("Refusing removal of reparse point '{}'.", slug_dir.display()),
                None,
            ));
        }
        check_ancestors_and_self_reparse_free(&slug_dir, true)
            .map_err(|e| HelperOperationError::new("invalid_input", e, None))?;
        ensure_inside_managed_root_for(&canon_root, &slug_dir, "helper removal")
            .map_err(|e| HelperOperationError::new("invalid_input", e, None))?;
        remove_dir_no_follow(&slug_dir)
            .map_err(|e| HelperOperationError::new("promotion_failed", e, None))?;
        removed = true;
    }

    let loose_exe = canon_root.join(entry.executable_name);
    if let Ok(meta) = fs::symlink_metadata(&loose_exe) {
        if is_metadata_reparse_point(&meta) || !meta.is_file() {
            return Err(HelperOperationError::new(
                "invalid_input",
                format!("Refusing removal of non-regular file '{}'.", loose_exe.display()),
                None,
            ));
        }
        fs::remove_file(&loose_exe).map_err(|e| {
            HelperOperationError::new(
                "promotion_failed",
                format!("Failed removing loose helper executable: {}", e),
                None,
            )
        })?;
        removed = true;
    }

    let mut rollback_cleared = false;
    let rb_dir = canon_root.join(HELPER_ROLLBACK_SUBDIR).join(entry.slug);
    if fs::symlink_metadata(&rb_dir).is_ok() && remove_dir_no_follow(&rb_dir).is_ok() {
        rollback_cleared = true;
    }

    let post_scan = scan_helper_binaries_in_root(&canon_root, None)
        .map_err(|e| HelperOperationError::new("internal_error", e, None))?;
    let status = post_scan
        .helpers
        .into_iter()
        .find(|h| h.helper_id == entry.id)
        .ok_or_else(|| {
            HelperOperationError::new(
                "internal_error",
                "Post-removal scan omitted target helper.",
                None,
            )
        })?;

    Ok(HelperRemoveResult {
        helper_id: entry.id.to_string(),
        removed,
        rollback_cleared,
        status,
        message: if removed || rollback_cleared {
            format!("Removed managed {} installation.", entry.display_name)
        } else {
            format!("{} was not present in managed tools.", entry.display_name)
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fpm_helpers_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn compile_synthetic_pe_exe(src_rs: &Path, out_exe: &Path, code: &str) {
        fs::write(src_rs, code).unwrap();
        let out = std::process::Command::new("rustc")
            .args([
                &src_rs.to_string_lossy(),
                "-O",
                "-o",
                &out_exe.to_string_lossy(),
            ])
            .output()
            .expect("rustc available in cargo test");
        assert!(
            out.status.success(),
            "rustc failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn catalog_has_exact_3_entries_and_unresolved_provenance() {
        validate_helper_binary_catalog_entries(&HELPER_BINARY_CATALOG).expect("catalog valid");
        assert_eq!(HELPER_BINARY_CATALOG.len(), 3);

        for (id, exe) in [
            ("bin:ffmpeg", "ffmpeg.exe"),
            ("bin:yt-dlp", "yt-dlp.exe"),
            ("bin:deno", "deno.exe"),
        ] {
            let e = lookup_helper_binary(id).expect("entry present");
            assert_eq!(e.executable_name, exe);
            assert!(!e.publisher_authenticity_verified);
            assert_eq!(e.provenance, ModelProvenance::Unresolved);
            assert_eq!(e.availability, ModelAvailability::UnavailableUnresolvedSource);
        }

        assert!(validate_helper_binary_id("").is_err());
        assert!(validate_helper_binary_id("../bin:ffmpeg").is_err());
        assert!(validate_helper_binary_id("bin:unknown").is_err());
    }

    #[test]
    fn rejects_duplicate_id_and_traversal_root() {
        let mut dup = HELPER_BINARY_CATALOG[0..2].to_vec();
        dup[1].id = dup[0].id;
        assert!(validate_helper_binary_catalog_entries(&dup).is_err());

        assert!(scan_helper_binaries_in_root(Path::new("C:\\Users\\..\\tools"), None).is_err());
        assert!(scan_helper_binaries_in_root(Path::new("\\\\server\\share\\tools"), None).is_err());
    }

    #[test]
    fn missing_tools_root_succeeds_without_creating_dir() {
        let root = temp_dir("missing_tools");
        let missing = root.join("tools");
        let report = scan_helper_binaries_in_root(&missing, None).expect("missing root ok");
        assert!(!report.root_exists);
        assert!(!missing.exists());
        assert_eq!(report.helpers.len(), 3);
        assert!(report.helpers.iter().all(|h| !h.installed));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn invalid_pe_file_is_never_executed_and_probe_timeout_kills_stalled_exe() {
        let root = temp_dir("probe_timeout");
        let tools = root.join("tools");
        fs::create_dir_all(&tools).unwrap();

        // Non-PE script pretending to be yt-dlp.exe must fail PE validation before any spawn.
        fs::write(tools.join("yt-dlp.exe"), b"@echo PWNED\r\n").unwrap();

        // Real fast PE executable printing safe version string plus profile path & token to verify redaction.
        compile_synthetic_pe_exe(
            &root.join("deno_stub.rs"),
            &tools.join("deno.exe"),
            r#"fn main() { let up = std::env::var("USERPROFILE").unwrap_or_default(); println!("deno 2.1.0-synthetic {}?token=secret123", up); }"#,
        );

        // Real PE executable that sleeps longer than timeout for ffmpeg.exe.
        compile_synthetic_pe_exe(
            &root.join("ffmpeg_sleep.rs"),
            &tools.join("ffmpeg.exe"),
            r#"fn main() { std::thread::sleep(std::time::Duration::from_secs(5)); }"#,
        );

        let report = scan_helper_binaries_in_root(&tools, Some(200)).expect("scan finishes");
        let ytdlp = report
            .helpers
            .iter()
            .find(|h| h.helper_id == "bin:yt-dlp")
            .unwrap();
        assert!(!ytdlp.installed);
        assert_eq!(ytdlp.install_state, HelperBinaryInstallState::InstalledInvalidBinary);
        assert!(!ytdlp.probe_timed_out);

        let deno = report
            .helpers
            .iter()
            .find(|h| h.helper_id == "bin:deno")
            .unwrap();
        assert!(deno.installed);
        assert!(!deno.publisher_authenticity_verified);
        assert_eq!(deno.probe_exit_code, Some(0));
        assert!(!deno.probe_timed_out);
        let ver_out = deno.detected_version_output.as_deref().unwrap_or("");
        assert!(ver_out.contains("deno 2.1.0-synthetic"));
        assert!(!ver_out.contains("secret123"));
        if let Ok(up) = std::env::var("USERPROFILE") {
            if !up.is_empty() {
                assert!(!ver_out.contains(&up));
            }
        }

        let ffmpeg = report
            .helpers
            .iter()
            .find(|h| h.helper_id == "bin:ffmpeg")
            .unwrap();
        assert!(!ffmpeg.installed);
        assert!(ffmpeg.probe_timed_out);
        assert_eq!(ffmpeg.install_state, HelperBinaryInstallState::ProbeTimedOut);

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn rejects_reparse_point_tools_root_and_binary_symlink() {
        let root = temp_dir("reparse_tools");
        let target = root.join("target");
        fs::create_dir_all(&target).unwrap();
        let junction = root.join("junc_tools");
        let res = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junction.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .output()
            .unwrap();
        assert!(res.status.success());

        assert!(scan_helper_binaries_in_root(&junction, None).is_err());

        // Junction inside valid tools root replacing ffmpeg/ subdir must be rejected cleanly.
        let safe_tools = root.join("safe_tools");
        fs::create_dir_all(&safe_tools).unwrap();
        let ffmpeg_dir_junc = safe_tools.join("ffmpeg");
        let _ = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &ffmpeg_dir_junc.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .output()
            .unwrap();
        fs::write(target.join("ffmpeg.exe"), b"MZ").unwrap();

        let report = scan_helper_binaries_in_root(&safe_tools, None).expect("report handles unsafe child");
        let ffmpeg = report
            .helpers
            .iter()
            .find(|h| h.helper_id == "bin:ffmpeg")
            .unwrap();
        assert!(!ffmpeg.installed);
        assert_eq!(ffmpeg.install_state, HelperBinaryInstallState::InstalledInvalidBinary);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn bounds_noisy_probe_output_and_preserves_readonly_directory() {
        assert!(validate_helper_binary_id(" bin:ffmpeg ").is_err());

        let root = temp_dir("noisy_probe");
        let tools = root.join("tools");
        fs::create_dir_all(&tools).unwrap();

        let sentinel = tools.join("keep_me.txt");
        fs::write(&sentinel, b"no-mutation").unwrap();

        compile_synthetic_pe_exe(
            &root.join("ffmpeg_noisy.rs"),
            &tools.join("ffmpeg.exe"),
            r#"fn main() { let long_line = "x".repeat(500); println!("ffmpeg version 7.0 {}", long_line); }"#,
        );

        let report = scan_helper_binaries_in_root(&tools, Some(2_000)).expect("scan completes");
        let ffmpeg = report
            .helpers
            .iter()
            .find(|h| h.helper_id == "bin:ffmpeg")
            .unwrap();
        assert!(ffmpeg.installed);
        assert!(!ffmpeg.publisher_authenticity_verified);
        assert_eq!(
            ffmpeg.authenticity_status,
            Some(BinaryAuthenticityStatus::UnverifiedLocalHashOnly)
        );
        let ver = ffmpeg.detected_version_output.as_deref().unwrap_or("");
        assert!(ver.starts_with("ffmpeg version 7.0 "));
        assert!(ver.chars().count() <= MAX_VERSION_SUMMARY_CHARS);

        assert_eq!(fs::read(&sentinel).unwrap(), b"no-mutation");
        assert!(!tools.join("yt-dlp.exe").exists());
        assert!(!tools.join("deno.exe").exists());

        let _ = fs::remove_dir_all(&root);
    }

    fn build_signed_helper_manifest_with_kind(
        key: &crate::crypto_p256::test_support::EphemeralP256TestKey,
        helper_id: &str,
        version: &str,
        url: &str,
        payload_kind: crate::remote_acquisition::AcquisitionPayloadKind,
        payload: &[u8],
        rel_path: &str,
    ) -> String {
        use sha2::{Digest, Sha256};
        let manifest = crate::remote_acquisition::SignedAddonArtifactManifest {
            schema_version: crate::remote_acquisition::SIGNED_MANIFEST_SCHEMA_VERSION,
            subsystem: AddonSubsystem::HelperBinary,
            resource_id: helper_id.to_string(),
            version: version.to_string(),
            download_url: url.to_string(),
            payload_kind,
            expected_size_bytes: payload.len() as u64,
            expected_sha256: hex::encode(Sha256::digest(payload)),
            expected_relative_path: rel_path.to_string(),
            signature: crate::remote_acquisition::ManifestSignatureMetadata {
                format: SIGNED_MANIFEST_FORMAT.to_string(),
                algorithm: SIGNED_MANIFEST_SIGNATURE_ALG.to_string(),
                key_id: "day2-test-key".to_string(),
                signature_b64: String::new(),
            },
        };
        let msg = crate::remote_acquisition::canonical_signed_manifest_message(&manifest);
        let mut signed = manifest;
        signed.signature.signature_b64 = key.sign(msg.as_bytes());
        serde_json::to_string(&signed).unwrap()
    }

    fn build_signed_helper_manifest(
        key: &crate::crypto_p256::test_support::EphemeralP256TestKey,
        helper_id: &str,
        version: &str,
        url: &str,
        payload: &[u8],
        rel_path: &str,
    ) -> String {
        build_signed_helper_manifest_with_kind(
            key,
            helper_id,
            version,
            url,
            crate::remote_acquisition::AcquisitionPayloadKind::DirectBinary,
            payload,
            rel_path,
        )
    }

    #[test]
    fn day2_production_install_fails_closed_when_policy_unconfigured() {
        let root = temp_dir("prod_fail_closed");
        let tools = root.join("never_created");
        let key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let manifest_json = build_signed_helper_manifest(
            &key,
            "bin:ffmpeg",
            "7.1.0",
            "https://cdn.example.invalid/ffmpeg/7.1.0/ffmpeg.exe",
            b"MZdummy",
            "ffmpeg.exe",
        );

        let err = install_helper_binary_in_root(
            &tools,
            "bin:ffmpeg",
            "op-prod-1",
            &manifest_json,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(err.code, "download_unavailable");
        assert!(!tools.exists());

        let _ = remove_dir_no_follow(&root);
    }

    #[test]
    fn day2_manifest_signature_host_hash_interrupt_cancel_and_concurrency_checks() {
        let root = temp_dir("negatives");
        let tools = root.join("tools");
        let key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let wrong_key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();

        let exe_path = root.join("ffmpeg_v1.exe");
        compile_synthetic_pe_exe(
            &root.join("ffmpeg_v1.rs"),
            &exe_path,
            r#"fn main() { println!("ffmpeg version 7.1.0-fixture"); }"#,
        );
        let payload = fs::read(&exe_path).unwrap();
        let valid_url = "https://cdn.example.invalid/helpers/ffmpeg/7.1.0/ffmpeg.exe";
        let manifest_json = build_signed_helper_manifest(
            &key,
            "bin:ffmpeg",
            "7.1.0",
            valid_url,
            &payload,
            "ffmpeg.exe",
        );
        let cfg = ModelDownloadConfig::default();

        // 1. Invalid manifest schema / wrong resource
        let err_json = install_helper_binary_with_transport_in_root(
            &tools,
            "bin:ffmpeg",
            "op-bad-json",
            "{not-json",
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &crate::model_manager::WinHttpStreamTransport,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(err_json.code, "invalid_manifest");

        let ytdlp_manifest = build_signed_helper_manifest(
            &key,
            "bin:yt-dlp",
            "2025.01",
            "https://cdn.example.invalid/ytdlp/2025.01/yt-dlp.exe",
            &payload,
            "yt-dlp.exe",
        );
        let err_mismatch = install_helper_binary_with_transport_in_root(
            &tools,
            "bin:ffmpeg",
            "op-mismatch",
            &ytdlp_manifest,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &crate::model_manager::WinHttpStreamTransport,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(err_mismatch.code, "invalid_manifest");

        // 2. Invalid signature
        let err_sig = install_helper_binary_with_transport_in_root(
            &tools,
            "bin:ffmpeg",
            "op-bad-sig",
            &manifest_json,
            Some(&wrong_key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &crate::model_manager::WinHttpStreamTransport,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(err_sig.code, "invalid_signature");

        // 3. Unapproved host
        let err_host = install_helper_binary_with_transport_in_root(
            &tools,
            "bin:ffmpeg",
            "op-bad-host",
            &manifest_json,
            Some(&key.public_spki_b64),
            &["other.example.invalid"],
            &cfg,
            &crate::model_manager::WinHttpStreamTransport,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(err_host.code, "invalid_input");

        // 4. Loopback incorrect SHA-256 & interrupted download clean staging
        let listener_bad_hash = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr_bad = listener_bad_hash.local_addr().unwrap();
        let mut wrong_bytes = payload.clone();
        let last_idx = wrong_bytes.len() - 1;
        wrong_bytes[last_idx] ^= 0xFF;
        let srv_hash = std::thread::spawn(move || {
            use std::io::Read;
            if let Ok((mut s, _)) = listener_bad_hash.accept() {
                let mut sink = [0u8; 512];
                let _ = s.read(&mut sink);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    wrong_bytes.len()
                );
                let _ = s.write_all(hdr.as_bytes());
                let _ = s.write_all(&wrong_bytes);
            }
        });
        let transport_hash = crate::model_manager::TestLoopbackTransport::new(vec![(
            "cdn.example.invalid",
            443,
            addr_bad.port(),
        )]);
        let err_hash = install_helper_binary_with_transport_in_root(
            &tools,
            "bin:ffmpeg",
            "op-bad-hash",
            &manifest_json,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &transport_hash,
            None,
            None,
            None,
        )
        .unwrap_err();
        let _ = srv_hash.join();
        assert_eq!(err_hash.code, "integrity_mismatch");
        assert!(!tools.join("ffmpeg").exists());

        // Interrupted / truncated download
        let listener_trunc = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr_trunc = listener_trunc.local_addr().unwrap();
        let trunc_bytes = payload[..payload.len() / 2].to_vec();
        let total_len = payload.len();
        let srv_trunc = std::thread::spawn(move || {
            use std::io::Read;
            if let Ok((mut s, _)) = listener_trunc.accept() {
                let mut sink = [0u8; 512];
                let _ = s.read(&mut sink);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    total_len
                );
                let _ = s.write_all(hdr.as_bytes());
                let _ = s.write_all(&trunc_bytes);
            }
        });
        let transport_trunc = crate::model_manager::TestLoopbackTransport::new(vec![(
            "cdn.example.invalid",
            443,
            addr_trunc.port(),
        )]);
        let err_trunc = install_helper_binary_with_transport_in_root(
            &tools,
            "bin:ffmpeg",
            "op-trunc",
            &manifest_json,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &transport_trunc,
            None,
            None,
            None,
        )
        .unwrap_err();
        let _ = srv_trunc.join();
        assert!(err_trunc.code == "network_error" || err_trunc.code == "size_mismatch");

        // 5. Cancellation before/during transfer
        let cancel_flag = AtomicBool::new(true);
        let err_cancel = install_helper_binary_with_transport_in_root(
            &tools,
            "bin:ffmpeg",
            "op-cancel",
            &manifest_json,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &transport_hash,
            Some(&cancel_flag),
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(err_cancel.code, "operation_cancelled");

        // 6. Concurrent operation rejection when ManagedResourceLock is held on acq target
        let canon_tools = validate_managed_root_for(&tools, true, "helper binary").unwrap();
        let acq_root = canon_tools.join(HELPER_ACQ_STAGE_SUBDIR);
        validate_managed_root_for(&acq_root, true, "acq").unwrap();
        let _held = ManagedResourceLock::acquire_with_validated_id(&acq_root, "bin_ffmpeg", "addon")
            .unwrap();
        let err_lock = install_helper_binary_with_transport_in_root(
            &tools,
            "bin:ffmpeg",
            "op-locked",
            &manifest_json,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &transport_hash,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(err_lock.code, "lock_contended");

        let _ = remove_dir_no_follow(&root);
    }

    #[test]
    fn day2_full_install_update_rollback_tamper_removal_and_day1_integration() {
        let root = temp_dir("lifecycle");
        let tools = root.join("tools");
        let out_dir = root.join("media_out");
        fs::create_dir_all(&out_dir).unwrap();
        let key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let cfg = ModelDownloadConfig::default();

        // Build two valid PE FFmpeg mock binaries (v1 extracts real WAV, v2 prints 7.2) + 1 bad probe exe
        let v1_exe = root.join("ffmpeg_v1.exe");
        let v1_code = r#"
use std::io::Write;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "-version") {
        println!("ffmpeg version 7.1.0-fixture");
        return;
    }
    let out_path = args.last().unwrap();
    let data_len: u32 = 16000;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&32000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.resize(44 + data_len as usize, 0);
    std::fs::File::create(out_path).unwrap().write_all(&wav).unwrap();
}
"#;
        compile_synthetic_pe_exe(&root.join("v1.rs"), &v1_exe, v1_code);
        let v1_bytes = fs::read(&v1_exe).unwrap();

        let v2_exe = root.join("ffmpeg_v2.exe");
        compile_synthetic_pe_exe(
            &root.join("v2.rs"),
            &v2_exe,
            r#"fn main() { println!("ffmpeg version 7.2.0-fixture"); }"#,
        );
        let v2_bytes = fs::read(&v2_exe).unwrap();

        let bad_probe_exe = root.join("ffmpeg_bad_probe.exe");
        compile_synthetic_pe_exe(
            &root.join("bad_probe.rs"),
            &bad_probe_exe,
            r#"fn main() { std::process::exit(9); }"#,
        );
        let bad_probe_bytes = fs::read(&bad_probe_exe).unwrap();

        let serve_once = |bytes: Vec<u8>| {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let handle = std::thread::spawn(move || {
                use std::io::Read;
                if let Ok((mut s, _)) = listener.accept() {
                    let mut sink = [0u8; 512];
                    let _ = s.read(&mut sink);
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        bytes.len()
                    );
                    let _ = s.write_all(hdr.as_bytes());
                    let _ = s.write_all(&bytes);
                }
            });
            (addr, handle)
        };

        // Sibling file in deno dir must remain untouched on ffmpeg remove
        fs::create_dir_all(tools.join("deno")).unwrap();
        let sibling_marker = tools.join("deno").join("keep.txt");
        fs::write(&sibling_marker, b"keep-sibling").unwrap();

        // 1. Install v1.0.0
        let m1 = build_signed_helper_manifest(
            &key,
            "bin:ffmpeg",
            "7.1.0",
            "https://cdn.example.invalid/ffmpeg/7.1.0/ffmpeg.exe",
            &v1_bytes,
            "ffmpeg.exe",
        );
        let (addr1, h1) = serve_once(v1_bytes);
        let t1 = crate::model_manager::TestLoopbackTransport::new(vec![(
            "cdn.example.invalid",
            443,
            addr1.port(),
        )]);
        let mut saw_progress = false;
        let mut pcb = |_: &str, _: u8, _: Option<u64>, _: Option<u64>, _: bool| saw_progress = true;
        let res1 = install_helper_binary_with_transport_in_root(
            &tools,
            "bin:ffmpeg",
            "op-v1",
            &m1,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &t1,
            None,
            Some(&mut pcb),
            None,
        )
        .expect("v1 install passes");
        let _ = h1.join();
        assert!(saw_progress);
        assert_eq!(res1.action, "install");
        assert_eq!(res1.status.install_state, HelperBinaryInstallState::InstalledVerified);
        assert_eq!(res1.status.installed_version.as_deref(), Some("7.1.0"));
        assert_eq!(
            res1.status.authenticity_status,
            Some(BinaryAuthenticityStatus::TrustedSignedProvenance)
        );

        // Day 1 integration: resolve_managed_ffmpeg_status & extract_audio_from_managed_ffmpeg succeed!
        let video_path = root.join("sample.mp4");
        fs::write(&video_path, b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00").unwrap();
        let ff_status = crate::media_subtitles::resolve_managed_ffmpeg_status(Some(&tools)).unwrap();
        assert!(ff_status.available);
        let mut noop = |_: &str, _: u8| {};
        let extracted = crate::media_subtitles::extract_audio_from_managed_ffmpeg(
            Some(&tools),
            &video_path,
            &out_dir,
            None,
            Duration::from_secs(10),
            Some(&mut noop),
        )
        .expect("Day 1 extraction succeeds with verified bin:ffmpeg");
        assert_eq!(extracted.audio.sample_rate_hz, 16000);

        // 2. Failed v-bad update preserves working v1 (rollback protection)
        let m_bad = build_signed_helper_manifest(
            &key,
            "bin:ffmpeg",
            "7.9.9-bad",
            "https://cdn.example.invalid/ffmpeg/7.9.9/ffmpeg.exe",
            &bad_probe_bytes,
            "ffmpeg.exe",
        );
        let (addr_bad, h_bad) = serve_once(bad_probe_bytes);
        let t_bad = crate::model_manager::TestLoopbackTransport::new(vec![(
            "cdn.example.invalid",
            443,
            addr_bad.port(),
        )]);
        let err_bad = install_helper_binary_with_transport_in_root(
            &tools,
            "bin:ffmpeg",
            "op-vbad",
            &m_bad,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &t_bad,
            None,
            None,
            None,
        )
        .unwrap_err();
        let _ = h_bad.join();
        assert_eq!(err_bad.code, "invalid_binary");
        let after_bad_scan = scan_helper_binaries_in_root(&tools, None).unwrap();
        let ff_after_bad = after_bad_scan
            .helpers
            .iter()
            .find(|h| h.helper_id == "bin:ffmpeg")
            .unwrap();
        assert!(ff_after_bad.installed);
        assert_eq!(ff_after_bad.installed_version.as_deref(), Some("7.1.0"));

        // 3. Valid update to v2 preserves rollback snapshot -> confirmed rollback restores v1
        let m2 = build_signed_helper_manifest(
            &key,
            "bin:ffmpeg",
            "7.2.0",
            "https://cdn.example.invalid/ffmpeg/7.2.0/ffmpeg.exe",
            &v2_bytes,
            "ffmpeg.exe",
        );
        let (addr2, h2) = serve_once(v2_bytes);
        let t2 = crate::model_manager::TestLoopbackTransport::new(vec![(
            "cdn.example.invalid",
            443,
            addr2.port(),
        )]);
        let res2 = install_helper_binary_with_transport_in_root(
            &tools,
            "bin:ffmpeg",
            "op-v2",
            &m2,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &t2,
            None,
            None,
            None,
        )
        .expect("v2 update succeeds");
        let _ = h2.join();
        assert_eq!(res2.action, "update");
        assert!(res2.rollback_preserved);
        assert!(res2.status.rollback_available);
        assert_eq!(res2.status.installed_version.as_deref(), Some("7.2.0"));

        assert_eq!(
            rollback_helper_binary_in_root(&tools, "bin:ffmpeg", false)
                .unwrap_err()
                .code,
            "confirmation_required"
        );
        let rb = rollback_helper_binary_in_root(&tools, "bin:ffmpeg", true)
            .expect("rollback restores v1");
        assert_eq!(rb.restored_version, "7.1.0");
        assert_eq!(rb.status.installed_version.as_deref(), Some("7.1.0"));

        // 4. Receipt / SHA-256 tamper is detected & BLOCKS Day 1 audio extraction
        let receipt_path = tools.join("ffmpeg").join(HELPER_RECEIPT_FILENAME);
        let tampered = fs::read_to_string(&receipt_path)
            .unwrap()
            .replace("7.1.0", "9.9.9")
            .replace(&res1.status.sha256.clone().unwrap(), &"0".repeat(64));
        fs::write(&receipt_path, tampered).unwrap();

        let ff_tampered =
            crate::media_subtitles::resolve_managed_ffmpeg_status(Some(&tools)).unwrap();
        assert!(!ff_tampered.available);
        assert_eq!(
            ff_tampered.install_state,
            HelperBinaryInstallState::InstalledInvalidBinary
        );
        let err_extract_tampered = crate::media_subtitles::extract_audio_from_managed_ffmpeg(
            Some(&tools),
            &video_path,
            &out_dir,
            None,
            Duration::from_secs(5),
            Some(&mut noop),
        )
        .unwrap_err();
        assert_eq!(
            err_extract_tampered.kind,
            crate::media_subtitles::MediaSubtitleErrorKind::FfmpegInvalid
        );

        // 5. Confirmed removal cleans tools/ffmpeg while unconfirmed fails and sibling deno/ stays untouched
        assert_eq!(
            remove_helper_binary_in_root(&tools, "bin:ffmpeg", false)
                .unwrap_err()
                .code,
            "confirmation_required"
        );
        let rm = remove_helper_binary_in_root(&tools, "bin:ffmpeg", true).unwrap();
        assert!(rm.removed);
        assert_eq!(rm.status.install_state, HelperBinaryInstallState::NotInstalled);
        assert!(!tools.join("ffmpeg").exists());
        assert_eq!(fs::read(&sibling_marker).unwrap(), b"keep-sibling");

        let _ = remove_dir_no_follow(&root);
    }

    #[test]
    fn day14_local_signed_ffmpeg_import_verifies_zip_signature_sha256_pe_rollback_and_fails_closed() {
        use crate::remote_acquisition::AcquisitionPayloadKind;
        use std::sync::atomic::{AtomicBool, Ordering};
        use zip::write::SimpleFileOptions;
        use zip::ZipWriter;

        let root = temp_dir("local_import");
        let tools = root.join("tools");
        let key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let wrong_key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let cfg = ModelDownloadConfig::default();

        let v1_exe = root.join("ffmpeg_v1.exe");
        let v2_exe = root.join("ffmpeg_v2.exe");
        compile_synthetic_pe_exe(
            &root.join("ff1.rs"),
            &v1_exe,
            r#"fn main() { println!("ffmpeg version 7.1.0-local-zip"); }"#,
        );
        compile_synthetic_pe_exe(
            &root.join("ff2.rs"),
            &v2_exe,
            r#"fn main() { println!("ffmpeg version 7.2.0-local-direct"); }"#,
        );
        let v1_bytes = fs::read(&v1_exe).unwrap();
        let v2_bytes = fs::read(&v2_exe).unwrap();

        let zip_v1_path = root.join("ffmpeg-v1.zip");
        {
            let f = File::create(&zip_v1_path).unwrap();
            let mut w = ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            w.start_file("bin/ffmpeg.exe", opts).unwrap();
            w.write_all(&v1_bytes).unwrap();
            w.finish().unwrap();
        }
        let zip_v1_bytes = fs::read(&zip_v1_path).unwrap();

        let manifest_zip_v1 = build_signed_helper_manifest_with_kind(
            &key,
            "bin:ffmpeg",
            "7.1.0",
            "https://cdn.example.invalid/ffmpeg/7.1.0/ffmpeg-win64.zip",
            AcquisitionPayloadKind::ZipArchive,
            &zip_v1_bytes,
            "bin/ffmpeg.exe",
        );

        // 1. Production entrypoint MUST fail closed when trusted production public key is None
        let prod_err = import_local_helper_package_in_root(
            &tools,
            "bin:ffmpeg",
            "op-local-prod",
            &zip_v1_path.to_string_lossy(),
            &manifest_zip_v1,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(prod_err.code, "download_unavailable");
        assert!(!tools.exists());

        // 2. Wrong verification key, tampered SHA-256, ZIP-slip, non-PE binary, traversal, and cancel fail safely
        let wrong_sig_err = import_local_helper_package_with_key_in_root(
            &tools,
            "bin:ffmpeg",
            "op-local-bad-sig",
            &zip_v1_path.to_string_lossy(),
            &manifest_zip_v1,
            Some(&wrong_key.public_spki_b64),
            &cfg,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(wrong_sig_err.code, "invalid_signature");

        let tampered_zip = root.join("tampered.zip");
        let mut tampered_bytes = zip_v1_bytes.clone();
        let tail = tampered_bytes.len() - 1;
        tampered_bytes[tail] ^= 0xFF;
        fs::write(&tampered_zip, &tampered_bytes).unwrap();
        let hash_err = import_local_helper_package_with_key_in_root(
            &tools,
            "bin:ffmpeg",
            "op-local-bad-hash",
            &tampered_zip.to_string_lossy(),
            &manifest_zip_v1,
            Some(&key.public_spki_b64),
            &cfg,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(hash_err.code, "integrity_mismatch");

        let bad_pe_exe = root.join("not_pe.exe");
        let bad_pe_bytes = b"not-a-valid-pe-executable-payload".to_vec();
        fs::write(&bad_pe_exe, &bad_pe_bytes).unwrap();
        let bad_pe_manifest = build_signed_helper_manifest(
            &key,
            "bin:ffmpeg",
            "7.1.0",
            "https://cdn.example.invalid/ffmpeg/7.1.0/bad.exe",
            &bad_pe_bytes,
            "ffmpeg.exe",
        );
        let bad_pe_err = import_local_helper_package_with_key_in_root(
            &tools,
            "bin:ffmpeg",
            "op-local-bad-pe",
            &bad_pe_exe.to_string_lossy(),
            &bad_pe_manifest,
            Some(&key.public_spki_b64),
            &cfg,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(bad_pe_err.code, "invalid_binary");

        let trav_err = import_local_helper_package_with_key_in_root(
            &tools,
            "bin:ffmpeg",
            "op-local-trav",
            "C:\\Temp\\..\\evil.zip",
            &manifest_zip_v1,
            Some(&key.public_spki_b64),
            &cfg,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(trav_err.code, "invalid_input");

        let cancel_flag = AtomicBool::new(true);
        let cancel_err = import_local_helper_package_with_key_in_root(
            &tools,
            "bin:ffmpeg",
            "op-local-cancel",
            &zip_v1_path.to_string_lossy(),
            &manifest_zip_v1,
            Some(&key.public_spki_b64),
            &cfg,
            Some(&cancel_flag),
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(cancel_err.code, "operation_cancelled");
        cancel_flag.store(false, Ordering::Relaxed);

        // 3. Valid signed .zip FFmpeg import succeeds with InstalledVerified receipt and absolute install_path
        let ok1 = import_local_helper_package_with_key_in_root(
            &tools,
            "bin:ffmpeg",
            "op-local-v1",
            &zip_v1_path.to_string_lossy(),
            &manifest_zip_v1,
            Some(&key.public_spki_b64),
            &cfg,
            None,
            None,
            None,
        )
        .expect("verified local zip import succeeds");
        assert_eq!(ok1.action, "install");
        assert_eq!(ok1.status.install_state, HelperBinaryInstallState::InstalledVerified);
        assert_eq!(
            ok1.status.receipt.as_ref().map(|r| r.sanitized_source_url.as_str()),
            Some("local://verified-package")
        );
        assert_eq!(
            ok1.status.receipt.as_ref().map(|r| r.manifest_signature_verified),
            Some(true)
        );
        let abs_path = Path::new(ok1.status.install_path.as_deref().unwrap());
        assert!(abs_path.is_file() && abs_path.is_absolute());

        // 4. Verified direct .exe import updates v1 -> v2 cleanly and preserves rollback
        let manifest_exe_v2 = build_signed_helper_manifest(
            &key,
            "bin:ffmpeg",
            "7.2.0",
            "https://cdn.example.invalid/ffmpeg/7.2.0/ffmpeg.exe",
            &v2_bytes,
            "ffmpeg.exe",
        );
        let ok2 = import_local_helper_package_with_key_in_root(
            &tools,
            "bin:ffmpeg",
            "op-local-v2",
            &v2_exe.to_string_lossy(),
            &manifest_exe_v2,
            Some(&key.public_spki_b64),
            &cfg,
            None,
            None,
            None,
        )
        .expect("verified local direct exe update succeeds");
        assert_eq!(ok2.action, "update");
        assert!(ok2.rollback_preserved);
        assert_eq!(ok2.status.installed_version.as_deref(), Some("7.2.0"));

        let _ = remove_dir_no_follow(&root);
    }
}

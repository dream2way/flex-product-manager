use crate::addons::{
    copy_bounded_stream, validate_entry_safety, MAX_ZIP_ENTRIES, MAX_ZIP_ENTRY_BYTES,
    MAX_ZIP_UNCOMPRESSED_BYTES,
};
use crate::companion_apps;
use crate::crypto_p256;
use crate::helper_binaries;
use crate::model_manager::{
    ensure_non_reparse_subdir, is_disallowed_host_literal, join_safe_rel_path, parse_strict_u64,
    sanitize_model_log_text, sanitize_model_url_for_log, validate_model_download_url,
    validate_redirect_target, validate_safe_relative_artifact_path, validate_sha256_hex,
    HttpStreamTransport, ModelDownloadConfig, ModelDownloadError, ModelDownloadErrorKind,
    ModelLogCb, ModelProgressCb, OpenedHttpStream, ValidatedModelUrl, WinHttpStreamTransport,
};
use crate::native_plugins;
use crate::panels::is_metadata_reparse_point;
use crate::python_environment::{
    check_available_disk_space, check_existing_tree_reparse_free, compute_file_sha256,
    ensure_inside_managed_root_for, next_staging_seq, remove_dir_no_follow, unix_nanos, unix_now,
    validate_managed_root_for, ManagedResourceLock, APP_IDENTIFIER,
};
use crate::storage::inspect_pe_file_readonly;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use zip::ZipArchive;

pub const SIGNED_MANIFEST_SCHEMA_VERSION: u32 = 1;
pub const SIGNED_MANIFEST_FORMAT: &str = "FPM-MANIFEST-V1";
pub const SIGNED_MANIFEST_SIGNATURE_ALG: &str = "ECDSA-P256-SHA256";
pub const ACQUISITION_RECEIPT_SCHEMA_VERSION: u32 = 1;
pub const ACQUISITION_RECEIPT_FORMAT: &str = "fpm-acquisition-receipt-v1";
pub const ACQUISITION_RECEIPT_FILENAME: &str = ".fpm_acquisition_receipt.json";
pub const STAGING_SUBDIR: &str = ".staging";
pub const VERIFIED_SUBDIR: &str = "verified";
pub const MAX_SIGNED_MANIFEST_BYTES: u64 = 512 * 1024;
pub const DEFAULT_MAX_ADDON_ARTIFACT_BYTES: u64 = 512 * 1024 * 1024;

/// Production trust configuration remains intentionally unconfigured in Step 3.
/// No release public key or production host allowlist is embedded until approved
/// clean-room release infrastructure is supplied.
pub const PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64: Option<&str> = None;
pub const PRODUCTION_APPROVED_RELEASE_HOSTS: &[&str] = &[];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum AddonSubsystem {
    NativePlugin,
    HelperBinary,
    CompanionApp,
}

impl AddonSubsystem {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NativePlugin => "native_plugin",
            Self::HelperBinary => "helper_binary",
            Self::CompanionApp => "companion_app",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionPayloadKind {
    DirectBinary,
    ZipArchive,
}

impl AcquisitionPayloadKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DirectBinary => "direct_binary",
            Self::ZipArchive => "zip_archive",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RemoteAcquisitionAvailability {
    DownloadUnavailable,
    VerifiedManifestReady,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ProductionAcquisitionPolicyStatus {
    pub availability: RemoteAcquisitionAvailability,
    pub production_downloads_enabled: bool,
    pub trusted_manifest_public_key_configured: bool,
    pub approved_release_hosts_configured: bool,
    pub authenticode_verification_enforced: bool,
    pub reason: String,
}

pub fn production_acquisition_policy_status() -> ProductionAcquisitionPolicyStatus {
    let pk_ok = PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let hosts_ok = !PRODUCTION_APPROVED_RELEASE_HOSTS.is_empty();
    let enabled = pk_ok && hosts_ok;
    ProductionAcquisitionPolicyStatus {
        availability: if enabled {
            RemoteAcquisitionAvailability::VerifiedManifestReady
        } else {
            RemoteAcquisitionAvailability::DownloadUnavailable
        },
        production_downloads_enabled: enabled,
        trusted_manifest_public_key_configured: pk_ok,
        approved_release_hosts_configured: hosts_ok,
        authenticode_verification_enforced: false,
        reason: if enabled {
            "Trusted manifest verification key and approved hosts configured (Authenticode verification remains unresolved).".to_string()
        } else {
            "Production release manifests, approved HTTPS hosts, and trusted ECDSA P-256 verification public key are not configured; remote downloads remain disabled (download_unavailable).".to_string()
        },
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ManifestSignatureMetadata {
    pub format: String,
    pub algorithm: String,
    pub key_id: String,
    pub signature_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SignedAddonArtifactManifest {
    pub schema_version: u32,
    pub subsystem: AddonSubsystem,
    pub resource_id: String,
    pub version: String,
    pub download_url: String,
    pub payload_kind: AcquisitionPayloadKind,
    pub expected_size_bytes: u64,
    pub expected_sha256: String,
    pub expected_relative_path: String,
    pub signature: ManifestSignatureMetadata,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SignedAddonManifestCatalog {
    pub schema_version: u32,
    pub entries: Vec<SignedAddonArtifactManifest>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionErrorKind {
    DownloadUnavailable,
    InvalidManifest,
    InvalidSignature,
    UnsupportedPlatform,
    ValidationRejected,
    LockContended,
    InsufficientDiskSpace,
    RedirectRejected,
    HttpError(u16),
    NetworkError,
    SizeMismatch,
    IntegrityMismatch,
    InvalidArchive,
    InvalidBinary,
    Cancelled,
    TimedOut,
    PromotionFailed,
}

#[derive(Debug, Clone, Serialize)]
pub struct AcquisitionError {
    pub kind: AcquisitionErrorKind,
    pub message: String,
}

impl AcquisitionError {
    fn new(kind: AcquisitionErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: sanitize_model_log_text(&message.into()),
        }
    }

    fn from_download_error(err: ModelDownloadError) -> Self {
        let kind = match err.kind {
            ModelDownloadErrorKind::UnresolvedMetadata => AcquisitionErrorKind::DownloadUnavailable,
            ModelDownloadErrorKind::ValidationRejected => AcquisitionErrorKind::ValidationRejected,
            ModelDownloadErrorKind::LockContended => AcquisitionErrorKind::LockContended,
            ModelDownloadErrorKind::InsufficientDiskSpace => {
                AcquisitionErrorKind::InsufficientDiskSpace
            }
            ModelDownloadErrorKind::RedirectRejected => AcquisitionErrorKind::RedirectRejected,
            ModelDownloadErrorKind::HttpError(code) => AcquisitionErrorKind::HttpError(code),
            ModelDownloadErrorKind::InvalidRangeResponse
            | ModelDownloadErrorKind::NetworkError => AcquisitionErrorKind::NetworkError,
            ModelDownloadErrorKind::SizeMismatch => AcquisitionErrorKind::SizeMismatch,
            ModelDownloadErrorKind::IntegrityMismatch => AcquisitionErrorKind::IntegrityMismatch,
            ModelDownloadErrorKind::Cancelled => AcquisitionErrorKind::Cancelled,
            ModelDownloadErrorKind::TimedOut => AcquisitionErrorKind::TimedOut,
            ModelDownloadErrorKind::PromotionFailed => AcquisitionErrorKind::PromotionFailed,
        };
        Self {
            kind,
            message: err.message,
        }
    }
}

impl fmt::Display for AcquisitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AcquisitionError {}

#[derive(Debug, Clone)]
pub struct VerifiedManifestTarget {
    pub subsystem: AddonSubsystem,
    pub resource_id: String,
    pub lock_safe_id: String,
    pub version: String,
    pub validated_url: ValidatedModelUrl,
    pub sanitized_url: String,
    pub allowed_hosts: Vec<String>,
    pub payload_kind: AcquisitionPayloadKind,
    pub expected_size_bytes: u64,
    pub expected_sha256: String,
    pub expected_relative_path: String,
    pub key_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VerifiedAcquisitionReceipt {
    pub schema_version: u32,
    pub format: String,
    pub managed_by: String,
    pub subsystem: AddonSubsystem,
    pub resource_id: String,
    pub version: String,
    pub payload_kind: AcquisitionPayloadKind,
    pub sanitized_source_url: String,
    pub payload_size_bytes: u64,
    pub payload_sha256: String,
    pub target_rel_path: String,
    pub target_file_sha256: String,
    pub manifest_format: String,
    pub manifest_algorithm: String,
    pub manifest_key_id: String,
    pub manifest_signature_verified: bool,
    pub authenticode_verified: bool,
    pub authenticity_policy: String,
    pub promoted_at_unix: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct VerifiedAcquisitionResult {
    pub subsystem: AddonSubsystem,
    pub resource_id: String,
    pub version: String,
    pub staged_promoted_dir: String,
    pub target_file_path: String,
    pub payload_size_bytes: u64,
    pub payload_sha256: String,
    pub target_file_sha256: String,
    pub redirects_followed: usize,
    pub sanitized_source_url: String,
    pub manifest_signature_verified: bool,
    pub authenticode_verified: bool,
    pub authenticity_policy: String,
    pub receipt: VerifiedAcquisitionReceipt,
}

pub struct AcquisitionTransferRequest<'a, 'p, 'l> {
    pub managed_root: &'a Path,
    pub manifest: &'a SignedAddonArtifactManifest,
    pub trusted_public_key_b64: Option<&'a str>,
    pub approved_hosts: &'a [&'a str],
    pub config: &'a ModelDownloadConfig,
    pub cancel_flag: Option<&'a AtomicBool>,
    pub progress_cb: Option<ModelProgressCb<'p>>,
    pub log_cb: Option<ModelLogCb<'l>>,
}

pub fn canonical_signed_manifest_message(manifest: &SignedAddonArtifactManifest) -> String {
    [
        SIGNED_MANIFEST_FORMAT.to_string(),
        manifest.schema_version.to_string(),
        manifest.subsystem.as_str().to_string(),
        manifest.resource_id.clone(),
        manifest.version.clone(),
        manifest.download_url.clone(),
        manifest.payload_kind.as_str().to_string(),
        manifest.expected_size_bytes.to_string(),
        manifest.expected_sha256.to_ascii_lowercase(),
        manifest.expected_relative_path.clone(),
        manifest.signature.algorithm.clone(),
        manifest.signature.key_id.clone(),
    ]
    .join("\n")
}

pub fn parse_signed_manifest_json(raw_json: &str) -> Result<SignedAddonArtifactManifest, AcquisitionError> {
    if raw_json.len() as u64 > MAX_SIGNED_MANIFEST_BYTES {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidManifest,
            "Signed manifest JSON exceeds maximum allowed size.",
        ));
    }
    let clean = raw_json.trim_start_matches('\u{feff}');
    serde_json::from_str::<SignedAddonArtifactManifest>(clean).map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::InvalidManifest,
            format!("Invalid signed manifest JSON schema: {}", e),
        )
    })
}

pub fn parse_signed_manifest_catalog_json(
    raw_json: &str,
) -> Result<SignedAddonManifestCatalog, AcquisitionError> {
    if raw_json.len() as u64 > MAX_SIGNED_MANIFEST_BYTES {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidManifest,
            "Signed manifest catalog JSON exceeds maximum allowed size.",
        ));
    }
    let clean = raw_json.trim_start_matches('\u{feff}');
    serde_json::from_str::<SignedAddonManifestCatalog>(clean).map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::InvalidManifest,
            format!("Invalid signed manifest catalog JSON schema: {}", e),
        )
    })
}

fn validate_version_string(raw: &str) -> Result<String, AcquisitionError> {
    let trimmed = raw.trim();
    if trimmed != raw || trimmed.is_empty() || trimmed.len() > 64 {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidManifest,
            "Manifest version must be 1-64 characters without surrounding whitespace.",
        ));
    }
    if trimmed.contains("..")
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
    {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidManifest,
            "Manifest version contains disallowed characters.",
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_key_id(raw: &str) -> Result<String, AcquisitionError> {
    let trimmed = raw.trim();
    if trimmed != raw || trimmed.is_empty() || trimmed.len() > 64 {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidManifest,
            "Manifest signature key_id must be 1-64 characters without surrounding whitespace.",
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
    {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidManifest,
            "Manifest signature key_id contains disallowed characters.",
        ));
    }
    Ok(trimmed.to_string())
}

fn is_floating_latest_url_path(url_path: &str) -> bool {
    let lower = url_path.to_ascii_lowercase();
    lower.split('/').any(|seg| seg == "latest") || lower.ends_with("/latest.json")
}

fn validate_approved_hosts_slice(hosts: &[&str]) -> Result<Vec<String>, AcquisitionError> {
    let mut out = Vec::new();
    for raw in hosts {
        let h = raw.trim().to_ascii_lowercase();
        if h.is_empty()
            || h.contains('*')
            || h.contains('/')
            || h.contains(':')
            || h.contains('@')
            || h.chars().any(|c| c.is_control() || c.is_whitespace())
            || is_disallowed_host_literal(&h)
        {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::ValidationRejected,
                format!("Invalid or unsafe approved host entry '{}'.", raw),
            ));
        }
        if !out.iter().any(|existing| existing == &h) {
            out.push(h);
        }
    }
    if out.is_empty() {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::DownloadUnavailable,
            "No approved release hosts are configured; remote downloads remain disabled (download_unavailable).",
        ));
    }
    Ok(out)
}

fn validate_subsystem_catalog_binding(
    manifest: &SignedAddonArtifactManifest,
    expected_rel_path: &str,
) -> Result<String, AcquisitionError> {
    let leaf_name = expected_rel_path
        .rsplit('/')
        .next()
        .unwrap_or(expected_rel_path);

    match manifest.subsystem {
        AddonSubsystem::NativePlugin => {
            let entry = native_plugins::lookup_native_plugin(&manifest.resource_id).map_err(|e| {
                AcquisitionError::new(AcquisitionErrorKind::InvalidManifest, e)
            })?;
            if !leaf_name.to_ascii_lowercase().ends_with(".aex") {
                return Err(AcquisitionError::new(
                    AcquisitionErrorKind::InvalidManifest,
                    format!(
                        "Native plug-in '{}' expected_relative_path '{}' must target a .aex binary.",
                        entry.id, expected_rel_path
                    ),
                ));
            }
            if let Some(expected_aex) = entry.aex_filename {
                if !leaf_name.eq_ignore_ascii_case(expected_aex) {
                    return Err(AcquisitionError::new(
                        AcquisitionErrorKind::InvalidManifest,
                        format!(
                            "Native plug-in '{}' expected .aex filename '{}', manifest declared '{}'.",
                            entry.id, expected_aex, leaf_name
                        ),
                    ));
                }
            }
            Ok(entry.id.to_string())
        }
        AddonSubsystem::HelperBinary => {
            let entry = helper_binaries::lookup_helper_binary(&manifest.resource_id).map_err(|e| {
                AcquisitionError::new(AcquisitionErrorKind::InvalidManifest, e)
            })?;
            if !leaf_name.eq_ignore_ascii_case(entry.executable_name) {
                return Err(AcquisitionError::new(
                    AcquisitionErrorKind::InvalidManifest,
                    format!(
                        "Helper binary '{}' expected executable '{}', manifest declared '{}'.",
                        entry.id, entry.executable_name, leaf_name
                    ),
                ));
            }
            Ok(format!("bin_{}", entry.slug))
        }
        AddonSubsystem::CompanionApp => {
            let entry = companion_apps::lookup_companion_app(&manifest.resource_id).map_err(|e| {
                AcquisitionError::new(AcquisitionErrorKind::InvalidManifest, e)
            })?;
            if entry.macos_only || !entry.supported_on_windows {
                return Err(AcquisitionError::new(
                    AcquisitionErrorKind::UnsupportedPlatform,
                    format!(
                        "Companion app '{}' is unsupported on Windows.",
                        entry.id
                    ),
                ));
            }
            if !leaf_name.to_ascii_lowercase().ends_with(".exe") {
                return Err(AcquisitionError::new(
                    AcquisitionErrorKind::InvalidManifest,
                    format!(
                        "Companion app '{}' expected_relative_path '{}' must target a .exe binary.",
                        entry.id, expected_rel_path
                    ),
                ));
            }
            Ok(entry.id.to_string())
        }
    }
}

pub fn verify_signed_manifest(
    manifest: &SignedAddonArtifactManifest,
    trusted_public_key_b64: Option<&str>,
    approved_hosts: &[&str],
    max_artifact_size_bytes: u64,
) -> Result<VerifiedManifestTarget, AcquisitionError> {
    verify_signed_manifest_inner(
        manifest,
        trusted_public_key_b64,
        Some(approved_hosts),
        max_artifact_size_bytes,
    )
}

/// Verifies an offline/local signed `FPM-MANIFEST-V1` package manifest using the
/// trusted ECDSA P-256 public key without requiring approved remote HTTPS hosts.
/// Never accepts unsigned manifests or missing trusted verification keys.
pub fn verify_signed_local_manifest(
    manifest: &SignedAddonArtifactManifest,
    trusted_public_key_b64: Option<&str>,
    max_artifact_size_bytes: u64,
) -> Result<VerifiedManifestTarget, AcquisitionError> {
    verify_signed_manifest_inner(
        manifest,
        trusted_public_key_b64,
        None,
        max_artifact_size_bytes,
    )
}

fn verify_signed_manifest_inner(
    manifest: &SignedAddonArtifactManifest,
    trusted_public_key_b64: Option<&str>,
    approved_hosts_opt: Option<&[&str]>,
    max_artifact_size_bytes: u64,
) -> Result<VerifiedManifestTarget, AcquisitionError> {
    let trusted_pk = trusted_public_key_b64
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            AcquisitionError::new(
                AcquisitionErrorKind::DownloadUnavailable,
                "Trusted manifest public key is not configured; remote downloads and unverified local imports remain disabled (download_unavailable).",
            )
        })?;

    crypto_p256::parse_p256_spki_b64_to_xy(trusted_pk).map_err(|e| {
        AcquisitionError::new(AcquisitionErrorKind::InvalidSignature, e)
    })?;

    let approved_host_list = match approved_hosts_opt {
        Some(hosts) => validate_approved_hosts_slice(hosts)?,
        None => Vec::new(),
    };

    if manifest.schema_version != SIGNED_MANIFEST_SCHEMA_VERSION {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidManifest,
            format!(
                "Unsupported signed manifest schema_version {} (expected {}).",
                manifest.schema_version, SIGNED_MANIFEST_SCHEMA_VERSION
            ),
        ));
    }
    if manifest.signature.format != SIGNED_MANIFEST_FORMAT {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidSignature,
            format!(
                "Unexpected manifest signature format '{}' (expected '{}').",
                manifest.signature.format, SIGNED_MANIFEST_FORMAT
            ),
        ));
    }
    if manifest.signature.algorithm != SIGNED_MANIFEST_SIGNATURE_ALG {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidSignature,
            format!(
                "Unsupported manifest signature algorithm '{}' (expected '{}').",
                manifest.signature.algorithm, SIGNED_MANIFEST_SIGNATURE_ALG
            ),
        ));
    }

    let key_id = validate_key_id(&manifest.signature.key_id)?;
    let version = validate_version_string(&manifest.version)?;

    if manifest.expected_size_bytes == 0 {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidManifest,
            "Manifest expected_size_bytes must be greater than zero.",
        ));
    }
    if manifest.expected_size_bytes > max_artifact_size_bytes {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::SizeMismatch,
            format!(
                "Manifest expected_size_bytes ({}) exceeds maximum allowed artifact size ({}).",
                manifest.expected_size_bytes, max_artifact_size_bytes
            ),
        ));
    }

    let expected_sha256 = validate_sha256_hex(&manifest.expected_sha256).map_err(|e| {
        AcquisitionError::new(AcquisitionErrorKind::InvalidManifest, e)
    })?;

    let expected_relative_path =
        validate_safe_relative_artifact_path(&manifest.expected_relative_path).map_err(|e| {
            AcquisitionError::new(AcquisitionErrorKind::InvalidManifest, e)
        })?;

    let lock_safe_id = validate_subsystem_catalog_binding(manifest, &expected_relative_path)?;

    let (validated_url, sanitized_url) = if approved_hosts_opt.is_some() {
        let approved_refs: Vec<&str> = approved_host_list.iter().map(String::as_str).collect();
        let url = validate_model_download_url(&manifest.download_url, &approved_refs).map_err(|e| {
            AcquisitionError::new(AcquisitionErrorKind::ValidationRejected, e)
        })?;

        if is_floating_latest_url_path(&url.path) {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::ValidationRejected,
                "Floating '/latest/' release URLs are disallowed; manifests must bind immutable versioned URLs.",
            ));
        }
        let clean = sanitize_model_url_for_log(&url.normalized_url);
        (url, clean)
    } else {
        (
            ValidatedModelUrl {
                normalized_url: "local://verified-package".to_string(),
                host: "local".to_string(),
                port: 0,
                path: "/verified-package".to_string(),
            },
            "local://verified-package".to_string(),
        )
    };

    let sig_b64 = manifest.signature.signature_b64.trim();
    if sig_b64.is_empty() {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidSignature,
            "Manifest signature_b64 is empty.",
        ));
    }

    let canonical_msg = canonical_signed_manifest_message(manifest);
    let sig_valid = crypto_p256::verify_p256_sha256_signature(
        trusted_pk,
        canonical_msg.as_bytes(),
        sig_b64,
    )
    .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::InvalidSignature, e))?;

    if !sig_valid {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidSignature,
            format!(
                "ECDSA P-256 signature verification failed for '{}' ({}).",
                manifest.resource_id, manifest.subsystem.as_str()
            ),
        ));
    }

    Ok(VerifiedManifestTarget {
        subsystem: manifest.subsystem,
        resource_id: manifest.resource_id.clone(),
        lock_safe_id,
        version,
        validated_url,
        sanitized_url,
        allowed_hosts: approved_host_list,
        payload_kind: manifest.payload_kind,
        expected_size_bytes: manifest.expected_size_bytes,
        expected_sha256,
        expected_relative_path,
        key_id,
    })
}

pub fn verify_signed_manifest_catalog(
    catalog: &SignedAddonManifestCatalog,
    trusted_public_key_b64: Option<&str>,
    approved_hosts: &[&str],
    max_artifact_size_bytes: u64,
) -> Result<Vec<VerifiedManifestTarget>, AcquisitionError> {
    if catalog.schema_version != SIGNED_MANIFEST_SCHEMA_VERSION {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidManifest,
            format!(
                "Unsupported manifest catalog schema_version {} (expected {}).",
                catalog.schema_version, SIGNED_MANIFEST_SCHEMA_VERSION
            ),
        ));
    }
    if catalog.entries.is_empty() {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidManifest,
            "Signed manifest catalog cannot be empty.",
        ));
    }

    let mut seen = HashSet::new();
    let mut verified = Vec::with_capacity(catalog.entries.len());
    for entry in &catalog.entries {
        if !seen.insert((entry.subsystem, entry.resource_id.to_ascii_lowercase())) {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::InvalidManifest,
                format!(
                    "Duplicate resource ID '{}' for subsystem '{}' in manifest catalog.",
                    entry.resource_id,
                    entry.subsystem.as_str()
                ),
            ));
        }
        verified.push(verify_signed_manifest(
            entry,
            trusted_public_key_b64,
            approved_hosts,
            max_artifact_size_bytes,
        )?);
    }
    Ok(verified)
}

struct StagingWorkspaceGuard {
    staging_dir: PathBuf,
    promoted: bool,
}

impl Drop for StagingWorkspaceGuard {
    fn drop(&mut self) {
        if !self.promoted && self.staging_dir.exists() {
            let _ = remove_dir_no_follow(&self.staging_dir);
        }
    }
}

fn check_cancelled(flag: Option<&AtomicBool>) -> bool {
    flag.is_some_and(|f| f.load(Ordering::Acquire))
}

fn emit_progress(
    cb: &mut Option<ModelProgressCb<'_>>,
    stage: &str,
    pct: u8,
    got: Option<u64>,
    total: Option<u64>,
    done: bool,
) {
    if let Some(f) = cb.as_deref_mut() {
        f(&sanitize_model_log_text(stage), pct.min(100), got, total, done);
    }
}

fn emit_log(cb: &mut Option<ModelLogCb<'_>>, level: &str, message: &str) {
    if let Some(f) = cb.as_deref_mut() {
        f(level, &sanitize_model_log_text(message));
    }
}

pub(crate) struct VerifiedStreamSpec<'a> {
    pub resource_id: &'a str,
    pub validated_url: &'a ValidatedModelUrl,
    pub allowed_hosts: &'a [String],
    pub expected_size_bytes: u64,
    pub expected_sha256: &'a str,
}

fn stream_https_payload_to_file(
    target: &VerifiedManifestTarget,
    part_path: &Path,
    config: &ModelDownloadConfig,
    transport: &dyn HttpStreamTransport,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: &mut Option<ModelProgressCb<'_>>,
    log_cb: &mut Option<ModelLogCb<'_>>,
) -> Result<(String, usize), AcquisitionError> {
    let spec = VerifiedStreamSpec {
        resource_id: &target.resource_id,
        validated_url: &target.validated_url,
        allowed_hosts: &target.allowed_hosts,
        expected_size_bytes: target.expected_size_bytes,
        expected_sha256: &target.expected_sha256,
    };
    stream_verified_https_spec_to_file(
        &spec,
        part_path,
        config,
        transport,
        cancel_flag,
        progress_cb,
        log_cb,
    )
}

pub(crate) fn stream_verified_https_spec_to_file(
    target: &VerifiedStreamSpec<'_>,
    part_path: &Path,
    config: &ModelDownloadConfig,
    transport: &dyn HttpStreamTransport,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: &mut Option<ModelProgressCb<'_>>,
    log_cb: &mut Option<ModelLogCb<'_>>,
) -> Result<(String, usize), AcquisitionError> {
    let deadline = Instant::now() + config.overall_timeout;
    let mut allowed_hosts = target.allowed_hosts.to_vec();
    for extra in &config.allowed_redirect_hosts {
        let h = extra.trim().to_ascii_lowercase();
        if !h.is_empty() && !is_disallowed_host_literal(&h) && !allowed_hosts.contains(&h) {
            allowed_hosts.push(h);
        }
    }
    let allowed_refs: Vec<&str> = allowed_hosts.iter().map(String::as_str).collect();

    let mut current_url = target.validated_url.clone();
    let mut redirects_followed = 0usize;

    let mut stream: OpenedHttpStream = loop {
        if check_cancelled(cancel_flag) {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::Cancelled,
                format!("Download of '{}' was cancelled.", target.resource_id),
            ));
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::TimedOut,
                format!("Download of '{}' exceeded overall timeout.", target.resource_id),
            ));
        }

        let eff_connect = config.connect_timeout.min(remaining);
        let eff_read = config.read_timeout.min(remaining);
        let opened = transport
            .open_stream(&current_url, &[], eff_connect, eff_read)
            .map_err(AcquisitionError::from_download_error)?;

        match opened.status {
            301 | 302 | 303 | 307 | 308 => {
                if redirects_followed >= config.max_redirects {
                    return Err(AcquisitionError::new(
                        AcquisitionErrorKind::RedirectRejected,
                        format!(
                            "Download of '{}' exceeded maximum redirect limit ({}).",
                            target.resource_id, config.max_redirects
                        ),
                    ));
                }
                let location = opened
                    .header("location")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| {
                        AcquisitionError::new(
                            AcquisitionErrorKind::RedirectRejected,
                            format!("HTTP {} redirect missing Location header.", opened.status),
                        )
                    })?;
                let next_url = validate_redirect_target(location, &allowed_refs).map_err(|e| {
                    AcquisitionError::new(
                        AcquisitionErrorKind::RedirectRejected,
                        format!("Redirect rejected: {}", e),
                    )
                })?;
                if is_floating_latest_url_path(&next_url.path) {
                    return Err(AcquisitionError::new(
                        AcquisitionErrorKind::RedirectRejected,
                        "Redirect to floating '/latest/' path rejected.",
                    ));
                }
                emit_log(
                    log_cb,
                    "info",
                    &format!(
                        "Validated redirect hop {} for '{}' to {}.",
                        redirects_followed + 1,
                        target.resource_id,
                        sanitize_model_url_for_log(&next_url.normalized_url)
                    ),
                );
                current_url = next_url;
                redirects_followed += 1;
            }
            200 => break opened,
            other => {
                return Err(AcquisitionError::new(
                    AcquisitionErrorKind::HttpError(other),
                    format!("Remote download failed with HTTP status {}.", other),
                ));
            }
        }
    };

    if let Some(enc) = stream.header("content-encoding") {
        let enc_trim = enc.trim();
        if !enc_trim.is_empty() && !enc_trim.eq_ignore_ascii_case("identity") {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::ValidationRejected,
                format!(
                    "Unsupported Content-Encoding '{}' for binary transfer.",
                    sanitize_model_log_text(enc_trim)
                ),
            ));
        }
    }

    let declared_cl = match stream.header("content-length") {
        Some(raw) => {
            let parsed = parse_strict_u64(raw.trim()).ok_or_else(|| {
                AcquisitionError::new(
                    AcquisitionErrorKind::SizeMismatch,
                    format!("Invalid Content-Length header '{}'.", sanitize_model_log_text(raw)),
                )
            })?;
            if parsed > config.max_artifact_size_bytes || parsed != target.expected_size_bytes {
                return Err(AcquisitionError::new(
                    AcquisitionErrorKind::SizeMismatch,
                    format!(
                        "Server Content-Length ({} bytes) does not match manifest expected_size_bytes ({} bytes).",
                        parsed, target.expected_size_bytes
                    ),
                ));
            }
            Some(parsed)
        }
        None => None,
    };

    let mut out_file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(part_path)
        .map_err(|e| {
            AcquisitionError::new(
                AcquisitionErrorKind::NetworkError,
                format!("Failed creating staged download file: {}", e),
            )
        })?;

    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut written: u64 = 0;

    loop {
        if check_cancelled(cancel_flag) {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::Cancelled,
                format!("Download of '{}' was cancelled.", target.resource_id),
            ));
        }
        if Instant::now() >= deadline {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::TimedOut,
                format!("Download of '{}' exceeded overall timeout.", target.resource_id),
            ));
        }

        match stream.body.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if check_cancelled(cancel_flag) {
                    return Err(AcquisitionError::new(
                        AcquisitionErrorKind::Cancelled,
                        format!("Download of '{}' was cancelled.", target.resource_id),
                    ));
                }
                if Instant::now() >= deadline {
                    return Err(AcquisitionError::new(
                        AcquisitionErrorKind::TimedOut,
                        format!("Download of '{}' exceeded overall timeout.", target.resource_id),
                    ));
                }

                let next_total = written.saturating_add(n as u64);
                if next_total > target.expected_size_bytes || next_total > config.max_artifact_size_bytes {
                    return Err(AcquisitionError::new(
                        AcquisitionErrorKind::SizeMismatch,
                        format!(
                            "Streamed payload ({} bytes) exceeded expected size ({} bytes).",
                            next_total, target.expected_size_bytes
                        ),
                    ));
                }

                out_file.write_all(&buf[..n]).map_err(|e| {
                    AcquisitionError::new(
                        AcquisitionErrorKind::NetworkError,
                        format!("Failed writing staged payload chunk: {}", e),
                    )
                })?;
                hasher.update(&buf[..n]);
                written = next_total;

                let pct = ((written.saturating_mul(90)) / target.expected_size_bytes).clamp(2, 90) as u8;
                emit_progress(
                    progress_cb,
                    "Streaming verified payload to staging",
                    pct,
                    Some(written),
                    Some(target.expected_size_bytes),
                    false,
                );
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock => {
                return Err(AcquisitionError::new(
                    AcquisitionErrorKind::TimedOut,
                    format!("Download stream read timed out: {}", e),
                ));
            }
            Err(e) => {
                return Err(AcquisitionError::new(
                    AcquisitionErrorKind::NetworkError,
                    format!("Download stream read failed: {}", e),
                ));
            }
        }
    }

    out_file.flush().map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::NetworkError,
            format!("Failed flushing staged payload: {}", e),
        )
    })?;
    out_file.sync_all().map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::NetworkError,
            format!("Failed syncing staged payload: {}", e),
        )
    })?;
    drop(out_file);

    if let Some(cl) = declared_cl {
        if written != cl {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::NetworkError,
                format!(
                    "Truncated HTTP response for '{}': declared {} bytes, received {} bytes.",
                    target.resource_id, cl, written
                ),
            ));
        }
    }

    if written != target.expected_size_bytes {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::SizeMismatch,
            format!(
                "Downloaded size mismatch for '{}': expected {} bytes, got {} bytes.",
                target.resource_id, target.expected_size_bytes, written
            ),
        ));
    }

    let actual_sha = hex::encode(hasher.finalize());
    if !actual_sha.eq_ignore_ascii_case(&target.expected_sha256) {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::IntegrityMismatch,
            format!(
                "SHA-256 mismatch for '{}': expected {}, got {}.",
                target.resource_id, target.expected_sha256, actual_sha
            ),
        ));
    }

    Ok((actual_sha, redirects_followed))
}

fn stage_direct_binary_payload(
    canon_root: &Path,
    staging_dir: &Path,
    part_path: &Path,
    target: &VerifiedManifestTarget,
) -> Result<(PathBuf, String), AcquisitionError> {
    let pe = inspect_pe_file_readonly(part_path);
    if !pe.pe_valid {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidBinary,
            format!(
                "Downloaded binary '{}' failed read-only PE validation: {}",
                target.resource_id,
                pe.error.unwrap_or_else(|| "invalid PE header".to_string())
            ),
        ));
    }

    let payload_root = ensure_non_reparse_subdir(staging_dir, "payload", true).map_err(|e| {
        AcquisitionError::new(AcquisitionErrorKind::PromotionFailed, e)
    })?;
    let target_path = join_safe_rel_path(&payload_root, &target.expected_relative_path)
        .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::InvalidManifest, e))?;
    ensure_inside_managed_root_for(canon_root, &target_path, "remote addon staging")
        .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::ValidationRejected, e))?;

    if let Some(parent) = target_path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            AcquisitionError::new(
                AcquisitionErrorKind::PromotionFailed,
                format!("Failed creating staged payload parent directory: {}", e),
            )
        })?;
        check_existing_tree_reparse_free(staging_dir).map_err(|e| {
            AcquisitionError::new(AcquisitionErrorKind::ValidationRejected, e)
        })?;
    }

    fs::rename(part_path, &target_path).map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::PromotionFailed,
            format!("Failed moving staged binary into payload tree: {}", e),
        )
    })?;

    let target_sha = compute_file_sha256(&target_path).map_err(|e| {
        AcquisitionError::new(AcquisitionErrorKind::IntegrityMismatch, e)
    })?;

    Ok((target_path, target_sha))
}

fn stage_zip_archive_payload(
    canon_root: &Path,
    staging_dir: &Path,
    part_path: &Path,
    target: &VerifiedManifestTarget,
) -> Result<(PathBuf, String), AcquisitionError> {
    let part_meta = fs::symlink_metadata(part_path).map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::InvalidArchive,
            format!("Unable to inspect staged archive: {}", e),
        )
    })?;
    if is_metadata_reparse_point(&part_meta) || !part_meta.is_file() {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidArchive,
            "Staged archive must be a regular non-reparse file.",
        ));
    }

    let mut file = File::open(part_path).map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::InvalidArchive,
            format!("Failed opening staged archive: {}", e),
        )
    })?;

    let mut archive = ZipArchive::new(&mut file).map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::InvalidArchive,
            format!("Invalid ZIP archive: {}", e),
        )
    })?;

    let entry_count = archive.len();
    if entry_count == 0 || entry_count > MAX_ZIP_ENTRIES {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidArchive,
            format!(
                "ZIP archive entry count {} violates bounds (1..={}).",
                entry_count, MAX_ZIP_ENTRIES
            ),
        ));
    }

    let payload_root = ensure_non_reparse_subdir(staging_dir, "payload", true).map_err(|e| {
        AcquisitionError::new(AcquisitionErrorKind::PromotionFailed, e)
    })?;

    let mut seen_rel_paths = HashSet::new();
    let mut extracted_bytes: u64 = 0;
    let mut found_expected_member = false;
    let expected_posix = target.expected_relative_path.as_str();

    for idx in 0..entry_count {
        let mut entry = archive.by_index(idx).map_err(|e| {
            AcquisitionError::new(
                AcquisitionErrorKind::InvalidArchive,
                format!("Failed reading ZIP entry #{}: {}", idx, e),
            )
        })?;

        let raw_name = entry
            .name()
            .map_err(|e| {
                AcquisitionError::new(
                    AcquisitionErrorKind::InvalidArchive,
                    format!("Invalid ZIP entry name at #{}: {}", idx, e),
                )
            })?
            .to_string();
        let rel = validate_entry_safety(&entry).map_err(|e| {
            AcquisitionError::new(AcquisitionErrorKind::InvalidArchive, e)
        })?;
        let rel_posix = rel.to_string_lossy().replace('\\', "/");

        if !entry.is_dir() && !seen_rel_paths.insert(rel_posix.to_ascii_lowercase()) {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::InvalidArchive,
                format!("Duplicate ZIP member path '{}' rejected.", rel_posix),
            ));
        }

        let out_path = payload_root.join(&rel);
        ensure_inside_managed_root_for(canon_root, &out_path, "remote addon archive extract")
            .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::InvalidArchive, e))?;

        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| {
                AcquisitionError::new(
                    AcquisitionErrorKind::InvalidArchive,
                    format!("Failed creating archive directory: {}", e),
                )
            })?;
            check_existing_tree_reparse_free(&payload_root).map_err(|e| {
                AcquisitionError::new(AcquisitionErrorKind::InvalidArchive, e)
            })?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    AcquisitionError::new(
                        AcquisitionErrorKind::InvalidArchive,
                        format!("Failed creating archive parent directory: {}", e),
                    )
                })?;
                check_existing_tree_reparse_free(&payload_root).map_err(|e| {
                    AcquisitionError::new(AcquisitionErrorKind::InvalidArchive, e)
                })?;
            }
            let mut out = File::create(&out_path).map_err(|e| {
                AcquisitionError::new(
                    AcquisitionErrorKind::InvalidArchive,
                    format!("Failed creating extracted file: {}", e),
                )
            })?;
            let remaining = MAX_ZIP_UNCOMPRESSED_BYTES.saturating_sub(extracted_bytes);
            let copied = copy_bounded_stream(
                &mut entry,
                &mut out,
                MAX_ZIP_ENTRY_BYTES,
                remaining,
                &raw_name,
            )
            .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::InvalidArchive, e))?;
            extracted_bytes = extracted_bytes.saturating_add(copied);

            if rel_posix.eq_ignore_ascii_case(expected_posix) {
                found_expected_member = true;
            }
        }
    }

    drop(archive);
    drop(file);

    if !found_expected_member {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidArchive,
            format!(
                "ZIP archive is missing expected member '{}'.",
                target.expected_relative_path
            ),
        ));
    }

    check_existing_tree_reparse_free(&payload_root).map_err(|e| {
        AcquisitionError::new(AcquisitionErrorKind::InvalidArchive, e)
    })?;

    let extracted_target = join_safe_rel_path(&payload_root, &target.expected_relative_path)
        .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::InvalidArchive, e))?;
    let target_meta = fs::symlink_metadata(&extracted_target).map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::InvalidArchive,
            format!("Expected extracted member is missing: {}", e),
        )
    })?;
    if is_metadata_reparse_point(&target_meta) || !target_meta.is_file() {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidArchive,
            "Expected extracted member must be a regular non-reparse file.",
        ));
    }

    let pe = inspect_pe_file_readonly(&extracted_target);
    if !pe.pe_valid {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InvalidBinary,
            format!(
                "Extracted target '{}' failed read-only PE validation: {}",
                target.expected_relative_path,
                pe.error.unwrap_or_else(|| "invalid PE header".to_string())
            ),
        ));
    }

    let target_sha = compute_file_sha256(&extracted_target).map_err(|e| {
        AcquisitionError::new(AcquisitionErrorKind::IntegrityMismatch, e)
    })?;

    let _ = fs::remove_file(part_path);
    Ok((extracted_target, target_sha))
}

/// Executes verified remote acquisition using an explicit signed manifest, trusted P-256 key,
/// approved host list, and HTTP stream transport.
///
/// Never launches downloaded executables and never writes to Adobe MediaCore.
/// Promotes verified artifacts only into `<managed_root>\verified\<subsystem>\<lock_safe_id>\`
/// after every signature, URL, byte-size, SHA-256, archive, and PE check passes.
pub(crate) fn acquire_with_signed_manifest_and_transport_in_root<'a, 'p, 'l>(
    mut req: AcquisitionTransferRequest<'a, 'p, 'l>,
    transport: &dyn HttpStreamTransport,
) -> Result<VerifiedAcquisitionResult, AcquisitionError> {
    let target = verify_signed_manifest(
        req.manifest,
        req.trusted_public_key_b64,
        req.approved_hosts,
        req.config.max_artifact_size_bytes,
    )?;

    if check_cancelled(req.cancel_flag) {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::Cancelled,
            format!("Acquisition of '{}' was cancelled before starting.", target.resource_id),
        ));
    }

    let canon_root = validate_managed_root_for(req.managed_root, true, "remote addon acquisition")
        .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::ValidationRejected, e))?;

    let _lock =
        ManagedResourceLock::acquire_with_validated_id(&canon_root, &target.lock_safe_id, "addon")
            .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::LockContended, e))?;

    let (subsystem_dir, final_dir, staging_dir) =
        prepare_acquisition_staging_dirs(&canon_root, &target, req.config)?;
    let mut staging_guard = StagingWorkspaceGuard {
        staging_dir: staging_dir.clone(),
        promoted: false,
    };

    emit_progress(
        &mut req.progress_cb,
        "Verified signed manifest; starting HTTPS transfer",
        1,
        Some(0),
        Some(target.expected_size_bytes),
        false,
    );

    let part_path = staging_dir.join("payload.part");
    let (payload_sha256, redirects_followed) = stream_https_payload_to_file(
        &target,
        &part_path,
        req.config,
        transport,
        req.cancel_flag,
        &mut req.progress_cb,
        &mut req.log_cb,
    )?;

    finalize_and_promote_staged_payload(
        target,
        &canon_root,
        &subsystem_dir,
        &final_dir,
        &staging_dir,
        &mut staging_guard,
        &part_path,
        payload_sha256,
        redirects_followed,
        req.config.replace_existing_confirmed,
        req.cancel_flag,
        &mut req.progress_cb,
        &mut req.log_cb,
    )
}

/// Imports and stages a verified local package archive or executable matching an ECDSA P-256
/// signed `FPM-MANIFEST-V1` manifest. Validates path confinement, reparse-free regular file,
/// exact byte size, SHA-256 digest, ZIP-slip/symlink rules, and PE structure prior to promotion.
#[allow(clippy::too_many_arguments)]
pub(crate) fn acquire_local_with_signed_manifest_in_root<'a, 'p, 'l>(
    managed_root: &Path,
    local_package_path: &str,
    manifest: &SignedAddonArtifactManifest,
    trusted_public_key_b64: Option<&'a str>,
    config: &'a ModelDownloadConfig,
    cancel_flag: Option<&'a AtomicBool>,
    mut progress_cb: Option<ModelProgressCb<'p>>,
    mut log_cb: Option<ModelLogCb<'l>>,
) -> Result<VerifiedAcquisitionResult, AcquisitionError> {
    let target = verify_signed_local_manifest(
        manifest,
        trusted_public_key_b64,
        config.max_artifact_size_bytes,
    )?;

    if check_cancelled(cancel_flag) {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::Cancelled,
            format!("Local import of '{}' was cancelled before starting.", target.resource_id),
        ));
    }

    let validated_local = crate::storage::validate_windows_local_path(local_package_path)
        .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::ValidationRejected, e))?;
    let local_meta = fs::symlink_metadata(&validated_local).map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::ValidationRejected,
            format!("Local package '{}' is not accessible: {}", validated_local.display(), e),
        )
    })?;
    if is_metadata_reparse_point(&local_meta) || !local_meta.is_file() {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::ValidationRejected,
            "Local package path must be a regular non-reparse file.",
        ));
    }

    let ext = validated_local
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match target.payload_kind {
        AcquisitionPayloadKind::ZipArchive if ext != "zip" => {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::ValidationRejected,
                "Manifest specifies zip_archive payload; local file must have a .zip extension.",
            ));
        }
        AcquisitionPayloadKind::DirectBinary if ext != "exe" && ext != "aex" => {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::ValidationRejected,
                "Manifest specifies direct_binary payload; local file must have an .exe or .aex extension.",
            ));
        }
        _ => {}
    }

    let actual_size = local_meta.len();
    if actual_size != target.expected_size_bytes {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::SizeMismatch,
            format!(
                "Local package size ({} bytes) does not match manifest expected_size_bytes ({} bytes).",
                actual_size, target.expected_size_bytes
            ),
        ));
    }

    let canon_root = validate_managed_root_for(managed_root, true, "local addon acquisition")
        .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::ValidationRejected, e))?;
    let _lock =
        ManagedResourceLock::acquire_with_validated_id(&canon_root, &target.lock_safe_id, "addon")
            .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::LockContended, e))?;

    let (subsystem_dir, final_dir, staging_dir) =
        prepare_acquisition_staging_dirs(&canon_root, &target, config)?;
    let mut staging_guard = StagingWorkspaceGuard {
        staging_dir: staging_dir.clone(),
        promoted: false,
    };

    emit_progress(
        &mut progress_cb,
        "Verified signed manifest; hashing local package into staging",
        5,
        Some(0),
        Some(target.expected_size_bytes),
        false,
    );

    let part_path = staging_dir.join("payload.part");
    let mut src_file = File::open(&validated_local).map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::ValidationRejected,
            format!("Failed opening local package '{}': {}", validated_local.display(), e),
        )
    })?;
    let mut out_file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&part_path)
        .map_err(|e| {
            AcquisitionError::new(
                AcquisitionErrorKind::PromotionFailed,
                format!("Failed creating staged package file: {}", e),
            )
        })?;

    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut written: u64 = 0;
    loop {
        if check_cancelled(cancel_flag) {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::Cancelled,
                format!("Local import of '{}' was cancelled.", target.resource_id),
            ));
        }
        match src_file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let next_total = written.saturating_add(n as u64);
                if next_total > target.expected_size_bytes || next_total > config.max_artifact_size_bytes {
                    return Err(AcquisitionError::new(
                        AcquisitionErrorKind::SizeMismatch,
                        format!(
                            "Local package read ({} bytes) exceeded expected size ({} bytes).",
                            next_total, target.expected_size_bytes
                        ),
                    ));
                }
                out_file.write_all(&buf[..n]).map_err(|e| {
                    AcquisitionError::new(
                        AcquisitionErrorKind::PromotionFailed,
                        format!("Failed writing staged local package chunk: {}", e),
                    )
                })?;
                hasher.update(&buf[..n]);
                written = next_total;
                let pct = ((written.saturating_mul(85)) / target.expected_size_bytes).clamp(5, 90) as u8;
                emit_progress(
                    &mut progress_cb,
                    "Verifying SHA-256 of local package in staging",
                    pct,
                    Some(written),
                    Some(target.expected_size_bytes),
                    false,
                );
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                return Err(AcquisitionError::new(
                    AcquisitionErrorKind::ValidationRejected,
                    format!("Failed reading local package '{}': {}", validated_local.display(), e),
                ));
            }
        }
    }
    out_file.sync_all().map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::PromotionFailed,
            format!("Failed syncing staged local package: {}", e),
        )
    })?;
    drop(out_file);

    if written != target.expected_size_bytes {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::SizeMismatch,
            format!(
                "Local package copied ({} bytes) did not match expected size ({} bytes).",
                written, target.expected_size_bytes
            ),
        ));
    }

    let payload_sha256 = hex::encode(hasher.finalize());
    if !payload_sha256.eq_ignore_ascii_case(&target.expected_sha256) {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::IntegrityMismatch,
            format!(
                "Local package SHA-256 mismatch for '{}' (expected {}, got {}).",
                target.resource_id, target.expected_sha256, payload_sha256
            ),
        ));
    }

    finalize_and_promote_staged_payload(
        target,
        &canon_root,
        &subsystem_dir,
        &final_dir,
        &staging_dir,
        &mut staging_guard,
        &part_path,
        payload_sha256,
        0,
        config.replace_existing_confirmed,
        cancel_flag,
        &mut progress_cb,
        &mut log_cb,
    )
}

fn prepare_acquisition_staging_dirs(
    canon_root: &Path,
    target: &VerifiedManifestTarget,
    config: &ModelDownloadConfig,
) -> Result<(PathBuf, PathBuf, PathBuf), AcquisitionError> {
    let verified_root = ensure_non_reparse_subdir(canon_root, VERIFIED_SUBDIR, true)
        .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::PromotionFailed, e))?;
    let subsystem_dir =
        ensure_non_reparse_subdir(&verified_root, target.subsystem.as_str(), true)
            .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::PromotionFailed, e))?;
    let final_dir = subsystem_dir.join(&target.lock_safe_id);
    ensure_inside_managed_root_for(canon_root, &final_dir, "verified addon promotion")
        .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::PromotionFailed, e))?;

    if !config.replace_existing_confirmed && fs::symlink_metadata(&final_dir).is_ok() {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::PromotionFailed,
            format!(
                "Verified staged directory for '{}' is already occupied; explicit replacement confirmation is required.",
                target.resource_id
            ),
        ));
    }

    let disk_req = target
        .expected_size_bytes
        .saturating_add(config.min_free_disk_margin_bytes);
    let disk = check_available_disk_space(canon_root, disk_req)
        .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::InsufficientDiskSpace, e))?;
    if !disk.sufficient {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::InsufficientDiskSpace,
            format!(
                "Insufficient free disk space at '{}': {} bytes available, {} required.",
                disk.path, disk.available_bytes, disk.required_bytes
            ),
        ));
    }

    let staging_root = ensure_non_reparse_subdir(canon_root, STAGING_SUBDIR, true)
        .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::PromotionFailed, e))?;
    let staging_dir_name = format!(
        "{}.{}.{}.{}",
        target.lock_safe_id,
        std::process::id(),
        next_staging_seq(),
        unix_nanos()
    );
    let staging_dir = staging_root.join(staging_dir_name);
    ensure_inside_managed_root_for(canon_root, &staging_dir, "remote addon staging")
        .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::PromotionFailed, e))?;
    fs::create_dir(&staging_dir).map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::PromotionFailed,
            format!("Failed creating staging directory: {}", e),
        )
    })?;

    Ok((subsystem_dir, final_dir, staging_dir))
}

#[allow(clippy::too_many_arguments)]
fn finalize_and_promote_staged_payload(
    target: VerifiedManifestTarget,
    canon_root: &Path,
    subsystem_dir: &Path,
    final_dir: &Path,
    staging_dir: &Path,
    staging_guard: &mut StagingWorkspaceGuard,
    part_path: &Path,
    payload_sha256: String,
    redirects_followed: usize,
    replace_existing_confirmed: bool,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: &mut Option<ModelProgressCb<'_>>,
    log_cb: &mut Option<ModelLogCb<'_>>,
) -> Result<VerifiedAcquisitionResult, AcquisitionError> {
    emit_progress(
        progress_cb,
        "Validating staged payload and binary structure",
        93,
        Some(target.expected_size_bytes),
        Some(target.expected_size_bytes),
        false,
    );

    let (_, target_file_sha256) = match target.payload_kind {
        AcquisitionPayloadKind::DirectBinary => {
            stage_direct_binary_payload(canon_root, staging_dir, part_path, &target)?
        }
        AcquisitionPayloadKind::ZipArchive => {
            stage_zip_archive_payload(canon_root, staging_dir, part_path, &target)?
        }
    };

    if check_cancelled(cancel_flag) {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::Cancelled,
            format!("Acquisition of '{}' was cancelled before promotion.", target.resource_id),
        ));
    }

    let authenticity_policy = "manifest_p256_verified_authenticode_unresolved".to_string();
    let receipt = VerifiedAcquisitionReceipt {
        schema_version: ACQUISITION_RECEIPT_SCHEMA_VERSION,
        format: ACQUISITION_RECEIPT_FORMAT.to_string(),
        managed_by: APP_IDENTIFIER.to_string(),
        subsystem: target.subsystem,
        resource_id: target.resource_id.clone(),
        version: target.version.clone(),
        payload_kind: target.payload_kind,
        sanitized_source_url: target.sanitized_url.clone(),
        payload_size_bytes: target.expected_size_bytes,
        payload_sha256: payload_sha256.clone(),
        target_rel_path: target.expected_relative_path.clone(),
        target_file_sha256: target_file_sha256.clone(),
        manifest_format: SIGNED_MANIFEST_FORMAT.to_string(),
        manifest_algorithm: SIGNED_MANIFEST_SIGNATURE_ALG.to_string(),
        manifest_key_id: target.key_id.clone(),
        manifest_signature_verified: true,
        authenticode_verified: false,
        authenticity_policy: authenticity_policy.clone(),
        promoted_at_unix: unix_now(),
    };

    let receipt_json = serde_json::to_string_pretty(&receipt).map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::PromotionFailed,
            format!("Failed serializing acquisition receipt: {}", e),
        )
    })?;
    let receipt_path = staging_dir.join(ACQUISITION_RECEIPT_FILENAME);
    let mut rf = File::create(&receipt_path).map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::PromotionFailed,
            format!("Failed creating acquisition receipt: {}", e),
        )
    })?;
    rf.write_all(receipt_json.as_bytes()).map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::PromotionFailed,
            format!("Failed writing acquisition receipt: {}", e),
        )
    })?;
    rf.sync_all().map_err(|e| {
        AcquisitionError::new(
            AcquisitionErrorKind::PromotionFailed,
            format!("Failed syncing acquisition receipt: {}", e),
        )
    })?;
    drop(rf);

    if let Ok(dest_meta) = fs::symlink_metadata(final_dir) {
        if is_metadata_reparse_point(&dest_meta) {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::PromotionFailed,
                "Destination directory is a reparse point; refusing promotion.",
            ));
        }
        if !replace_existing_confirmed {
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::PromotionFailed,
                "Destination directory is occupied; explicit confirmation is required.",
            ));
        }
        check_existing_tree_reparse_free(final_dir)
            .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::PromotionFailed, e))?;

        let backup_dir = subsystem_dir.join(format!(
            ".backup.{}.{}.{}",
            target.lock_safe_id,
            std::process::id(),
            next_staging_seq()
        ));
        fs::rename(final_dir, &backup_dir).map_err(|e| {
            AcquisitionError::new(
                AcquisitionErrorKind::PromotionFailed,
                format!("Unable to back up existing verified directory: {}", e),
            )
        })?;
        if let Err(rename_err) = fs::rename(staging_dir, final_dir) {
            let _ = fs::rename(&backup_dir, final_dir);
            return Err(AcquisitionError::new(
                AcquisitionErrorKind::PromotionFailed,
                format!("Failed promoting staged addon ({}); previous copy restored.", rename_err),
            ));
        }
        staging_guard.promoted = true;
        let _ = remove_dir_no_follow(&backup_dir);
    } else {
        fs::rename(staging_dir, final_dir).map_err(|e| {
            AcquisitionError::new(
                AcquisitionErrorKind::PromotionFailed,
                format!("Failed promoting verified staged addon: {}", e),
            )
        })?;
        staging_guard.promoted = true;
    }

    let promoted_payload_root = final_dir.join("payload");
    let target_file_path = join_safe_rel_path(&promoted_payload_root, &target.expected_relative_path)
        .map_err(|e| AcquisitionError::new(AcquisitionErrorKind::PromotionFailed, e))?;

    emit_progress(
        progress_cb,
        "Verified acquisition staged cleanly",
        100,
        Some(target.expected_size_bytes),
        Some(target.expected_size_bytes),
        true,
    );
    emit_log(
        log_cb,
        "info",
        &format!(
            "Verified and staged '{}' ({}) v{} from {} (manifest P-256 verified; Authenticode unresolved).",
            target.resource_id,
            target.subsystem.as_str(),
            target.version,
            target.sanitized_url
        ),
    );

    Ok(VerifiedAcquisitionResult {
        subsystem: target.subsystem,
        resource_id: target.resource_id,
        version: target.version,
        staged_promoted_dir: final_dir.to_string_lossy().to_string(),
        target_file_path: target_file_path.to_string_lossy().to_string(),
        payload_size_bytes: target.expected_size_bytes,
        payload_sha256,
        target_file_sha256,
        redirects_followed,
        sanitized_source_url: target.sanitized_url,
        manifest_signature_verified: true,
        authenticode_verified: false,
        authenticity_policy,
        receipt,
    })
}

/// Production acquisition entrypoint wired to `WinHttpStreamTransport` and the compiled
/// production trust configuration (`PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64` and
/// `PRODUCTION_APPROVED_RELEASE_HOSTS`). Fails closed with `DownloadUnavailable` until
/// authoritative production release configuration is supplied.
pub fn acquire_production_addon_with_manifest(
    managed_root: &Path,
    manifest: &SignedAddonArtifactManifest,
    config: &ModelDownloadConfig,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<ModelProgressCb<'_>>,
    log_cb: Option<ModelLogCb<'_>>,
) -> Result<VerifiedAcquisitionResult, AcquisitionError> {
    let status = production_acquisition_policy_status();
    if !status.production_downloads_enabled {
        return Err(AcquisitionError::new(
            AcquisitionErrorKind::DownloadUnavailable,
            status.reason,
        ));
    }

    let transport = WinHttpStreamTransport;
    acquire_with_signed_manifest_and_transport_in_root(
        AcquisitionTransferRequest {
            managed_root,
            manifest,
            trusted_public_key_b64: PRODUCTION_TRUSTED_MANIFEST_PUBLIC_KEY_B64,
            approved_hosts: PRODUCTION_APPROVED_RELEASE_HOSTS,
            config,
            cancel_flag,
            progress_cb,
            log_cb,
        },
        &transport,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto_p256::test_support::EphemeralP256TestKey;
    use crate::model_manager::TestLoopbackTransport;
    use std::io::Cursor;
    use std::time::Duration;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    fn fresh_temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fpm_m6_step3_{}_{}_{}",
            name,
            std::process::id(),
            unix_nanos()
        ));
        let _ = remove_dir_no_follow(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn minimal_pe64_payload(extra_tag: &[u8]) -> Vec<u8> {
        let mut buf = vec![0u8; 512 + extra_tag.len()];
        buf[0..2].copy_from_slice(b"MZ");
        buf[60..64].copy_from_slice(&0x80u32.to_le_bytes());
        let p = 0x80usize;
        buf[p..p + 4].copy_from_slice(b"PE\0\0");
        buf[p + 4..p + 6].copy_from_slice(&0x8664u16.to_le_bytes());
        buf[p + 20..p + 22].copy_from_slice(&240u16.to_le_bytes());
        buf[p + 22..p + 24].copy_from_slice(&0x0022u16.to_le_bytes());
        buf[p + 24..p + 26].copy_from_slice(&0x020Bu16.to_le_bytes());
        buf[512..].copy_from_slice(extra_tag);
        buf
    }

    fn build_zip_bytes(entries: &[(&str, &[u8], Option<u32>)]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = ZipWriter::new(&mut cursor);
            for (name, data, unix_mode) in entries {
                let mut opts = SimpleFileOptions::default();
                if let Some(mode) = unix_mode {
                    opts = opts.unix_permissions(*mode);
                }
                zw.start_file(*name, opts).unwrap();
                zw.write_all(data).unwrap();
            }
            zw.finish().unwrap();
        }
        cursor.into_inner()
    }

    fn build_symlink_zip_bytes(name: &str, target: &str) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = ZipWriter::new(&mut cursor);
            zw.add_symlink(name, target, SimpleFileOptions::default())
                .unwrap();
            zw.finish().unwrap();
        }
        cursor.into_inner()
    }

    fn build_raw_traversal_zip_bytes(malicious_name: &str, data: &[u8]) -> Vec<u8> {
        // Build a minimal stored ZIP archive whose filename bypasses ZipWriter normalization
        // so we directly test `validate_entry_safety` rejection of `../` entries.
        let name_bytes = malicious_name.as_bytes();
        let crc = crc32_ieee(data);
        let mut local = Vec::new();
        local.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        local.extend_from_slice(&20u16.to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(&crc.to_le_bytes());
        local.extend_from_slice(&(data.len() as u32).to_le_bytes());
        local.extend_from_slice(&(data.len() as u32).to_le_bytes());
        local.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        local.extend_from_slice(&0u16.to_le_bytes());
        local.extend_from_slice(name_bytes);
        local.extend_from_slice(data);

        let central_offset = local.len() as u32;
        let mut central = Vec::new();
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(name_bytes);

        let mut eocd = Vec::new();
        eocd.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        eocd.extend_from_slice(&0u16.to_le_bytes());
        eocd.extend_from_slice(&0u16.to_le_bytes());
        eocd.extend_from_slice(&1u16.to_le_bytes());
        eocd.extend_from_slice(&1u16.to_le_bytes());
        eocd.extend_from_slice(&(central.len() as u32).to_le_bytes());
        eocd.extend_from_slice(&central_offset.to_le_bytes());
        eocd.extend_from_slice(&0u16.to_le_bytes());

        let mut out = local;
        out.extend_from_slice(&central);
        out.extend_from_slice(&eocd);
        out
    }

    fn crc32_ieee(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    #[allow(clippy::too_many_arguments)]
    fn sign_manifest(
        key: &EphemeralP256TestKey,
        subsystem: AddonSubsystem,
        resource_id: &str,
        version: &str,
        download_url: &str,
        payload_kind: AcquisitionPayloadKind,
        payload: &[u8],
        expected_relative_path: &str,
    ) -> SignedAddonArtifactManifest {
        let mut manifest = SignedAddonArtifactManifest {
            schema_version: SIGNED_MANIFEST_SCHEMA_VERSION,
            subsystem,
            resource_id: resource_id.to_string(),
            version: version.to_string(),
            download_url: download_url.to_string(),
            payload_kind,
            expected_size_bytes: payload.len() as u64,
            expected_sha256: sha256_hex(payload),
            expected_relative_path: expected_relative_path.to_string(),
            signature: ManifestSignatureMetadata {
                format: SIGNED_MANIFEST_FORMAT.to_string(),
                algorithm: SIGNED_MANIFEST_SIGNATURE_ALG.to_string(),
                key_id: "test-key-1".to_string(),
                signature_b64: String::new(),
            },
        };
        let msg = canonical_signed_manifest_message(&manifest);
        manifest.signature.signature_b64 = key.sign(msg.as_bytes());
        manifest
    }

    fn read_http_req(stream: &mut std::net::TcpStream) -> String {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 16384 {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&buf).to_string()
    }

    fn staging_is_empty(root: &Path) -> bool {
        let st = root.join(STAGING_SUBDIR);
        if !st.exists() {
            return true;
        }
        fs::read_dir(&st).map(|mut rd| rd.next().is_none()).unwrap_or(false)
    }

    #[test]
    fn production_catalog_and_policy_remain_disabled_fail_closed() {
        let status = production_acquisition_policy_status();
        assert_eq!(status.availability, RemoteAcquisitionAvailability::DownloadUnavailable);
        assert!(!status.production_downloads_enabled);
        assert!(!status.trusted_manifest_public_key_configured);
        assert!(!status.approved_release_hosts_configured);
        assert!(!status.authenticode_verification_enforced);

        // Verify all Step 1 catalogs remain unresolved/untrusted with no source URLs or checksums.
        for p in native_plugins::list_native_plugin_catalog() {
            assert!(p.source_url.is_none());
            assert!(p.expected_sha256.is_none());
            assert!(!p.publisher_authenticity_verified);
        }
        for h in helper_binaries::list_helper_binary_catalog() {
            assert!(h.source_url.is_none());
            assert!(h.expected_sha256.is_none());
            assert!(!h.publisher_authenticity_verified);
        }
        for a in companion_apps::list_companion_app_catalog() {
            assert!(a.source_url.is_none());
            assert!(a.expected_sha256.is_none());
            assert!(!a.publisher_authenticity_verified);
        }

        let key = EphemeralP256TestKey::generate();
        let payload = minimal_pe64_payload(b"prod-block");
        let manifest = sign_manifest(
            &key,
            AddonSubsystem::NativePlugin,
            "flex-preview",
            "1.0.0",
            "https://releases.example.invalid/flex-preview/1.0.0/FlexPreview.aex",
            AcquisitionPayloadKind::DirectBinary,
            &payload,
            "FlexPreview.aex",
        );

        let base = fresh_temp_root("prod_disabled");
        let target_root = base.join("never_created");
        let err = acquire_production_addon_with_manifest(
            &target_root,
            &manifest,
            &ModelDownloadConfig::default(),
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(err.kind, AcquisitionErrorKind::DownloadUnavailable);
        assert!(!target_root.exists());

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn manifest_signature_schema_host_and_url_validation_fail_closed() {
        let key = EphemeralP256TestKey::generate();
        let other_key = EphemeralP256TestKey::generate();
        let payload = minimal_pe64_payload(b"manifest-tests");
        let valid_url = "https://cdn.example.invalid/plugins/flex-preview/1.2.0/FlexPreview.aex";

        let valid = sign_manifest(
            &key,
            AddonSubsystem::NativePlugin,
            "flex-preview",
            "1.2.0",
            valid_url,
            AcquisitionPayloadKind::DirectBinary,
            &payload,
            "FlexPreview.aex",
        );

        // 1. Valid signed manifest passes
        let verified = verify_signed_manifest(
            &valid,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            DEFAULT_MAX_ADDON_ARTIFACT_BYTES,
        )
        .expect("valid signed manifest");
        assert_eq!(verified.resource_id, "flex-preview");

        // 2. Wrong public key / invalid signature rejected
        assert_eq!(
            verify_signed_manifest(
                &valid,
                Some(&other_key.public_spki_b64),
                &["cdn.example.invalid"],
                DEFAULT_MAX_ADDON_ARTIFACT_BYTES,
            )
            .unwrap_err()
            .kind,
            AcquisitionErrorKind::InvalidSignature
        );

        let mut bad_sig = valid.clone();
        bad_sig.signature.signature_b64 = "AAAA".to_string();
        assert_eq!(
            verify_signed_manifest(
                &bad_sig,
                Some(&key.public_spki_b64),
                &["cdn.example.invalid"],
                DEFAULT_MAX_ADDON_ARTIFACT_BYTES,
            )
            .unwrap_err()
            .kind,
            AcquisitionErrorKind::InvalidSignature
        );

        // 3. Modified manifest after signing rejected
        let mut tampered_ver = valid.clone();
        tampered_ver.version = "1.2.1".to_string();
        assert_eq!(
            verify_signed_manifest(
                &tampered_ver,
                Some(&key.public_spki_b64),
                &["cdn.example.invalid"],
                DEFAULT_MAX_ADDON_ARTIFACT_BYTES,
            )
            .unwrap_err()
            .kind,
            AcquisitionErrorKind::InvalidSignature
        );

        let mut tampered_hash = valid.clone();
        tampered_hash.expected_sha256 = "f".repeat(64);
        assert_eq!(
            verify_signed_manifest(
                &tampered_hash,
                Some(&key.public_spki_b64),
                &["cdn.example.invalid"],
                DEFAULT_MAX_ADDON_ARTIFACT_BYTES,
            )
            .unwrap_err()
            .kind,
            AcquisitionErrorKind::InvalidSignature
        );

        // 4. Unknown schema version & missing fields in JSON rejected
        let mut bad_schema = valid.clone();
        bad_schema.schema_version = 99;
        assert_eq!(
            verify_signed_manifest(
                &bad_schema,
                Some(&key.public_spki_b64),
                &["cdn.example.invalid"],
                DEFAULT_MAX_ADDON_ARTIFACT_BYTES,
            )
            .unwrap_err()
            .kind,
            AcquisitionErrorKind::InvalidManifest
        );
        assert_eq!(
            parse_signed_manifest_json(r#"{"schema_version":1}"#)
                .unwrap_err()
                .kind,
            AcquisitionErrorKind::InvalidManifest
        );

        // 5. Unknown resource ID & macOS-only flex-dial rejected
        let unknown_id = sign_manifest(
            &key,
            AddonSubsystem::NativePlugin,
            "unknown-plugin-id",
            "1.0.0",
            valid_url,
            AcquisitionPayloadKind::DirectBinary,
            &payload,
            "Unknown.aex",
        );
        assert_eq!(
            verify_signed_manifest(
                &unknown_id,
                Some(&key.public_spki_b64),
                &["cdn.example.invalid"],
                DEFAULT_MAX_ADDON_ARTIFACT_BYTES,
            )
            .unwrap_err()
            .kind,
            AcquisitionErrorKind::InvalidManifest
        );

        let flex_dial = sign_manifest(
            &key,
            AddonSubsystem::CompanionApp,
            "flex-dial",
            "1.0.0",
            "https://cdn.example.invalid/apps/flex-dial/1.0.0/FlexDial.exe",
            AcquisitionPayloadKind::DirectBinary,
            &payload,
            "FlexDial.exe",
        );
        assert_eq!(
            verify_signed_manifest(
                &flex_dial,
                Some(&key.public_spki_b64),
                &["cdn.example.invalid"],
                DEFAULT_MAX_ADDON_ARTIFACT_BYTES,
            )
            .unwrap_err()
            .kind,
            AcquisitionErrorKind::UnsupportedPlatform
        );

        // 6. Unapproved host, HTTP URL, and floating /latest/ URL rejected
        assert_eq!(
            verify_signed_manifest(
                &valid,
                Some(&key.public_spki_b64),
                &["other-cdn.example.invalid"],
                DEFAULT_MAX_ADDON_ARTIFACT_BYTES,
            )
            .unwrap_err()
            .kind,
            AcquisitionErrorKind::ValidationRejected
        );

        let http_manifest = sign_manifest(
            &key,
            AddonSubsystem::NativePlugin,
            "flex-preview",
            "1.2.0",
            "http://cdn.example.invalid/plugins/flex-preview/1.2.0/FlexPreview.aex",
            AcquisitionPayloadKind::DirectBinary,
            &payload,
            "FlexPreview.aex",
        );
        assert_eq!(
            verify_signed_manifest(
                &http_manifest,
                Some(&key.public_spki_b64),
                &["cdn.example.invalid"],
                DEFAULT_MAX_ADDON_ARTIFACT_BYTES,
            )
            .unwrap_err()
            .kind,
            AcquisitionErrorKind::ValidationRejected
        );

        let floating_latest = sign_manifest(
            &key,
            AddonSubsystem::HelperBinary,
            "bin:yt-dlp",
            "2026.1.0",
            "https://cdn.example.invalid/yt-dlp/releases/latest/download/yt-dlp.exe",
            AcquisitionPayloadKind::DirectBinary,
            &payload,
            "yt-dlp.exe",
        );
        assert_eq!(
            verify_signed_manifest(
                &floating_latest,
                Some(&key.public_spki_b64),
                &["cdn.example.invalid"],
                DEFAULT_MAX_ADDON_ARTIFACT_BYTES,
            )
            .unwrap_err()
            .kind,
            AcquisitionErrorKind::ValidationRejected
        );

        // 7. Duplicate resource IDs in catalog rejected
        let dup_catalog = SignedAddonManifestCatalog {
            schema_version: SIGNED_MANIFEST_SCHEMA_VERSION,
            entries: vec![valid.clone(), valid],
        };
        assert_eq!(
            verify_signed_manifest_catalog(
                &dup_catalog,
                Some(&key.public_spki_b64),
                &["cdn.example.invalid"],
                DEFAULT_MAX_ADDON_ARTIFACT_BYTES,
            )
            .unwrap_err()
            .kind,
            AcquisitionErrorKind::InvalidManifest
        );
    }

    #[test]
    fn synthetic_https_acquisition_succeeds_across_all_three_subsystems_without_touching_mediacore() {
        let base = fresh_temp_root("success_all_subsystems");
        let root = base.join("staged_addons");
        let key = EphemeralP256TestKey::generate();

        // A. NativePlugin direct .aex binary
        let aex_bytes = minimal_pe64_payload(b"flex-preview-v1");
        let aex_manifest = sign_manifest(
            &key,
            AddonSubsystem::NativePlugin,
            "flex-preview",
            "1.0.0",
            "https://cdn.example.invalid/plugins/FlexPreview.aex",
            AcquisitionPayloadKind::DirectBinary,
            &aex_bytes,
            "FlexPreview.aex",
        );

        // B. HelperBinary ZIP archive containing deno.exe
        let deno_exe = minimal_pe64_payload(b"deno-pe");
        let deno_zip = build_zip_bytes(&[("bin/deno.exe", &deno_exe, None)]);
        let deno_manifest = sign_manifest(
            &key,
            AddonSubsystem::HelperBinary,
            "bin:deno",
            "2.1.0",
            "https://cdn.example.invalid/tools/deno-2.1.0.zip",
            AcquisitionPayloadKind::ZipArchive,
            &deno_zip,
            "bin/deno.exe",
        );

        // C. CompanionApp ZIP archive containing FlexBrowser.exe
        let app_exe = minimal_pe64_payload(b"flexbrowser-pe");
        let app_zip = build_zip_bytes(&[("FlexBrowser.exe", &app_exe, None)]);
        let app_manifest = sign_manifest(
            &key,
            AddonSubsystem::CompanionApp,
            "flexbrowser",
            "1.5.0",
            "https://cdn.example.invalid/apps/FlexBrowser-1.5.0.zip",
            AcquisitionPayloadKind::ZipArchive,
            &app_zip,
            "FlexBrowser.exe",
        );

        for (manifest, body) in [
            (&aex_manifest, aex_bytes.clone()),
            (&deno_manifest, deno_zip.clone()),
            (&app_manifest, app_zip.clone()),
        ] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let srv = std::thread::spawn(move || {
                let (mut s, _) = listener.accept().unwrap();
                let _ = read_http_req(&mut s);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                s.write_all(hdr.as_bytes()).unwrap();
                s.write_all(&body).unwrap();
            });
            let transport = TestLoopbackTransport::new(vec![("cdn.example.invalid", 443, port)]);
            let res = acquire_with_signed_manifest_and_transport_in_root(
                AcquisitionTransferRequest {
                    managed_root: &root,
                    manifest,
                    trusted_public_key_b64: Some(&key.public_spki_b64),
                    approved_hosts: &["cdn.example.invalid"],
                    config: &ModelDownloadConfig::default(),
                    cancel_flag: None,
                    progress_cb: None,
                    log_cb: None,
                },
                &transport,
            )
            .expect("synthetic acquisition succeeds");
            srv.join().unwrap();

            assert!(res.manifest_signature_verified);
            assert!(!res.authenticode_verified);
            assert_eq!(
                res.authenticity_policy,
                "manifest_p256_verified_authenticode_unresolved"
            );
            assert!(Path::new(&res.target_file_path).is_file());
            assert!(Path::new(&res.staged_promoted_dir)
                .join(ACQUISITION_RECEIPT_FILENAME)
                .is_file());
            assert!(staging_is_empty(&root));
        }

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn synthetic_redirects_size_sha256_truncation_cancel_timeout_and_zip_attacks_fail_without_promotion() {
        let base = fresh_temp_root("failure_matrix");
        let root = base.join("staged_addons");
        let key = EphemeralP256TestKey::generate();

        let good_pe = minimal_pe64_payload(b"helper-v1");
        let good_manifest = sign_manifest(
            &key,
            AddonSubsystem::HelperBinary,
            "bin:ffmpeg",
            "7.0.0",
            "https://cdn1.example.invalid/ffmpeg/7.0.0/ffmpeg.exe",
            AcquisitionPayloadKind::DirectBinary,
            &good_pe,
            "ffmpeg.exe",
        );

        // 1. Redirect to unapproved host rejected
        {
            let l1 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let p1 = l1.local_addr().unwrap().port();
            let t1 = std::thread::spawn(move || {
                let (mut s, _) = l1.accept().unwrap();
                let _ = read_http_req(&mut s);
                let _ = s.write_all(b"HTTP/1.1 302 Found\r\nLocation: https://evil.example.invalid/ffmpeg.exe\r\nConnection: close\r\n\r\n");
            });
            let transport = TestLoopbackTransport::new(vec![("cdn1.example.invalid", 443, p1)]);
            let err = acquire_with_signed_manifest_and_transport_in_root(
                AcquisitionTransferRequest {
                    managed_root: &root,
                    manifest: &good_manifest,
                    trusted_public_key_b64: Some(&key.public_spki_b64),
                    approved_hosts: &["cdn1.example.invalid"],
                    config: &ModelDownloadConfig::default(),
                    cancel_flag: None,
                    progress_cb: None,
                    log_cb: None,
                },
                &transport,
            )
            .unwrap_err();
            t1.join().unwrap();
            assert_eq!(err.kind, AcquisitionErrorKind::RedirectRejected);
            assert!(staging_is_empty(&root));
        }

        // 2. Size mismatch (wrong Content-Length)
        {
            let l1 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let p1 = l1.local_addr().unwrap().port();
            let t1 = std::thread::spawn(move || {
                let (mut s, _) = l1.accept().unwrap();
                let _ = read_http_req(&mut s);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 99999\r\nConnection: close\r\n\r\n");
            });
            let transport = TestLoopbackTransport::new(vec![("cdn1.example.invalid", 443, p1)]);
            let err = acquire_with_signed_manifest_and_transport_in_root(
                AcquisitionTransferRequest {
                    managed_root: &root,
                    manifest: &good_manifest,
                    trusted_public_key_b64: Some(&key.public_spki_b64),
                    approved_hosts: &["cdn1.example.invalid"],
                    config: &ModelDownloadConfig::default(),
                    cancel_flag: None,
                    progress_cb: None,
                    log_cb: None,
                },
                &transport,
            )
            .unwrap_err();
            t1.join().unwrap();
            assert_eq!(err.kind, AcquisitionErrorKind::SizeMismatch);
            assert!(staging_is_empty(&root));
        }

        // 3. SHA-256 mismatch (exact length, wrong content)
        {
            let mut bad_pe = good_pe.clone();
            bad_pe[512] ^= 0xFF;
            let l1 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let p1 = l1.local_addr().unwrap().port();
            let t1 = std::thread::spawn(move || {
                let (mut s, _) = l1.accept().unwrap();
                let _ = read_http_req(&mut s);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bad_pe.len()
                );
                s.write_all(hdr.as_bytes()).unwrap();
                s.write_all(&bad_pe).unwrap();
            });
            let transport = TestLoopbackTransport::new(vec![("cdn1.example.invalid", 443, p1)]);
            let err = acquire_with_signed_manifest_and_transport_in_root(
                AcquisitionTransferRequest {
                    managed_root: &root,
                    manifest: &good_manifest,
                    trusted_public_key_b64: Some(&key.public_spki_b64),
                    approved_hosts: &["cdn1.example.invalid"],
                    config: &ModelDownloadConfig::default(),
                    cancel_flag: None,
                    progress_cb: None,
                    log_cb: None,
                },
                &transport,
            )
            .unwrap_err();
            t1.join().unwrap();
            assert_eq!(err.kind, AcquisitionErrorKind::IntegrityMismatch);
            assert!(staging_is_empty(&root));
        }

        // 4. Truncated transfer
        {
            let l1 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let p1 = l1.local_addr().unwrap().port();
            let part = good_pe[..100].to_vec();
            let expected_len = good_pe.len();
            let t1 = std::thread::spawn(move || {
                let (mut s, _) = l1.accept().unwrap();
                let _ = read_http_req(&mut s);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    expected_len
                );
                s.write_all(hdr.as_bytes()).unwrap();
                s.write_all(&part).unwrap();
            });
            let transport = TestLoopbackTransport::new(vec![("cdn1.example.invalid", 443, p1)]);
            let err = acquire_with_signed_manifest_and_transport_in_root(
                AcquisitionTransferRequest {
                    managed_root: &root,
                    manifest: &good_manifest,
                    trusted_public_key_b64: Some(&key.public_spki_b64),
                    approved_hosts: &["cdn1.example.invalid"],
                    config: &ModelDownloadConfig::default(),
                    cancel_flag: None,
                    progress_cb: None,
                    log_cb: None,
                },
                &transport,
            )
            .unwrap_err();
            t1.join().unwrap();
            assert_eq!(err.kind, AcquisitionErrorKind::NetworkError);
            assert!(staging_is_empty(&root));
        }

        // 5. Cancellation mid-stream
        {
            let cancel = AtomicBool::new(false);
            let l1 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let p1 = l1.local_addr().unwrap().port();
            let (tx, rx) = std::sync::mpsc::channel::<()>();
            let part1 = good_pe[..64].to_vec();
            let part2 = good_pe[64..].to_vec();
            let expected_len = good_pe.len();
            let t1 = std::thread::spawn(move || {
                let (mut s, _) = l1.accept().unwrap();
                let _ = read_http_req(&mut s);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    expected_len
                );
                let _ = s.write_all(hdr.as_bytes());
                let _ = s.write_all(&part1);
                let _ = s.flush();
                let _ = rx.recv();
                let _ = s.write_all(&part2);
            });
            let transport = TestLoopbackTransport::new(vec![("cdn1.example.invalid", 443, p1)]);
            let mut pcb = |_stage: &str, _pct: u8, got: Option<u64>, _total: Option<u64>, _done: bool| {
                if got.unwrap_or(0) >= 64 {
                    cancel.store(true, Ordering::Release);
                    let _ = tx.send(());
                }
            };
            let err = acquire_with_signed_manifest_and_transport_in_root(
                AcquisitionTransferRequest {
                    managed_root: &root,
                    manifest: &good_manifest,
                    trusted_public_key_b64: Some(&key.public_spki_b64),
                    approved_hosts: &["cdn1.example.invalid"],
                    config: &ModelDownloadConfig::default(),
                    cancel_flag: Some(&cancel),
                    progress_cb: Some(&mut pcb),
                    log_cb: None,
                },
                &transport,
            )
            .unwrap_err();
            t1.join().unwrap();
            assert_eq!(err.kind, AcquisitionErrorKind::Cancelled);
            assert!(staging_is_empty(&root));
        }

        // 6. Timeout during read
        {
            let l1 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let p1 = l1.local_addr().unwrap().port();
            let expected_len = good_pe.len();
            let t1 = std::thread::spawn(move || {
                let (mut s, _) = l1.accept().unwrap();
                let _ = read_http_req(&mut s);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    expected_len
                );
                let _ = s.write_all(hdr.as_bytes());
                let _ = s.flush();
                std::thread::sleep(Duration::from_millis(350));
            });
            let transport = TestLoopbackTransport::new(vec![("cdn1.example.invalid", 443, p1)]);
            let cfg = ModelDownloadConfig {
                read_timeout: Duration::from_millis(80),
                overall_timeout: Duration::from_millis(120),
                ..Default::default()
            };
            let err = acquire_with_signed_manifest_and_transport_in_root(
                AcquisitionTransferRequest {
                    managed_root: &root,
                    manifest: &good_manifest,
                    trusted_public_key_b64: Some(&key.public_spki_b64),
                    approved_hosts: &["cdn1.example.invalid"],
                    config: &cfg,
                    cancel_flag: None,
                    progress_cb: None,
                    log_cb: None,
                },
                &transport,
            )
            .unwrap_err();
            t1.join().unwrap();
            assert_eq!(err.kind, AcquisitionErrorKind::TimedOut);
            assert!(staging_is_empty(&root));
        }

        // 7. ZIP traversal, ZIP symlink entry, missing expected member, and non-PE member all fail cleanly
        let zip_traversal = build_raw_traversal_zip_bytes("../evil.aex", &minimal_pe64_payload(b"evil"));
        let zip_symlink = build_symlink_zip_bytes("FlexPreview.aex", "/etc/passwd");
        let zip_missing_member = build_zip_bytes(&[("Other.aex", &minimal_pe64_payload(b"other"), None)]);
        let zip_invalid_pe = build_zip_bytes(&[("FlexPreview.aex", b"not-a-pe-executable", None)]);

        for (bad_zip, expected_kind) in [
            (zip_traversal, AcquisitionErrorKind::InvalidArchive),
            (zip_symlink, AcquisitionErrorKind::InvalidArchive),
            (zip_missing_member, AcquisitionErrorKind::InvalidArchive),
            (zip_invalid_pe, AcquisitionErrorKind::InvalidBinary),
        ] {
            let zip_manifest = sign_manifest(
                &key,
                AddonSubsystem::NativePlugin,
                "flex-preview",
                "1.0.0",
                "https://cdn1.example.invalid/FlexPreview.zip",
                AcquisitionPayloadKind::ZipArchive,
                &bad_zip,
                "FlexPreview.aex",
            );
            let l1 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let p1 = l1.local_addr().unwrap().port();
            let srv = std::thread::spawn(move || {
                let (mut s, _) = l1.accept().unwrap();
                let _ = read_http_req(&mut s);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bad_zip.len()
                );
                s.write_all(hdr.as_bytes()).unwrap();
                s.write_all(&bad_zip).unwrap();
            });
            let transport = TestLoopbackTransport::new(vec![("cdn1.example.invalid", 443, p1)]);
            let err = acquire_with_signed_manifest_and_transport_in_root(
                AcquisitionTransferRequest {
                    managed_root: &root,
                    manifest: &zip_manifest,
                    trusted_public_key_b64: Some(&key.public_spki_b64),
                    approved_hosts: &["cdn1.example.invalid"],
                    config: &ModelDownloadConfig::default(),
                    cancel_flag: None,
                    progress_cb: None,
                    log_cb: None,
                },
                &transport,
            )
            .unwrap_err();
            srv.join().unwrap();
            assert_eq!(err.kind, expected_kind);
            assert!(staging_is_empty(&root));
        }

        // Verify zero promotions happened across all failure cases above.
        assert!(!root.join(VERIFIED_SUBDIR).join("helper_binary").join("bin_ffmpeg").exists());
        assert!(!root.join(VERIFIED_SUBDIR).join("native_plugin").join("flex-preview").exists());

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn failed_replacement_preserves_existing_verified_artifact_and_winhttp_rejects_unsafe_urls() {
        let base = fresh_temp_root("preserve_v1");
        let root = base.join("staged_addons");
        let key = EphemeralP256TestKey::generate();

        let v1_pe = minimal_pe64_payload(b"v1-ytdlp");
        let v1_sha = sha256_hex(&v1_pe);
        let v1_manifest = sign_manifest(
            &key,
            AddonSubsystem::HelperBinary,
            "bin:yt-dlp",
            "2026.1.0",
            "https://cdn.example.invalid/yt-dlp/2026.1.0/yt-dlp.exe",
            AcquisitionPayloadKind::DirectBinary,
            &v1_pe,
            "yt-dlp.exe",
        );

        let l1 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p1 = l1.local_addr().unwrap().port();
        let v1_srv = v1_pe.clone();
        let t1 = std::thread::spawn(move || {
            let (mut s, _) = l1.accept().unwrap();
            let _ = read_http_req(&mut s);
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                v1_srv.len()
            );
            s.write_all(hdr.as_bytes()).unwrap();
            s.write_all(&v1_srv).unwrap();
        });
        let transport1 = TestLoopbackTransport::new(vec![("cdn.example.invalid", 443, p1)]);
        let res1 = acquire_with_signed_manifest_and_transport_in_root(
            AcquisitionTransferRequest {
                managed_root: &root,
                manifest: &v1_manifest,
                trusted_public_key_b64: Some(&key.public_spki_b64),
                approved_hosts: &["cdn.example.invalid"],
                config: &ModelDownloadConfig::default(),
                cancel_flag: None,
                progress_cb: None,
                log_cb: None,
            },
            &transport1,
        )
        .expect("v1 acquisition succeeds");
        t1.join().unwrap();
        assert_eq!(res1.target_file_sha256, v1_sha);

        // Attempt v2 with wrong SHA-256 and replace_existing_confirmed=true -> must preserve v1
        let v2_expected = minimal_pe64_payload(b"v2-ytdlp-expected");
        let v2_tampered = minimal_pe64_payload(b"v2-ytdlp-tampered");
        let v2_manifest = sign_manifest(
            &key,
            AddonSubsystem::HelperBinary,
            "bin:yt-dlp",
            "2026.2.0",
            "https://cdn.example.invalid/yt-dlp/2026.2.0/yt-dlp.exe",
            AcquisitionPayloadKind::DirectBinary,
            &v2_expected,
            "yt-dlp.exe",
        );
        let l2 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p2 = l2.local_addr().unwrap().port();
        let t2 = std::thread::spawn(move || {
            let (mut s, _) = l2.accept().unwrap();
            let _ = read_http_req(&mut s);
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                v2_tampered.len()
            );
            s.write_all(hdr.as_bytes()).unwrap();
            s.write_all(&v2_tampered).unwrap();
        });
        let transport2 = TestLoopbackTransport::new(vec![("cdn.example.invalid", 443, p2)]);
        let cfg_replace = ModelDownloadConfig {
            replace_existing_confirmed: true,
            ..Default::default()
        };
        let err = acquire_with_signed_manifest_and_transport_in_root(
            AcquisitionTransferRequest {
                managed_root: &root,
                manifest: &v2_manifest,
                trusted_public_key_b64: Some(&key.public_spki_b64),
                approved_hosts: &["cdn.example.invalid"],
                config: &cfg_replace,
                cancel_flag: None,
                progress_cb: None,
                log_cb: None,
            },
            &transport2,
        )
        .unwrap_err();
        t2.join().unwrap();
        assert_eq!(err.kind, AcquisitionErrorKind::IntegrityMismatch);
        assert!(staging_is_empty(&root));
        assert_eq!(
            compute_file_sha256(Path::new(&res1.target_file_path)).unwrap(),
            v1_sha
        );

        // WinHttpStreamTransport path rejects HTTP & localhost before any socket I/O
        let localhost_manifest = sign_manifest(
            &key,
            AddonSubsystem::HelperBinary,
            "bin:yt-dlp",
            "2026.2.0",
            "https://127.0.0.1/yt-dlp.exe",
            AcquisitionPayloadKind::DirectBinary,
            &v2_expected,
            "yt-dlp.exe",
        );
        let winhttp_err = acquire_with_signed_manifest_and_transport_in_root(
            AcquisitionTransferRequest {
                managed_root: &root,
                manifest: &localhost_manifest,
                trusted_public_key_b64: Some(&key.public_spki_b64),
                approved_hosts: &["127.0.0.1"],
                config: &ModelDownloadConfig::default(),
                cancel_flag: None,
                progress_cb: None,
                log_cb: None,
            },
            &WinHttpStreamTransport,
        )
        .unwrap_err();
        assert_eq!(winhttp_err.kind, AcquisitionErrorKind::ValidationRejected);

        let _ = remove_dir_no_follow(&base);
    }
}

use crate::addons::validate_package_id;
use crate::model_manager::{
    sanitize_model_log_text, HttpStreamTransport, IntegrityMode, ModelAvailability,
    ModelDownloadConfig, ModelLogCb, ModelMetadataStatus, ModelProgressCb, ModelProvenance,
};
use crate::panels::is_metadata_reparse_point;
use crate::python_environment::{
    check_ancestors_and_self_reparse_free, check_existing_tree_reparse_free, compute_file_sha256,
    ensure_inside_managed_root_for, next_staging_seq, paths_equal_case_insensitive,
    reject_raw_dot_segments, remove_dir_no_follow, resolve_windows_local_appdata, unix_now,
    validate_managed_root_for, ManagedResourceLock, APP_IDENTIFIER,
};
use crate::remote_acquisition::{
    self, acquire_with_signed_manifest_and_transport_in_root, parse_signed_manifest_json,
    production_acquisition_policy_status, AcquisitionError, AcquisitionErrorKind,
    AcquisitionTransferRequest, AddonSubsystem, ProductionAcquisitionPolicyStatus,
    SignedAddonArtifactManifest, SIGNED_MANIFEST_FORMAT, SIGNED_MANIFEST_SIGNATURE_ALG,
};
use crate::storage::{
    self, canonicalize_existing_or_ancestor, inspect_pe_file_readonly, is_windows_reserved_name,
    PeInspectionResult,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub const NATIVE_PLUGIN_CATALOG_SCHEMA_VERSION: u32 = 1;
pub const NATIVE_PLUGIN_RECEIPT_SCHEMA_VERSION: u32 = 1;
pub const NATIVE_PLUGIN_RECEIPT_FORMAT: &str = "fpm-native-plugin-receipt-v1";
pub const NATIVE_PLUGIN_ROLLBACK_META_FILENAME: &str = ".fpm_rollback_meta.json";
pub const NATIVE_PLUGINS_STATE_DIRNAME: &str = "native_plugins_state";
pub const NATIVE_PLUGIN_RECEIPTS_SUBDIR: &str = "receipts";
pub const NATIVE_PLUGIN_ROLLBACK_SUBDIR: &str = "rollback";
pub const NATIVE_PLUGIN_ACQ_STAGE_SUBDIR: &str = "acq_stage";
const MAX_PLUGIN_RECEIPT_BYTES: u64 = 128 * 1024;
pub const MAX_MEDIACORE_SCAN_ENTRIES: usize = 256;
pub const MAX_MEDIACORE_SCAN_DEPTH: usize = 1;
pub const MAX_AEX_HASH_BYTES: u64 = 512 * 1024 * 1024;
const MAX_VERSION_FILE_BYTES: u64 = 256;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NativePluginInstallKind {
    Single,
    Suite,
    Manual,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BinaryAuthenticityStatus {
    UnverifiedLocalHashOnly,
    TrustedSignedProvenance,
    InvalidOrCorrupt,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NativePluginInstallState {
    NotInstalled,
    InstalledVerified,
    InstalledUnverified,
    InstalledInvalidBinary,
    RejectedReparsePoint,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NativePluginReceipt {
    pub schema_version: u32,
    pub format: String,
    pub plugin_id: String,
    pub aex_filename: String,
    pub version: String,
    pub payload_sha256: String,
    pub target_file_sha256: String,
    pub sanitized_source_url: String,
    pub manifest_format: String,
    pub manifest_algorithm: String,
    pub manifest_key_id: String,
    pub manifest_signature_verified: bool,
    pub authenticode_verified: bool,
    pub target_install_path: String,
    pub promoted_at_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct NativePluginRollbackMeta {
    schema_version: u32,
    plugin_id: String,
    aex_filename: String,
    expected_aex_sha256: String,
    snapshot_version: Option<String>,
    prior_receipt: Option<NativePluginReceipt>,
    saved_at_unix: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NativePluginOperationError {
    pub code: String,
    pub message: String,
    pub hint: Option<String>,
}

impl fmt::Display for NativePluginOperationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl NativePluginOperationError {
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
            AcquisitionErrorKind::ValidationRejected => "validation_rejected",
            AcquisitionErrorKind::UnsupportedPlatform => "unsupported_platform",
            AcquisitionErrorKind::RedirectRejected => "redirect_rejected",
            AcquisitionErrorKind::HttpError(_) | AcquisitionErrorKind::NetworkError => {
                "network_error"
            }
            AcquisitionErrorKind::SizeMismatch | AcquisitionErrorKind::IntegrityMismatch => {
                "integrity_mismatch"
            }
            AcquisitionErrorKind::InvalidArchive => "invalid_archive",
            AcquisitionErrorKind::InvalidBinary => "invalid_binary",
            AcquisitionErrorKind::Cancelled => "cancelled",
            AcquisitionErrorKind::TimedOut => "operation_timed_out",
            AcquisitionErrorKind::LockContended => "lock_contended",
            AcquisitionErrorKind::InsufficientDiskSpace => "insufficient_disk_space",
            AcquisitionErrorKind::PromotionFailed => "promotion_failed",
        };
        Self::new(code, err.message, None)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NativePluginCatalogEntry {
    pub id: &'static str,
    pub display_name: &'static str,
    pub aex_filename: Option<&'static str>,
    pub install_kind: NativePluginInstallKind,
    pub requires_license_key: bool,
    pub feature_relationship: &'static str,
    pub target_relative_dir: &'static str,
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

pub const NATIVE_PLUGIN_CATALOG: [NativePluginCatalogEntry; 12] = [
    NativePluginCatalogEntry {
        id: "flex-preview",
        display_name: "Flex Preview",
        aex_filename: Some("FlexPreview.aex"),
        install_kind: NativePluginInstallKind::Single,
        requires_license_key: false,
        feature_relationship: "Flex GUI Pro > FX & ADV RIGS > Force Preview Render",
        target_relative_dir: "Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Reference .aex filename confirmed; clean-room distribution URL, size, version, and SHA-256 remain unresolved.",
    },
    NativePluginCatalogEntry {
        id: "flex-particles",
        display_name: "Flex Particle Simulator",
        aex_filename: Some("FlexParticleSimulator.aex"),
        install_kind: NativePluginInstallKind::Single,
        requires_license_key: false,
        feature_relationship: "Flex GUI Pro > FX & ADV RIGS > Particle Simulator",
        target_relative_dir: "Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Reference .aex filename confirmed; clean-room distribution URL, size, version, and SHA-256 remain unresolved.",
    },
    NativePluginCatalogEntry {
        id: "flex-studio-effect",
        display_name: "Flex STUDIO",
        aex_filename: Some("FlexStudio.aex"),
        install_kind: NativePluginInstallKind::Single,
        requires_license_key: false,
        feature_relationship: "Flex GUI Pro > FX & ADV RIGS > Flex Studio",
        target_relative_dir: "Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Reference .aex filename confirmed; clean-room distribution URL, size, version, and SHA-256 remain unresolved.",
    },
    NativePluginCatalogEntry {
        id: "flex-studio-warp",
        display_name: "Flex Studio Warp",
        aex_filename: Some("FlexStudioWarp.aex"),
        install_kind: NativePluginInstallKind::Single,
        requires_license_key: false,
        feature_relationship: "Flex Studio > tracking",
        target_relative_dir: "Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Reference .aex filename confirmed; clean-room distribution URL, size, version, and SHA-256 remain unresolved.",
    },
    NativePluginCatalogEntry {
        id: "flex-nemitrix",
        display_name: "Flex Nemitrix",
        aex_filename: None,
        install_kind: NativePluginInstallKind::Suite,
        requires_license_key: true,
        feature_relationship: "After Effects & Premiere Pro GPU effects suite",
        target_relative_dir: "Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Suite entry requiring key-based activation; exact Windows .aex file inventory, signed manifest, and checksums remain unresolved.",
    },
    NativePluginCatalogEntry {
        id: "flex-wheel",
        display_name: "Flex Wheel",
        aex_filename: Some("FlexWheel.aex"),
        install_kind: NativePluginInstallKind::Manual,
        requires_license_key: false,
        feature_relationship: "Radial speed menu for After Effects and Premiere Pro",
        target_relative_dir: "Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Reference .aex filename confirmed; authoritative clean-room manifest and publisher verification remain unresolved.",
    },
    NativePluginCatalogEntry {
        id: "flex-liquid-glass",
        display_name: "Flex Liquid Glass",
        aex_filename: Some("FlexLiquidGlass.aex"),
        install_kind: NativePluginInstallKind::Single,
        requires_license_key: false,
        feature_relationship: "After Effects optical refraction effect",
        target_relative_dir: "Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Reference .aex filename confirmed; authoritative clean-room manifest and publisher verification remain unresolved.",
    },
    NativePluginCatalogEntry {
        id: "flex-masker",
        display_name: "Flex Masker",
        aex_filename: Some("FlexMasker.aex"),
        install_kind: NativePluginInstallKind::Single,
        requires_license_key: false,
        feature_relationship: "After Effects matte selection and baking",
        target_relative_dir: "Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Reference .aex filename confirmed; authoritative clean-room manifest and publisher verification remain unresolved.",
    },
    NativePluginCatalogEntry {
        id: "flex-mosaic-max",
        display_name: "Flex Mosaic MAX",
        aex_filename: Some("FlexMosaicMAX.aex"),
        install_kind: NativePluginInstallKind::Single,
        requires_license_key: false,
        feature_relationship: "After Effects selective mosaic and blur",
        target_relative_dir: "Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Reference .aex filename confirmed; authoritative clean-room manifest and publisher verification remain unresolved.",
    },
    NativePluginCatalogEntry {
        id: "flex-grid",
        display_name: "Flex Grid",
        aex_filename: Some("FlexGrid.aex"),
        install_kind: NativePluginInstallKind::Single,
        requires_license_key: false,
        feature_relationship: "Flex GUI Pro > Shape Tools > Flex Grid",
        target_relative_dir: "Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Reference .aex filename confirmed; authoritative clean-room manifest and publisher verification remain unresolved.",
    },
    NativePluginCatalogEntry {
        id: "flex-glow",
        display_name: "Flex Glow",
        aex_filename: Some("FlexGlow.aex"),
        install_kind: NativePluginInstallKind::Single,
        requires_license_key: false,
        feature_relationship: "After Effects exponential glow",
        target_relative_dir: "Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Reference .aex filename confirmed; authoritative clean-room manifest and publisher verification remain unresolved.",
    },
    NativePluginCatalogEntry {
        id: "flex-command-console",
        display_name: "Flex Command Console",
        aex_filename: Some("FlexSwitcher.aex"),
        install_kind: NativePluginInstallKind::Single,
        requires_license_key: false,
        feature_relationship: "Flex GUI Pro global shortcuts and command palette",
        target_relative_dir: "Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Reference .aex filename confirmed; authoritative clean-room manifest and publisher verification remain unresolved.",
    },
];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DetectedAexArtifact {
    pub plugin_id: Option<String>,
    pub filename: String,
    pub install_path: String,
    pub size_bytes: u64,
    pub sha256: Option<String>,
    pub pe_valid: bool,
    pub machine: Option<String>,
    pub detected_version: Option<String>,
    pub authenticity_status: BinaryAuthenticityStatus,
    pub authenticity_note: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NativePluginDiscoveryStatus {
    pub plugin_id: String,
    pub display_name: String,
    pub aex_filename: Option<String>,
    pub install_kind: NativePluginInstallKind,
    pub requires_license_key: bool,
    pub install_state: NativePluginInstallState,
    pub installed: bool,
    pub install_path: Option<String>,
    pub detected_version: Option<String>,
    pub installed_version: Option<String>,
    pub latest_verified_version: Option<String>,
    pub update_available: bool,
    pub rollback_available: bool,
    pub blocked_reason: Option<String>,
    pub install_allowed: bool,
    pub update_allowed: bool,
    pub remove_allowed: bool,
    pub size_bytes: Option<u64>,
    pub sha256: Option<String>,
    pub authenticity_status: Option<BinaryAuthenticityStatus>,
    pub publisher_authenticity_verified: bool,
    pub receipt: Option<NativePluginReceipt>,
    pub availability: ModelAvailability,
    pub provenance: ModelProvenance,
    pub diagnostic_note: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NativePluginsScanReport {
    pub schema_version: u32,
    pub target_dir: String,
    pub directory_exists: bool,
    pub target_writable: bool,
    pub entries_examined: usize,
    pub truncated: bool,
    pub skipped_reparse_entries: usize,
    pub acquisition_policy: ProductionAcquisitionPolicyStatus,
    pub catalog_entries: Vec<NativePluginDiscoveryStatus>,
    pub detected_artifacts: Vec<DetectedAexArtifact>,
    pub unmanaged_aex_artifacts: Vec<DetectedAexArtifact>,
    pub scan_warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NativePluginProvisionResult {
    pub operation_id: String,
    pub plugin_id: String,
    pub action: String,
    pub previous_version: Option<String>,
    pub installed_version: String,
    pub rollback_preserved: bool,
    pub status: NativePluginDiscoveryStatus,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NativePluginRemoveResult {
    pub plugin_id: String,
    pub removed: bool,
    pub rollback_preserved: bool,
    pub status: NativePluginDiscoveryStatus,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NativePluginRollbackResult {
    pub plugin_id: String,
    pub restored_version: Option<String>,
    pub status: NativePluginDiscoveryStatus,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NativePluginStagingCleanupResult {
    pub removed_stage_dirs: usize,
    pub removed_mediacore_temps: usize,
    pub message: String,
}

pub fn list_native_plugin_catalog() -> &'static [NativePluginCatalogEntry] {
    &NATIVE_PLUGIN_CATALOG
}

pub fn validate_native_plugin_id(raw_id: &str) -> Result<String, String> {
    if raw_id.trim() != raw_id {
        return Err("Native plug-in identifier cannot contain leading or trailing whitespace.".to_string());
    }
    validate_package_id(raw_id)?;
    if NATIVE_PLUGIN_CATALOG.iter().any(|e| e.id == raw_id) {
        Ok(raw_id.to_string())
    } else {
        Err(format!(
            "Unknown native plug-in identifier '{}': rejected by Milestone 6 allowlist.",
            raw_id
        ))
    }
}

pub fn lookup_native_plugin(plugin_id: &str) -> Result<&'static NativePluginCatalogEntry, String> {
    let id = validate_native_plugin_id(plugin_id)?;
    NATIVE_PLUGIN_CATALOG
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| format!("Unknown native plug-in '{}'.", id))
}

pub fn validate_native_plugin_catalog_entries(
    entries: &[NativePluginCatalogEntry],
) -> Result<(), String> {
    let mut seen_ids = HashSet::new();
    let mut seen_aex = HashSet::new();

    for entry in entries {
        validate_package_id(entry.id)?;
        if !seen_ids.insert(entry.id.to_ascii_lowercase()) {
            return Err(format!("Duplicate native plug-in ID '{}'.", entry.id));
        }
        if entry.display_name.trim().is_empty() {
            return Err(format!(
                "Native plug-in '{}' must have a non-empty display name.",
                entry.id
            ));
        }
        if let Some(aex) = entry.aex_filename {
            let trimmed = aex.trim();
            if trimmed.is_empty()
                || trimmed.contains('\\')
                || trimmed.contains('/')
                || trimmed.contains("..")
                || !trimmed.to_ascii_lowercase().ends_with(".aex")
                || is_windows_reserved_name(trimmed)
            {
                return Err(format!(
                    "Native plug-in '{}' declares unsafe .aex filename '{}'.",
                    entry.id, aex
                ));
            }
            if !seen_aex.insert(trimmed.to_ascii_lowercase()) {
                return Err(format!(
                    "Duplicate .aex filename '{}' in native plug-in catalog.",
                    trimmed
                ));
            }
        }
        if (entry.expected_sha256.is_none() || entry.source_url.is_none())
            && (entry.publisher_authenticity_verified
                || entry.provenance == ModelProvenance::VerifiedTrusted
                || entry.metadata_status == ModelMetadataStatus::Verified
                || entry.availability == ModelAvailability::VerifiedSourceReady)
        {
            return Err(format!(
                "Native plug-in '{}' claims verified provenance or availability without verified source/checksum.",
                entry.id
            ));
        }
    }
    Ok(())
}

pub fn default_mediacore_flex_plugins_dir() -> Result<PathBuf, String> {
    let pf = std::env::var_os("ProgramFiles")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\Program Files"));
    let validated_pf = storage::validate_windows_local_path(&pf.to_string_lossy())?;
    Ok(validated_pf
        .join("Adobe")
        .join("Common")
        .join("Plug-ins")
        .join("7.0")
        .join("MediaCore")
        .join("Flex Plugins"))
}

pub fn validate_mediacore_scan_dir(target_dir: &Path) -> Result<(PathBuf, bool), String> {
    let raw = target_dir.to_string_lossy();
    reject_raw_dot_segments(&raw)?;
    let validated = storage::validate_windows_local_path(&raw)?;
    check_ancestors_and_self_reparse_free(&validated, true)?;

    if !validated.exists() {
        let canon = canonicalize_existing_or_ancestor(&validated)?;
        return Ok((canon, false));
    }

    let meta = fs::symlink_metadata(&validated).map_err(|e| {
        format!(
            "Failed inspecting MediaCore directory '{}': {}",
            validated.display(),
            e
        )
    })?;
    if is_metadata_reparse_point(&meta) {
        return Err(format!(
            "Refusing MediaCore directory '{}': path is a symlink or junction reparse point.",
            validated.display()
        ));
    }
    if !meta.is_dir() {
        return Err(format!(
            "MediaCore target '{}' exists as a file, not a directory.",
            validated.display()
        ));
    }

    let canon = fs::canonicalize(&validated).map_err(|e| {
        format!(
            "Failed canonicalizing MediaCore directory '{}': {}",
            validated.display(),
            e
        )
    })?;
    let clean = storage::strip_verbatim_disk_prefix(&canon)?;
    check_ancestors_and_self_reparse_free(&clean, true)?;
    Ok((clean, true))
}

fn read_optional_adjacent_version_txt(dir: &Path) -> Option<String> {
    let ver_path = dir.join("VERSION.txt");
    let meta = fs::symlink_metadata(&ver_path).ok()?;
    if is_metadata_reparse_point(&meta) || !meta.is_file() || meta.len() > MAX_VERSION_FILE_BYTES {
        return None;
    }
    let raw = fs::read_to_string(&ver_path).ok()?;
    let line = raw
        .trim_start_matches('\u{feff}')
        .lines()
        .next()
        .unwrap_or("")
        .trim();
    if line.is_empty()
        || line.len() > 64
        || !line
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
    {
        return None;
    }
    Some(sanitize_model_log_text(line))
}

fn inspect_aex_file(
    path: &Path,
    filename: &str,
    adjacent_version: Option<&str>,
) -> DetectedAexArtifact {
    let matched_entry = NATIVE_PLUGIN_CATALOG.iter().find(|entry| {
        entry
            .aex_filename
            .map(|expected| expected.eq_ignore_ascii_case(filename))
            .unwrap_or(false)
    });

    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) => {
            return DetectedAexArtifact {
                plugin_id: matched_entry.map(|e| e.id.to_string()),
                filename: filename.to_string(),
                install_path: path.to_string_lossy().to_string(),
                size_bytes: 0,
                sha256: None,
                pe_valid: false,
                machine: None,
                detected_version: None,
                authenticity_status: BinaryAuthenticityStatus::InvalidOrCorrupt,
                authenticity_note: "Unable to read .aex file metadata.".to_string(),
                error: Some(sanitize_model_log_text(&e.to_string())),
            };
        }
    };

    if is_metadata_reparse_point(&meta) || !meta.is_file() {
        return DetectedAexArtifact {
            plugin_id: matched_entry.map(|e| e.id.to_string()),
            filename: filename.to_string(),
            install_path: path.to_string_lossy().to_string(),
            size_bytes: 0,
            sha256: None,
            pe_valid: false,
            machine: None,
            detected_version: None,
            authenticity_status: BinaryAuthenticityStatus::InvalidOrCorrupt,
            authenticity_note: "Rejected symbolic link or non-regular .aex file.".to_string(),
            error: Some("Reparse point or non-file rejected.".to_string()),
        };
    }

    let size_bytes = meta.len();
    let pe: PeInspectionResult = inspect_pe_file_readonly(path);
    let sha256 = if size_bytes <= MAX_AEX_HASH_BYTES {
        compute_file_sha256(path).ok()
    } else {
        None
    };
    let detected_version = pe
        .file_version
        .clone()
        .or_else(|| adjacent_version.map(|v| v.to_string()));

    let (authenticity_status, authenticity_note) = if pe.pe_valid {
        (
            BinaryAuthenticityStatus::UnverifiedLocalHashOnly,
            "Valid PE header; local SHA-256 computed. Publisher authenticity is NOT verified without a trusted signature or signed manifest.".to_string(),
        )
    } else {
        (
            BinaryAuthenticityStatus::InvalidOrCorrupt,
            format!(
                "Invalid or corrupted .aex binary: {}",
                pe.error
                    .as_deref()
                    .unwrap_or("PE header verification failed")
            ),
        )
    };

    DetectedAexArtifact {
        plugin_id: matched_entry.map(|e| e.id.to_string()),
        filename: filename.to_string(),
        install_path: path.to_string_lossy().to_string(),
        size_bytes,
        sha256,
        pe_valid: pe.pe_valid,
        machine: pe.machine,
        detected_version,
        authenticity_status,
        authenticity_note,
        error: pe.error,
    }
}

pub fn default_managed_native_plugins_state_root() -> Result<PathBuf, String> {
    let local = resolve_windows_local_appdata()?;
    Ok(local.join(APP_IDENTIFIER).join(NATIVE_PLUGINS_STATE_DIRNAME))
}

fn probe_dir_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(
        ".__fpm_probe_{}_{}.tmp",
        std::process::id(),
        next_staging_seq()
    ));
    match OpenOptions::new().create_new(true).write(true).open(&probe) {
        Ok(f) => {
            drop(f);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn is_mediacore_target_writable(canon_dir: &Path, directory_exists: bool) -> bool {
    if directory_exists {
        probe_dir_writable(canon_dir)
    } else if let Ok(ancestor) = canonicalize_existing_or_ancestor(canon_dir) {
        probe_dir_writable(&ancestor)
    } else {
        false
    }
}

fn receipt_file_path(state_root: &Path, plugin_id: &str) -> PathBuf {
    state_root
        .join(NATIVE_PLUGIN_RECEIPTS_SUBDIR)
        .join(format!("{}.json", plugin_id))
}

fn rollback_prev_dir(state_root: &Path, plugin_id: &str) -> PathBuf {
    state_root
        .join(NATIVE_PLUGIN_ROLLBACK_SUBDIR)
        .join(plugin_id)
        .join("prev")
}

fn read_raw_native_plugin_receipt(
    state_root: &Path,
    entry: &NativePluginCatalogEntry,
) -> Result<Option<NativePluginReceipt>, String> {
    let path = receipt_file_path(state_root, entry.id);
    let meta = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(_) => return Ok(None),
    };
    if is_metadata_reparse_point(&meta) || !meta.is_file() || meta.len() > MAX_PLUGIN_RECEIPT_BYTES {
        return Err("Native plug-in receipt is a reparse point, non-file, or exceeds maximum size.".to_string());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("Failed reading native plug-in receipt: {}", e))?;
    let receipt: NativePluginReceipt = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Malformed native plug-in receipt JSON: {}", e))?;

    if receipt.schema_version != NATIVE_PLUGIN_RECEIPT_SCHEMA_VERSION
        || receipt.format != NATIVE_PLUGIN_RECEIPT_FORMAT
        || receipt.plugin_id != entry.id
        || receipt.manifest_format != SIGNED_MANIFEST_FORMAT
        || receipt.manifest_algorithm != SIGNED_MANIFEST_SIGNATURE_ALG
        || !receipt.manifest_signature_verified
    {
        return Err("Native plug-in receipt metadata failed schema or signature policy validation.".to_string());
    }
    if let Some(expected_aex) = entry.aex_filename {
        if !receipt.aex_filename.eq_ignore_ascii_case(expected_aex) {
            return Err("Native plug-in receipt filename does not match catalog entry.".to_string());
        }
    }
    Ok(Some(receipt))
}

fn canonicalize_local_path_best_effort(path: &Path) -> PathBuf {
    fs::canonicalize(path)
        .ok()
        .and_then(|c| storage::strip_verbatim_disk_prefix(&c).ok())
        .unwrap_or_else(|| path.to_path_buf())
}

fn read_verified_native_plugin_receipt(
    state_root: &Path,
    entry: &NativePluginCatalogEntry,
    installed_path: &Path,
    actual_sha256: Option<&str>,
) -> Result<Option<NativePluginReceipt>, String> {
    let Some(receipt) = read_raw_native_plugin_receipt(state_root, entry)? else {
        return Ok(None);
    };
    let canon_installed = canonicalize_local_path_best_effort(installed_path);
    let canon_receipt_target =
        canonicalize_local_path_best_effort(Path::new(&receipt.target_install_path));
    if !paths_equal_case_insensitive(&canon_installed, &canon_receipt_target) {
        return Err("Native plug-in install path does not match recorded receipt target.".to_string());
    }
    match actual_sha256 {
        Some(sha) if sha.eq_ignore_ascii_case(&receipt.target_file_sha256) => Ok(Some(receipt)),
        Some(_) => Err(
            "Native plug-in .aex SHA-256 mismatch against installed receipt; tampering or corruption detected."
                .to_string(),
        ),
        None => Err("Unable to verify native plug-in SHA-256 against installed receipt.".to_string()),
    }
}

fn read_verified_rollback_meta(
    state_root: &Path,
    entry: &NativePluginCatalogEntry,
) -> Option<(PathBuf, NativePluginRollbackMeta)> {
    let prev_dir = rollback_prev_dir(state_root, entry.id);
    if check_existing_tree_reparse_free(&prev_dir).is_err() || !prev_dir.is_dir() {
        return None;
    }
    let meta_path = prev_dir.join(NATIVE_PLUGIN_ROLLBACK_META_FILENAME);
    let m_meta = fs::symlink_metadata(&meta_path).ok()?;
    if is_metadata_reparse_point(&m_meta) || !m_meta.is_file() || m_meta.len() > MAX_PLUGIN_RECEIPT_BYTES {
        return None;
    }
    let raw = fs::read_to_string(&meta_path).ok()?;
    let rb_meta: NativePluginRollbackMeta =
        serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    if rb_meta.schema_version != NATIVE_PLUGIN_RECEIPT_SCHEMA_VERSION
        || rb_meta.plugin_id != entry.id
    {
        return None;
    }
    if let Some(expected_aex) = entry.aex_filename {
        if !rb_meta.aex_filename.eq_ignore_ascii_case(expected_aex) {
            return None;
        }
    }
    let prev_aex = prev_dir.join(&rb_meta.aex_filename);
    let p_meta = fs::symlink_metadata(&prev_aex).ok()?;
    if is_metadata_reparse_point(&p_meta) || !p_meta.is_file() {
        return None;
    }
    let pe = inspect_pe_file_readonly(&prev_aex);
    if !pe.pe_valid {
        return None;
    }
    let sha = compute_file_sha256(&prev_aex).ok()?;
    if !sha.eq_ignore_ascii_case(&rb_meta.expected_aex_sha256) {
        return None;
    }
    if let Some(ref rec) = rb_meta.prior_receipt {
        if rec.plugin_id != entry.id
            || !rec.target_file_sha256.eq_ignore_ascii_case(&sha)
            || rec.manifest_format != SIGNED_MANIFEST_FORMAT
            || rec.manifest_algorithm != SIGNED_MANIFEST_SIGNATURE_ALG
            || !rec.manifest_signature_verified
        {
            return None;
        }
    }
    Some((prev_aex, rb_meta))
}

fn copy_file_sync(src: &Path, dest: &Path) -> Result<(), NativePluginOperationError> {
    let mut reader = File::open(src).map_err(|e| {
        NativePluginOperationError::new(
            "promotion_failed",
            format!("Failed opening source file '{}': {}", src.display(), e),
            None,
        )
    })?;
    let mut writer = File::create(dest).map_err(|e| {
        NativePluginOperationError::new(
            "promotion_failed",
            format!("Failed creating destination file '{}': {}", dest.display(), e),
            None,
        )
    })?;
    std::io::copy(&mut reader, &mut writer).map_err(|e| {
        NativePluginOperationError::new(
            "promotion_failed",
            format!("Failed copying binary payload: {}", e),
            None,
        )
    })?;
    writer.sync_all().map_err(|e| {
        NativePluginOperationError::new(
            "promotion_failed",
            format!("Failed flushing promoted binary payload: {}", e),
            None,
        )
    })?;
    Ok(())
}

fn write_json_atomic<T: Serialize>(
    target: &Path,
    value: &T,
    label: &str,
) -> Result<(), NativePluginOperationError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            NativePluginOperationError::new(
                "promotion_failed",
                format!("Failed creating {} directory: {}", label, e),
                None,
            )
        })?;
    }
    let json = serde_json::to_string_pretty(value).map_err(|e| {
        NativePluginOperationError::new(
            "promotion_failed",
            format!("Failed serializing {}: {}", label, e),
            None,
        )
    })?;
    let tmp = target.with_extension(format!("tmp.{}.{}", std::process::id(), next_staging_seq()));
    {
        let mut file = File::create(&tmp).map_err(|e| {
            NativePluginOperationError::new(
                "promotion_failed",
                format!("Failed writing {}: {}", label, e),
                None,
            )
        })?;
        if let Err(e) = file.write_all(json.as_bytes()).and_then(|_| file.sync_all()) {
            let _ = fs::remove_file(&tmp);
            return Err(NativePluginOperationError::new(
                "promotion_failed",
                format!("Failed flushing {}: {}", label, e),
                None,
            ));
        }
    }
    if target.exists() {
        let _ = fs::remove_file(target);
    }
    fs::rename(&tmp, target).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        NativePluginOperationError::new(
            "promotion_failed",
            format!("Failed promoting {}: {}", label, e),
            None,
        )
    })
}

/// Performs read-only bounded scanning of a MediaCore `Flex Plugins` directory (depth <= 1).
/// Never creates directories, modifies files, deletes unmanaged files, or trusts raw hashes as publisher authenticity.
pub fn scan_native_plugins_in_dir(target_dir: &Path) -> Result<NativePluginsScanReport, String> {
    scan_native_plugins_in_roots(target_dir, None)
}

pub fn scan_native_plugins_in_roots(
    target_dir: &Path,
    state_root: Option<&Path>,
) -> Result<NativePluginsScanReport, String> {
    let (canon_dir, directory_exists) = validate_mediacore_scan_dir(target_dir)?;
    let canon_state_root = match state_root {
        Some(sr) => {
            let validated = validate_managed_root_for(sr, false, "native plugin state")?;
            if validated.is_dir() {
                Some(validated)
            } else {
                None
            }
        }
        None => None,
    };

    let acquisition_policy = production_acquisition_policy_status();
    let mut entries_examined = 0usize;
    let mut truncated = false;
    let mut skipped_reparse_entries = 0usize;
    let mut detected_artifacts = Vec::new();
    let mut unmanaged_aex_artifacts = Vec::new();
    let mut scan_warnings = Vec::new();
    let mut rejected_reparse_plugins = HashSet::new();

    if directory_exists {
        let mut stack: Vec<(PathBuf, usize)> = vec![(canon_dir.clone(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            let rd = match fs::read_dir(&dir) {
                Ok(r) => r,
                Err(e) => {
                    scan_warnings.push(sanitize_model_log_text(&format!(
                        "Unable to read directory '{}': {}",
                        dir.display(),
                        e
                    )));
                    continue;
                }
            };

            let adjacent_version = if !paths_equal_case_insensitive(&dir, &canon_dir) {
                read_optional_adjacent_version_txt(&dir)
            } else {
                None
            };

            let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            children.sort_by_key(|a| a.to_string_lossy().to_lowercase());

            for child in children {
                if entries_examined >= MAX_MEDIACORE_SCAN_ENTRIES {
                    truncated = true;
                    break;
                }
                entries_examined += 1;

                let Ok(meta) = fs::symlink_metadata(&child) else {
                    continue;
                };
                if is_metadata_reparse_point(&meta) {
                    skipped_reparse_entries += 1;
                    if let Some(fname) = child.file_name().and_then(|s| s.to_str()) {
                        if let Some(matched) = NATIVE_PLUGIN_CATALOG.iter().find(|entry| {
                            entry
                                .aex_filename
                                .map(|expected| expected.eq_ignore_ascii_case(fname))
                                .unwrap_or(false)
                        }) {
                            rejected_reparse_plugins.insert(matched.id.to_string());
                        }
                    }
                    scan_warnings.push(sanitize_model_log_text(&format!(
                        "Skipped reparse point/symlink during MediaCore scan: {}",
                        child.display()
                    )));
                    continue;
                }

                if meta.is_dir() {
                    if depth < MAX_MEDIACORE_SCAN_DEPTH {
                        stack.push((child, depth + 1));
                    }
                    continue;
                }

                if meta.is_file() {
                    let filename = child
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default();
                    if filename.to_ascii_lowercase().ends_with(".aex") {
                        let artifact = inspect_aex_file(
                            &child,
                            filename,
                            adjacent_version.as_deref(),
                        );
                        if artifact.plugin_id.is_some() {
                            detected_artifacts.push(artifact);
                        } else {
                            unmanaged_aex_artifacts.push(artifact);
                        }
                    }
                }
            }
            if truncated {
                break;
            }
        }
    }

    if truncated {
        scan_warnings.push(format!(
            "MediaCore scan stopped at safety limit of {} entries.",
            MAX_MEDIACORE_SCAN_ENTRIES
        ));
    }

    let target_writable = is_mediacore_target_writable(&canon_dir, directory_exists);

    // Index matched artifacts by plugin_id (first valid match wins, preserving deterministic order).
    let mut by_plugin: BTreeMap<String, DetectedAexArtifact> = BTreeMap::new();
    for art in &detected_artifacts {
        if let Some(pid) = &art.plugin_id {
            by_plugin.entry(pid.clone()).or_insert_with(|| art.clone());
        }
    }

    let mut catalog_entries = Vec::with_capacity(NATIVE_PLUGIN_CATALOG.len());
    for entry in &NATIVE_PLUGIN_CATALOG {
        let latest_verified_version = entry.expected_version.map(str::to_string);
        let rollback_available = canon_state_root
            .as_ref()
            .is_some_and(|sr| read_verified_rollback_meta(sr, entry).is_some());

        let blocked_reason = if !target_writable {
            Some(
                "MediaCore Flex Plugins directory is read-only; grant access on the Permissions screen before installing, updating, rolling back, or removing plug-ins."
                    .to_string(),
            )
        } else if entry.requires_license_key && entry.aex_filename.is_none() {
            Some(
                "Flex Nemitrix suite inventory, signed manifest, and license tool contract remain unresolved."
                    .to_string(),
            )
        } else if !acquisition_policy.production_downloads_enabled {
            Some(acquisition_policy.reason.clone())
        } else {
            None
        };

        if let Some(found) = by_plugin.get(entry.id) {
            if !found.pe_valid {
                let raw_receipt = canon_state_root
                    .as_ref()
                    .and_then(|sr| read_raw_native_plugin_receipt(sr, entry).ok().flatten());
                let remove_allowed = target_writable && raw_receipt.is_some();
                catalog_entries.push(NativePluginDiscoveryStatus {
                    plugin_id: entry.id.to_string(),
                    display_name: entry.display_name.to_string(),
                    aex_filename: entry.aex_filename.map(str::to_string),
                    install_kind: entry.install_kind,
                    requires_license_key: entry.requires_license_key,
                    install_state: NativePluginInstallState::InstalledInvalidBinary,
                    installed: false,
                    install_path: Some(found.install_path.clone()),
                    detected_version: found.detected_version.clone(),
                    installed_version: raw_receipt.as_ref().map(|r| r.version.clone()),
                    latest_verified_version,
                    update_available: false,
                    rollback_available,
                    blocked_reason,
                    install_allowed: target_writable
                        && acquisition_policy.production_downloads_enabled
                        && entry.aex_filename.is_some(),
                    update_allowed: false,
                    remove_allowed,
                    size_bytes: Some(found.size_bytes),
                    sha256: found.sha256.clone(),
                    authenticity_status: Some(BinaryAuthenticityStatus::InvalidOrCorrupt),
                    publisher_authenticity_verified: false,
                    receipt: None,
                    availability: entry.availability,
                    provenance: entry.provenance,
                    diagnostic_note: found.authenticity_note.clone(),
                });
                continue;
            }

            let receipt_check = match canon_state_root.as_ref() {
                Some(sr) => read_verified_native_plugin_receipt(
                    sr,
                    entry,
                    Path::new(&found.install_path),
                    found.sha256.as_deref(),
                ),
                None => Ok(None),
            };

            match receipt_check {
                Ok(Some(verified_receipt)) => {
                    let installed_version = Some(verified_receipt.version.clone());
                    let update_available = matches!(
                        (&installed_version, &latest_verified_version),
                        (Some(inst), Some(latest)) if inst != latest
                    );
                    catalog_entries.push(NativePluginDiscoveryStatus {
                        plugin_id: entry.id.to_string(),
                        display_name: entry.display_name.to_string(),
                        aex_filename: entry.aex_filename.map(str::to_string),
                        install_kind: entry.install_kind,
                        requires_license_key: entry.requires_license_key,
                        install_state: NativePluginInstallState::InstalledVerified,
                        installed: true,
                        install_path: Some(found.install_path.clone()),
                        detected_version: found.detected_version.clone(),
                        installed_version,
                        latest_verified_version,
                        update_available,
                        rollback_available,
                        blocked_reason,
                        install_allowed: false,
                        update_allowed: update_available
                            && target_writable
                            && acquisition_policy.production_downloads_enabled
                            && entry.aex_filename.is_some(),
                        remove_allowed: target_writable,
                        size_bytes: Some(found.size_bytes),
                        sha256: found.sha256.clone(),
                        authenticity_status: Some(BinaryAuthenticityStatus::TrustedSignedProvenance),
                        publisher_authenticity_verified: false,
                        receipt: Some(verified_receipt),
                        availability: entry.availability,
                        provenance: ModelProvenance::VerifiedTrusted,
                        diagnostic_note: "Verified against signed FPM-MANIFEST-V1 receipt and local SHA-256; Authenticode publisher verification unresolved.".to_string(),
                    });
                }
                Ok(None) => {
                    let installed_version = found.detected_version.clone();
                    let update_available = matches!(
                        (&installed_version, &latest_verified_version),
                        (Some(inst), Some(latest)) if inst != latest
                    );
                    catalog_entries.push(NativePluginDiscoveryStatus {
                        plugin_id: entry.id.to_string(),
                        display_name: entry.display_name.to_string(),
                        aex_filename: entry.aex_filename.map(str::to_string),
                        install_kind: entry.install_kind,
                        requires_license_key: entry.requires_license_key,
                        install_state: NativePluginInstallState::InstalledUnverified,
                        installed: true,
                        install_path: Some(found.install_path.clone()),
                        detected_version: found.detected_version.clone(),
                        installed_version,
                        latest_verified_version,
                        update_available,
                        rollback_available,
                        blocked_reason,
                        install_allowed: false,
                        update_allowed: update_available
                            && target_writable
                            && acquisition_policy.production_downloads_enabled
                            && entry.aex_filename.is_some(),
                        remove_allowed: false,
                        size_bytes: Some(found.size_bytes),
                        sha256: found.sha256.clone(),
                        authenticity_status: Some(found.authenticity_status),
                        publisher_authenticity_verified: false,
                        receipt: None,
                        availability: entry.availability,
                        provenance: entry.provenance,
                        diagnostic_note: found.authenticity_note.clone(),
                    });
                }
                Err(tamper_err) => {
                    let has_any_receipt = canon_state_root
                        .as_ref()
                        .is_some_and(|sr| receipt_file_path(sr, entry.id).exists());
                    catalog_entries.push(NativePluginDiscoveryStatus {
                        plugin_id: entry.id.to_string(),
                        display_name: entry.display_name.to_string(),
                        aex_filename: entry.aex_filename.map(str::to_string),
                        install_kind: entry.install_kind,
                        requires_license_key: entry.requires_license_key,
                        install_state: NativePluginInstallState::InstalledInvalidBinary,
                        installed: false,
                        install_path: Some(found.install_path.clone()),
                        detected_version: found.detected_version.clone(),
                        installed_version: None,
                        latest_verified_version,
                        update_available: false,
                        rollback_available,
                        blocked_reason,
                        install_allowed: target_writable
                            && acquisition_policy.production_downloads_enabled
                            && entry.aex_filename.is_some(),
                        update_allowed: false,
                        remove_allowed: target_writable && has_any_receipt,
                        size_bytes: Some(found.size_bytes),
                        sha256: found.sha256.clone(),
                        authenticity_status: Some(BinaryAuthenticityStatus::InvalidOrCorrupt),
                        publisher_authenticity_verified: false,
                        receipt: None,
                        availability: entry.availability,
                        provenance: entry.provenance,
                        diagnostic_note: sanitize_model_log_text(&tamper_err),
                    });
                }
            }
        } else if rejected_reparse_plugins.contains(entry.id) {
            catalog_entries.push(NativePluginDiscoveryStatus {
                plugin_id: entry.id.to_string(),
                display_name: entry.display_name.to_string(),
                aex_filename: entry.aex_filename.map(str::to_string),
                install_kind: entry.install_kind,
                requires_license_key: entry.requires_license_key,
                install_state: NativePluginInstallState::RejectedReparsePoint,
                installed: false,
                install_path: None,
                detected_version: None,
                installed_version: None,
                latest_verified_version,
                update_available: false,
                rollback_available,
                blocked_reason,
                install_allowed: false,
                update_allowed: false,
                remove_allowed: false,
                size_bytes: None,
                sha256: None,
                authenticity_status: None,
                publisher_authenticity_verified: false,
                receipt: None,
                availability: entry.availability,
                provenance: entry.provenance,
                diagnostic_note: "Rejected symbolic link or junction reparse point matching plug-in filename.".to_string(),
            });
        } else {
            let note = if !directory_exists {
                "MediaCore Flex Plugins directory does not exist on disk."
            } else if entry.aex_filename.is_none() {
                "Suite entry lacks confirmed single .aex filename mapping; download/install remains unavailable until signed manifest is configured."
            } else {
                "Not detected in MediaCore directory; remote download/install remains disabled until signed manifest metadata is configured."
            };
            catalog_entries.push(NativePluginDiscoveryStatus {
                plugin_id: entry.id.to_string(),
                display_name: entry.display_name.to_string(),
                aex_filename: entry.aex_filename.map(str::to_string),
                install_kind: entry.install_kind,
                requires_license_key: entry.requires_license_key,
                install_state: NativePluginInstallState::NotInstalled,
                installed: false,
                install_path: None,
                detected_version: None,
                installed_version: None,
                latest_verified_version,
                update_available: false,
                rollback_available,
                blocked_reason,
                install_allowed: target_writable
                    && acquisition_policy.production_downloads_enabled
                    && entry.aex_filename.is_some(),
                update_allowed: false,
                remove_allowed: false,
                size_bytes: None,
                sha256: None,
                authenticity_status: None,
                publisher_authenticity_verified: false,
                receipt: None,
                availability: entry.availability,
                provenance: entry.provenance,
                diagnostic_note: note.to_string(),
            });
        }
    }

    Ok(NativePluginsScanReport {
        schema_version: NATIVE_PLUGIN_CATALOG_SCHEMA_VERSION,
        target_dir: canon_dir.to_string_lossy().to_string(),
        directory_exists,
        target_writable,
        entries_examined,
        truncated,
        skipped_reparse_entries,
        acquisition_policy,
        catalog_entries,
        detected_artifacts,
        unmanaged_aex_artifacts,
        scan_warnings,
    })
}

fn ensure_writable_mediacore_dir(
    target_dir: &Path,
    create_if_missing: bool,
) -> Result<PathBuf, NativePluginOperationError> {
    let (canon_dir, exists) = validate_mediacore_scan_dir(target_dir)
        .map_err(|e| NativePluginOperationError::new("invalid_destination", e, None))?;
    if !is_mediacore_target_writable(&canon_dir, exists) {
        return Err(NativePluginOperationError::new(
            "permission_denied",
            format!(
                "MediaCore target directory '{}' is not writable by the current user.",
                canon_dir.display()
            ),
            Some(
                "Grant writable access to Adobe Common MediaCore Plug-ins in the Permissions screen before modifying native plug-ins."
                    .to_string(),
            ),
        ));
    }
    if !exists && create_if_missing {
        fs::create_dir_all(&canon_dir).map_err(|e| {
            NativePluginOperationError::new(
                "permission_denied",
                format!(
                    "Unable to create MediaCore Flex Plugins directory '{}': {}",
                    canon_dir.display(),
                    e
                ),
                None,
            )
        })?;
        let (reverified, _) = validate_mediacore_scan_dir(&canon_dir)
            .map_err(|e| NativePluginOperationError::new("invalid_destination", e, None))?;
        return Ok(reverified);
    }
    Ok(canon_dir)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn install_native_plugin_with_options_in_roots<'a, 'p, 'l>(
    target_dir: &Path,
    state_root: &Path,
    plugin_id: &str,
    operation_id: &str,
    manifest_json: &str,
    trusted_public_key_b64: Option<&'a str>,
    approved_hosts: &'a [&'a str],
    config: &'a ModelDownloadConfig,
    transport: &dyn HttpStreamTransport,
    cancel_flag: Option<&'a AtomicBool>,
    progress_cb: Option<ModelProgressCb<'p>>,
    log_cb: Option<ModelLogCb<'l>>,
    simulate_post_backup_failure: bool,
) -> Result<NativePluginProvisionResult, NativePluginOperationError> {
    let entry = lookup_native_plugin(plugin_id)
        .map_err(|e| NativePluginOperationError::new("invalid_input", e, None))?;
    let aex_filename = entry.aex_filename.ok_or_else(|| {
        NativePluginOperationError::new(
            "unsupported_operation",
            format!(
                "Native plug-in '{}' suite inventory and license tool contract remain unresolved.",
                entry.display_name
            ),
            None,
        )
    })?;

    let manifest: SignedAddonArtifactManifest = parse_signed_manifest_json(manifest_json)
        .map_err(NativePluginOperationError::from_acquisition)?;
    if manifest.subsystem != AddonSubsystem::NativePlugin || manifest.resource_id != entry.id {
        return Err(NativePluginOperationError::new(
            "invalid_manifest",
            format!(
                "Manifest target ({}/{}) does not match requested native plug-in '{}'.",
                manifest.subsystem.as_str(),
                manifest.resource_id,
                entry.id
            ),
            None,
        ));
    }

    let canon_state = validate_managed_root_for(state_root, true, "native plugin state")
        .map_err(|e| NativePluginOperationError::new("invalid_input", e, None))?;

    let lock_key = format!("native-plugin-live-{}", entry.id);
    let _lock = ManagedResourceLock::acquire_with_validated_id(&canon_state, &lock_key, "native_plugin")
        .map_err(|e| NativePluginOperationError::new("lock_contended", e, None))?;

    let _pre_writable_dir = ensure_writable_mediacore_dir(target_dir, false)?;

    let pre_scan = scan_native_plugins_in_roots(target_dir, Some(&canon_state))
        .map_err(|e| NativePluginOperationError::new("invalid_destination", e, None))?;
    let prev_status = pre_scan
        .catalog_entries
        .into_iter()
        .find(|p| p.plugin_id == entry.id);
    if matches!(
        prev_status.as_ref().map(|p| p.install_state),
        Some(NativePluginInstallState::RejectedReparsePoint)
    ) {
        return Err(NativePluginOperationError::new(
            "reparse_point_rejected",
            format!(
                "Refusing installation over rejected reparse point for '{}'.",
                entry.display_name
            ),
            None,
        ));
    }
    let previous_version = prev_status
        .as_ref()
        .and_then(|s| s.installed_version.clone().or_else(|| s.detected_version.clone()));
    let is_update = prev_status.as_ref().is_some_and(|s| s.installed);

    let acq_root = canon_state.join(NATIVE_PLUGIN_ACQ_STAGE_SUBDIR);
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
    .map_err(NativePluginOperationError::from_acquisition)?;

    let canon_target = ensure_writable_mediacore_dir(target_dir, true)?;
    let live_aex = canon_target.join(aex_filename);
    ensure_inside_managed_root_for(&canon_target, &live_aex, "MediaCore plug-in promotion")
        .map_err(|e| NativePluginOperationError::new("invalid_destination", e, None))?;

    let mut had_live_file = false;
    if let Ok(meta) = fs::symlink_metadata(&live_aex) {
        if is_metadata_reparse_point(&meta) || !meta.is_file() {
            return Err(NativePluginOperationError::new(
                "reparse_point_rejected",
                format!(
                    "Refusing to overwrite symlink or non-regular file at '{}'.",
                    live_aex.display()
                ),
                None,
            ));
        }
        had_live_file = true;
    }

    // Snapshot previous live binary into managed storage before MediaCore swap.
    let mut rollback_preserved = false;
    let rollback_prev = rollback_prev_dir(&canon_state, entry.id);
    if had_live_file {
        let live_pe = inspect_pe_file_readonly(&live_aex);
        let existing_valid_rb = read_verified_rollback_meta(&canon_state, entry).is_some();
        if live_pe.pe_valid || !existing_valid_rb {
            if let Ok(live_sha) = compute_file_sha256(&live_aex) {
                let prior_receipt =
                    read_verified_native_plugin_receipt(&canon_state, entry, &live_aex, Some(&live_sha))
                        .ok()
                        .flatten();
                let rb_parent = rollback_prev.parent().unwrap();
                let tmp_rb = rb_parent.join(format!(".prev.tmp.{}.{}", std::process::id(), next_staging_seq()));
                let _ = fs::create_dir_all(&tmp_rb);
                let tmp_rb_aex = tmp_rb.join(aex_filename);
                if copy_file_sync(&live_aex, &tmp_rb_aex).is_ok() {
                    let rb_meta = NativePluginRollbackMeta {
                        schema_version: NATIVE_PLUGIN_RECEIPT_SCHEMA_VERSION,
                        plugin_id: entry.id.to_string(),
                        aex_filename: aex_filename.to_string(),
                        expected_aex_sha256: live_sha,
                        snapshot_version: prior_receipt
                            .as_ref()
                            .map(|r| r.version.clone())
                            .or_else(|| previous_version.clone()),
                        prior_receipt,
                        saved_at_unix: unix_now(),
                    };
                    if write_json_atomic(&tmp_rb.join(NATIVE_PLUGIN_ROLLBACK_META_FILENAME), &rb_meta, "rollback metadata").is_ok() {
                        if rollback_prev.exists() {
                            let _ = remove_dir_no_follow(&rollback_prev);
                        }
                        if fs::rename(&tmp_rb, &rollback_prev).is_ok() {
                            rollback_preserved = true;
                        } else {
                            let _ = remove_dir_no_follow(&tmp_rb);
                        }
                    } else {
                        let _ = remove_dir_no_follow(&tmp_rb);
                    }
                } else {
                    let _ = remove_dir_no_follow(&tmp_rb);
                }
            }
        } else {
            rollback_preserved = existing_valid_rb;
        }
    }

    // Stage inside MediaCore directory using a hidden temp filename for atomic same-dir swap.
    let staged_aex = Path::new(&acq.target_file_path);
    let temp_next = canon_target.join(format!(
        ".{}.fpm_next.{}.{}",
        aex_filename,
        std::process::id(),
        next_staging_seq()
    ));
    let cleanup_next = |p: &Path| {
        let _ = fs::remove_file(p);
    };

    if let Err(err) = copy_file_sync(staged_aex, &temp_next) {
        cleanup_next(&temp_next);
        return Err(err);
    }
    let staged_next_sha = compute_file_sha256(&temp_next).map_err(|e| {
        cleanup_next(&temp_next);
        NativePluginOperationError::new("promotion_failed", e, None)
    })?;
    if !staged_next_sha.eq_ignore_ascii_case(&acq.target_file_sha256)
        || !inspect_pe_file_readonly(&temp_next).pe_valid
    {
        cleanup_next(&temp_next);
        return Err(NativePluginOperationError::new(
            "promotion_failed",
            "MediaCore staged temporary .aex failed SHA-256 or PE verification before promotion.",
            None,
        ));
    }

    let temp_old = canon_target.join(format!(
        ".{}.fpm_old.{}.{}",
        aex_filename,
        std::process::id(),
        next_staging_seq()
    ));
    if had_live_file {
        fs::rename(&live_aex, &temp_old).map_err(|e| {
            cleanup_next(&temp_next);
            NativePluginOperationError::new(
                "promotion_failed",
                format!("Unable to move existing MediaCore plug-in for atomic replacement: {}", e),
                None,
            )
        })?;
    }

    let swap_res: Result<(), String> = if simulate_post_backup_failure {
        Err("Simulated post-backup MediaCore swap failure.".to_string())
    } else {
        fs::rename(&temp_next, &live_aex).map_err(|e| e.to_string())
    };
    if let Err(swap_err) = swap_res {
        cleanup_next(&temp_next);
        if had_live_file {
            let _ = fs::rename(&temp_old, &live_aex);
        }
        return Err(NativePluginOperationError::new(
            "promotion_failed",
            format!(
                "Atomic MediaCore replacement failed ({}); previous plug-in restored.",
                swap_err
            ),
            None,
        ));
    }

    let receipt = NativePluginReceipt {
        schema_version: NATIVE_PLUGIN_RECEIPT_SCHEMA_VERSION,
        format: NATIVE_PLUGIN_RECEIPT_FORMAT.to_string(),
        plugin_id: entry.id.to_string(),
        aex_filename: aex_filename.to_string(),
        version: acq.version.clone(),
        payload_sha256: acq.payload_sha256.clone(),
        target_file_sha256: acq.target_file_sha256.clone(),
        sanitized_source_url: acq.sanitized_source_url.clone(),
        manifest_format: acq.receipt.manifest_format,
        manifest_algorithm: acq.receipt.manifest_algorithm,
        manifest_key_id: acq.receipt.manifest_key_id,
        manifest_signature_verified: acq.manifest_signature_verified,
        authenticode_verified: acq.authenticode_verified,
        target_install_path: live_aex.to_string_lossy().to_string(),
        promoted_at_unix: unix_now(),
    };

    let receipt_path = receipt_file_path(&canon_state, entry.id);
    let prior_receipt_raw = fs::read(&receipt_path).ok();
    if let Err(rec_err) = write_json_atomic(&receipt_path, &receipt, "native plug-in receipt") {
        let _ = fs::remove_file(&live_aex);
        if had_live_file {
            let _ = fs::rename(&temp_old, &live_aex);
        }
        if let Some(prev_bytes) = prior_receipt_raw {
            let _ = fs::write(&receipt_path, prev_bytes);
        }
        return Err(rec_err);
    }

    let verified_sha = compute_file_sha256(&live_aex).ok();
    let verified_pe = inspect_pe_file_readonly(&live_aex).pe_valid;
    if !verified_pe
        || !verified_sha
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case(&acq.target_file_sha256))
        || read_verified_native_plugin_receipt(
            &canon_state,
            entry,
            &live_aex,
            verified_sha.as_deref(),
        )
        .ok()
        .flatten()
        .is_none()
    {
        let _ = fs::remove_file(&live_aex);
        if had_live_file {
            let _ = fs::rename(&temp_old, &live_aex);
        }
        let _ = fs::remove_file(&receipt_path);
        if let Some(prev_bytes) = prior_receipt_raw {
            let _ = fs::write(&receipt_path, prev_bytes);
        }
        return Err(NativePluginOperationError::new(
            "promotion_failed",
            "Post-promotion MediaCore verification failed; previous plug-in restored.",
            None,
        ));
    }

    if had_live_file {
        let _ = fs::remove_file(&temp_old);
    }

    let post_scan = scan_native_plugins_in_roots(&canon_target, Some(&canon_state))
        .map_err(|e| NativePluginOperationError::new("internal_error", e, None))?;
    let status = post_scan
        .catalog_entries
        .into_iter()
        .find(|p| p.plugin_id == entry.id)
        .ok_or_else(|| {
            NativePluginOperationError::new(
                "internal_error",
                "Post-install MediaCore scan omitted target plug-in.",
                None,
            )
        })?;

    let action = if is_update { "update" } else { "install" }.to_string();
    let message = format!(
        "{} {} v{} into MediaCore Flex Plugins.",
        if is_update { "Updated" } else { "Installed" },
        entry.display_name,
        acq.version
    );

    Ok(NativePluginProvisionResult {
        operation_id: operation_id.to_string(),
        plugin_id: entry.id.to_string(),
        action,
        previous_version,
        installed_version: acq.version,
        rollback_preserved,
        status,
        message,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn install_native_plugin_with_transport_in_roots<'a, 'p, 'l>(
    target_dir: &Path,
    state_root: &Path,
    plugin_id: &str,
    operation_id: &str,
    manifest_json: &str,
    trusted_public_key_b64: Option<&'a str>,
    approved_hosts: &'a [&'a str],
    config: &'a ModelDownloadConfig,
    transport: &dyn HttpStreamTransport,
    cancel_flag: Option<&'a AtomicBool>,
    progress_cb: Option<ModelProgressCb<'p>>,
    log_cb: Option<ModelLogCb<'l>>,
) -> Result<NativePluginProvisionResult, NativePluginOperationError> {
    install_native_plugin_with_options_in_roots(
        target_dir,
        state_root,
        plugin_id,
        operation_id,
        manifest_json,
        trusted_public_key_b64,
        approved_hosts,
        config,
        transport,
        cancel_flag,
        progress_cb,
        log_cb,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn install_native_plugin_in_roots(
    target_dir: &Path,
    state_root: &Path,
    plugin_id: &str,
    operation_id: &str,
    manifest_json: &str,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<ModelProgressCb<'_>>,
    log_cb: Option<ModelLogCb<'_>>,
) -> Result<NativePluginProvisionResult, NativePluginOperationError> {
    let entry = lookup_native_plugin(plugin_id)
        .map_err(|e| NativePluginOperationError::new("invalid_input", e, None))?;
    if entry.requires_license_key && entry.aex_filename.is_none() {
        return Err(NativePluginOperationError::new(
            "unsupported_operation",
            "Flex Nemitrix suite inventory, signed manifest, and license tool contract remain unresolved.",
            None,
        ));
    }
    let policy = production_acquisition_policy_status();
    if !policy.production_downloads_enabled {
        return Err(NativePluginOperationError::new(
            "download_unavailable",
            policy.reason,
            Some(
                "Trusted ECDSA P-256 public key, approved HTTPS hosts, and signed FPM-MANIFEST-V1 metadata are required before downloading native plug-ins."
                    .to_string(),
            ),
        ));
    }
    let transport = crate::model_manager::WinHttpStreamTransport;
    install_native_plugin_with_transport_in_roots(
        target_dir,
        state_root,
        entry.id,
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

pub fn rollback_native_plugin_in_roots(
    target_dir: &Path,
    state_root: &Path,
    plugin_id: &str,
    confirmed: bool,
) -> Result<NativePluginRollbackResult, NativePluginOperationError> {
    if !confirmed {
        return Err(NativePluginOperationError::new(
            "confirmation_required",
            "Explicit user confirmation is required before rolling back a MediaCore native plug-in.",
            None,
        ));
    }
    let entry = lookup_native_plugin(plugin_id)
        .map_err(|e| NativePluginOperationError::new("invalid_input", e, None))?;
    let canon_state = validate_managed_root_for(state_root, false, "native plugin state")
        .map_err(|e| NativePluginOperationError::new("invalid_input", e, None))?;
    let lock_key = format!("native-plugin-live-{}", entry.id);
    let _lock = ManagedResourceLock::acquire_with_validated_id(&canon_state, &lock_key, "native_plugin")
        .map_err(|e| NativePluginOperationError::new("lock_contended", e, None))?;

    let (prev_aex, rb_meta) = read_verified_rollback_meta(&canon_state, entry).ok_or_else(|| {
        NativePluginOperationError::new(
            "invalid_input",
            format!(
                "No verified rollback snapshot exists for '{}'.",
                entry.display_name
            ),
            None,
        )
    })?;

    let canon_target = ensure_writable_mediacore_dir(target_dir, true)?;
    let live_aex = canon_target.join(&rb_meta.aex_filename);
    ensure_inside_managed_root_for(&canon_target, &live_aex, "MediaCore plug-in rollback")
        .map_err(|e| NativePluginOperationError::new("invalid_destination", e, None))?;

    let mut had_live_file = false;
    if let Ok(meta) = fs::symlink_metadata(&live_aex) {
        if is_metadata_reparse_point(&meta) || !meta.is_file() {
            return Err(NativePluginOperationError::new(
                "reparse_point_rejected",
                format!(
                    "Refusing rollback over symlink or non-regular file '{}'.",
                    live_aex.display()
                ),
                None,
            ));
        }
        had_live_file = true;
    }

    let temp_next = canon_target.join(format!(
        ".{}.fpm_rb_next.{}.{}",
        rb_meta.aex_filename,
        std::process::id(),
        next_staging_seq()
    ));
    copy_file_sync(&prev_aex, &temp_next)?;
    let temp_sha = compute_file_sha256(&temp_next).map_err(|e| {
        let _ = fs::remove_file(&temp_next);
        NativePluginOperationError::new("integrity_mismatch", e, None)
    })?;
    if !temp_sha.eq_ignore_ascii_case(&rb_meta.expected_aex_sha256) {
        let _ = fs::remove_file(&temp_next);
        return Err(NativePluginOperationError::new(
            "integrity_mismatch",
            "Rollback snapshot SHA-256 verification failed during staging.",
            None,
        ));
    }

    let temp_cur = canon_target.join(format!(
        ".{}.fpm_rb_cur.{}.{}",
        rb_meta.aex_filename,
        std::process::id(),
        next_staging_seq()
    ));
    if had_live_file {
        fs::rename(&live_aex, &temp_cur).map_err(|e| {
            let _ = fs::remove_file(&temp_next);
            NativePluginOperationError::new(
                "promotion_failed",
                format!("Failed moving current plug-in during rollback: {}", e),
                None,
            )
        })?;
    }
    if let Err(e) = fs::rename(&temp_next, &live_aex) {
        let _ = fs::remove_file(&temp_next);
        if had_live_file {
            let _ = fs::rename(&temp_cur, &live_aex);
        }
        return Err(NativePluginOperationError::new(
            "promotion_failed",
            format!("Failed restoring rollback plug-in: {}", e),
            None,
        ));
    }
    if had_live_file {
        let _ = fs::remove_file(&temp_cur);
    }

    let receipt_path = receipt_file_path(&canon_state, entry.id);
    if let Some(mut prior_rec) = rb_meta.prior_receipt.clone() {
        prior_rec.target_install_path = live_aex.to_string_lossy().to_string();
        write_json_atomic(&receipt_path, &prior_rec, "restored plug-in receipt")?;
    } else if receipt_path.exists() {
        let _ = fs::remove_file(&receipt_path);
    }

    let rb_dir = canon_state.join(NATIVE_PLUGIN_ROLLBACK_SUBDIR).join(entry.id);
    if rb_dir.exists() {
        let _ = remove_dir_no_follow(&rb_dir);
    }

    let post_scan = scan_native_plugins_in_roots(&canon_target, Some(&canon_state))
        .map_err(|e| NativePluginOperationError::new("internal_error", e, None))?;
    let status = post_scan
        .catalog_entries
        .into_iter()
        .find(|p| p.plugin_id == entry.id)
        .ok_or_else(|| {
            NativePluginOperationError::new(
                "internal_error",
                "Post-rollback MediaCore scan omitted target plug-in.",
                None,
            )
        })?;

    let restored_version = rb_meta.snapshot_version;
    let message = match restored_version.as_deref() {
        Some(v) => format!("Restored {} v{} into MediaCore.", entry.display_name, v),
        None => format!("Restored previous {} binary into MediaCore.", entry.display_name),
    };

    Ok(NativePluginRollbackResult {
        plugin_id: entry.id.to_string(),
        restored_version,
        status,
        message,
    })
}

pub fn remove_native_plugin_in_roots(
    target_dir: &Path,
    state_root: &Path,
    plugin_id: &str,
    confirmed: bool,
) -> Result<NativePluginRemoveResult, NativePluginOperationError> {
    if !confirmed {
        return Err(NativePluginOperationError::new(
            "confirmation_required",
            "Explicit user confirmation is required before removing a managed MediaCore plug-in.",
            None,
        ));
    }
    let entry = lookup_native_plugin(plugin_id)
        .map_err(|e| NativePluginOperationError::new("invalid_input", e, None))?;
    let canon_state = validate_managed_root_for(state_root, false, "native plugin state")
        .map_err(|e| NativePluginOperationError::new("invalid_input", e, None))?;
    let (canon_target, exists) = validate_mediacore_scan_dir(target_dir)
        .map_err(|e| NativePluginOperationError::new("invalid_destination", e, None))?;

    let lock_key = format!("native-plugin-live-{}", entry.id);
    let _lock = ManagedResourceLock::acquire_with_validated_id(&canon_state, &lock_key, "native_plugin")
        .map_err(|e| NativePluginOperationError::new("lock_contended", e, None))?;

    let receipt_path = receipt_file_path(&canon_state, entry.id);
    let raw_receipt = read_raw_native_plugin_receipt(&canon_state, entry).ok().flatten();
    if !receipt_path.exists() {
        return Err(NativePluginOperationError::new(
            "unmanaged_or_unreceipted",
            format!(
                "Refusing removal of '{}': no Flex PM installation receipt found in managed storage.",
                entry.display_name
            ),
            Some(
                "User-placed Adobe MediaCore plug-ins without a Flex PM receipt are never removed automatically."
                    .to_string(),
            ),
        ));
    }

    let _ = ensure_writable_mediacore_dir(&canon_target, false)?;

    let target_filename = raw_receipt
        .as_ref()
        .map(|r| r.aex_filename.as_str())
        .or(entry.aex_filename)
        .ok_or_else(|| {
            NativePluginOperationError::new(
                "invalid_input",
                "Unable to determine managed .aex filename from receipt or catalog.",
                None,
            )
        })?;
    let target_aex = canon_target.join(target_filename);
    ensure_inside_managed_root_for(&canon_target, &target_aex, "MediaCore plug-in removal")
        .map_err(|e| NativePluginOperationError::new("invalid_destination", e, None))?;

    if let Some(ref rec) = raw_receipt {
        let canon_rec = canonicalize_local_path_best_effort(Path::new(&rec.target_install_path));
        if !paths_equal_case_insensitive(&target_aex, &canon_rec) {
            return Err(NativePluginOperationError::new(
                "invalid_destination",
                "Receipt target_install_path escapes or mismatches validated MediaCore directory.",
                None,
            ));
        }
    }

    let mut removed = false;
    let mut rollback_preserved = read_verified_rollback_meta(&canon_state, entry).is_some();

    if exists {
        if let Ok(meta) = fs::symlink_metadata(&target_aex) {
            if is_metadata_reparse_point(&meta) || !meta.is_file() {
                return Err(NativePluginOperationError::new(
                    "reparse_point_rejected",
                    format!(
                        "Refusing removal of symlink or non-regular file '{}'.",
                        target_aex.display()
                    ),
                    None,
                ));
            }
            check_ancestors_and_self_reparse_free(&target_aex, true)
                .map_err(|e| NativePluginOperationError::new("reparse_point_rejected", e, None))?;

            // Preserve a recovery snapshot only when the live binary is valid and receipt-verified.
            if let Ok(live_sha) = compute_file_sha256(&target_aex) {
                let pe_ok = inspect_pe_file_readonly(&target_aex).pe_valid;
                let rec_ok = read_verified_native_plugin_receipt(
                    &canon_state,
                    entry,
                    &target_aex,
                    Some(&live_sha),
                )
                .ok()
                .flatten();
                if pe_ok {
                    if let Some(valid_rec) = rec_ok {
                        let rb_prev = rollback_prev_dir(&canon_state, entry.id);
                        let rb_parent = rb_prev.parent().unwrap();
                        let tmp_rb = rb_parent.join(format!(".rm.tmp.{}.{}", std::process::id(), next_staging_seq()));
                        let _ = fs::create_dir_all(&tmp_rb);
                        if copy_file_sync(&target_aex, &tmp_rb.join(target_filename)).is_ok() {
                            let rb_meta = NativePluginRollbackMeta {
                                schema_version: NATIVE_PLUGIN_RECEIPT_SCHEMA_VERSION,
                                plugin_id: entry.id.to_string(),
                                aex_filename: target_filename.to_string(),
                                expected_aex_sha256: live_sha,
                                snapshot_version: Some(valid_rec.version.clone()),
                                prior_receipt: Some(valid_rec),
                                saved_at_unix: unix_now(),
                            };
                            if write_json_atomic(&tmp_rb.join(NATIVE_PLUGIN_ROLLBACK_META_FILENAME), &rb_meta, "removal recovery metadata").is_ok() {
                                if rb_prev.exists() {
                                    let _ = remove_dir_no_follow(&rb_prev);
                                }
                                if fs::rename(&tmp_rb, &rb_prev).is_ok() {
                                    rollback_preserved = true;
                                } else {
                                    let _ = remove_dir_no_follow(&tmp_rb);
                                }
                            } else {
                                let _ = remove_dir_no_follow(&tmp_rb);
                            }
                        } else {
                            let _ = remove_dir_no_follow(&tmp_rb);
                        }
                    }
                }
            }

            fs::remove_file(&target_aex).map_err(|e| {
                NativePluginOperationError::new(
                    "promotion_failed",
                    format!("Failed removing managed MediaCore plug-in '{}': {}", target_aex.display(), e),
                    None,
                )
            })?;
            removed = true;
        }
    }

    if receipt_path.exists() {
        fs::remove_file(&receipt_path).map_err(|e| {
            NativePluginOperationError::new(
                "promotion_failed",
                format!("Failed removing plug-in receipt: {}", e),
                None,
            )
        })?;
    }

    let post_scan = scan_native_plugins_in_roots(&canon_target, Some(&canon_state))
        .map_err(|e| NativePluginOperationError::new("internal_error", e, None))?;
    let status = post_scan
        .catalog_entries
        .into_iter()
        .find(|p| p.plugin_id == entry.id)
        .ok_or_else(|| {
            NativePluginOperationError::new(
                "internal_error",
                "Post-removal MediaCore scan omitted target plug-in.",
                None,
            )
        })?;

    Ok(NativePluginRemoveResult {
        plugin_id: entry.id.to_string(),
        removed,
        rollback_preserved,
        status,
        message: if removed {
            format!("Removed managed {} from MediaCore Flex Plugins.", entry.display_name)
        } else {
            format!("Cleared stale managed receipt for {} (binary absent).", entry.display_name)
        },
    })
}

pub fn cleanup_abandoned_native_plugin_staging_in_roots(
    target_dir: &Path,
    state_root: &Path,
) -> Result<NativePluginStagingCleanupResult, NativePluginOperationError> {
    let canon_state = validate_managed_root_for(state_root, false, "native plugin state")
        .map_err(|e| NativePluginOperationError::new("invalid_input", e, None))?;
    let (canon_target, target_exists) = validate_mediacore_scan_dir(target_dir)
        .map_err(|e| NativePluginOperationError::new("invalid_destination", e, None))?;

    let mut removed_stage_dirs = 0usize;
    let acq_staging = canon_state
        .join(NATIVE_PLUGIN_ACQ_STAGE_SUBDIR)
        .join("staging");
    if acq_staging.is_dir() {
        check_existing_tree_reparse_free(&acq_staging)
            .map_err(|e| NativePluginOperationError::new("reparse_point_rejected", e, None))?;
        if let Ok(rd) = fs::read_dir(&acq_staging) {
            for child in rd.flatten() {
                let path = child.path();
                if let Ok(meta) = fs::symlink_metadata(&path) {
                    if !is_metadata_reparse_point(&meta)
                        && ((meta.is_dir() && remove_dir_no_follow(&path).is_ok())
                            || (meta.is_file() && fs::remove_file(&path).is_ok()))
                    {
                        removed_stage_dirs += 1;
                    }
                }
            }
        }
    }

    let mut removed_mediacore_temps = 0usize;
    if target_exists {
        if let Ok(rd) = fs::read_dir(&canon_target) {
            for child in rd.flatten() {
                let path = child.path();
                let name = child.file_name().to_string_lossy().to_string();
                let is_fpm_temp = name.starts_with('.')
                    && (name.contains(".fpm_next.")
                        || name.contains(".fpm_old.")
                        || name.contains(".fpm_rb_next.")
                        || name.contains(".fpm_rb_cur.")
                        || name.starts_with(".__fpm_probe_"));
                if !is_fpm_temp {
                    continue;
                }
                if let Ok(meta) = fs::symlink_metadata(&path) {
                    if !is_metadata_reparse_point(&meta)
                        && meta.is_file()
                        && fs::remove_file(&path).is_ok()
                    {
                        removed_mediacore_temps += 1;
                    }
                }
            }
        }
    }

    Ok(NativePluginStagingCleanupResult {
        removed_stage_dirs,
        removed_mediacore_temps,
        message: format!(
            "Cleaned {} abandoned staging item(s) and {} temporary MediaCore file(s).",
            removed_stage_dirs, removed_mediacore_temps
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fpm_native_plug_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn build_minimal_pe64_bytes() -> Vec<u8> {
        let mut buf = vec![0u8; 512];
        buf[0] = b'M';
        buf[1] = b'Z';
        let e_lfanew: u32 = 0x80;
        buf[60..64].copy_from_slice(&e_lfanew.to_le_bytes());
        let p = e_lfanew as usize;
        buf[p..p + 4].copy_from_slice(b"PE\0\0");
        buf[p + 4..p + 6].copy_from_slice(&0x8664u16.to_le_bytes()); // x64
        buf[p + 6..p + 8].copy_from_slice(&0u16.to_le_bytes());
        buf[p + 20..p + 22].copy_from_slice(&240u16.to_le_bytes());
        buf[p + 22..p + 24].copy_from_slice(&0x2022u16.to_le_bytes()); // DLL
        buf[p + 24..p + 26].copy_from_slice(&0x020Bu16.to_le_bytes()); // PE32+
        buf
    }

    #[test]
    fn catalog_has_exact_12_unique_ids_and_unresolved_provenance() {
        validate_native_plugin_catalog_entries(&NATIVE_PLUGIN_CATALOG).expect("catalog valid");
        assert_eq!(NATIVE_PLUGIN_CATALOG.len(), 12);

        let expected = [
            "flex-preview",
            "flex-particles",
            "flex-studio-effect",
            "flex-studio-warp",
            "flex-nemitrix",
            "flex-wheel",
            "flex-liquid-glass",
            "flex-masker",
            "flex-mosaic-max",
            "flex-grid",
            "flex-glow",
            "flex-command-console",
        ];
        for id in expected {
            let entry = lookup_native_plugin(id).expect("expected ID present");
            assert!(!entry.publisher_authenticity_verified);
            assert_eq!(entry.provenance, ModelProvenance::Unresolved);
            assert_eq!(entry.availability, ModelAvailability::UnavailableUnresolvedSource);
        }

        assert!(validate_native_plugin_id("").is_err());
        assert!(validate_native_plugin_id("../flex-glow").is_err());
        assert!(validate_native_plugin_id("unknown-plugin").is_err());
    }

    #[test]
    fn rejects_duplicate_id_and_verified_claim_without_checksum() {
        let mut dup = NATIVE_PLUGIN_CATALOG[0..2].to_vec();
        dup[1].id = dup[0].id;
        assert!(validate_native_plugin_catalog_entries(&dup).is_err());

        let mut fake_verified = NATIVE_PLUGIN_CATALOG[0].clone();
        fake_verified.publisher_authenticity_verified = true;
        assert!(validate_native_plugin_catalog_entries(&[fake_verified]).is_err());
    }

    #[test]
    fn missing_mediacore_dir_succeeds_without_creating_directory() {
        let root = temp_dir("missing_mc");
        let missing = root.join("Adobe").join("Common").join("Plug-ins").join("7.0").join("MediaCore").join("Flex Plugins");
        let report = scan_native_plugins_in_dir(&missing).expect("missing dir should scan cleanly");
        assert!(!report.directory_exists);
        assert!(!missing.exists());
        assert_eq!(report.catalog_entries.len(), 12);
        assert!(report.catalog_entries.iter().all(|e| !e.installed));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_valid_and_invalid_aex_without_claiming_publisher_trust() {
        let root = temp_dir("aex_valid_invalid");
        let mc = root.join("Flex Plugins");
        fs::create_dir_all(&mc).unwrap();

        let valid_aex = mc.join("FlexPreview.aex");
        fs::write(&valid_aex, build_minimal_pe64_bytes()).unwrap();

        let invalid_aex = mc.join("FlexGlow.aex");
        fs::write(&invalid_aex, b"NOT_A_PE_BINARY").unwrap();

        let report = scan_native_plugins_in_dir(&mc).expect("scan completes");
        assert!(report.directory_exists);

        let preview = report
            .catalog_entries
            .iter()
            .find(|e| e.plugin_id == "flex-preview")
            .unwrap();
        assert!(preview.installed);
        assert_eq!(preview.install_state, NativePluginInstallState::InstalledUnverified);
        assert_eq!(
            preview.authenticity_status,
            Some(BinaryAuthenticityStatus::UnverifiedLocalHashOnly)
        );
        assert!(!preview.publisher_authenticity_verified);
        assert_eq!(preview.sha256.as_ref().map(|s| s.len()), Some(64));

        let glow = report
            .catalog_entries
            .iter()
            .find(|e| e.plugin_id == "flex-glow")
            .unwrap();
        assert!(!glow.installed);
        assert_eq!(glow.install_state, NativePluginInstallState::InstalledInvalidBinary);
        assert_eq!(
            glow.authenticity_status,
            Some(BinaryAuthenticityStatus::InvalidOrCorrupt)
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_traversal_unc_and_bounded_scan_limit() {
        assert!(scan_native_plugins_in_dir(Path::new("C:\\Program Files\\..\\Windows")).is_err());
        assert!(scan_native_plugins_in_dir(Path::new("\\\\server\\share\\Flex Plugins")).is_err());

        let root = temp_dir("bounded_scan");
        let mc = root.join("Flex Plugins");
        fs::create_dir_all(&mc).unwrap();
        for i in 0..(MAX_MEDIACORE_SCAN_ENTRIES + 20) {
            fs::write(mc.join(format!("extra_{:03}.aex", i)), b"junk").unwrap();
        }
        let report = scan_native_plugins_in_dir(&mc).expect("bounded scan returns cleanly");
        assert!(report.truncated);
        assert_eq!(report.entries_examined, MAX_MEDIACORE_SCAN_ENTRIES);

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn rejects_reparse_point_mediacore_dir_and_skips_reparse_child() {
        let root = temp_dir("reparse_mc");
        let real_target = root.join("real_target");
        fs::create_dir_all(&real_target).unwrap();
        let junction = root.join("junction_mc");

        let status = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junction.to_string_lossy(),
                &real_target.to_string_lossy(),
            ])
            .output()
            .expect("mklink /J");
        assert!(status.status.success());

        // Junction as target root must fail closed.
        assert!(scan_native_plugins_in_dir(&junction).is_err());

        // Junction child inside valid directory must be skipped safely.
        let safe_mc = root.join("safe_mc");
        fs::create_dir_all(&safe_mc).unwrap();
        let child_junc = safe_mc.join("linked_plugin_dir");
        let _ = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &child_junc.to_string_lossy(),
                &real_target.to_string_lossy(),
            ])
            .output()
            .unwrap();
        let report = scan_native_plugins_in_dir(&safe_mc).expect("scan skips child junction");
        assert_eq!(report.skipped_reparse_entries, 1);

        // Junction named after a catalog .aex filename must record RejectedReparsePoint.
        let spoof_aex = safe_mc.join("FlexPreview.aex");
        let _ = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &spoof_aex.to_string_lossy(),
                &real_target.to_string_lossy(),
            ])
            .output()
            .unwrap();
        let report_spoof = scan_native_plugins_in_dir(&safe_mc).expect("rejects reparse .aex");
        assert_eq!(report_spoof.skipped_reparse_entries, 2);
        let preview = report_spoof
            .catalog_entries
            .iter()
            .find(|e| e.plugin_id == "flex-preview")
            .unwrap();
        assert!(!preview.installed);
        assert_eq!(preview.install_state, NativePluginInstallState::RejectedReparsePoint);

        let _ = fs::remove_dir_all(&root);
    }

    fn build_minimal_pe64_with_version(major: u16, minor: u16, build: u16, rev: u16) -> Vec<u8> {
        let mut pe = vec![0u8; 0x600];
        pe[0..2].copy_from_slice(b"MZ");
        pe[60..64].copy_from_slice(&0x80u32.to_le_bytes());

        let p = 0x80usize;
        pe[p..p + 4].copy_from_slice(b"PE\0\0");
        pe[p + 4..p + 6].copy_from_slice(&0x8664u16.to_le_bytes());
        pe[p + 6..p + 8].copy_from_slice(&1u16.to_le_bytes());
        pe[p + 20..p + 22].copy_from_slice(&240u16.to_le_bytes());
        pe[p + 22..p + 24].copy_from_slice(&0x2022u16.to_le_bytes());
        let opt = p + 24;
        pe[opt..opt + 2].copy_from_slice(&0x020Bu16.to_le_bytes());
        let dd_rsrc = opt + 112 + 16;
        pe[dd_rsrc..dd_rsrc + 4].copy_from_slice(&0x2000u32.to_le_bytes());
        pe[dd_rsrc + 4..dd_rsrc + 8].copy_from_slice(&0x200u32.to_le_bytes());

        let sec = opt + 240;
        pe[sec..sec + 5].copy_from_slice(b".rsrc");
        pe[sec + 8..sec + 12].copy_from_slice(&0x400u32.to_le_bytes());
        pe[sec + 12..sec + 16].copy_from_slice(&0x2000u32.to_le_bytes());
        pe[sec + 16..sec + 20].copy_from_slice(&0x400u32.to_le_bytes());
        pe[sec + 20..sec + 24].copy_from_slice(&0x200u32.to_le_bytes());

        let rsrc = 0x200usize;
        pe[rsrc + 14..rsrc + 16].copy_from_slice(&1u16.to_le_bytes());
        pe[rsrc + 16..rsrc + 20].copy_from_slice(&16u32.to_le_bytes());
        pe[rsrc + 20..rsrc + 24].copy_from_slice(&(0x8000_0000u32 | 0x18).to_le_bytes());
        pe[rsrc + 0x18 + 14..rsrc + 0x18 + 16].copy_from_slice(&1u16.to_le_bytes());
        pe[rsrc + 0x18 + 16..rsrc + 0x18 + 20].copy_from_slice(&1u32.to_le_bytes());
        pe[rsrc + 0x18 + 20..rsrc + 0x18 + 24].copy_from_slice(&(0x8000_0000u32 | 0x30).to_le_bytes());
        pe[rsrc + 0x30 + 14..rsrc + 0x30 + 16].copy_from_slice(&1u16.to_le_bytes());
        pe[rsrc + 0x30 + 16..rsrc + 0x30 + 20].copy_from_slice(&1033u32.to_le_bytes());
        pe[rsrc + 0x30 + 20..rsrc + 0x30 + 24].copy_from_slice(&0x48u32.to_le_bytes());
        pe[rsrc + 0x48..rsrc + 0x48 + 4].copy_from_slice(&0x2080u32.to_le_bytes());
        pe[rsrc + 0x48 + 4..rsrc + 0x48 + 8].copy_from_slice(&92u32.to_le_bytes());

        let v = 0x280usize;
        pe[v..v + 2].copy_from_slice(&92u16.to_le_bytes());
        pe[v + 2..v + 4].copy_from_slice(&52u16.to_le_bytes());
        let ffi = v + 40;
        pe[ffi..ffi + 4].copy_from_slice(&0xFEEF_04BDu32.to_le_bytes());
        pe[ffi + 8..ffi + 12].copy_from_slice(&(u32::from(major) << 16 | u32::from(minor)).to_le_bytes());
        pe[ffi + 12..ffi + 16].copy_from_slice(&(u32::from(build) << 16 | u32::from(rev)).to_le_bytes());
        pe
    }

    #[test]
    fn extracts_version_respects_depth_limit_and_preserves_files_readonly() {
        assert!(validate_native_plugin_id(" flex-preview ").is_err());

        let root = temp_dir("version_depth");
        let mc = root.join("Flex Plugins");
        let sub = mc.join("FlexGridPack");
        let nested = sub.join("Deep");
        fs::create_dir_all(&nested).unwrap();

        // Root .aex with PE RT_VERSION
        fs::write(
            mc.join("FlexLiquidGlass.aex"),
            build_minimal_pe64_with_version(2, 0, 0, 1),
        )
        .unwrap();
        // Depth-1 subfolder .aex without RT_VERSION, using adjacent VERSION.txt
        fs::write(sub.join("FlexGrid.aex"), build_minimal_pe64_bytes()).unwrap();
        fs::write(sub.join("VERSION.txt"), "1.3.0\n").unwrap();
        // Unmanaged .aex at root
        fs::write(mc.join("CustomThirdParty.aex"), build_minimal_pe64_bytes()).unwrap();
        // Depth-2 .aex must NOT be scanned (MAX_MEDIACORE_SCAN_DEPTH == 1)
        fs::write(nested.join("FlexMasker.aex"), build_minimal_pe64_bytes()).unwrap();
        // Sentinel file must stay untouched
        let sentinel = mc.join("keep_me.txt");
        fs::write(&sentinel, b"readonly-sentinel").unwrap();

        let report = scan_native_plugins_in_dir(&mc).expect("scan completes");
        let glass = report
            .catalog_entries
            .iter()
            .find(|e| e.plugin_id == "flex-liquid-glass")
            .unwrap();
        assert!(glass.installed);
        assert_eq!(glass.detected_version.as_deref(), Some("2.0.0.1"));
        assert!(!glass.publisher_authenticity_verified);

        let grid = report
            .catalog_entries
            .iter()
            .find(|e| e.plugin_id == "flex-grid")
            .unwrap();
        assert!(grid.installed);
        assert_eq!(grid.detected_version.as_deref(), Some("1.3.0"));

        let masker = report
            .catalog_entries
            .iter()
            .find(|e| e.plugin_id == "flex-masker")
            .unwrap();
        assert!(!masker.installed);

        assert_eq!(report.unmanaged_aex_artifacts.len(), 1);
        assert_eq!(report.unmanaged_aex_artifacts[0].filename, "CustomThirdParty.aex");
        assert_eq!(fs::read(&sentinel).unwrap(), b"readonly-sentinel");
        assert!(!mc.join(".fpm_plugin_receipt.json").exists());

        let _ = fs::remove_dir_all(&root);
    }

    fn build_signed_plugin_manifest(
        key: &crate::crypto_p256::test_support::EphemeralP256TestKey,
        plugin_id: &str,
        version: &str,
        url: &str,
        payload_kind: crate::remote_acquisition::AcquisitionPayloadKind,
        payload: &[u8],
        rel_path: &str,
    ) -> String {
        use sha2::{Digest, Sha256};
        let manifest = crate::remote_acquisition::SignedAddonArtifactManifest {
            schema_version: crate::remote_acquisition::SIGNED_MANIFEST_SCHEMA_VERSION,
            subsystem: AddonSubsystem::NativePlugin,
            resource_id: plugin_id.to_string(),
            version: version.to_string(),
            download_url: url.to_string(),
            payload_kind,
            expected_size_bytes: payload.len() as u64,
            expected_sha256: hex::encode(Sha256::digest(payload)),
            expected_relative_path: rel_path.to_string(),
            signature: crate::remote_acquisition::ManifestSignatureMetadata {
                format: SIGNED_MANIFEST_FORMAT.to_string(),
                algorithm: SIGNED_MANIFEST_SIGNATURE_ALG.to_string(),
                key_id: "day3-test-key".to_string(),
                signature_b64: String::new(),
            },
        };
        let msg = crate::remote_acquisition::canonical_signed_manifest_message(&manifest);
        let mut signed = manifest;
        signed.signature.signature_b64 = key.sign(msg.as_bytes());
        serde_json::to_string(&signed).unwrap()
    }

    fn build_plugin_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Cursor;
        use zip::write::SimpleFileOptions;
        use zip::ZipWriter;
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zw = ZipWriter::new(&mut cursor);
            for (name, data) in entries {
                zw.start_file(*name, SimpleFileOptions::default()).unwrap();
                zw.write_all(data).unwrap();
            }
            zw.finish().unwrap();
        }
        cursor.into_inner()
    }

    fn build_raw_traversal_plugin_zip(malicious_name: &str, data: &[u8]) -> Vec<u8> {
        let mut crc: u32 = 0xFFFF_FFFF;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        crc = !crc;
        let name_bytes = malicious_name.as_bytes();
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

        let central_size = central.len() as u32;
        let mut out = local;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&central_size.to_le_bytes());
        out.extend_from_slice(&central_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn day3_production_install_fails_closed_without_policy_and_blocks_nemitrix_suite() {
        let root = temp_dir("d3_prod_fail");
        let mc = root.join("MediaCore").join("Flex Plugins");
        let state = root.join("state");
        let key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let aex_bytes = build_minimal_pe64_with_version(1, 0, 0, 0);
        let manifest_json = build_signed_plugin_manifest(
            &key,
            "flex-preview",
            "1.0.0",
            "https://cdn.example.invalid/plugins/flex-preview/1.0.0/FlexPreview.aex",
            crate::remote_acquisition::AcquisitionPayloadKind::DirectBinary,
            &aex_bytes,
            "FlexPreview.aex",
        );

        let err = install_native_plugin_in_roots(
            &mc,
            &state,
            "flex-preview",
            "op-prod-1",
            &manifest_json,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(err.code, "download_unavailable");
        assert!(!mc.exists());

        // Flex Nemitrix suite entry stays blocked as unsupported_operation.
        let nem_err = install_native_plugin_in_roots(
            &mc,
            &state,
            "flex-nemitrix",
            "op-prod-nem",
            "{}",
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(nem_err.code, "unsupported_operation");

        let _ = remove_dir_no_follow(&root);
    }

    fn spawn_payload_server(
        bytes: &[u8],
    ) -> (crate::model_manager::TestLoopbackTransport, std::thread::JoinHandle<()>) {
        use std::io::Read;
        let payload = bytes.to_vec();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                let mut sink = [0u8; 512];
                let _ = s.read(&mut sink);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = s.write_all(hdr.as_bytes());
                let _ = s.write_all(&payload);
            }
        });
        let transport = crate::model_manager::TestLoopbackTransport::new(vec![(
            "cdn.example.invalid",
            443,
            addr.port(),
        )]);
        (transport, handle)
    }

    #[test]
    fn day3_security_rejects_bad_sig_hash_host_archive_zip_slip_cancel_and_lock() {
        use crate::remote_acquisition::AcquisitionPayloadKind;
        let root = temp_dir("d3_sec_neg");
        let mc = root.join("MediaCore").join("Flex Plugins");
        let state = root.join("state");
        fs::create_dir_all(&mc).unwrap();
        let key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let wrong_key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();

        let pe_v1 = build_minimal_pe64_with_version(1, 0, 0, 1);
        let zip_ok = build_plugin_zip(&[("Windows/FlexPreview.aex", &pe_v1)]);
        let url_ok = "https://cdn.example.invalid/plugins/flex-preview/1.0.0/FlexPreview.zip";
        let manifest_ok = build_signed_plugin_manifest(
            &key,
            "flex-preview",
            "1.0.0",
            url_ok,
            AcquisitionPayloadKind::ZipArchive,
            &zip_ok,
            "Windows/FlexPreview.aex",
        );
        let cfg = ModelDownloadConfig::default();

        // 1. Invalid signature (wrong public key)
        let e_sig = install_native_plugin_with_transport_in_roots(
            &mc,
            &state,
            "flex-preview",
            "op-sig",
            &manifest_ok,
            Some(&wrong_key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &crate::model_manager::WinHttpStreamTransport,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(e_sig.code, "invalid_signature");

        // 2. Unapproved host
        let e_host = install_native_plugin_with_transport_in_roots(
            &mc,
            &state,
            "flex-preview",
            "op-host",
            &manifest_ok,
            Some(&key.public_spki_b64),
            &["other.example.invalid"],
            &cfg,
            &crate::model_manager::WinHttpStreamTransport,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(e_host.code, "validation_rejected");

        // 3. Invalid hash (tampered bytes served over loopback)
        let mut bad_bytes = zip_ok.clone();
        bad_bytes[0] ^= 0xFF;
        let (transport_hash, h_hash) = spawn_payload_server(&bad_bytes);
        let e_hash = install_native_plugin_with_transport_in_roots(
            &mc,
            &state,
            "flex-preview",
            "op-hash",
            &manifest_ok,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &transport_hash,
            None,
            None,
            None,
        )
        .unwrap_err();
        let _ = h_hash.join();
        assert_eq!(e_hash.code, "integrity_mismatch");

        // 4. Invalid archive (not a ZIP)
        let non_zip = b"DEFINITELY_NOT_A_ZIP_ARCHIVE";
        let manifest_nonzip = build_signed_plugin_manifest(
            &key,
            "flex-preview",
            "1.0.0",
            url_ok,
            AcquisitionPayloadKind::ZipArchive,
            non_zip,
            "Windows/FlexPreview.aex",
        );
        let (t_nonzip, h_nonzip) = spawn_payload_server(non_zip);
        let e_arch = install_native_plugin_with_transport_in_roots(
            &mc,
            &state,
            "flex-preview",
            "op-arch",
            &manifest_nonzip,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &t_nonzip,
            None,
            None,
            None,
        )
        .unwrap_err();
        let _ = h_nonzip.join();
        assert_eq!(e_arch.code, "invalid_archive");

        // 5. ZIP-slip traversal entry inside signed ZIP archive
        let slip_zip = build_raw_traversal_plugin_zip("../evil/FlexPreview.aex", &pe_v1);
        let manifest_slip = build_signed_plugin_manifest(
            &key,
            "flex-preview",
            "1.0.0",
            url_ok,
            AcquisitionPayloadKind::ZipArchive,
            &slip_zip,
            "FlexPreview.aex",
        );
        let (t_slip, h_slip) = spawn_payload_server(&slip_zip);
        let e_slip = install_native_plugin_with_transport_in_roots(
            &mc,
            &state,
            "flex-preview",
            "op-slip",
            &manifest_slip,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &t_slip,
            None,
            None,
            None,
        )
        .unwrap_err();
        let _ = h_slip.join();
        assert_eq!(e_slip.code, "invalid_archive");

        // 6. Invalid destination (traversal and UNC rejected)
        let e_dest = install_native_plugin_with_transport_in_roots(
            Path::new("C:\\Program Files\\..\\Temp"),
            &state,
            "flex-preview",
            "op-dest",
            &manifest_ok,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &crate::model_manager::WinHttpStreamTransport,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(e_dest.code, "invalid_destination");

        // 7. Cancellation before transfer
        let cancel = AtomicBool::new(true);
        let e_cancel = install_native_plugin_with_transport_in_roots(
            &mc,
            &state,
            "flex-preview",
            "op-cancel",
            &manifest_ok,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &crate::model_manager::WinHttpStreamTransport,
            Some(&cancel),
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(e_cancel.code, "cancelled");

        // 8. Concurrent operation lock contention
        let canon_state = validate_managed_root_for(&state, true, "native plugin state").unwrap();
        let held_lock = ManagedResourceLock::acquire_with_validated_id(
            &canon_state,
            "native-plugin-live-flex-preview",
            "native_plugin",
        )
        .unwrap();
        let e_lock = install_native_plugin_with_transport_in_roots(
            &mc,
            &state,
            "flex-preview",
            "op-lock",
            &manifest_ok,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &crate::model_manager::WinHttpStreamTransport,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(e_lock.code, "lock_contended");
        drop(held_lock);

        // Staging remained clean and nothing landed in MediaCore
        assert!(!mc.join("FlexPreview.aex").exists());
        let _ = remove_dir_no_follow(&root);
    }

    #[test]
    fn day3_full_install_update_failed_swap_rollback_tamper_removal_and_cleanup() {
        use crate::remote_acquisition::AcquisitionPayloadKind;
        let root = temp_dir("d3_lifecycle");
        let mc = root.join("MediaCore").join("Flex Plugins");
        let state = root.join("state");
        fs::create_dir_all(&mc).unwrap();

        // Pre-existing user-placed plug-in (unreceipted) + unmanaged third-party .aex
        let user_glow = mc.join("FlexGlow.aex");
        fs::write(&user_glow, build_minimal_pe64_with_version(1, 0, 0, 0)).unwrap();
        let third_party = mc.join("ThirdPartyEffect.aex");
        fs::write(&third_party, b"third-party-keep").unwrap();

        let key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let pe_v1 = build_minimal_pe64_with_version(1, 4, 0, 0);
        let zip_v1 = build_plugin_zip(&[("Windows/FlexPreview.aex", &pe_v1)]);
        let url_v1 = "https://cdn.example.invalid/plugins/flex-preview/1.4.0/FlexPreview.zip";
        let manifest_v1 = build_signed_plugin_manifest(
            &key,
            "flex-preview",
            "1.4.0",
            url_v1,
            AcquisitionPayloadKind::ZipArchive,
            &zip_v1,
            "Windows/FlexPreview.aex",
        );
        let cfg = ModelDownloadConfig::default();
        let (t1, h1) = spawn_payload_server(&zip_v1);
        let mut progress_stages = Vec::new();
        let mut pcb = |stage: &str, pct: u8, _g: Option<u64>, _t: Option<u64>, _d: bool| {
            progress_stages.push((stage.to_string(), pct));
        };

        // 1. Successful staged promotion into MediaCore (zero receipt files in MediaCore)
        let inst = install_native_plugin_with_transport_in_roots(
            &mc,
            &state,
            "flex-preview",
            "op-inst-v1",
            &manifest_v1,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &t1,
            None,
            Some(&mut pcb),
            None,
        )
        .expect("v1 install succeeds");
        let _ = h1.join();
        assert_eq!(inst.action, "install");
        assert_eq!(inst.installed_version, "1.4.0");
        assert_eq!(inst.status.install_state, NativePluginInstallState::InstalledVerified);
        assert!(inst.status.remove_allowed);
        assert!(!progress_stages.is_empty());
        assert!(mc.join("FlexPreview.aex").is_file());
        assert!(!mc.join(".fpm_plugin_receipt.json").exists());

        // 2. Failed atomic promotion mid-swap restores v1 cleanly
        let pe_v2 = build_minimal_pe64_with_version(2, 0, 0, 0);
        let url_v2 = "https://cdn.example.invalid/plugins/flex-preview/2.0.0/FlexPreview.aex";
        let manifest_v2 = build_signed_plugin_manifest(
            &key,
            "flex-preview",
            "2.0.0",
            url_v2,
            AcquisitionPayloadKind::DirectBinary,
            &pe_v2,
            "FlexPreview.aex",
        );
        let (t2_fail, h2_fail) = spawn_payload_server(&pe_v2);
        let e_swap = install_native_plugin_with_options_in_roots(
            &mc,
            &state,
            "flex-preview",
            "op-fail-swap",
            &manifest_v2,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &t2_fail,
            None,
            None,
            None,
            true,
        )
        .unwrap_err();
        let _ = h2_fail.join();
        assert_eq!(e_swap.code, "promotion_failed");
        assert_eq!(fs::read(mc.join("FlexPreview.aex")).unwrap(), pe_v1);

        // 3. Successful atomic update v1.4.0 -> v2.0.0 preserving rollback snapshot
        let (t2, h2) = spawn_payload_server(&pe_v2);
        let upd = install_native_plugin_with_transport_in_roots(
            &mc,
            &state,
            "flex-preview",
            "op-upd-v2",
            &manifest_v2,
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
        assert_eq!(upd.action, "update");
        assert_eq!(upd.previous_version.as_deref(), Some("1.4.0"));
        assert_eq!(upd.installed_version, "2.0.0");
        assert!(upd.rollback_preserved);
        assert!(upd.status.rollback_available);
        assert_eq!(fs::read(mc.join("FlexPreview.aex")).unwrap(), pe_v2);

        // 4. Unconfirmed rollback refused; confirmed rollback restores v1.4.0 byte-for-byte
        assert_eq!(
            rollback_native_plugin_in_roots(&mc, &state, "flex-preview", false)
                .unwrap_err()
                .code,
            "confirmation_required"
        );
        let rb = rollback_native_plugin_in_roots(&mc, &state, "flex-preview", true)
            .expect("rollback restores v1.4.0");
        assert_eq!(rb.restored_version.as_deref(), Some("1.4.0"));
        assert_eq!(rb.status.install_state, NativePluginInstallState::InstalledVerified);
        assert_eq!(fs::read(mc.join("FlexPreview.aex")).unwrap(), pe_v1);

        // 5. Tampered binary invalidates receipt on scan
        let mut tampered = pe_v1.clone();
        tampered[100] ^= 0x5A;
        fs::write(mc.join("FlexPreview.aex"), &tampered).unwrap();
        let tamper_scan = scan_native_plugins_in_roots(&mc, Some(&state)).unwrap();
        let preview_tampered = tamper_scan
            .catalog_entries
            .iter()
            .find(|p| p.plugin_id == "flex-preview")
            .unwrap();
        assert_eq!(
            preview_tampered.install_state,
            NativePluginInstallState::InstalledInvalidBinary
        );
        assert!(!preview_tampered.installed);
        assert!(preview_tampered.diagnostic_note.contains("SHA-256 mismatch"));

        // 6. Removal containment: unconfirmed fails, user-placed unreceipted FlexGlow fails, managed FlexPreview succeeds
        assert_eq!(
            remove_native_plugin_in_roots(&mc, &state, "flex-preview", false)
                .unwrap_err()
                .code,
            "confirmation_required"
        );
        assert_eq!(
            remove_native_plugin_in_roots(&mc, &state, "flex-glow", true)
                .unwrap_err()
                .code,
            "unmanaged_or_unreceipted"
        );
        assert!(user_glow.is_file());

        let rm = remove_native_plugin_in_roots(&mc, &state, "flex-preview", true)
            .expect("confirmed removal clears tampered managed plugin");
        assert!(rm.removed);
        assert!(!mc.join("FlexPreview.aex").exists());
        assert!(third_party.is_file());
        assert!(user_glow.is_file());

        // 7. Abandoned staging cleanup removes temp files without touching live plugins
        let stale_stage = state
            .join(NATIVE_PLUGIN_ACQ_STAGE_SUBDIR)
            .join("staging")
            .join("abandoned.1");
        fs::create_dir_all(&stale_stage).unwrap();
        let stale_mc_tmp = mc.join(".FlexPreview.aex.fpm_next.999.1");
        fs::write(&stale_mc_tmp, b"partial").unwrap();
        let cleaned = cleanup_abandoned_native_plugin_staging_in_roots(&mc, &state).unwrap();
        assert_eq!(cleaned.removed_stage_dirs, 1);
        assert_eq!(cleaned.removed_mediacore_temps, 1);
        assert!(!stale_stage.exists());
        assert!(!stale_mc_tmp.exists());
        assert!(user_glow.is_file());

        let _ = remove_dir_no_follow(&root);
    }

    #[test]
    #[allow(clippy::permissions_set_readonly_false)]
    fn day3_rejects_readonly_destination_before_modifying_mediacore() {
        use crate::remote_acquisition::AcquisitionPayloadKind;
        let root = temp_dir("d3_readonly_dest");
        let mc = root.join("ReadOnlyMediaCore");
        let state = root.join("state");
        fs::create_dir_all(&mc).unwrap();
        let existing_aex = mc.join("FlexPreview.aex");
        fs::write(&existing_aex, b"keep-readonly").unwrap();

        let mut perms = fs::metadata(&mc).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&mc, perms).unwrap();

        let scan_ro = scan_native_plugins_in_roots(&mc, Some(&state)).unwrap();
        let key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let pe = build_minimal_pe64_bytes();
        let manifest = build_signed_plugin_manifest(
            &key,
            "flex-preview",
            "1.0.0",
            "https://cdn.example.invalid/plugins/FlexPreview.aex",
            AcquisitionPayloadKind::DirectBinary,
            &pe,
            "FlexPreview.aex",
        );
        if !scan_ro.target_writable {
            let err = install_native_plugin_with_transport_in_roots(
                &mc,
                &state,
                "flex-preview",
                "op-ro",
                &manifest,
                Some(&key.public_spki_b64),
                &["cdn.example.invalid"],
                &ModelDownloadConfig::default(),
                &crate::model_manager::WinHttpStreamTransport,
                None,
                None,
                None,
            )
            .unwrap_err();
            assert_eq!(err.code, "permission_denied");
            assert_eq!(fs::read(&existing_aex).unwrap(), b"keep-readonly");
        }

        // Also verify file-as-destination fails closed as invalid_destination.
        let file_dest = root.join("not_a_dir.txt");
        fs::write(&file_dest, b"file").unwrap();
        let file_err = install_native_plugin_with_transport_in_roots(
            &file_dest,
            &state,
            "flex-preview",
            "op-file-dest",
            &manifest,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &ModelDownloadConfig::default(),
            &crate::model_manager::WinHttpStreamTransport,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(file_err.code, "invalid_destination");

        let mut perms_rw = fs::metadata(&mc).unwrap().permissions();
        perms_rw.set_readonly(false);
        fs::set_permissions(&mc, perms_rw).unwrap();
        let _ = remove_dir_no_follow(&root);
    }
}

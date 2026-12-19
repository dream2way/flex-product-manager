use crate::addons::validate_package_id;
use crate::model_manager::{
    sanitize_model_log_text, HttpStreamTransport, IntegrityMode, ModelDownloadConfig, ModelLogCb,
    ModelMetadataStatus, ModelProgressCb, ModelProvenance,
};
use crate::native_plugins::BinaryAuthenticityStatus;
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
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;

pub const COMPANION_APP_CATALOG_SCHEMA_VERSION: u32 = 1;
pub const COMPANION_APP_RECEIPT_SCHEMA_VERSION: u32 = 1;
pub const COMPANION_APP_RECEIPT_FORMAT: &str = "fpm-companion-app-receipt-v1";
pub const COMPANION_APP_ROLLBACK_META_FILENAME: &str = ".fpm_rollback_meta.json";
pub const COMPANION_APPS_DIRNAME: &str = "companion_apps";
pub const COMPANION_APPS_STATE_DIRNAME: &str = "companion_apps_state";
pub const COMPANION_APP_RECEIPTS_SUBDIR: &str = "receipts";
pub const COMPANION_APP_ROLLBACK_SUBDIR: &str = "rollback";
pub const COMPANION_APP_ACQ_STAGE_SUBDIR: &str = "acq_stage";
const MAX_APP_RECEIPT_BYTES: u64 = 128 * 1024;
pub const MAX_APP_SCAN_ENTRIES: usize = 1024;
pub const MAX_APP_SCAN_DEPTH: usize = 2;
pub const MAX_APP_EXE_HASH_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CompanionAppAvailability {
    UnavailableUnresolvedSource,
    UnsupportedOnCurrentOs,
    SignedManifestPending,
    VerifiedSourceReady,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CompanionAppInstallState {
    NotInstalled,
    InstalledVerified,
    InstalledUnverified,
    InstalledInvalidBinary,
    UnsupportedPlatform,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CompanionAppReceipt {
    pub schema_version: u32,
    pub format: String,
    pub app_id: String,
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
    pub target_install_path: String,
    pub promoted_at_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct CompanionAppRollbackMeta {
    schema_version: u32,
    app_id: String,
    executable_name: String,
    expected_exe_sha256: String,
    snapshot_version: Option<String>,
    prior_receipt: Option<CompanionAppReceipt>,
    saved_at_unix: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CompanionAppOperationError {
    pub code: String,
    pub message: String,
    pub hint: Option<String>,
}

impl fmt::Display for CompanionAppOperationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl CompanionAppOperationError {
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
pub struct CompanionAppCatalogEntry {
    pub id: &'static str,
    pub display_name: &'static str,
    pub expected_windows_executable: Option<&'static str>,
    pub supported_on_windows: bool,
    pub supported_on_macos: bool,
    pub macos_only: bool,
    pub installable_on_current_os: bool,
    pub feature_relationship: &'static str,
    pub install_dir_evidence_verified: bool,
    pub expected_version: Option<&'static str>,
    pub expected_size_bytes: Option<u64>,
    pub expected_sha256: Option<&'static str>,
    pub source_url: Option<&'static str>,
    pub provenance: ModelProvenance,
    pub metadata_status: ModelMetadataStatus,
    pub integrity_mode: IntegrityMode,
    pub availability: CompanionAppAvailability,
    pub publisher_authenticity_verified: bool,
    pub notes: &'static str,
}

pub const COMPANION_APP_CATALOG: [CompanionAppCatalogEntry; 12] = [
    CompanionAppCatalogEntry {
        id: "flex-maps",
        display_name: "Flex Maps (Beta)",
        expected_windows_executable: Some("MapRigs.exe"),
        supported_on_windows: true,
        supported_on_macos: true,
        macos_only: false,
        installable_on_current_os: false,
        feature_relationship: "Flex GUI Pro > Map Rigs",
        install_dir_evidence_verified: false,
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: CompanionAppAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name MapRigs.exe confirmed from reference binary; install folder layout, signed manifest URL, version, and SHA-256 remain unresolved.",
    },
    CompanionAppCatalogEntry {
        id: "flex-studio",
        display_name: "Flex Studio (Beta)",
        expected_windows_executable: Some("Flex Studio.exe"),
        supported_on_windows: true,
        supported_on_macos: true,
        macos_only: false,
        installable_on_current_os: false,
        feature_relationship: "Flex GUI Pro & Flex ULTIMATE > Flex Studio",
        install_dir_evidence_verified: false,
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: CompanionAppAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name Flex Studio.exe confirmed; install folder layout, signed manifest URL, version, and SHA-256 remain unresolved.",
    },
    CompanionAppCatalogEntry {
        id: "flexbrowser",
        display_name: "FlexBrowser",
        expected_windows_executable: Some("FlexBrowser.exe"),
        supported_on_windows: true,
        supported_on_macos: true,
        macos_only: false,
        installable_on_current_os: false,
        feature_relationship: "Standalone browser for Flex panels",
        install_dir_evidence_verified: false,
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: CompanionAppAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name FlexBrowser.exe confirmed; install folder layout, signed manifest URL, version, and SHA-256 remain unresolved.",
    },
    CompanionAppCatalogEntry {
        id: "flex-downloader",
        display_name: "Flex Downloader",
        expected_windows_executable: Some("Flex Downloader.exe"),
        supported_on_windows: true,
        supported_on_macos: true,
        macos_only: false,
        installable_on_current_os: false,
        feature_relationship: "Companion video/audio media downloader",
        install_dir_evidence_verified: false,
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: CompanionAppAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name Flex Downloader.exe confirmed; clean-room signed release manifest and install folder layout remain unresolved.",
    },
    CompanionAppCatalogEntry {
        id: "flex-disk-analyzer",
        display_name: "Flex Disk Analyzer",
        expected_windows_executable: Some("Flex Disk Analyzer.exe"),
        supported_on_windows: true,
        supported_on_macos: true,
        macos_only: false,
        installable_on_current_os: false,
        feature_relationship: "Disk usage inspection utility",
        install_dir_evidence_verified: false,
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: CompanionAppAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name Flex Disk Analyzer.exe confirmed; clean-room signed release manifest and install folder layout remain unresolved.",
    },
    CompanionAppCatalogEntry {
        id: "flex-console",
        display_name: "Flex Console",
        expected_windows_executable: Some("Flex Console.exe"),
        supported_on_windows: true,
        supported_on_macos: true,
        macos_only: false,
        installable_on_current_os: false,
        feature_relationship: "Standalone command console for After Effects & Premiere Pro",
        install_dir_evidence_verified: false,
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: CompanionAppAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name Flex Console.exe confirmed; install folder layout, signed manifest URL, version, and SHA-256 remain unresolved.",
    },
    CompanionAppCatalogEntry {
        id: "flexhelper",
        display_name: "FlexHelper",
        expected_windows_executable: Some("FlexHelper.exe"),
        supported_on_windows: true,
        supported_on_macos: true,
        macos_only: false,
        installable_on_current_os: false,
        feature_relationship: "Desktop command & helper tray utility",
        install_dir_evidence_verified: false,
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: CompanionAppAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name FlexHelper.exe confirmed; install folder layout, signed manifest URL, version, and SHA-256 remain unresolved.",
    },
    CompanionAppCatalogEntry {
        id: "flex-notch",
        display_name: "Flex Dynamic Notch",
        expected_windows_executable: Some("Flex Dynamic Notch.exe"),
        supported_on_windows: true,
        supported_on_macos: true,
        macos_only: false,
        installable_on_current_os: false,
        feature_relationship: "Desktop notch overlay & recording utility",
        install_dir_evidence_verified: false,
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: CompanionAppAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name Flex Dynamic Notch.exe confirmed; install folder layout, signed manifest URL, version, and SHA-256 remain unresolved.",
    },
    CompanionAppCatalogEntry {
        id: "flex-dial",
        display_name: "Flex Dial",
        expected_windows_executable: None,
        supported_on_windows: false,
        supported_on_macos: true,
        macos_only: true,
        installable_on_current_os: false,
        feature_relationship: "Radial switcher for windows and apps (macOS only)",
        install_dir_evidence_verified: false,
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: CompanionAppAvailability::UnsupportedOnCurrentOs,
        publisher_authenticity_verified: false,
        notes: "Confirmed macOS-only utility; not installable or launchable on Windows.",
    },
    CompanionAppCatalogEntry {
        id: "flex-echo",
        display_name: "Flex Echo",
        expected_windows_executable: Some("Flex Echo.exe"),
        supported_on_windows: true,
        supported_on_macos: true,
        macos_only: false,
        installable_on_current_os: false,
        feature_relationship: "Mobile screen mirroring companion app",
        install_dir_evidence_verified: false,
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: CompanionAppAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name Flex Echo.exe confirmed; install folder layout, signed manifest URL, version, and SHA-256 remain unresolved.",
    },
    CompanionAppCatalogEntry {
        id: "flex-void",
        display_name: "Flex VOID",
        expected_windows_executable: Some("Flex VOID.exe"),
        supported_on_windows: true,
        supported_on_macos: true,
        macos_only: false,
        installable_on_current_os: false,
        feature_relationship: "Flex cloud drive companion app",
        install_dir_evidence_verified: false,
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: CompanionAppAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name Flex VOID.exe confirmed; install folder layout, signed manifest URL, version, and SHA-256 remain unresolved.",
    },
    CompanionAppCatalogEntry {
        id: "flex-ai",
        display_name: "Flex AI",
        expected_windows_executable: Some("FlexAI.exe"),
        supported_on_windows: true,
        supported_on_macos: true,
        macos_only: false,
        installable_on_current_os: false,
        feature_relationship: "Desktop AI assistant companion app",
        install_dir_evidence_verified: false,
        expected_version: None,
        expected_size_bytes: None,
        expected_sha256: None,
        source_url: None,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: CompanionAppAvailability::UnavailableUnresolvedSource,
        publisher_authenticity_verified: false,
        notes: "Executable name FlexAI.exe confirmed; install folder layout, signed manifest URL, version, and SHA-256 remain unresolved.",
    },
];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DetectedCompanionExecutable {
    pub app_id: String,
    pub executable_name: String,
    pub executable_path: String,
    pub size_bytes: u64,
    pub sha256: Option<String>,
    pub pe_valid: bool,
    pub machine: Option<String>,
    pub detected_version: Option<String>,
    pub authenticity_status: BinaryAuthenticityStatus,
    pub authenticity_note: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CompanionAppDiscoveryStatus {
    pub app_id: String,
    pub display_name: String,
    pub expected_windows_executable: Option<String>,
    pub macos_only: bool,
    pub installable_on_current_os: bool,
    pub install_state: CompanionAppInstallState,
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
    pub launch_allowed: bool,
    pub remove_allowed: bool,
    pub size_bytes: Option<u64>,
    pub sha256: Option<String>,
    pub authenticity_status: Option<BinaryAuthenticityStatus>,
    pub publisher_authenticity_verified: bool,
    pub receipt: Option<CompanionAppReceipt>,
    pub availability: CompanionAppAvailability,
    pub provenance: ModelProvenance,
    pub diagnostic_note: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CompanionAppsScanReport {
    pub schema_version: u32,
    pub scanned_roots: Vec<String>,
    pub managed_apps_root: Option<String>,
    pub entries_examined: usize,
    pub truncated: bool,
    pub skipped_reparse_entries: usize,
    pub acquisition_policy: ProductionAcquisitionPolicyStatus,
    pub apps: Vec<CompanionAppDiscoveryStatus>,
    pub scan_warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CompanionAppProvisionResult {
    pub operation_id: String,
    pub app_id: String,
    pub action: String,
    pub previous_version: Option<String>,
    pub installed_version: String,
    pub rollback_preserved: bool,
    pub status: CompanionAppDiscoveryStatus,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CompanionAppLaunchResult {
    pub app_id: String,
    pub executable_path: String,
    pub process_id: u32,
    pub verified_version: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CompanionAppRemoveResult {
    pub app_id: String,
    pub removed: bool,
    pub rollback_preserved: bool,
    pub status: CompanionAppDiscoveryStatus,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CompanionAppRollbackResult {
    pub app_id: String,
    pub restored_version: Option<String>,
    pub status: CompanionAppDiscoveryStatus,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CompanionAppStagingCleanupResult {
    pub removed_stage_dirs: usize,
    pub removed_app_temps: usize,
    pub message: String,
}

pub fn list_companion_app_catalog() -> &'static [CompanionAppCatalogEntry] {
    &COMPANION_APP_CATALOG
}

pub fn validate_companion_app_id(raw_id: &str) -> Result<String, String> {
    if raw_id.trim() != raw_id {
        return Err("Companion application identifier cannot contain leading or trailing whitespace.".to_string());
    }
    validate_package_id(raw_id)?;
    if COMPANION_APP_CATALOG.iter().any(|e| e.id == raw_id) {
        Ok(raw_id.to_string())
    } else {
        Err(format!(
            "Unknown companion application identifier '{}': rejected by Milestone 6 allowlist.",
            raw_id
        ))
    }
}

pub fn lookup_companion_app(app_id: &str) -> Result<&'static CompanionAppCatalogEntry, String> {
    let id = validate_companion_app_id(app_id)?;
    COMPANION_APP_CATALOG
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| format!("Unknown companion application '{}'.", id))
}

pub fn validate_companion_app_catalog_entries(
    entries: &[CompanionAppCatalogEntry],
) -> Result<(), String> {
    let mut seen_ids = HashSet::new();
    let mut seen_exe = HashSet::new();

    for entry in entries {
        validate_package_id(entry.id)?;
        if !seen_ids.insert(entry.id.to_ascii_lowercase()) {
            return Err(format!("Duplicate companion app ID '{}'.", entry.id));
        }
        if entry.display_name.trim().is_empty() {
            return Err(format!(
                "Companion app '{}' must have a non-empty display name.",
                entry.id
            ));
        }
        if entry.macos_only
            && (entry.supported_on_windows
                || entry.installable_on_current_os
                || entry.expected_windows_executable.is_some())
        {
            return Err(format!(
                "macOS-only companion app '{}' must not expose Windows executable or Windows installability.",
                entry.id
            ));
        }
        if let Some(exe) = entry.expected_windows_executable {
            let trimmed = exe.trim();
            if trimmed.is_empty()
                || trimmed.contains('\\')
                || trimmed.contains('/')
                || trimmed.contains("..")
                || !trimmed.to_ascii_lowercase().ends_with(".exe")
                || is_windows_reserved_name(trimmed)
            {
                return Err(format!(
                    "Companion app '{}' has unsafe Windows executable name '{}'.",
                    entry.id, exe
                ));
            }
            if !seen_exe.insert(trimmed.to_ascii_lowercase()) {
                return Err(format!(
                    "Duplicate companion Windows executable '{}' in catalog.",
                    trimmed
                ));
            }
        }
        if (entry.expected_sha256.is_none() || entry.source_url.is_none())
            && (entry.publisher_authenticity_verified
                || entry.provenance == ModelProvenance::VerifiedTrusted
                || entry.metadata_status == ModelMetadataStatus::Verified
                || entry.availability == CompanionAppAvailability::VerifiedSourceReady)
        {
            return Err(format!(
                "Companion app '{}' claims verified provenance or availability without verified source/checksum.",
                entry.id
            ));
        }
    }
    Ok(())
}

/// Returns standard Windows application base directories only.
/// Does NOT invent app-specific subfolders or probe arbitrary filesystem locations.
pub fn default_windows_app_search_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(val) = std::env::var_os(env_key).filter(|v| !v.is_empty()) {
            roots.push(PathBuf::from(val));
        }
    }
    if let Some(local_appdata) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        roots.push(PathBuf::from(local_appdata).join("Programs"));
    }
    roots
}

fn validate_search_root(root: &Path) -> Result<(PathBuf, bool), String> {
    let raw = root.to_string_lossy();
    reject_raw_dot_segments(&raw)?;
    let validated = storage::validate_windows_local_path(&raw)?;
    check_ancestors_and_self_reparse_free(&validated, true)?;

    if !validated.exists() {
        let canon = canonicalize_existing_or_ancestor(&validated)?;
        return Ok((canon, false));
    }
    let meta = fs::symlink_metadata(&validated)
        .map_err(|e| format!("Failed inspecting root '{}': {}", validated.display(), e))?;
    if is_metadata_reparse_point(&meta) {
        return Err(format!(
            "Refusing companion app search root '{}': path is a symlink or junction.",
            validated.display()
        ));
    }
    if !meta.is_dir() {
        return Err(format!(
            "Companion app search root '{}' is not a directory.",
            validated.display()
        ));
    }
    let canon = fs::canonicalize(&validated)
        .map_err(|e| format!("Failed canonicalizing root '{}': {}", validated.display(), e))?;
    let clean = storage::strip_verbatim_disk_prefix(&canon)?;
    check_ancestors_and_self_reparse_free(&clean, true)?;
    Ok((clean, true))
}

fn inspect_detected_exe(entry: &CompanionAppCatalogEntry, path: &Path) -> DetectedCompanionExecutable {
    let pe: PeInspectionResult = inspect_pe_file_readonly(path);
    let size_bytes = fs::symlink_metadata(path).map(|m| m.len()).unwrap_or(0);
    let sha256 = if pe.pe_valid && size_bytes <= MAX_APP_EXE_HASH_BYTES {
        compute_file_sha256(path).ok()
    } else {
        None
    };

    let (authenticity_status, authenticity_note) = if pe.pe_valid {
        (
            BinaryAuthenticityStatus::UnverifiedLocalHashOnly,
            "Valid Windows PE executable; local SHA-256 computed. Publisher authenticity and installation provenance remain unverified.",
        )
    } else {
        (
            BinaryAuthenticityStatus::InvalidOrCorrupt,
            "Detected file matching expected name failed read-only PE validation.",
        )
    };

    DetectedCompanionExecutable {
        app_id: entry.id.to_string(),
        executable_name: entry.expected_windows_executable.unwrap_or_default().to_string(),
        executable_path: path.to_string_lossy().to_string(),
        size_bytes,
        sha256,
        pe_valid: pe.pe_valid,
        machine: pe.machine,
        detected_version: pe.file_version,
        authenticity_status,
        authenticity_note: authenticity_note.to_string(),
    }
}

pub fn default_managed_companion_apps_root() -> Result<PathBuf, String> {
    let local = resolve_windows_local_appdata()?;
    Ok(local.join(APP_IDENTIFIER).join(COMPANION_APPS_DIRNAME))
}

pub fn default_managed_companion_apps_state_root() -> Result<PathBuf, String> {
    let local = resolve_windows_local_appdata()?;
    Ok(local.join(APP_IDENTIFIER).join(COMPANION_APPS_STATE_DIRNAME))
}

fn canonicalize_local_path_best_effort(path: &Path) -> PathBuf {
    fs::canonicalize(path)
        .ok()
        .and_then(|c| storage::strip_verbatim_disk_prefix(&c).ok())
        .unwrap_or_else(|| path.to_path_buf())
}

fn app_receipt_file_path(state_root: &Path, app_id: &str) -> PathBuf {
    state_root
        .join(COMPANION_APP_RECEIPTS_SUBDIR)
        .join(format!("{}.json", app_id))
}

fn app_rollback_prev_dir(state_root: &Path, app_id: &str) -> PathBuf {
    state_root
        .join(COMPANION_APP_ROLLBACK_SUBDIR)
        .join(app_id)
        .join("prev")
}

fn read_raw_companion_app_receipt(
    state_root: &Path,
    entry: &CompanionAppCatalogEntry,
) -> Result<Option<CompanionAppReceipt>, String> {
    let path = app_receipt_file_path(state_root, entry.id);
    let meta = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(_) => return Ok(None),
    };
    if is_metadata_reparse_point(&meta) || !meta.is_file() || meta.len() > MAX_APP_RECEIPT_BYTES {
        return Err("Companion app receipt is a reparse point, non-file, or exceeds maximum size.".to_string());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("Failed reading companion app receipt: {}", e))?;
    let receipt: CompanionAppReceipt = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Malformed companion app receipt JSON: {}", e))?;

    if receipt.schema_version != COMPANION_APP_RECEIPT_SCHEMA_VERSION
        || receipt.format != COMPANION_APP_RECEIPT_FORMAT
        || receipt.app_id != entry.id
        || receipt.manifest_format != SIGNED_MANIFEST_FORMAT
        || receipt.manifest_algorithm != SIGNED_MANIFEST_SIGNATURE_ALG
        || !receipt.manifest_signature_verified
    {
        return Err("Companion app receipt metadata failed schema or signature policy validation.".to_string());
    }
    if let Some(expected_exe) = entry.expected_windows_executable {
        if !receipt.executable_name.eq_ignore_ascii_case(expected_exe) {
            return Err("Companion app receipt executable name does not match catalog entry.".to_string());
        }
    }
    Ok(Some(receipt))
}

fn read_verified_companion_app_receipt(
    state_root: &Path,
    entry: &CompanionAppCatalogEntry,
    installed_path: &Path,
    actual_sha256: Option<&str>,
) -> Result<Option<CompanionAppReceipt>, String> {
    let Some(receipt) = read_raw_companion_app_receipt(state_root, entry)? else {
        return Ok(None);
    };
    let canon_installed = canonicalize_local_path_best_effort(installed_path);
    let canon_receipt_target =
        canonicalize_local_path_best_effort(Path::new(&receipt.target_install_path));
    if !paths_equal_case_insensitive(&canon_installed, &canon_receipt_target) {
        return Err("Companion app install path does not match recorded ownership receipt.".to_string());
    }
    match actual_sha256 {
        Some(sha) if sha.eq_ignore_ascii_case(&receipt.target_file_sha256) => Ok(Some(receipt)),
        Some(_) => Err(
            "Companion app executable SHA-256 mismatch against installed receipt; tampering or corruption detected."
                .to_string(),
        ),
        None => Err("Unable to verify companion app executable SHA-256 against installed receipt.".to_string()),
    }
}

fn read_verified_app_rollback_meta(
    state_root: &Path,
    entry: &CompanionAppCatalogEntry,
) -> Option<(PathBuf, CompanionAppRollbackMeta)> {
    let prev_dir = app_rollback_prev_dir(state_root, entry.id);
    if check_existing_tree_reparse_free(&prev_dir).is_err() || !prev_dir.is_dir() {
        return None;
    }
    let meta_path = prev_dir.join(COMPANION_APP_ROLLBACK_META_FILENAME);
    let m_meta = fs::symlink_metadata(&meta_path).ok()?;
    if is_metadata_reparse_point(&m_meta) || !m_meta.is_file() || m_meta.len() > MAX_APP_RECEIPT_BYTES {
        return None;
    }
    let raw = fs::read_to_string(&meta_path).ok()?;
    let rb_meta: CompanionAppRollbackMeta =
        serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    if rb_meta.schema_version != COMPANION_APP_RECEIPT_SCHEMA_VERSION
        || rb_meta.app_id != entry.id
    {
        return None;
    }
    if let Some(expected_exe) = entry.expected_windows_executable {
        if !rb_meta.executable_name.eq_ignore_ascii_case(expected_exe) {
            return None;
        }
    }
    let prev_exe = prev_dir.join(&rb_meta.executable_name);
    let p_meta = fs::symlink_metadata(&prev_exe).ok()?;
    if is_metadata_reparse_point(&p_meta) || !p_meta.is_file() {
        return None;
    }
    let pe = inspect_pe_file_readonly(&prev_exe);
    if !pe.pe_valid {
        return None;
    }
    let sha = compute_file_sha256(&prev_exe).ok()?;
    if !sha.eq_ignore_ascii_case(&rb_meta.expected_exe_sha256) {
        return None;
    }
    if let Some(ref rec) = rb_meta.prior_receipt {
        if rec.app_id != entry.id
            || !rec.target_file_sha256.eq_ignore_ascii_case(&sha)
            || rec.manifest_format != SIGNED_MANIFEST_FORMAT
            || rec.manifest_algorithm != SIGNED_MANIFEST_SIGNATURE_ALG
            || !rec.manifest_signature_verified
        {
            return None;
        }
    }
    Some((prev_exe, rb_meta))
}

fn copy_file_sync(src: &Path, dest: &Path) -> Result<(), CompanionAppOperationError> {
    let mut reader = File::open(src).map_err(|e| {
        CompanionAppOperationError::new(
            "promotion_failed",
            format!("Failed opening source binary '{}': {}", src.display(), e),
            None,
        )
    })?;
    let mut writer = File::create(dest).map_err(|e| {
        CompanionAppOperationError::new(
            "promotion_failed",
            format!("Failed creating destination binary '{}': {}", dest.display(), e),
            None,
        )
    })?;
    std::io::copy(&mut reader, &mut writer).map_err(|e| {
        CompanionAppOperationError::new(
            "promotion_failed",
            format!("Failed copying companion binary payload: {}", e),
            None,
        )
    })?;
    writer.sync_all().map_err(|e| {
        CompanionAppOperationError::new(
            "promotion_failed",
            format!("Failed flushing promoted companion binary: {}", e),
            None,
        )
    })?;
    Ok(())
}

fn write_json_atomic<T: Serialize>(
    target: &Path,
    value: &T,
    label: &str,
) -> Result<(), CompanionAppOperationError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            CompanionAppOperationError::new(
                "promotion_failed",
                format!("Failed creating {} directory: {}", label, e),
                None,
            )
        })?;
    }
    let json = serde_json::to_string_pretty(value).map_err(|e| {
        CompanionAppOperationError::new(
            "promotion_failed",
            format!("Failed serializing {}: {}", label, e),
            None,
        )
    })?;
    let tmp = target.with_extension(format!("tmp.{}.{}", std::process::id(), next_staging_seq()));
    {
        let mut file = File::create(&tmp).map_err(|e| {
            CompanionAppOperationError::new(
                "promotion_failed",
                format!("Failed writing {}: {}", label, e),
                None,
            )
        })?;
        if let Err(e) = file.write_all(json.as_bytes()).and_then(|_| file.sync_all()) {
            let _ = fs::remove_file(&tmp);
            return Err(CompanionAppOperationError::new(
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
        CompanionAppOperationError::new(
            "promotion_failed",
            format!("Failed promoting {}: {}", label, e),
            None,
        )
    })
}

/// Scans an explicit list of validated base directories at bounded depth (`<= 2`, `<= 1024` entries)
/// for allowlisted companion `.exe` filenames only. Never executes any binary.
pub fn scan_companion_apps_in_roots(roots: &[PathBuf]) -> Result<CompanionAppsScanReport, String> {
    scan_companion_apps_in_all_roots(roots, None, None)
}

pub fn scan_companion_apps_in_all_roots(
    search_roots: &[PathBuf],
    managed_apps_root: Option<&Path>,
    state_root: Option<&Path>,
) -> Result<CompanionAppsScanReport, String> {
    let canon_managed_apps = match managed_apps_root {
        Some(p) => Some(validate_search_root(p)?),
        None => None,
    };
    let canon_state_root = match state_root {
        Some(sr) => {
            let validated = validate_managed_root_for(sr, false, "companion apps state")?;
            if validated.is_dir() {
                Some(validated)
            } else {
                None
            }
        }
        None => None,
    };

    let mut validated_roots: Vec<(PathBuf, bool)> = Vec::new();
    if let Some(ref managed_pair) = canon_managed_apps {
        validated_roots.push(managed_pair.clone());
    }
    for r in search_roots {
        let pair = validate_search_root(r)?;
        if !validated_roots
            .iter()
            .any(|(existing, _)| paths_equal_case_insensitive(existing, &pair.0))
        {
            validated_roots.push(pair);
        }
    }

    let acquisition_policy = production_acquisition_policy_status();
    let mut entries_examined = 0usize;
    let mut truncated = false;
    let mut skipped_reparse_entries = 0usize;
    let mut scan_warnings = Vec::new();
    let mut detected_by_id: BTreeMap<String, DetectedCompanionExecutable> = BTreeMap::new();

    for (root_path, exists) in &validated_roots {
        if !exists {
            continue;
        }
        let mut stack: Vec<(PathBuf, usize)> = vec![(root_path.clone(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            let rd = match fs::read_dir(&dir) {
                Ok(r) => r,
                Err(e) => {
                    scan_warnings.push(sanitize_model_log_text(&format!(
                        "Unable to read '{}': {}",
                        dir.display(),
                        e
                    )));
                    continue;
                }
            };
            let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            children.sort_by_key(|a| a.to_string_lossy().to_lowercase());

            for child in children {
                if entries_examined >= MAX_APP_SCAN_ENTRIES {
                    truncated = true;
                    break;
                }
                entries_examined += 1;

                let Ok(meta) = fs::symlink_metadata(&child) else {
                    continue;
                };
                if is_metadata_reparse_point(&meta) {
                    skipped_reparse_entries += 1;
                    continue;
                }
                if meta.is_dir() {
                    if depth < MAX_APP_SCAN_DEPTH {
                        stack.push((child, depth + 1));
                    }
                    continue;
                }
                if meta.is_file() {
                    let filename = child
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default();
                    if let Some(entry) = COMPANION_APP_CATALOG.iter().find(|c| {
                        c.supported_on_windows
                            && c.expected_windows_executable
                                .map(|exe| exe.eq_ignore_ascii_case(filename))
                                .unwrap_or(false)
                    }) {
                        if !detected_by_id.contains_key(entry.id) {
                            let detected = inspect_detected_exe(entry, &child);
                            detected_by_id.insert(entry.id.to_string(), detected);
                        }
                    }
                }
            }
            if truncated {
                break;
            }
        }
        if truncated {
            break;
        }
    }

    if truncated {
        scan_warnings.push(format!(
            "Companion app scan stopped at bounded safety limit of {} entries.",
            MAX_APP_SCAN_ENTRIES
        ));
    }

    let blocked_reason_default = if acquisition_policy.production_downloads_enabled {
        None
    } else {
        Some(acquisition_policy.reason.clone())
    };

    let mut apps = Vec::with_capacity(COMPANION_APP_CATALOG.len());
    for entry in &COMPANION_APP_CATALOG {
        let latest_verified_version = entry.expected_version.map(str::to_string);
        if entry.macos_only || !entry.supported_on_windows {
            apps.push(CompanionAppDiscoveryStatus {
                app_id: entry.id.to_string(),
                display_name: entry.display_name.to_string(),
                expected_windows_executable: None,
                macos_only: true,
                installable_on_current_os: false,
                install_state: CompanionAppInstallState::UnsupportedPlatform,
                installed: false,
                install_path: None,
                detected_version: None,
                installed_version: None,
                latest_verified_version: None,
                update_available: false,
                rollback_available: false,
                blocked_reason: Some("macOS-only companion application; unsupported on Windows.".to_string()),
                install_allowed: false,
                update_allowed: false,
                launch_allowed: false,
                remove_allowed: false,
                size_bytes: None,
                sha256: None,
                authenticity_status: None,
                publisher_authenticity_verified: false,
                receipt: None,
                availability: CompanionAppAvailability::UnsupportedOnCurrentOs,
                provenance: entry.provenance,
                diagnostic_note: "macOS-only companion application; unavailable on Windows.".to_string(),
            });
            continue;
        }

        let rollback_available = canon_state_root
            .as_ref()
            .is_some_and(|sr| read_verified_app_rollback_meta(sr, entry).is_some());
        let has_any_receipt = canon_state_root
            .as_ref()
            .is_some_and(|sr| app_receipt_file_path(sr, entry.id).exists());

        if let Some(found) = detected_by_id.get(entry.id) {
            if !found.pe_valid {
                let raw_receipt = canon_state_root
                    .as_ref()
                    .and_then(|sr| read_raw_companion_app_receipt(sr, entry).ok().flatten());
                apps.push(CompanionAppDiscoveryStatus {
                    app_id: entry.id.to_string(),
                    display_name: entry.display_name.to_string(),
                    expected_windows_executable: entry.expected_windows_executable.map(str::to_string),
                    macos_only: false,
                    installable_on_current_os: acquisition_policy.production_downloads_enabled,
                    install_state: CompanionAppInstallState::InstalledInvalidBinary,
                    installed: false,
                    install_path: Some(found.executable_path.clone()),
                    detected_version: found.detected_version.clone(),
                    installed_version: raw_receipt.as_ref().map(|r| r.version.clone()),
                    latest_verified_version,
                    update_available: false,
                    rollback_available,
                    blocked_reason: blocked_reason_default.clone(),
                    install_allowed: acquisition_policy.production_downloads_enabled,
                    update_allowed: false,
                    launch_allowed: false,
                    remove_allowed: has_any_receipt,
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
                Some(sr) => read_verified_companion_app_receipt(
                    sr,
                    entry,
                    Path::new(&found.executable_path),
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
                    apps.push(CompanionAppDiscoveryStatus {
                        app_id: entry.id.to_string(),
                        display_name: entry.display_name.to_string(),
                        expected_windows_executable: entry.expected_windows_executable.map(str::to_string),
                        macos_only: false,
                        installable_on_current_os: acquisition_policy.production_downloads_enabled,
                        install_state: CompanionAppInstallState::InstalledVerified,
                        installed: true,
                        install_path: Some(found.executable_path.clone()),
                        detected_version: found.detected_version.clone(),
                        installed_version,
                        latest_verified_version,
                        update_available,
                        rollback_available,
                        blocked_reason: blocked_reason_default.clone(),
                        install_allowed: false,
                        update_allowed: update_available && acquisition_policy.production_downloads_enabled,
                        launch_allowed: true,
                        remove_allowed: true,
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
                    apps.push(CompanionAppDiscoveryStatus {
                        app_id: entry.id.to_string(),
                        display_name: entry.display_name.to_string(),
                        expected_windows_executable: entry.expected_windows_executable.map(str::to_string),
                        macos_only: false,
                        installable_on_current_os: acquisition_policy.production_downloads_enabled,
                        install_state: CompanionAppInstallState::InstalledUnverified,
                        installed: true,
                        install_path: Some(found.executable_path.clone()),
                        detected_version: found.detected_version.clone(),
                        installed_version,
                        latest_verified_version,
                        update_available,
                        rollback_available,
                        blocked_reason: blocked_reason_default.clone(),
                        install_allowed: false,
                        update_allowed: update_available && acquisition_policy.production_downloads_enabled,
                        launch_allowed: false,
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
                    apps.push(CompanionAppDiscoveryStatus {
                        app_id: entry.id.to_string(),
                        display_name: entry.display_name.to_string(),
                        expected_windows_executable: entry.expected_windows_executable.map(str::to_string),
                        macos_only: false,
                        installable_on_current_os: acquisition_policy.production_downloads_enabled,
                        install_state: CompanionAppInstallState::InstalledInvalidBinary,
                        installed: false,
                        install_path: Some(found.executable_path.clone()),
                        detected_version: found.detected_version.clone(),
                        installed_version: None,
                        latest_verified_version,
                        update_available: false,
                        rollback_available,
                        blocked_reason: blocked_reason_default.clone(),
                        install_allowed: acquisition_policy.production_downloads_enabled,
                        update_allowed: false,
                        launch_allowed: false,
                        remove_allowed: has_any_receipt,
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
        } else {
            apps.push(CompanionAppDiscoveryStatus {
                app_id: entry.id.to_string(),
                display_name: entry.display_name.to_string(),
                expected_windows_executable: entry.expected_windows_executable.map(str::to_string),
                macos_only: false,
                installable_on_current_os: acquisition_policy.production_downloads_enabled,
                install_state: CompanionAppInstallState::NotInstalled,
                installed: false,
                install_path: None,
                detected_version: None,
                installed_version: None,
                latest_verified_version,
                update_available: false,
                rollback_available,
                blocked_reason: blocked_reason_default.clone(),
                install_allowed: acquisition_policy.production_downloads_enabled,
                update_allowed: false,
                launch_allowed: false,
                remove_allowed: has_any_receipt,
                size_bytes: None,
                sha256: None,
                authenticity_status: None,
                publisher_authenticity_verified: false,
                receipt: None,
                availability: entry.availability,
                provenance: entry.provenance,
                diagnostic_note: "Not found in scanned Windows application roots; installer source and signed manifest remain unresolved.".to_string(),
            });
        }
    }

    Ok(CompanionAppsScanReport {
        schema_version: COMPANION_APP_CATALOG_SCHEMA_VERSION,
        scanned_roots: validated_roots
            .into_iter()
            .map(|(p, _)| p.to_string_lossy().to_string())
            .collect(),
        managed_apps_root: canon_managed_apps.map(|(p, _)| p.to_string_lossy().to_string()),
        entries_examined,
        truncated,
        skipped_reparse_entries,
        acquisition_policy,
        apps,
        scan_warnings,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn install_companion_app_with_options_in_roots<'a, 'p, 'l>(
    managed_apps_root: &Path,
    state_root: &Path,
    app_id: &str,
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
) -> Result<CompanionAppProvisionResult, CompanionAppOperationError> {
    let entry = lookup_companion_app(app_id)
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;
    if entry.macos_only || !entry.supported_on_windows {
        return Err(CompanionAppOperationError::new(
            "unsupported_platform",
            format!("{} is macOS-only and unsupported on Windows.", entry.display_name),
            None,
        ));
    }
    let expected_exe = entry.expected_windows_executable.ok_or_else(|| {
        CompanionAppOperationError::new(
            "unsupported_platform",
            format!("Companion app '{}' declares no Windows executable.", entry.display_name),
            None,
        )
    })?;

    let manifest: SignedAddonArtifactManifest = parse_signed_manifest_json(manifest_json)
        .map_err(CompanionAppOperationError::from_acquisition)?;
    if manifest.subsystem != AddonSubsystem::CompanionApp || manifest.resource_id != entry.id {
        return Err(CompanionAppOperationError::new(
            "invalid_manifest",
            format!(
                "Manifest target ({}/{}) does not match requested companion app '{}'.",
                manifest.subsystem.as_str(),
                manifest.resource_id,
                entry.id
            ),
            None,
        ));
    }
    let leaf_name = manifest
        .expected_relative_path
        .rsplit('/')
        .next()
        .unwrap_or(&manifest.expected_relative_path);
    if !leaf_name.eq_ignore_ascii_case(expected_exe) {
        return Err(CompanionAppOperationError::new(
            "invalid_manifest",
            format!(
                "Companion app '{}' requires executable '{}', manifest declared '{}'.",
                entry.id, expected_exe, manifest.expected_relative_path
            ),
            None,
        ));
    }

    let canon_apps = validate_managed_root_for(managed_apps_root, true, "companion apps")
        .map_err(|e| CompanionAppOperationError::new("invalid_destination", e, None))?;
    let canon_state = validate_managed_root_for(state_root, true, "companion apps state")
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;

    let lock_key = format!("companion-app-live-{}", entry.id);
    let _lock = ManagedResourceLock::acquire_with_validated_id(&canon_state, &lock_key, "companion_app")
        .map_err(|e| CompanionAppOperationError::new("lock_contended", e, None))?;

    let pre_scan = scan_companion_apps_in_all_roots(&[], Some(&canon_apps), Some(&canon_state))
        .map_err(|e| CompanionAppOperationError::new("internal_error", e, None))?;
    let prev_status = pre_scan.apps.into_iter().find(|a| a.app_id == entry.id);
    let previous_version = prev_status
        .as_ref()
        .and_then(|s| s.installed_version.clone().or_else(|| s.detected_version.clone()));
    let is_update = prev_status.as_ref().is_some_and(|s| s.installed);

    let acq_root = canon_state.join(COMPANION_APP_ACQ_STAGE_SUBDIR);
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
    .map_err(CompanionAppOperationError::from_acquisition)?;

    let live_dir = canon_apps.join(entry.id);
    ensure_inside_managed_root_for(&canon_apps, &live_dir, "companion app installation")
        .map_err(|e| CompanionAppOperationError::new("invalid_destination", e, None))?;
    let live_exe = live_dir.join(expected_exe);

    let next_dir = canon_apps.join(format!(
        ".{}.next.{}.{}",
        entry.id,
        std::process::id(),
        next_staging_seq()
    ));
    fs::create_dir_all(&next_dir).map_err(|e| {
        CompanionAppOperationError::new(
            "promotion_failed",
            format!("Failed creating companion app staging directory: {}", e),
            None,
        )
    })?;
    let cleanup_dir = |p: &Path| {
        let _ = remove_dir_no_follow(p);
    };

    let next_exe = next_dir.join(expected_exe);
    if let Err(err) = copy_file_sync(Path::new(&acq.target_file_path), &next_exe) {
        cleanup_dir(&next_dir);
        return Err(err);
    }
    let next_sha = compute_file_sha256(&next_exe).map_err(|e| {
        cleanup_dir(&next_dir);
        CompanionAppOperationError::new("promotion_failed", e, None)
    })?;
    if !next_sha.eq_ignore_ascii_case(&acq.target_file_sha256)
        || !inspect_pe_file_readonly(&next_exe).pe_valid
    {
        cleanup_dir(&next_dir);
        return Err(CompanionAppOperationError::new(
            "promotion_failed",
            "Staged companion executable failed SHA-256 or PE verification before promotion.",
            None,
        ));
    }

    // Preserve previous known-good installation in managed state storage before atomic swap.
    let mut rollback_preserved = false;
    let had_live_dir = fs::symlink_metadata(&live_dir).is_ok();
    if had_live_dir {
        check_existing_tree_reparse_free(&live_dir).map_err(|e| {
            cleanup_dir(&next_dir);
            CompanionAppOperationError::new("reparse_point_rejected", e, None)
        })?;
        let rb_prev = app_rollback_prev_dir(&canon_state, entry.id);
        let existing_valid_rb = read_verified_app_rollback_meta(&canon_state, entry).is_some();
        let live_pe_ok = live_exe.is_file() && inspect_pe_file_readonly(&live_exe).pe_valid;
        if live_pe_ok || !existing_valid_rb {
            if let Ok(live_sha) = compute_file_sha256(&live_exe) {
                let prior_receipt = read_verified_companion_app_receipt(
                    &canon_state,
                    entry,
                    &live_exe,
                    Some(&live_sha),
                )
                .ok()
                .flatten();
                let rb_parent = rb_prev.parent().unwrap();
                let tmp_rb =
                    rb_parent.join(format!(".prev.tmp.{}.{}", std::process::id(), next_staging_seq()));
                let _ = fs::create_dir_all(&tmp_rb);
                if copy_file_sync(&live_exe, &tmp_rb.join(expected_exe)).is_ok() {
                    let rb_meta = CompanionAppRollbackMeta {
                        schema_version: COMPANION_APP_RECEIPT_SCHEMA_VERSION,
                        app_id: entry.id.to_string(),
                        executable_name: expected_exe.to_string(),
                        expected_exe_sha256: live_sha,
                        snapshot_version: prior_receipt
                            .as_ref()
                            .map(|r| r.version.clone())
                            .or_else(|| previous_version.clone()),
                        prior_receipt,
                        saved_at_unix: unix_now(),
                    };
                    if write_json_atomic(
                        &tmp_rb.join(COMPANION_APP_ROLLBACK_META_FILENAME),
                        &rb_meta,
                        "companion rollback metadata",
                    )
                    .is_ok()
                    {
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
        } else {
            rollback_preserved = existing_valid_rb;
        }
    }

    let temp_backup = canon_apps.join(format!(
        ".{}.prev.{}.{}",
        entry.id,
        std::process::id(),
        next_staging_seq()
    ));
    if had_live_dir {
        fs::rename(&live_dir, &temp_backup).map_err(|e| {
            cleanup_dir(&next_dir);
            CompanionAppOperationError::new(
                "promotion_failed",
                format!("Unable to back up existing companion app folder: {}", e),
                None,
            )
        })?;
    }

    let swap_res: Result<(), String> = if simulate_post_backup_failure {
        Err("Simulated post-backup companion app promotion failure.".to_string())
    } else {
        fs::rename(&next_dir, &live_dir).map_err(|e| e.to_string())
    };
    if let Err(swap_err) = swap_res {
        cleanup_dir(&next_dir);
        if had_live_dir {
            let _ = fs::rename(&temp_backup, &live_dir);
        }
        return Err(CompanionAppOperationError::new(
            "promotion_failed",
            format!(
                "Atomic companion app promotion failed ({}); previous installation restored.",
                swap_err
            ),
            None,
        ));
    }

    let receipt = CompanionAppReceipt {
        schema_version: COMPANION_APP_RECEIPT_SCHEMA_VERSION,
        format: COMPANION_APP_RECEIPT_FORMAT.to_string(),
        app_id: entry.id.to_string(),
        executable_name: expected_exe.to_string(),
        version: acq.version.clone(),
        payload_sha256: acq.payload_sha256.clone(),
        target_file_sha256: acq.target_file_sha256.clone(),
        sanitized_source_url: acq.sanitized_source_url.clone(),
        manifest_format: acq.receipt.manifest_format,
        manifest_algorithm: acq.receipt.manifest_algorithm,
        manifest_key_id: acq.receipt.manifest_key_id,
        manifest_signature_verified: acq.manifest_signature_verified,
        authenticode_verified: acq.authenticode_verified,
        target_install_path: live_exe.to_string_lossy().to_string(),
        promoted_at_unix: unix_now(),
    };

    let receipt_path = app_receipt_file_path(&canon_state, entry.id);
    let prior_receipt_raw = fs::read(&receipt_path).ok();
    if let Err(rec_err) = write_json_atomic(&receipt_path, &receipt, "companion app receipt") {
        let _ = remove_dir_no_follow(&live_dir);
        if had_live_dir {
            let _ = fs::rename(&temp_backup, &live_dir);
        }
        if let Some(prev_bytes) = prior_receipt_raw {
            let _ = fs::write(&receipt_path, prev_bytes);
        }
        return Err(rec_err);
    }

    let verified_sha = compute_file_sha256(&live_exe).ok();
    let verified_pe = inspect_pe_file_readonly(&live_exe).pe_valid;
    if !verified_pe
        || !verified_sha
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case(&acq.target_file_sha256))
        || read_verified_companion_app_receipt(
            &canon_state,
            entry,
            &live_exe,
            verified_sha.as_deref(),
        )
        .ok()
        .flatten()
        .is_none()
    {
        let _ = remove_dir_no_follow(&live_dir);
        if had_live_dir {
            let _ = fs::rename(&temp_backup, &live_dir);
        }
        let _ = fs::remove_file(&receipt_path);
        if let Some(prev_bytes) = prior_receipt_raw {
            let _ = fs::write(&receipt_path, prev_bytes);
        }
        return Err(CompanionAppOperationError::new(
            "promotion_failed",
            "Post-promotion companion executable verification failed; previous state restored.",
            None,
        ));
    }

    if had_live_dir {
        let _ = remove_dir_no_follow(&temp_backup);
    }

    let post_scan = scan_companion_apps_in_all_roots(&[], Some(&canon_apps), Some(&canon_state))
        .map_err(|e| CompanionAppOperationError::new("internal_error", e, None))?;
    let status = post_scan
        .apps
        .into_iter()
        .find(|a| a.app_id == entry.id)
        .ok_or_else(|| {
            CompanionAppOperationError::new(
                "internal_error",
                "Post-install companion scan omitted target application.",
                None,
            )
        })?;

    let action = if is_update { "update" } else { "install" }.to_string();
    let message = format!(
        "{} {} v{} into managed companion apps.",
        if is_update { "Updated" } else { "Installed" },
        entry.display_name,
        acq.version
    );

    Ok(CompanionAppProvisionResult {
        operation_id: operation_id.to_string(),
        app_id: entry.id.to_string(),
        action,
        previous_version,
        installed_version: acq.version,
        rollback_preserved,
        status,
        message,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn install_companion_app_with_transport_in_roots<'a, 'p, 'l>(
    managed_apps_root: &Path,
    state_root: &Path,
    app_id: &str,
    operation_id: &str,
    manifest_json: &str,
    trusted_public_key_b64: Option<&'a str>,
    approved_hosts: &'a [&'a str],
    config: &'a ModelDownloadConfig,
    transport: &dyn HttpStreamTransport,
    cancel_flag: Option<&'a AtomicBool>,
    progress_cb: Option<ModelProgressCb<'p>>,
    log_cb: Option<ModelLogCb<'l>>,
) -> Result<CompanionAppProvisionResult, CompanionAppOperationError> {
    install_companion_app_with_options_in_roots(
        managed_apps_root,
        state_root,
        app_id,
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
pub fn install_companion_app_in_roots(
    managed_apps_root: &Path,
    state_root: &Path,
    app_id: &str,
    operation_id: &str,
    manifest_json: &str,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<ModelProgressCb<'_>>,
    log_cb: Option<ModelLogCb<'_>>,
) -> Result<CompanionAppProvisionResult, CompanionAppOperationError> {
    let entry = lookup_companion_app(app_id)
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;
    if entry.macos_only || !entry.supported_on_windows {
        return Err(CompanionAppOperationError::new(
            "unsupported_platform",
            format!("{} is macOS-only and unsupported on Windows.", entry.display_name),
            None,
        ));
    }
    let policy = production_acquisition_policy_status();
    if !policy.production_downloads_enabled {
        return Err(CompanionAppOperationError::new(
            "download_unavailable",
            policy.reason,
            Some(
                "Trusted ECDSA P-256 public key, approved HTTPS hosts, and signed FPM-MANIFEST-V1 metadata are required before downloading companion apps."
                    .to_string(),
            ),
        ));
    }
    let transport = crate::model_manager::WinHttpStreamTransport;
    install_companion_app_with_transport_in_roots(
        managed_apps_root,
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

/// Safely launches ONLY a receipt-verified Flex PM-managed companion executable directly without a shell or arbitrary arguments.
pub fn launch_companion_app_in_roots(
    managed_apps_root: &Path,
    state_root: &Path,
    app_id: &str,
) -> Result<CompanionAppLaunchResult, CompanionAppOperationError> {
    let entry = lookup_companion_app(app_id)
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;
    if entry.macos_only || !entry.supported_on_windows {
        return Err(CompanionAppOperationError::new(
            "unsupported_platform",
            format!("{} is macOS-only and cannot be launched on Windows.", entry.display_name),
            None,
        ));
    }
    let expected_exe = entry.expected_windows_executable.ok_or_else(|| {
        CompanionAppOperationError::new(
            "unsupported_platform",
            format!("Companion app '{}' declares no Windows executable.", entry.display_name),
            None,
        )
    })?;

    let canon_apps = validate_managed_root_for(managed_apps_root, false, "companion apps")
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;
    let canon_state = validate_managed_root_for(state_root, false, "companion apps state")
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;

    let lock_key = format!("companion-app-live-{}", entry.id);
    let _lock = ManagedResourceLock::acquire_with_validated_id(&canon_state, &lock_key, "companion_app")
        .map_err(|e| CompanionAppOperationError::new("lock_contended", e, None))?;

    let app_dir = canon_apps.join(entry.id);
    ensure_inside_managed_root_for(&canon_apps, &app_dir, "companion app launch")
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;
    let exe_path = app_dir.join(expected_exe);
    ensure_inside_managed_root_for(&canon_apps, &exe_path, "companion app launch executable")
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;

    let meta = fs::symlink_metadata(&exe_path).map_err(|_| {
        CompanionAppOperationError::new(
            "not_installed",
            format!(
                "Managed executable for '{}' is not present at '{}'. Unverified external binaries are not auto-launched.",
                entry.display_name,
                exe_path.display()
            ),
            None,
        )
    })?;
    if is_metadata_reparse_point(&meta) || !meta.is_file() {
        return Err(CompanionAppOperationError::new(
            "reparse_point_rejected",
            format!("Refusing launch of reparse point or non-regular file '{}'.", exe_path.display()),
            None,
        ));
    }
    check_ancestors_and_self_reparse_free(&exe_path, true)
        .map_err(|e| CompanionAppOperationError::new("reparse_point_rejected", e, None))?;

    let canon_exe = fs::canonicalize(&exe_path)
        .and_then(|c| storage::strip_verbatim_disk_prefix(&c).map_err(std::io::Error::other))
        .map_err(|e| {
            CompanionAppOperationError::new(
                "invalid_input",
                format!("Failed canonicalizing companion executable '{}': {}", exe_path.display(), e),
                None,
            )
        })?;
    ensure_inside_managed_root_for(&canon_apps, &canon_exe, "canonical companion app launch")
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;

    let pe = inspect_pe_file_readonly(&canon_exe);
    if !pe.pe_valid {
        return Err(CompanionAppOperationError::new(
            "invalid_binary",
            format!("Refusing launch of invalid or corrupted PE binary '{}'.", canon_exe.display()),
            None,
        ));
    }
    let sha = compute_file_sha256(&canon_exe)
        .map_err(|e| CompanionAppOperationError::new("integrity_mismatch", e, None))?;
    let receipt = read_verified_companion_app_receipt(&canon_state, entry, &canon_exe, Some(&sha))
        .map_err(|e| CompanionAppOperationError::new("integrity_mismatch", e, None))?
        .ok_or_else(|| {
            CompanionAppOperationError::new(
                "unmanaged_or_unreceipted",
                format!(
                    "Refusing launch of '{}': no verified Flex PM ownership receipt found.",
                    entry.display_name
                ),
                None,
            )
        })?;

    let canon_app_dir = canon_exe.parent().unwrap_or(&canon_apps);
    let child = Command::new(&canon_exe)
        .args([] as [&str; 0])
        .current_dir(canon_app_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            CompanionAppOperationError::new(
                "launch_failed",
                format!("Failed launching '{}': {}", entry.display_name, e),
                None,
            )
        })?;
    let pid = child.id();

    Ok(CompanionAppLaunchResult {
        app_id: entry.id.to_string(),
        executable_path: canon_exe.to_string_lossy().to_string(),
        process_id: pid,
        verified_version: receipt.version.clone(),
        message: format!(
            "Launched {} v{} (PID {}).",
            entry.display_name, receipt.version, pid
        ),
    })
}

pub fn rollback_companion_app_in_roots(
    managed_apps_root: &Path,
    state_root: &Path,
    app_id: &str,
    confirmed: bool,
) -> Result<CompanionAppRollbackResult, CompanionAppOperationError> {
    if !confirmed {
        return Err(CompanionAppOperationError::new(
            "confirmation_required",
            "Explicit user confirmation is required before rolling back a managed companion app.",
            None,
        ));
    }
    let entry = lookup_companion_app(app_id)
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;
    let canon_apps = validate_managed_root_for(managed_apps_root, true, "companion apps")
        .map_err(|e| CompanionAppOperationError::new("invalid_destination", e, None))?;
    let canon_state = validate_managed_root_for(state_root, false, "companion apps state")
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;

    let lock_key = format!("companion-app-live-{}", entry.id);
    let _lock = ManagedResourceLock::acquire_with_validated_id(&canon_state, &lock_key, "companion_app")
        .map_err(|e| CompanionAppOperationError::new("lock_contended", e, None))?;

    let (prev_exe, rb_meta) = read_verified_app_rollback_meta(&canon_state, entry).ok_or_else(|| {
        CompanionAppOperationError::new(
            "invalid_input",
            format!("No verified rollback snapshot exists for '{}'.", entry.display_name),
            None,
        )
    })?;

    let live_dir = canon_apps.join(entry.id);
    ensure_inside_managed_root_for(&canon_apps, &live_dir, "companion app rollback")
        .map_err(|e| CompanionAppOperationError::new("invalid_destination", e, None))?;
    let live_exe = live_dir.join(&rb_meta.executable_name);

    let next_dir = canon_apps.join(format!(
        ".{}.rb_next.{}.{}",
        entry.id,
        std::process::id(),
        next_staging_seq()
    ));
    fs::create_dir_all(&next_dir).map_err(|e| {
        CompanionAppOperationError::new(
            "promotion_failed",
            format!("Failed creating rollback staging directory: {}", e),
            None,
        )
    })?;
    let next_exe = next_dir.join(&rb_meta.executable_name);
    if let Err(err) = copy_file_sync(&prev_exe, &next_exe) {
        let _ = remove_dir_no_follow(&next_dir);
        return Err(err);
    }
    let next_sha = compute_file_sha256(&next_exe).map_err(|e| {
        let _ = remove_dir_no_follow(&next_dir);
        CompanionAppOperationError::new("integrity_mismatch", e, None)
    })?;
    if !next_sha.eq_ignore_ascii_case(&rb_meta.expected_exe_sha256) {
        let _ = remove_dir_no_follow(&next_dir);
        return Err(CompanionAppOperationError::new(
            "integrity_mismatch",
            "Rollback snapshot SHA-256 verification failed during staging.",
            None,
        ));
    }

    let had_live = fs::symlink_metadata(&live_dir).is_ok();
    let temp_cur = canon_apps.join(format!(
        ".{}.rb_cur.{}.{}",
        entry.id,
        std::process::id(),
        next_staging_seq()
    ));
    if had_live {
        check_existing_tree_reparse_free(&live_dir).map_err(|e| {
            let _ = remove_dir_no_follow(&next_dir);
            CompanionAppOperationError::new("reparse_point_rejected", e, None)
        })?;
        fs::rename(&live_dir, &temp_cur).map_err(|e| {
            let _ = remove_dir_no_follow(&next_dir);
            CompanionAppOperationError::new(
                "promotion_failed",
                format!("Failed moving current companion app during rollback: {}", e),
                None,
            )
        })?;
    }
    if let Err(e) = fs::rename(&next_dir, &live_dir) {
        let _ = remove_dir_no_follow(&next_dir);
        if had_live {
            let _ = fs::rename(&temp_cur, &live_dir);
        }
        return Err(CompanionAppOperationError::new(
            "promotion_failed",
            format!("Failed restoring companion app rollback snapshot: {}", e),
            None,
        ));
    }
    if had_live {
        let _ = remove_dir_no_follow(&temp_cur);
    }

    let receipt_path = app_receipt_file_path(&canon_state, entry.id);
    if let Some(mut prior_rec) = rb_meta.prior_receipt.clone() {
        prior_rec.target_install_path = live_exe.to_string_lossy().to_string();
        write_json_atomic(&receipt_path, &prior_rec, "restored companion receipt")?;
    } else if receipt_path.exists() {
        let _ = fs::remove_file(&receipt_path);
    }

    let rb_dir = canon_state.join(COMPANION_APP_ROLLBACK_SUBDIR).join(entry.id);
    if rb_dir.exists() {
        let _ = remove_dir_no_follow(&rb_dir);
    }

    let post_scan = scan_companion_apps_in_all_roots(&[], Some(&canon_apps), Some(&canon_state))
        .map_err(|e| CompanionAppOperationError::new("internal_error", e, None))?;
    let status = post_scan
        .apps
        .into_iter()
        .find(|a| a.app_id == entry.id)
        .ok_or_else(|| {
            CompanionAppOperationError::new(
                "internal_error",
                "Post-rollback companion scan omitted target app.",
                None,
            )
        })?;

    let restored_version = rb_meta.snapshot_version;
    let message = match restored_version.as_deref() {
        Some(v) => format!("Restored {} v{} in managed companion apps.", entry.display_name, v),
        None => format!("Restored previous {} binary in managed companion apps.", entry.display_name),
    };

    Ok(CompanionAppRollbackResult {
        app_id: entry.id.to_string(),
        restored_version,
        status,
        message,
    })
}

pub fn remove_companion_app_in_roots(
    managed_apps_root: &Path,
    state_root: &Path,
    app_id: &str,
    confirmed: bool,
) -> Result<CompanionAppRemoveResult, CompanionAppOperationError> {
    if !confirmed {
        return Err(CompanionAppOperationError::new(
            "confirmation_required",
            "Explicit user confirmation is required before removing a managed companion application.",
            None,
        ));
    }
    let entry = lookup_companion_app(app_id)
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;
    let canon_apps = validate_managed_root_for(managed_apps_root, false, "companion apps")
        .map_err(|e| CompanionAppOperationError::new("invalid_destination", e, None))?;
    let canon_state = validate_managed_root_for(state_root, false, "companion apps state")
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;

    let lock_key = format!("companion-app-live-{}", entry.id);
    let _lock = ManagedResourceLock::acquire_with_validated_id(&canon_state, &lock_key, "companion_app")
        .map_err(|e| CompanionAppOperationError::new("lock_contended", e, None))?;

    let receipt_path = app_receipt_file_path(&canon_state, entry.id);
    if !receipt_path.exists() {
        return Err(CompanionAppOperationError::new(
            "unmanaged_or_unreceipted",
            format!(
                "Refusing removal of '{}': no Flex PM ownership receipt found in managed storage.",
                entry.display_name
            ),
            Some("User-installed or third-party applications without an ownership receipt are never deleted.".to_string()),
        ));
    }

    let raw_receipt = read_raw_companion_app_receipt(&canon_state, entry).ok().flatten();
    let target_exe_name = raw_receipt
        .as_ref()
        .map(|r| r.executable_name.as_str())
        .or(entry.expected_windows_executable)
        .ok_or_else(|| {
            CompanionAppOperationError::new(
                "invalid_input",
                "Unable to determine managed companion executable name from receipt or catalog.",
                None,
            )
        })?;

    let app_dir = canon_apps.join(entry.id);
    ensure_inside_managed_root_for(&canon_apps, &app_dir, "companion app removal")
        .map_err(|e| CompanionAppOperationError::new("invalid_destination", e, None))?;
    let target_exe = app_dir.join(target_exe_name);
    ensure_inside_managed_root_for(&canon_apps, &target_exe, "companion app removal binary")
        .map_err(|e| CompanionAppOperationError::new("invalid_destination", e, None))?;

    if let Some(ref rec) = raw_receipt {
        let canon_rec = canonicalize_local_path_best_effort(Path::new(&rec.target_install_path));
        let canon_target = canonicalize_local_path_best_effort(&target_exe);
        if !paths_equal_case_insensitive(&canon_target, &canon_rec) {
            return Err(CompanionAppOperationError::new(
                "invalid_destination",
                "Receipt target_install_path escapes or mismatches validated companion app directory.",
                None,
            ));
        }
    }

    let mut removed = false;
    let mut rollback_preserved = read_verified_app_rollback_meta(&canon_state, entry).is_some();

    if fs::symlink_metadata(&app_dir).is_ok() {
        check_existing_tree_reparse_free(&app_dir)
            .map_err(|e| CompanionAppOperationError::new("reparse_point_rejected", e, None))?;
        if let Ok(meta) = fs::symlink_metadata(&target_exe) {
            if is_metadata_reparse_point(&meta) || !meta.is_file() {
                return Err(CompanionAppOperationError::new(
                    "reparse_point_rejected",
                    format!("Refusing removal of symlink or non-regular file '{}'.", target_exe.display()),
                    None,
                ));
            }
            if let Ok(live_sha) = compute_file_sha256(&target_exe) {
                let pe_ok = inspect_pe_file_readonly(&target_exe).pe_valid;
                let rec_ok = read_verified_companion_app_receipt(
                    &canon_state,
                    entry,
                    &target_exe,
                    Some(&live_sha),
                )
                .ok()
                .flatten();
                if pe_ok {
                    if let Some(valid_rec) = rec_ok {
                        let rb_prev = app_rollback_prev_dir(&canon_state, entry.id);
                        let rb_parent = rb_prev.parent().unwrap();
                        let tmp_rb =
                            rb_parent.join(format!(".rm.tmp.{}.{}", std::process::id(), next_staging_seq()));
                        let _ = fs::create_dir_all(&tmp_rb);
                        if copy_file_sync(&target_exe, &tmp_rb.join(target_exe_name)).is_ok() {
                            let rb_meta = CompanionAppRollbackMeta {
                                schema_version: COMPANION_APP_RECEIPT_SCHEMA_VERSION,
                                app_id: entry.id.to_string(),
                                executable_name: target_exe_name.to_string(),
                                expected_exe_sha256: live_sha,
                                snapshot_version: Some(valid_rec.version.clone()),
                                prior_receipt: Some(valid_rec),
                                saved_at_unix: unix_now(),
                            };
                            if write_json_atomic(
                                &tmp_rb.join(COMPANION_APP_ROLLBACK_META_FILENAME),
                                &rb_meta,
                                "companion removal recovery metadata",
                            )
                            .is_ok()
                            {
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
        }
        remove_dir_no_follow(&app_dir)
            .map_err(|e| CompanionAppOperationError::new("promotion_failed", e, None))?;
        removed = true;
    }

    if receipt_path.exists() {
        fs::remove_file(&receipt_path).map_err(|e| {
            CompanionAppOperationError::new(
                "promotion_failed",
                format!("Failed removing companion app receipt: {}", e),
                None,
            )
        })?;
    }

    let post_scan = scan_companion_apps_in_all_roots(&[], Some(&canon_apps), Some(&canon_state))
        .map_err(|e| CompanionAppOperationError::new("internal_error", e, None))?;
    let status = post_scan
        .apps
        .into_iter()
        .find(|a| a.app_id == entry.id)
        .ok_or_else(|| {
            CompanionAppOperationError::new(
                "internal_error",
                "Post-removal companion scan omitted target app.",
                None,
            )
        })?;

    Ok(CompanionAppRemoveResult {
        app_id: entry.id.to_string(),
        removed,
        rollback_preserved,
        status,
        message: if removed {
            format!("Removed managed {} installation.", entry.display_name)
        } else {
            format!("Cleared stale managed receipt for {} (binary absent).", entry.display_name)
        },
    })
}

pub fn cleanup_abandoned_companion_app_staging_in_roots(
    managed_apps_root: &Path,
    state_root: &Path,
) -> Result<CompanionAppStagingCleanupResult, CompanionAppOperationError> {
    let canon_apps = validate_managed_root_for(managed_apps_root, false, "companion apps")
        .map_err(|e| CompanionAppOperationError::new("invalid_destination", e, None))?;
    let canon_state = validate_managed_root_for(state_root, false, "companion apps state")
        .map_err(|e| CompanionAppOperationError::new("invalid_input", e, None))?;

    let mut removed_stage_dirs = 0usize;
    let acq_staging = canon_state
        .join(COMPANION_APP_ACQ_STAGE_SUBDIR)
        .join("staging");
    if acq_staging.is_dir() {
        check_existing_tree_reparse_free(&acq_staging)
            .map_err(|e| CompanionAppOperationError::new("reparse_point_rejected", e, None))?;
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

    let mut removed_app_temps = 0usize;
    if canon_apps.is_dir() {
        if let Ok(rd) = fs::read_dir(&canon_apps) {
            for child in rd.flatten() {
                let path = child.path();
                let name = child.file_name().to_string_lossy().to_string();
                let is_temp = name.starts_with('.')
                    && (name.contains(".next.")
                        || name.contains(".prev.")
                        || name.contains(".rb_next.")
                        || name.contains(".rb_cur."));
                if !is_temp {
                    continue;
                }
                if let Ok(meta) = fs::symlink_metadata(&path) {
                    if !is_metadata_reparse_point(&meta)
                        && meta.is_dir()
                        && remove_dir_no_follow(&path).is_ok()
                    {
                        removed_app_temps += 1;
                    }
                }
            }
        }
    }

    Ok(CompanionAppStagingCleanupResult {
        removed_stage_dirs,
        removed_app_temps,
        message: format!(
            "Cleaned {} abandoned staging item(s) and {} temporary companion folder(s).",
            removed_stage_dirs, removed_app_temps
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fpm_comp_apps_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn minimal_pe64() -> Vec<u8> {
        let mut buf = vec![0u8; 512];
        buf[0..2].copy_from_slice(b"MZ");
        buf[60..64].copy_from_slice(&0x80u32.to_le_bytes());
        let p = 0x80usize;
        buf[p..p + 4].copy_from_slice(b"PE\0\0");
        buf[p + 4..p + 6].copy_from_slice(&0x8664u16.to_le_bytes());
        buf[p + 20..p + 22].copy_from_slice(&240u16.to_le_bytes());
        buf[p + 22..p + 24].copy_from_slice(&0x0022u16.to_le_bytes());
        buf[p + 24..p + 26].copy_from_slice(&0x020Bu16.to_le_bytes());
        buf
    }

    #[test]
    fn catalog_has_exact_12_entries_and_flex_dial_is_macos_only() {
        validate_companion_app_catalog_entries(&COMPANION_APP_CATALOG).expect("catalog valid");
        assert_eq!(COMPANION_APP_CATALOG.len(), 12);

        let expected = [
            "flex-maps",
            "flex-studio",
            "flexbrowser",
            "flex-downloader",
            "flex-disk-analyzer",
            "flex-console",
            "flexhelper",
            "flex-notch",
            "flex-dial",
            "flex-echo",
            "flex-void",
            "flex-ai",
        ];
        for id in expected {
            assert!(lookup_companion_app(id).is_ok());
        }

        let dial = lookup_companion_app("flex-dial").unwrap();
        assert!(dial.macos_only);
        assert!(!dial.supported_on_windows);
        assert!(!dial.installable_on_current_os);
        assert_eq!(dial.expected_windows_executable, None);
        assert_eq!(dial.availability, CompanionAppAvailability::UnsupportedOnCurrentOs);

        assert!(validate_companion_app_id("").is_err());
        assert!(validate_companion_app_id("../flex-ai").is_err());
        assert!(validate_companion_app_id("nonexistent-app").is_err());
    }

    #[test]
    fn rejects_duplicate_id_and_unsafe_paths() {
        let mut dup = COMPANION_APP_CATALOG[0..2].to_vec();
        dup[1].id = dup[0].id;
        assert!(validate_companion_app_catalog_entries(&dup).is_err());

        assert!(scan_companion_apps_in_roots(&[PathBuf::from("C:\\Program Files\\..\\Temp")]).is_err());
        assert!(scan_companion_apps_in_roots(&[PathBuf::from("\\\\server\\share\\Programs")]).is_err());
    }

    #[test]
    fn missing_roots_and_valid_detected_app_keep_unverified_provenance() {
        let root = temp_dir("app_scan");
        let existing_root = root.join("Programs");
        let missing_root = root.join("MissingPrograms");
        let app_dir = existing_root.join("FlexBrowser");
        fs::create_dir_all(&app_dir).unwrap();
        fs::write(app_dir.join("FlexBrowser.exe"), minimal_pe64()).unwrap();

        // Arbitrary unrelated deep file at depth 3 must NOT be picked up (depth limit <= 2).
        let deep = existing_root.join("Org").join("Nested").join("Deep");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("FlexAI.exe"), minimal_pe64()).unwrap();

        let report =
            scan_companion_apps_in_roots(&[existing_root.clone(), missing_root.clone()])
                .expect("scan completes");
        assert!(!missing_root.exists());
        assert_eq!(report.apps.len(), 12);

        let browser = report.apps.iter().find(|a| a.app_id == "flexbrowser").unwrap();
        assert!(browser.installed);
        assert_eq!(browser.install_state, CompanionAppInstallState::InstalledUnverified);
        assert!(!browser.publisher_authenticity_verified);
        assert_eq!(browser.sha256.as_ref().map(|s| s.len()), Some(64));

        // Depth 3 FlexAI.exe must not be discovered via bounded depth <= 2 scan.
        let flex_ai = report.apps.iter().find(|a| a.app_id == "flex-ai").unwrap();
        assert!(!flex_ai.installed);

        let dial = report.apps.iter().find(|a| a.app_id == "flex-dial").unwrap();
        assert!(dial.macos_only);
        assert!(!dial.installable_on_current_os);
        assert_eq!(dial.install_state, CompanionAppInstallState::UnsupportedPlatform);

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn rejects_reparse_search_root_and_skips_reparse_subdir() {
        let root = temp_dir("reparse_apps");
        let target = root.join("target");
        fs::create_dir_all(&target).unwrap();
        let junction = root.join("junc_root");
        let out = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junction.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .output()
            .unwrap();
        assert!(out.status.success());

        assert!(scan_companion_apps_in_roots(&[junction]).is_err());

        let safe_root = root.join("safe");
        fs::create_dir_all(&safe_root).unwrap();
        let child_junc = safe_root.join("FlexBrowser");
        let _ = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &child_junc.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .output()
            .unwrap();
        fs::write(target.join("FlexBrowser.exe"), minimal_pe64()).unwrap();

        let report = scan_companion_apps_in_roots(&[safe_root]).expect("skips junction subdir");
        assert_eq!(report.skipped_reparse_entries, 1);
        let browser = report.apps.iter().find(|a| a.app_id == "flexbrowser").unwrap();
        assert!(!browser.installed);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn enforces_max_app_scan_entries_bound() {
        let root = temp_dir("bounded_apps");
        let programs = root.join("Programs");
        fs::create_dir_all(&programs).unwrap();
        for i in 0..(MAX_APP_SCAN_ENTRIES + 15) {
            fs::write(programs.join(format!("unrelated_{:04}.txt", i)), b"x").unwrap();
        }
        let report = scan_companion_apps_in_roots(&[programs]).expect("bounded scan returns");
        assert!(report.truncated);
        assert_eq!(report.entries_examined, MAX_APP_SCAN_ENTRIES);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_invalid_exe_never_installs_flex_dial_and_has_no_side_effects() {
        assert!(validate_companion_app_id(" flexbrowser ").is_err());

        let root = temp_dir("invalid_exe_dial");
        let programs = root.join("Programs");
        let maps_dir = programs.join("Flex Maps");
        let dial_dir = programs.join("Flex Dial");
        fs::create_dir_all(&maps_dir).unwrap();
        fs::create_dir_all(&dial_dir).unwrap();

        // Corrupt/non-PE file matching MapRigs.exe must be marked InstalledInvalidBinary.
        fs::write(maps_dir.join("MapRigs.exe"), b"NOT_A_PE_FILE").unwrap();
        // Even if a rogue Flex Dial.exe exists on Windows, flex-dial stays UnsupportedPlatform.
        fs::write(dial_dir.join("Flex Dial.exe"), minimal_pe64()).unwrap();
        fs::write(dial_dir.join("FlexDial.exe"), minimal_pe64()).unwrap();

        let sentinel = programs.join("sentinel.txt");
        fs::write(&sentinel, b"untouched").unwrap();

        let report = scan_companion_apps_in_roots(std::slice::from_ref(&programs)).expect("scan completes");
        let maps = report.apps.iter().find(|a| a.app_id == "flex-maps").unwrap();
        assert!(!maps.installed);
        assert_eq!(maps.install_state, CompanionAppInstallState::InstalledInvalidBinary);
        assert_eq!(maps.authenticity_status, Some(BinaryAuthenticityStatus::InvalidOrCorrupt));
        assert!(!maps.publisher_authenticity_verified);

        let dial = report.apps.iter().find(|a| a.app_id == "flex-dial").unwrap();
        assert!(dial.macos_only);
        assert!(!dial.installed);
        assert!(!dial.installable_on_current_os);
        assert_eq!(dial.install_state, CompanionAppInstallState::UnsupportedPlatform);
        assert_eq!(dial.availability, CompanionAppAvailability::UnsupportedOnCurrentOs);

        assert_eq!(fs::read(&sentinel).unwrap(), b"untouched");
        let _ = fs::remove_dir_all(&root);
    }

    fn build_signed_app_manifest(
        key: &crate::crypto_p256::test_support::EphemeralP256TestKey,
        app_id: &str,
        version: &str,
        url: &str,
        payload_kind: crate::remote_acquisition::AcquisitionPayloadKind,
        payload: &[u8],
        rel_path: &str,
    ) -> String {
        use sha2::{Digest, Sha256};
        let manifest = crate::remote_acquisition::SignedAddonArtifactManifest {
            schema_version: crate::remote_acquisition::SIGNED_MANIFEST_SCHEMA_VERSION,
            subsystem: AddonSubsystem::CompanionApp,
            resource_id: app_id.to_string(),
            version: version.to_string(),
            download_url: url.to_string(),
            payload_kind,
            expected_size_bytes: payload.len() as u64,
            expected_sha256: hex::encode(Sha256::digest(payload)),
            expected_relative_path: rel_path.to_string(),
            signature: crate::remote_acquisition::ManifestSignatureMetadata {
                format: SIGNED_MANIFEST_FORMAT.to_string(),
                algorithm: SIGNED_MANIFEST_SIGNATURE_ALG.to_string(),
                key_id: "day4-test-key".to_string(),
                signature_b64: String::new(),
            },
        };
        let msg = crate::remote_acquisition::canonical_signed_manifest_message(&manifest);
        let mut signed = manifest;
        signed.signature.signature_b64 = key.sign(msg.as_bytes());
        serde_json::to_string(&signed).unwrap()
    }

    fn build_app_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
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

    fn build_raw_traversal_app_zip(malicious_name: &str, data: &[u8]) -> Vec<u8> {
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

    fn spawn_app_payload_server(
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
    fn day4_production_install_fails_closed_and_flex_dial_blocked() {
        let root = temp_dir("d4_prod_fail");
        let apps_root = root.join("companion_apps");
        let state = root.join("state");
        let key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let exe_bytes = minimal_pe64();
        let manifest = build_signed_app_manifest(
            &key,
            "flexbrowser",
            "1.0.0",
            "https://cdn.example.invalid/apps/flexbrowser/1.0.0/FlexBrowser.exe",
            crate::remote_acquisition::AcquisitionPayloadKind::DirectBinary,
            &exe_bytes,
            "FlexBrowser.exe",
        );

        let err = install_companion_app_in_roots(
            &apps_root,
            &state,
            "flexbrowser",
            "op-app-prod-1",
            &manifest,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(err.code, "download_unavailable");
        assert!(!apps_root.exists());

        // macOS-only flex-dial rejected on both install and launch
        assert_eq!(
            install_companion_app_in_roots(
                &apps_root,
                &state,
                "flex-dial",
                "op-dial-1",
                "{}",
                None,
                None,
                None,
            )
            .unwrap_err()
            .code,
            "unsupported_platform"
        );
        fs::create_dir_all(&apps_root).unwrap();
        fs::create_dir_all(&state).unwrap();
        assert_eq!(
            launch_companion_app_in_roots(&apps_root, &state, "flex-dial")
                .unwrap_err()
                .code,
            "unsupported_platform"
        );

        let _ = remove_dir_no_follow(&root);
    }

    #[test]
    fn day4_security_rejects_bad_sig_host_hash_archive_zip_slip_cancel_lock_and_malformed_receipt() {
        use crate::remote_acquisition::AcquisitionPayloadKind;
        let root = temp_dir("d4_sec_neg");
        let apps_root = root.join("companion_apps");
        let state = root.join("state");
        fs::create_dir_all(&apps_root).unwrap();
        let key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let wrong_key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();

        let pe_v1 = minimal_pe64();
        let zip_ok = build_app_zip(&[("FlexBrowser/FlexBrowser.exe", &pe_v1)]);
        let url_ok = "https://cdn.example.invalid/apps/flexbrowser/1.0.0/FlexBrowser.zip";
        let manifest_ok = build_signed_app_manifest(
            &key,
            "flexbrowser",
            "1.0.0",
            url_ok,
            AcquisitionPayloadKind::ZipArchive,
            &zip_ok,
            "FlexBrowser/FlexBrowser.exe",
        );
        let cfg = ModelDownloadConfig::default();

        // 1. Invalid signature
        let e_sig = install_companion_app_with_transport_in_roots(
            &apps_root,
            &state,
            "flexbrowser",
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
        let e_host = install_companion_app_with_transport_in_roots(
            &apps_root,
            &state,
            "flexbrowser",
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

        // 3. SHA-256 mismatch
        let mut bad_bytes = zip_ok.clone();
        bad_bytes[0] ^= 0xFF;
        let (t_hash, h_hash) = spawn_app_payload_server(&bad_bytes);
        let e_hash = install_companion_app_with_transport_in_roots(
            &apps_root,
            &state,
            "flexbrowser",
            "op-hash",
            &manifest_ok,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &t_hash,
            None,
            None,
            None,
        )
        .unwrap_err();
        let _ = h_hash.join();
        assert_eq!(e_hash.code, "integrity_mismatch");

        // 4. Invalid archive & ZIP-slip
        let non_zip = b"NOT_A_ZIP_APP";
        let manifest_nonzip = build_signed_app_manifest(
            &key,
            "flexbrowser",
            "1.0.0",
            url_ok,
            AcquisitionPayloadKind::ZipArchive,
            non_zip,
            "FlexBrowser/FlexBrowser.exe",
        );
        let (t_nz, h_nz) = spawn_app_payload_server(non_zip);
        assert_eq!(
            install_companion_app_with_transport_in_roots(
                &apps_root,
                &state,
                "flexbrowser",
                "op-nz",
                &manifest_nonzip,
                Some(&key.public_spki_b64),
                &["cdn.example.invalid"],
                &cfg,
                &t_nz,
                None,
                None,
                None,
            )
            .unwrap_err()
            .code,
            "invalid_archive"
        );
        let _ = h_nz.join();

        let slip_zip = build_raw_traversal_app_zip("../evil/FlexBrowser.exe", &pe_v1);
        let manifest_slip = build_signed_app_manifest(
            &key,
            "flexbrowser",
            "1.0.0",
            url_ok,
            AcquisitionPayloadKind::ZipArchive,
            &slip_zip,
            "FlexBrowser.exe",
        );
        let (t_slip, h_slip) = spawn_app_payload_server(&slip_zip);
        assert_eq!(
            install_companion_app_with_transport_in_roots(
                &apps_root,
                &state,
                "flexbrowser",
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
            .unwrap_err()
            .code,
            "invalid_archive"
        );
        let _ = h_slip.join();

        // 5. Cancellation & Lock contention
        let cancel = AtomicBool::new(true);
        assert_eq!(
            install_companion_app_with_transport_in_roots(
                &apps_root,
                &state,
                "flexbrowser",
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
            .unwrap_err()
            .code,
            "cancelled"
        );

        let canon_state = validate_managed_root_for(&state, true, "companion apps state").unwrap();
        let held_lock = ManagedResourceLock::acquire_with_validated_id(
            &canon_state,
            "companion-app-live-flexbrowser",
            "companion_app",
        )
        .unwrap();
        assert_eq!(
            install_companion_app_with_transport_in_roots(
                &apps_root,
                &state,
                "flexbrowser",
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
            .unwrap_err()
            .code,
            "lock_contended"
        );
        drop(held_lock);

        // 6. Malformed receipt rejects binary as InstalledInvalidBinary instead of trusting PE
        let installed_dir = apps_root.join("flexbrowser");
        fs::create_dir_all(&installed_dir).unwrap();
        fs::write(installed_dir.join("FlexBrowser.exe"), &pe_v1).unwrap();
        fs::create_dir_all(state.join(COMPANION_APP_RECEIPTS_SUBDIR)).unwrap();
        fs::write(app_receipt_file_path(&state, "flexbrowser"), b"{corrupt_json").unwrap();
        let scan_bad = scan_companion_apps_in_all_roots(&[], Some(&apps_root), Some(&state)).unwrap();
        let br = scan_bad.apps.iter().find(|a| a.app_id == "flexbrowser").unwrap();
        assert_eq!(br.install_state, CompanionAppInstallState::InstalledInvalidBinary);
        assert!(!br.launch_allowed);
        assert!(br.diagnostic_note.contains("Malformed"));

        let _ = remove_dir_no_follow(&root);
    }

    #[test]
    fn day4_install_update_failed_swap_rollback_removal_cleanup_and_safe_launch() {
        use crate::remote_acquisition::AcquisitionPayloadKind;
        let root = temp_dir("d4_lifecycle");
        let user_pf = root.join("ProgramFiles");
        let apps_root = root.join("companion_apps");
        let state = root.join("state");
        fs::create_dir_all(user_pf.join("FlexAI")).unwrap();
        // Pre-existing unreceipted user binary + unrelated file
        let user_ai_exe = user_pf.join("FlexAI").join("FlexAI.exe");
        fs::write(&user_ai_exe, minimal_pe64()).unwrap();
        let keep_file = user_pf.join("keep_unrelated.txt");
        fs::write(&keep_file, b"keep-user-file").unwrap();

        // Compile a tiny valid native Windows executable that exits cleanly (0ms) to verify safe launch.
        let src_v1 = root.join("flexbrowser_v1.rs");
        let bin_v1 = root.join("flexbrowser_v1.exe");
        fs::write(&src_v1, "fn main() {}").unwrap();
        let rc1 = Command::new("rustc")
            .args([&src_v1.to_string_lossy(), "-O", "-o", &bin_v1.to_string_lossy()])
            .output()
            .expect("rustc available in tests");
        assert!(rc1.status.success());
        let exe_v1 = fs::read(&bin_v1).unwrap();

        let src_v2 = root.join("flexbrowser_v2.rs");
        let bin_v2 = root.join("flexbrowser_v2.exe");
        fs::write(&src_v2, "fn main() { let _ = std::env::args().count(); }").unwrap();
        let rc2 = Command::new("rustc")
            .args([&src_v2.to_string_lossy(), "-O", "-o", &bin_v2.to_string_lossy()])
            .output()
            .expect("rustc available");
        assert!(rc2.status.success());
        let exe_v2 = fs::read(&bin_v2).unwrap();

        let key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let zip_v1 = build_app_zip(&[("FlexBrowser.exe", &exe_v1)]);
        let m_v1 = build_signed_app_manifest(
            &key,
            "flexbrowser",
            "1.0.0",
            "https://cdn.example.invalid/apps/flexbrowser/1.0.0/FlexBrowser.zip",
            AcquisitionPayloadKind::ZipArchive,
            &zip_v1,
            "FlexBrowser.exe",
        );
        let cfg = ModelDownloadConfig::default();
        let (t1, h1) = spawn_app_payload_server(&zip_v1);
        let inst = install_companion_app_with_transport_in_roots(
            &apps_root,
            &state,
            "flexbrowser",
            "op-inst-v1",
            &m_v1,
            Some(&key.public_spki_b64),
            &["cdn.example.invalid"],
            &cfg,
            &t1,
            None,
            None,
            None,
        )
        .expect("v1 install succeeds");
        let _ = h1.join();
        assert_eq!(inst.action, "install");
        assert_eq!(inst.status.install_state, CompanionAppInstallState::InstalledVerified);
        assert!(inst.status.launch_allowed);
        assert!(inst.status.remove_allowed);
        // External app dir must NOT contain Flex PM receipt JSON
        assert!(!apps_root.join("flexbrowser").join(".fpm_app_receipt.json").exists());

        // Safe launch of verified FlexBrowser.exe succeeds; unreceipted FlexAI.exe refuses!
        let launched = launch_companion_app_in_roots(&apps_root, &state, "flexbrowser")
            .expect("verified companion exe launches directly");
        assert!(launched.process_id > 0);
        assert_eq!(launched.verified_version, "1.0.0");

        assert_eq!(
            launch_companion_app_in_roots(&apps_root, &state, "flex-ai")
                .unwrap_err()
                .code,
            "not_installed"
        );

        // Failed swap mid-promotion preserves v1 byte-for-byte
        let m_v2 = build_signed_app_manifest(
            &key,
            "flexbrowser",
            "2.0.0",
            "https://cdn.example.invalid/apps/flexbrowser/2.0.0/FlexBrowser.exe",
            AcquisitionPayloadKind::DirectBinary,
            &exe_v2,
            "FlexBrowser.exe",
        );
        let (t2_fail, h2_fail) = spawn_app_payload_server(&exe_v2);
        let e_swap = install_companion_app_with_options_in_roots(
            &apps_root,
            &state,
            "flexbrowser",
            "op-fail-swap",
            &m_v2,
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
        assert_eq!(
            fs::read(apps_root.join("flexbrowser").join("FlexBrowser.exe")).unwrap(),
            exe_v1
        );

        // Update v1 -> v2 preserves rollback snapshot
        let (t2, h2) = spawn_app_payload_server(&exe_v2);
        let upd = install_companion_app_with_transport_in_roots(
            &apps_root,
            &state,
            "flexbrowser",
            "op-upd-v2",
            &m_v2,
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
        assert!(upd.rollback_preserved);
        assert!(upd.status.rollback_available);
        assert_eq!(
            fs::read(apps_root.join("flexbrowser").join("FlexBrowser.exe")).unwrap(),
            exe_v2
        );

        // Rollback requires confirmation and restores v1 byte-for-byte
        assert_eq!(
            rollback_companion_app_in_roots(&apps_root, &state, "flexbrowser", false)
                .unwrap_err()
                .code,
            "confirmation_required"
        );
        let rb = rollback_companion_app_in_roots(&apps_root, &state, "flexbrowser", true)
            .expect("rollback restores v1");
        assert_eq!(rb.restored_version.as_deref(), Some("1.0.0"));
        assert_eq!(rb.status.install_state, CompanionAppInstallState::InstalledVerified);
        assert_eq!(
            fs::read(apps_root.join("flexbrowser").join("FlexBrowser.exe")).unwrap(),
            exe_v1
        );

        // Tampered executable blocks BOTH scan trust AND launch!
        let mut tampered = exe_v1.clone();
        tampered[exe_v1.len() - 1] ^= 0x77;
        fs::write(apps_root.join("flexbrowser").join("FlexBrowser.exe"), &tampered).unwrap();
        let tamper_scan =
            scan_companion_apps_in_all_roots(std::slice::from_ref(&user_pf), Some(&apps_root), Some(&state))
                .unwrap();
        let br_tampered = tamper_scan
            .apps
            .iter()
            .find(|a| a.app_id == "flexbrowser")
            .unwrap();
        assert_eq!(br_tampered.install_state, CompanionAppInstallState::InstalledInvalidBinary);
        assert!(!br_tampered.launch_allowed);
        assert_eq!(
            launch_companion_app_in_roots(&apps_root, &state, "flexbrowser")
                .unwrap_err()
                .code,
            "integrity_mismatch"
        );

        // Unreceipted user FlexAI in ProgramFiles preserves remove_allowed=false & refuses remove
        let ai_scanned = tamper_scan.apps.iter().find(|a| a.app_id == "flex-ai").unwrap();
        assert_eq!(ai_scanned.install_state, CompanionAppInstallState::InstalledUnverified);
        assert!(!ai_scanned.launch_allowed);
        assert!(!ai_scanned.remove_allowed);
        assert_eq!(
            remove_companion_app_in_roots(&apps_root, &state, "flex-ai", true)
                .unwrap_err()
                .code,
            "unmanaged_or_unreceipted"
        );
        assert!(user_ai_exe.is_file());

        // Removal requires confirmation, removes owned broken app, and leaves unrelated files untouched
        assert_eq!(
            remove_companion_app_in_roots(&apps_root, &state, "flexbrowser", false)
                .unwrap_err()
                .code,
            "confirmation_required"
        );
        let rm = remove_companion_app_in_roots(&apps_root, &state, "flexbrowser", true)
            .expect("confirmed removal clears owned app");
        assert!(rm.removed);
        assert!(!apps_root.join("flexbrowser").exists());
        assert_eq!(fs::read(&keep_file).unwrap(), b"keep-user-file");
        assert!(user_ai_exe.is_file());

        // Abandoned staging cleanup clears stale temps without touching user data
        let stale_stage = state
            .join(COMPANION_APP_ACQ_STAGE_SUBDIR)
            .join("staging")
            .join("abandoned.1");
        fs::create_dir_all(&stale_stage).unwrap();
        let stale_temp_dir = apps_root.join(".flexbrowser.next.999.1");
        fs::create_dir_all(&stale_temp_dir).unwrap();
        let cleaned = cleanup_abandoned_companion_app_staging_in_roots(&apps_root, &state).unwrap();
        assert_eq!(cleaned.removed_stage_dirs, 1);
        assert_eq!(cleaned.removed_app_temps, 1);
        assert!(!stale_stage.exists());
        assert!(!stale_temp_dir.exists());

        let _ = remove_dir_no_follow(&root);
    }
}

use crate::panels::is_metadata_reparse_point;
use crate::python_environment::{
    check_ancestors_and_self_reparse_free, check_available_disk_space,
    check_existing_tree_reparse_free, compute_file_sha256, ensure_inside_managed_root_for,
    next_staging_seq, paths_equal_case_insensitive, reject_raw_dot_segments,
    remove_dir_no_follow, resolve_windows_local_appdata, sanitize_log_text, unix_nanos, unix_now,
    validate_managed_root_for, EnvironmentInspectionResult, EnvironmentStatus,
    ManagedResourceLock, APP_IDENTIFIER,
};
use crate::python_manager::{self, FEATURE_MODULES};
use crate::python_packages::{sanitize_pip_log_line, ModuleInstallState};
use crate::storage;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::ffi::c_void;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const MODEL_CATALOG_SCHEMA_VERSION: u32 = 1;
pub const MODELS_DIRNAME: &str = "models";
pub const INSTALLED_MODELS_SUBDIR: &str = "installed";
pub const STAGING_MODELS_SUBDIR: &str = ".staging";
pub const MODEL_RECEIPT_FILENAME: &str = ".fpm_model_receipt.json";
pub const MODEL_STAGING_STATE_FILENAME: &str = ".fpm_staging_state.json";
pub const MODEL_DOWNLOAD_RESUME_FILENAME: &str = ".fpm_download_resume.json";
pub const MODEL_LOGS_SUBDIR: &str = ".logs";
pub const MODEL_LOG_FILENAME: &str = "model_operations.jsonl";
pub const MODEL_RECEIPT_SCHEMA_VERSION: u32 = 1;
pub const MODEL_RECEIPT_FORMAT: &str = "fpm-model-receipt-v1";
pub const MODEL_RECEIPT_INTEGRITY_DOMAIN: &str = "FPM-MODEL-RECEIPT-V1";
pub const MODEL_STAGING_SCHEMA_VERSION: u32 = 1;
pub const MODEL_DOWNLOAD_RESUME_SCHEMA_VERSION: u32 = 1;
pub const MIN_REQUIRED_MODEL_FREE_DISK_BYTES: u64 = 16 * 1024 * 1024;
pub const DEFAULT_DOWNLOAD_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
pub const DEFAULT_DOWNLOAD_READ_TIMEOUT: Duration = Duration::from_secs(30);
pub const DEFAULT_DOWNLOAD_OVERALL_TIMEOUT: Duration = Duration::from_secs(1800);
pub const DEFAULT_MAX_MODEL_ARTIFACT_BYTES: u64 = 16 * 1024 * 1024 * 1024;
pub const DEFAULT_MAX_DOWNLOAD_REDIRECTS: usize = 3;
pub const DEFAULT_MAX_DOWNLOAD_RETRIES: usize = 2;
const MAX_MODEL_RECEIPT_FILE_BYTES: u64 = 256 * 1024;
const MAX_STAGING_STATE_BYTES: u64 = 64 * 1024;
const MAX_RESUME_METADATA_BYTES: u64 = 64 * 1024;
const MAX_RESPONSE_HEADER_BYTES: usize = 64 * 1024;
const DOWNLOAD_CHUNK_SIZE_BYTES: usize = 64 * 1024;
const MAX_MODEL_DIAGNOSTIC_LOG_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum ModelCategory {
    Whisper,
    Rembg,
    ImageDiffusion,
}

impl ModelCategory {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("Model category cannot be empty.".to_string());
        }
        match trimmed.to_ascii_lowercase().as_str() {
            "whisper" => Ok(Self::Whisper),
            "rembg" => Ok(Self::Rembg),
            "image_diffusion" | "imagediffusion" | "diffusion" | "imagen" => {
                Ok(Self::ImageDiffusion)
            }
            _ => Err(format!(
                "Invalid model category '{}': expected whisper, rembg, or image_diffusion.",
                trimmed
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Whisper => "whisper",
            Self::Rembg => "rembg",
            Self::ImageDiffusion => "image_diffusion",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelFileFormat {
    PyTorchPt,
    Onnx,
    DiffusersBundle,
    Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum IntegrityMode {
    VerifiedSha256,
    SignedManifestPending,
    LocalImportOnly,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelProvenance {
    VerifiedTrusted,
    MetadataUnverified,
    SourceUnverified,
    ChecksumUnavailable,
    Unresolved,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelMetadataStatus {
    Verified,
    MetadataUnverified,
    SourceUnverified,
    ChecksumUnavailable,
    Unresolved,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelAvailability {
    VerifiedSourceReady,
    SignedManifestPending,
    LocalImportOnly,
    UnavailableUnresolvedSource,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CpuArchitectureRequirement {
    X64Only,
    Any,
    Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RequirementState {
    Required,
    Optional,
    NotRequired,
    Unknown,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ModelCompatibility {
    pub python_min_version: Option<&'static str>,
    pub python_max_version: Option<&'static str>,
    pub required_python_modules: &'static [&'static str],
    pub optional_python_modules: &'static [&'static str],
    pub cpu_architecture: CpuArchitectureRequirement,
    pub gpu_requirement: RequirementState,
    pub cuda_requirement: RequirementState,
    pub min_ram_mb: Option<u64>,
    pub min_storage_bytes: Option<u64>,
    pub verified: bool,
    pub notes: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ModelSourceMetadata {
    pub host: &'static str,
    pub https_url: &'static str,
    pub supports_range: Option<bool>,
    pub manifest_signed: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ModelCatalogEntry {
    pub id: &'static str,
    pub reference_id: Option<&'static str>,
    pub display_name: &'static str,
    pub category: ModelCategory,
    pub provider: &'static str,
    pub file_format: ModelFileFormat,
    pub artifact_filename: Option<&'static str>,
    pub associated_feature_id: &'static str,
    pub feature_relationship_verified: bool,
    pub required_python_modules: &'static [&'static str],
    pub compatibility: ModelCompatibility,
    pub expected_size_bytes: Option<u64>,
    pub expected_sha256: Option<&'static str>,
    pub source: Option<ModelSourceMetadata>,
    pub provenance: ModelProvenance,
    pub integrity_mode: IntegrityMode,
    pub metadata_status: ModelMetadataStatus,
    pub metadata_verified: bool,
    pub availability: ModelAvailability,
    pub warnings: &'static [&'static str],
    pub notes: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ModelFeatureRelationship {
    pub model_id: &'static str,
    pub feature_id: &'static str,
    pub feature_label: &'static str,
    pub required_python_modules: &'static [&'static str],
    pub relationship_verified_against_reference: bool,
    pub rationale: &'static str,
}

/// Prepared Step 4/6 data model distinguishing Python runtime health, module state,
/// model installation state, and hardware compatibility without running the evaluator yet.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelInstallState {
    NotInstalled,
    PartialResumable,
    InstalledVerified,
    InstalledUnverifiedSource,
    Corrupt,
    Untrusted,
    Incompatible,
}

#[derive(Debug, Clone, Serialize)]
pub struct CombinedFeatureReadinessInput {
    pub feature_id: String,
    pub selected_env_id: Option<String>,
    pub environment_status: Option<EnvironmentStatus>,
    pub environment_inspection: Option<EnvironmentInspectionResult>,
    pub required_module_states: Vec<(String, ModuleInstallState)>,
    pub model_id: String,
    pub model_install_state: ModelInstallState,
    pub model_integrity_verified: bool,
    pub compatibility_verified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedModelUrl {
    pub normalized_url: String,
    pub host: String,
    pub port: u16,
    pub path: String,
}

const WHISPER_MODULES: &[&str] = &["whisper", "torch", "numpy"];
const REMBG_MODULES: &[&str] = &["rembg", "onnxruntime", "pil", "numpy"];
const DIFFUSION_MODULES: &[&str] = &["diffusers", "transformers", "accelerate", "torch", "pil", "numpy"];

const DEFAULT_WHISPER_WARNINGS: &[&str] = &[
    "Download URL, byte size, and SHA-256 digest are unverified; remote download remains disabled until a verified source or signed manifest is configured.",
    "Clean-room package dependency mapping is unverified against the reference Flex 3.0.4 executable.",
];

const DEFAULT_REMBG_WARNINGS: &[&str] = &[
    "Download URL, byte size, and SHA-256 digest are unverified; remote download remains disabled until a verified source or signed manifest is configured.",
    "Clean-room ONNX/Rembg module dependency mapping is unverified against the reference Flex 3.0.4 executable.",
];

const DEFAULT_DIFFUSION_WARNINGS: &[&str] = &[
    "Diffusion models are multi-file repositories; exact archive layout, total size, download source, and SHA-256 checksums are unverified.",
    "GPU/VRAM requirements and CUDA wheel dependencies are unknown and not probed automatically.",
];

const fn base_compatibility(
    modules: &'static [&'static str],
    notes: &'static str,
) -> ModelCompatibility {
    ModelCompatibility {
        python_min_version: None,
        python_max_version: None,
        required_python_modules: modules,
        optional_python_modules: &[],
        cpu_architecture: CpuArchitectureRequirement::X64Only,
        gpu_requirement: RequirementState::Unknown,
        cuda_requirement: RequirementState::Unknown,
        min_ram_mb: None,
        min_storage_bytes: None,
        verified: false,
        notes,
    }
}

const fn whisper_entry(
    id: &'static str,
    reference_id: &'static str,
    display_name: &'static str,
    artifact_filename: Option<&'static str>,
    notes: &'static str,
) -> ModelCatalogEntry {
    ModelCatalogEntry {
        id,
        reference_id: Some(reference_id),
        display_name,
        category: ModelCategory::Whisper,
        provider: "OpenAI Whisper (Clean-Room Entry)",
        file_format: ModelFileFormat::PyTorchPt,
        artifact_filename,
        associated_feature_id: "captions",
        feature_relationship_verified: false,
        required_python_modules: WHISPER_MODULES,
        compatibility: base_compatibility(
            WHISPER_MODULES,
            "Exact Python version bounds, memory footprint, and GPU acceleration requirements remain unverified.",
        ),
        expected_size_bytes: None,
        expected_sha256: None,
        source: None,
        provenance: ModelProvenance::SourceUnverified,
        integrity_mode: IntegrityMode::SignedManifestPending,
        metadata_status: ModelMetadataStatus::ChecksumUnavailable,
        metadata_verified: false,
        availability: ModelAvailability::SignedManifestPending,
        warnings: DEFAULT_WHISPER_WARNINGS,
        notes,
    }
}

const fn rembg_entry(
    id: &'static str,
    reference_id: &'static str,
    display_name: &'static str,
    notes: &'static str,
) -> ModelCatalogEntry {
    ModelCatalogEntry {
        id,
        reference_id: Some(reference_id),
        display_name,
        category: ModelCategory::Rembg,
        provider: "Rembg / U2-Net ONNX (Clean-Room Entry)",
        file_format: ModelFileFormat::Onnx,
        artifact_filename: None,
        associated_feature_id: "bgremove",
        feature_relationship_verified: false,
        required_python_modules: REMBG_MODULES,
        compatibility: base_compatibility(
            REMBG_MODULES,
            "Exact ONNX Runtime provider requirements (CPU vs GPU/DirectML), Python version bounds, and RAM minimums remain unverified.",
        ),
        expected_size_bytes: None,
        expected_sha256: None,
        source: None,
        provenance: ModelProvenance::SourceUnverified,
        integrity_mode: IntegrityMode::SignedManifestPending,
        metadata_status: ModelMetadataStatus::ChecksumUnavailable,
        metadata_verified: false,
        availability: ModelAvailability::SignedManifestPending,
        warnings: DEFAULT_REMBG_WARNINGS,
        notes,
    }
}

const fn diffusion_entry(
    id: &'static str,
    reference_id: &'static str,
    display_name: &'static str,
    notes: &'static str,
) -> ModelCatalogEntry {
    ModelCatalogEntry {
        id,
        reference_id: Some(reference_id),
        display_name,
        category: ModelCategory::ImageDiffusion,
        provider: "Hugging Face Diffusers (Clean-Room Entry)",
        file_format: ModelFileFormat::DiffusersBundle,
        artifact_filename: None,
        associated_feature_id: "imagen",
        feature_relationship_verified: false,
        required_python_modules: DIFFUSION_MODULES,
        compatibility: base_compatibility(
            DIFFUSION_MODULES,
            "Exact CUDA/GPU requirements, VRAM threshold, disk footprint, and Python version constraints remain unverified.",
        ),
        expected_size_bytes: None,
        expected_sha256: None,
        source: None,
        provenance: ModelProvenance::MetadataUnverified,
        integrity_mode: IntegrityMode::SignedManifestPending,
        metadata_status: ModelMetadataStatus::SourceUnverified,
        metadata_verified: false,
        availability: ModelAvailability::SignedManifestPending,
        warnings: DEFAULT_DIFFUSION_WARNINGS,
        notes,
    }
}

/// Static allowlist covering the 16 approved Milestone 5 Step 1 catalog items
/// (10 Whisper + 4 Rembg + 2 Image Diffusion) grounded in Phase 1 metadata.
pub const CATALOG_MODELS: [ModelCatalogEntry; 16] = [
    // 10 Whisper entries observed in reference catalog (architecture_report.md §6.2)
    whisper_entry(
        "whisper-turbo",
        "turbo",
        "Whisper Large v3 Turbo",
        Some("large-v3-turbo.pt"),
        "Reference ID 'turbo' mapped to filesystem-safe 'whisper-turbo'; filename 'large-v3-turbo.pt' observed in Phase 1 metadata. Size and SHA-256 remain unverified.",
    ),
    whisper_entry(
        "whisper-large",
        "large",
        "Whisper Large v3",
        Some("large-v3.pt"),
        "Reference ID 'large' mapped to 'whisper-large'; filename 'large-v3.pt' observed in Phase 1 metadata. Size and SHA-256 remain unverified.",
    ),
    whisper_entry(
        "whisper-medium",
        "medium",
        "Whisper Medium",
        None,
        "Reference ID 'medium' observed in Phase 1 metadata; exact upstream filename, byte size, and SHA-256 remain unverified.",
    ),
    whisper_entry(
        "whisper-medium-en",
        "medium.en",
        "Whisper Medium (English)",
        None,
        "Reference ID 'medium.en' mapped to 'whisper-medium-en'; exact upstream filename, byte size, and SHA-256 remain unverified.",
    ),
    whisper_entry(
        "whisper-small",
        "small",
        "Whisper Small",
        None,
        "Reference ID 'small' observed in Phase 1 metadata; exact upstream filename, byte size, and SHA-256 remain unverified.",
    ),
    whisper_entry(
        "whisper-small-en",
        "small.en",
        "Whisper Small (English)",
        None,
        "Reference ID 'small.en' mapped to 'whisper-small-en'; exact upstream filename, byte size, and SHA-256 remain unverified.",
    ),
    whisper_entry(
        "whisper-base",
        "base",
        "Whisper Base",
        None,
        "Reference ID 'base' observed in Phase 1 metadata; exact upstream filename, byte size, and SHA-256 remain unverified.",
    ),
    whisper_entry(
        "whisper-base-en",
        "base.en",
        "Whisper Base (English)",
        None,
        "Reference ID 'base.en' mapped to 'whisper-base-en'; exact upstream filename, byte size, and SHA-256 remain unverified.",
    ),
    whisper_entry(
        "whisper-tiny",
        "tiny",
        "Whisper Tiny",
        None,
        "Reference ID 'tiny' observed in Phase 1 metadata; exact upstream filename, byte size, and SHA-256 remain unverified.",
    ),
    whisper_entry(
        "whisper-tiny-en",
        "tiny.en",
        "Whisper Tiny (English)",
        None,
        "Reference ID 'tiny.en' mapped to 'whisper-tiny-en'; exact upstream filename, byte size, and SHA-256 remain unverified.",
    ),
    // 4 Rembg ONNX entries observed in reference catalog (architecture_report.md §6.2)
    rembg_entry(
        "u2net",
        "u2net",
        "U2-Net",
        "Reference ID 'u2net' observed in Phase 1 metadata; ONNX URL, byte size, and SHA-256 remain unverified.",
    ),
    rembg_entry(
        "u2netp",
        "u2netp",
        "U2-Net Lite (u2netp)",
        "Reference ID 'u2netp' observed in Phase 1 metadata; ONNX URL, byte size, and SHA-256 remain unverified.",
    ),
    rembg_entry(
        "isnet-general-use",
        "isnet-general-use",
        "IS-Net General",
        "Reference ID 'isnet-general-use' observed in Phase 1 metadata; ONNX URL, byte size, and SHA-256 remain unverified.",
    ),
    rembg_entry(
        "silueta",
        "silueta",
        "Silueta",
        "Reference ID 'silueta' observed in Phase 1 metadata; ONNX URL, byte size, and SHA-256 remain unverified.",
    ),
    // 2 Image Diffusion entries observed in reference catalog (architecture_report.md §6.2)
    diffusion_entry(
        "hf-stabilityai-sd-turbo",
        "hf:stabilityai/sd-turbo",
        "SD Turbo",
        "Reference ID 'hf:stabilityai/sd-turbo' normalized to filesystem-safe 'hf-stabilityai-sd-turbo' (colons/slashes rejected in storage IDs). Snapshot layout, URL, size, and hashes remain unverified.",
    ),
    diffusion_entry(
        "hf-runwayml-stable-diffusion-v1-5",
        "hf:runwayml/stable-diffusion-v1-5",
        "Stable Diffusion 1.5",
        "Reference ID 'hf:runwayml/stable-diffusion-v1-5' normalized to filesystem-safe 'hf-runwayml-stable-diffusion-v1-5' (colons/slashes rejected in storage IDs). Snapshot layout, URL, size, and hashes remain unverified.",
    ),
];

pub fn validate_model_id(raw_id: &str) -> Result<String, String> {
    let trimmed = raw_id.trim();
    if trimmed != raw_id || trimmed.is_empty() || trimmed.len() > 64 {
        return Err(
            "Model identifier must be 1-64 characters without surrounding whitespace.".to_string(),
        );
    }
    if trimmed.starts_with('.')
        || trimmed.starts_with('-')
        || trimmed.starts_with('_')
        || trimmed.ends_with('-')
        || trimmed.ends_with('_')
    {
        return Err(
            "Model identifier must start and end with an ASCII letter or digit.".to_string(),
        );
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(
            "Model identifier may contain only lowercase ASCII letters, digits, '-' and '_'."
                .to_string(),
        );
    }
    if storage::is_windows_reserved_name(trimmed) {
        return Err(format!(
            "Model identifier '{}' is a reserved Windows device name.",
            trimmed
        ));
    }
    Ok(trimmed.to_string())
}

pub fn list_model_catalog() -> &'static [ModelCatalogEntry] {
    &CATALOG_MODELS
}

pub fn list_models_by_category(category: ModelCategory) -> Vec<&'static ModelCatalogEntry> {
    CATALOG_MODELS
        .iter()
        .filter(|m| m.category == category)
        .collect()
}

pub fn list_models_for_feature(feature_id: &str) -> Result<Vec<&'static ModelCatalogEntry>, String> {
    let trimmed = feature_id.trim();
    if trimmed.is_empty() {
        return Err("Feature identifier cannot be empty.".to_string());
    }
    let group = python_manager::lookup_feature_group(trimmed)?;
    Ok(CATALOG_MODELS
        .iter()
        .filter(|m| m.associated_feature_id.eq_ignore_ascii_case(group.id))
        .collect())
}

pub fn lookup_model_entry(model_id: &str) -> Result<&'static ModelCatalogEntry, String> {
    let valid_id = validate_model_id(model_id)?;
    CATALOG_MODELS
        .iter()
        .find(|m| m.id == valid_id)
        .ok_or_else(|| {
            format!(
                "Unknown model identifier '{}': rejected by Step 1 allowlist.",
                valid_id
            )
        })
}

/// Validates a catalog slice for structural invariants (unique IDs, unique reference IDs,
/// allowlisted Python modules, known feature groups, and no unbacked verified claims).
pub fn validate_catalog_entries(entries: &[ModelCatalogEntry]) -> Result<(), String> {
    let mut seen_ids = HashSet::new();
    let mut seen_refs = HashSet::new();

    for entry in entries {
        validate_model_id(entry.id)?;
        if !seen_ids.insert(entry.id.to_ascii_lowercase()) {
            return Err(format!("Duplicate model identifier '{}' in catalog.", entry.id));
        }
        if let Some(ref_id) = entry.reference_id {
            if !seen_refs.insert(ref_id.to_ascii_lowercase()) {
                return Err(format!(
                    "Duplicate reference model identifier '{}' in catalog.",
                    ref_id
                ));
            }
        }
        python_manager::lookup_feature_group(entry.associated_feature_id)?;
        for &mod_id in entry.required_python_modules {
            let valid_mod = FEATURE_MODULES.iter().any(|m| m.id == mod_id);
            if !valid_mod {
                return Err(format!(
                    "Model '{}' references unknown Python module '{}'.",
                    entry.id, mod_id
                ));
            }
        }
        if entry.expected_sha256.is_none()
            && (entry.integrity_mode == IntegrityMode::VerifiedSha256
                || entry.provenance == ModelProvenance::VerifiedTrusted
                || entry.metadata_status == ModelMetadataStatus::Verified
                || entry.metadata_verified)
        {
            return Err(format!(
                "Model '{}' claims verified integrity/provenance without an expected SHA-256.",
                entry.id
            ));
        }
    }
    Ok(())
}

pub fn build_model_feature_relationships() -> Result<Vec<ModelFeatureRelationship>, String> {
    let mut out = Vec::with_capacity(CATALOG_MODELS.len());
    for entry in &CATALOG_MODELS {
        let grp = python_manager::lookup_feature_group(entry.associated_feature_id)?;
        out.push(ModelFeatureRelationship {
            model_id: entry.id,
            feature_id: grp.id,
            feature_label: grp.label,
            required_python_modules: entry.required_python_modules,
            relationship_verified_against_reference: entry.feature_relationship_verified,
            rationale: entry.notes,
        });
    }
    Ok(out)
}

pub fn validate_sha256_hex(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.len() != 64 || !trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Expected SHA-256 must be exactly 64 hexadecimal characters.".to_string());
    }
    Ok(trimmed.to_ascii_lowercase())
}

fn is_disallowed_ipv4(ip: Ipv4Addr) -> bool {
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_documentation()
        // Shared Address Space / CGNAT 100.64.0.0/10
        || (ip.octets()[0] == 100 && (ip.octets()[1] & 0b1100_0000) == 64)
}

fn is_disallowed_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_disallowed_ipv4(v4);
    }
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_unique_local()
        || ip.is_unicast_link_local()
}

pub(crate) fn is_disallowed_host_literal(host_lower: &str) -> bool {
    if host_lower == "localhost"
        || host_lower.ends_with(".localhost")
        || host_lower.ends_with(".local")
        || host_lower.ends_with(".internal")
    {
        return true;
    }
    if let Ok(v4) = host_lower.parse::<Ipv4Addr>() {
        return is_disallowed_ipv4(v4);
    }
    let trimmed_v6 = host_lower
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host_lower);
    if let Ok(v6) = trimmed_v6.parse::<Ipv6Addr>() {
        return is_disallowed_ipv6(v6);
    }
    false
}

/// Strictly validates a future HTTPS model download URL against an explicit host allowlist.
/// Rejects HTTP, file/UNC/device paths, embedded credentials, non-443 ports, fragments,
/// localhost/private IPs, and hosts outside `allowed_hosts`.
pub fn validate_model_download_url(
    raw_url: &str,
    allowed_hosts: &[&str],
) -> Result<ValidatedModelUrl, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("Model download URL cannot be empty.".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Model download URL cannot contain whitespace or control characters.".to_string());
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return Err("UNC and Windows device paths are rejected as model download URLs.".to_string());
    }
    if storage::validate_windows_local_path(trimmed).is_ok() {
        return Err("Arbitrary local filesystem paths are rejected as model download URLs.".to_string());
    }
    if trimmed.contains('#') {
        return Err("Model download URL cannot contain URI fragments.".to_string());
    }

    let rest = trimmed.strip_prefix("https://").ok_or_else(|| {
        "Model download URLs must use the https:// scheme exclusively.".to_string()
    })?;

    let (authority, path_and_query) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => {
            return Err("Model download URL must include a concrete file path.".to_string());
        }
    };

    if authority.is_empty() {
        return Err("Model download URL host authority cannot be empty.".to_string());
    }
    if authority.contains('@') {
        return Err("Model download URL cannot include embedded userinfo or credentials.".to_string());
    }
    if authority.contains('\\') || authority.contains('?') {
        return Err("Model download URL host authority contains invalid characters.".to_string());
    }

    let (host_lower, port) = if authority.starts_with('[') {
        return Err("Literal IPv6 hosts are not permitted in production model download URLs.".to_string());
    } else if let Some(colon) = authority.rfind(':') {
        let h = &authority[..colon];
        let p_str = &authority[colon + 1..];
        let p = p_str
            .parse::<u16>()
            .map_err(|_| format!("Invalid port '{}' in model download URL.", p_str))?;
        if p != 443 {
            return Err(format!(
                "Unexpected port {} in model download URL: only HTTPS port 443 is permitted.",
                p
            ));
        }
        (h.to_ascii_lowercase(), p)
    } else {
        (authority.to_ascii_lowercase(), 443u16)
    };

    if host_lower.is_empty() {
        return Err("Model download hostname cannot be empty.".to_string());
    }
    if is_disallowed_host_literal(&host_lower) {
        return Err(format!(
            "Disallowed localhost, loopback, or private-network host '{}' in model download URL.",
            host_lower
        ));
    }

    let host_allowlisted = allowed_hosts
        .iter()
        .any(|allowed| !allowed.trim().is_empty() && host_lower == allowed.trim().to_ascii_lowercase());
    if !host_allowlisted {
        return Err(format!(
            "Host '{}' is not on the approved model download allowlist.",
            host_lower
        ));
    }

    let path_only = path_and_query.split('?').next().unwrap_or(path_and_query);
    if path_only.len() <= 1 || path_only.contains("..") || path_only.contains('\\') {
        return Err("Model download URL path must be a non-empty normalized HTTPS resource path without traversal.".to_string());
    }

    Ok(ValidatedModelUrl {
        normalized_url: format!("https://{}{}", host_lower, path_and_query),
        host: host_lower,
        port,
        path: path_only.to_string(),
    })
}

/// Validates an HTTP redirect target URL so redirects cannot bypass scheme, port, private-IP,
/// or host-allowlist restrictions.
pub fn validate_redirect_target(
    redirect_location: &str,
    allowed_hosts: &[&str],
) -> Result<ValidatedModelUrl, String> {
    let trimmed = redirect_location.trim();
    if trimmed.starts_with('/') {
        return Err(
            "Relative HTTP redirects must be resolved against an already-allowlisted origin or use explicit allowlisted https:// URL."
                .to_string(),
        );
    }
    validate_model_download_url(trimmed, allowed_hosts)
}

// =========================================================================
// Step 2: Secure Model Storage, Cross-Process Locking & Receipts
// =========================================================================

pub fn managed_models_root_from_local_appdata(local_appdata: &Path) -> Result<PathBuf, String> {
    let validated = storage::validate_windows_local_path(&local_appdata.to_string_lossy())?;
    check_ancestors_and_self_reparse_free(&validated, true)?;
    let root = validated.join(APP_IDENTIFIER).join(MODELS_DIRNAME);
    validate_managed_models_root(&root, false)
}

pub fn default_managed_models_root() -> Result<PathBuf, String> {
    let local_appdata = resolve_windows_local_appdata()?;
    managed_models_root_from_local_appdata(&local_appdata)
}

pub fn validate_managed_models_root(
    root: &Path,
    create_if_missing: bool,
) -> Result<PathBuf, String> {
    validate_managed_root_for(root, create_if_missing, "AI model")
}

pub fn ensure_inside_managed_models_root(
    managed_root: &Path,
    candidate: &Path,
) -> Result<PathBuf, String> {
    ensure_inside_managed_root_for(managed_root, candidate, "AI model")
}

/// Cross-process and in-process per-model lock reusing `python_environment::ManagedResourceLock`
/// (exclusive Win32 `CreateFileW` sharing=0 handle under `<models_root>\.locks\<model_id>.lock`).
pub struct ModelOperationLock(#[allow(dead_code)] ManagedResourceLock);

impl ModelOperationLock {
    pub fn acquire(canon_root: &Path, model_id: &str) -> Result<Self, String> {
        let entry = lookup_model_entry(model_id)?;
        ManagedResourceLock::acquire_with_validated_id(canon_root, entry.id, "model").map(Self)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModelFileHashEntry {
    pub rel_path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModelReceipt {
    pub schema_version: u32,
    pub format: String,
    pub managed_by: String,
    pub model_id: String,
    pub reference_id: Option<String>,
    pub category: ModelCategory,
    pub file_format: ModelFileFormat,
    pub canonical_model_dir: String,
    pub installed_rel_path: String,
    pub artifact_size_bytes: u64,
    pub artifact_sha256: String,
    pub artifact_file_hashes: Vec<ModelFileHashEntry>,
    pub expected_size_bytes: Option<u64>,
    pub expected_sha256: Option<String>,
    pub integrity_mode: IntegrityMode,
    pub provenance: ModelProvenance,
    pub metadata_status: ModelMetadataStatus,
    pub install_state: ModelInstallState,
    pub installed_at_unix: u64,
    pub last_verified_unix: Option<u64>,
    pub receipt_integrity_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModelStagingStateRecord {
    pub schema_version: u32,
    pub model_id: String,
    pub operation: String,
    pub pid: u32,
    pub partial_rel_path: Option<String>,
    pub bytes_written: u64,
    pub interrupted_or_partial: bool,
    pub created_at_unix: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelInspectionResult {
    pub model_id: String,
    pub category: ModelCategory,
    pub managed_root: String,
    pub model_dir: String,
    pub install_state: ModelInstallState,
    pub receipt_present: bool,
    pub receipt: Option<ModelReceipt>,
    pub local_digest_valid: bool,
    pub trusted_provenance: bool,
    pub metadata_verified: bool,
    pub integrity_mode: IntegrityMode,
    pub provenance: ModelProvenance,
    pub metadata_status: ModelMetadataStatus,
    pub artifact_present: bool,
    pub actual_size_bytes: Option<u64>,
    pub actual_sha256: Option<String>,
    pub interrupted_staging_present: bool,
    pub interrupted_staging_dirs: Vec<String>,
    pub can_delete: bool,
    pub issues: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManagedModelsScanReport {
    pub managed_root: String,
    pub root_exists: bool,
    pub available_disk_bytes: u64,
    pub total_installed_bytes: u64,
    pub models: Vec<ModelInspectionResult>,
    pub orphaned_install_dirs: Vec<String>,
    pub interrupted_staging_dirs: Vec<String>,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeleteModelResult {
    pub model_id: String,
    pub deleted: bool,
    pub freed_bytes: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CleanupStagingResult {
    pub model_id: String,
    pub removed_dirs: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManagedModelsDirInfo {
    pub managed_root: String,
    pub root_exists: bool,
    pub installed_dir: String,
    pub staging_dir: String,
    pub available_disk_bytes: u64,
    pub total_disk_bytes: u64,
    pub min_required_free_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct InterruptedStagingEntry {
    pub model_id: String,
    pub staging_dir_name: String,
    pub operation: String,
    pub pid: u32,
    pub bytes_written: u64,
    pub partial_file_bytes: u64,
    pub expected_size_bytes: Option<u64>,
    pub resumable: bool,
    pub created_at_unix: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct InterruptedModelStagingView {
    pub managed_root: String,
    pub filter_model_id: Option<String>,
    pub entries: Vec<InterruptedStagingEntry>,
    pub total_partial_bytes: u64,
    pub issues: Vec<String>,
}

pub struct ModelStagingWorkspace {
    pub canon_root: PathBuf,
    pub model_id: String,
    pub staging_dir: PathBuf,
    preserve_as_interrupted: bool,
}

impl ModelStagingWorkspace {
    /// Marks the staging workspace to persist on disk as an explicit partial/interrupted
    /// state (never promoted as installed) when dropped without promotion.
    pub fn preserve_interrupted_state(&mut self) {
        self.preserve_as_interrupted = true;
    }
}

impl Drop for ModelStagingWorkspace {
    fn drop(&mut self) {
        if !self.preserve_as_interrupted && self.staging_dir.exists() {
            let _ = remove_dir_no_follow(&self.staging_dir);
        }
    }
}

pub fn validate_safe_relative_artifact_path(raw_rel: &str) -> Result<String, String> {
    let trimmed = raw_rel.trim();
    if trimmed != raw_rel || trimmed.is_empty() || trimmed.len() > 240 {
        return Err("Artifact relative path must be 1-240 characters without surrounding whitespace.".to_string());
    }
    if trimmed.contains('\0')
        || trimmed.contains('\\')
        || trimmed.contains(':')
        || trimmed.starts_with('/')
        || trimmed.ends_with('/')
    {
        return Err(format!(
            "Unsafe artifact relative path '{}': backslashes, drive prefixes, leading/trailing slashes are disallowed.",
            raw_rel
        ));
    }
    let mut cleaned = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(format!(
                "Unsafe path traversal or empty segment in artifact relative path '{}'.",
                raw_rel
            ));
        }
        if storage::is_windows_reserved_name(seg) {
            return Err(format!(
                "Reserved Windows filename '{}' in artifact relative path.",
                seg
            ));
        }
        cleaned.push(seg);
    }
    Ok(cleaned.join("/"))
}

pub(crate) fn join_safe_rel_path(base_dir: &Path, rel_posix: &str) -> Result<PathBuf, String> {
    let valid = validate_safe_relative_artifact_path(rel_posix)?;
    let mut target = base_dir.to_path_buf();
    for seg in valid.split('/') {
        target.push(seg);
    }
    Ok(target)
}

fn enum_label<T: Serialize>(val: &T) -> String {
    serde_json::to_string(val)
        .map(|s| s.trim_matches('"').to_string())
        .unwrap_or_default()
}

pub fn compute_model_receipt_integrity_sha256(receipt: &ModelReceipt) -> String {
    let mut hasher = Sha256::new();
    let hashes_joined: String = receipt
        .artifact_file_hashes
        .iter()
        .map(|h| format!("{}:{}:{}", h.rel_path, h.size_bytes, h.sha256.to_ascii_lowercase()))
        .collect::<Vec<_>>()
        .join("|");

    let parts = [
        MODEL_RECEIPT_INTEGRITY_DOMAIN.to_string(),
        receipt.schema_version.to_string(),
        receipt.format.clone(),
        receipt.managed_by.clone(),
        receipt.model_id.clone(),
        receipt.reference_id.clone().unwrap_or_default(),
        enum_label(&receipt.category),
        enum_label(&receipt.file_format),
        receipt.canonical_model_dir.to_ascii_lowercase(),
        receipt.installed_rel_path.clone(),
        receipt.artifact_size_bytes.to_string(),
        receipt.artifact_sha256.to_ascii_lowercase(),
        hashes_joined,
        receipt
            .expected_size_bytes
            .map(|v| v.to_string())
            .unwrap_or_default(),
        receipt
            .expected_sha256
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase(),
        enum_label(&receipt.integrity_mode),
        enum_label(&receipt.provenance),
        enum_label(&receipt.metadata_status),
        enum_label(&receipt.install_state),
        receipt.installed_at_unix.to_string(),
        receipt
            .last_verified_unix
            .map(|v| v.to_string())
            .unwrap_or_default(),
    ];

    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update(b"\n");
    }
    hex::encode(hasher.finalize())
}

pub fn parse_and_validate_model_receipt(
    raw_json: &str,
    expected_model_id: &str,
    expected_canon_dir: &Path,
) -> Result<ModelReceipt, String> {
    let entry = lookup_model_entry(expected_model_id)?;
    parse_and_validate_model_receipt_for_entry(raw_json, entry, expected_canon_dir)
}

fn parse_and_validate_model_receipt_for_entry(
    raw_json: &str,
    entry: &ModelCatalogEntry,
    expected_canon_dir: &Path,
) -> Result<ModelReceipt, String> {
    if raw_json.len() as u64 > MAX_MODEL_RECEIPT_FILE_BYTES {
        return Err("Model receipt exceeds maximum allowed file size.".to_string());
    }
    let clean = raw_json.trim_start_matches('\u{feff}');
    let parsed: ModelReceipt = serde_json::from_str(clean)
        .map_err(|e| format!("Invalid .fpm_model_receipt.json schema: {}", e))?;

    if parsed.schema_version != MODEL_RECEIPT_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported model receipt schema_version {} (expected {}).",
            parsed.schema_version, MODEL_RECEIPT_SCHEMA_VERSION
        ));
    }
    if parsed.format != MODEL_RECEIPT_FORMAT {
        return Err(format!(
            "Unexpected model receipt format '{}' (expected '{}').",
            parsed.format, MODEL_RECEIPT_FORMAT
        ));
    }
    if parsed.managed_by != APP_IDENTIFIER {
        return Err(format!(
            "Model receipt managed_by '{}' does not match '{}'.",
            parsed.managed_by, APP_IDENTIFIER
        ));
    }

    validate_model_id(entry.id)?;
    if parsed.model_id != entry.id {
        return Err(format!(
            "Model receipt model_id '{}' does not match expected '{}'.",
            parsed.model_id, entry.id
        ));
    }
    if parsed.category != entry.category {
        return Err(format!(
            "Model receipt category mismatch for '{}'.",
            entry.id
        ));
    }

    let receipt_dir_path = Path::new(&parsed.canonical_model_dir);
    reject_raw_dot_segments(&parsed.canonical_model_dir)?;
    if !paths_equal_case_insensitive(receipt_dir_path, expected_canon_dir) {
        return Err(format!(
            "Model receipt canonical_model_dir '{}' does not match '{}'.",
            parsed.canonical_model_dir,
            expected_canon_dir.display()
        ));
    }

    validate_safe_relative_artifact_path(&parsed.installed_rel_path)?;
    validate_sha256_hex(&parsed.artifact_sha256)?;
    for fh in &parsed.artifact_file_hashes {
        validate_safe_relative_artifact_path(&fh.rel_path)?;
        validate_sha256_hex(&fh.sha256)?;
    }

    // Refuse spoofed provenance/verified claims if the authoritative Step 1 catalog
    // has no trusted expected checksum / verified metadata.
    if !entry.metadata_verified && parsed.provenance == ModelProvenance::VerifiedTrusted {
        return Err(format!(
            "Model receipt for '{}' falsely claims verified_trusted provenance without trusted catalog metadata.",
            entry.id
        ));
    }
    if !entry.metadata_verified && parsed.install_state == ModelInstallState::InstalledVerified {
        return Err(format!(
            "Model receipt for '{}' falsely claims installed_verified state without trusted catalog metadata.",
            entry.id
        ));
    }

    let expected_integrity = compute_model_receipt_integrity_sha256(&parsed);
    if !parsed
        .receipt_integrity_sha256
        .eq_ignore_ascii_case(&expected_integrity)
    {
        return Err(format!(
            "Model receipt integrity hash mismatch for '{}'.",
            entry.id
        ));
    }

    Ok(parsed)
}

fn read_regular_file_bounded(path: &Path, max_bytes: u64, label: &str) -> Result<String, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("Failed inspecting {} '{}': {}", label, path.display(), e))?;
    if is_metadata_reparse_point(&meta) || !meta.is_file() {
        return Err(format!(
            "{} '{}' must be a regular non-reparse file.",
            label,
            path.display()
        ));
    }
    if meta.len() > max_bytes {
        return Err(format!(
            "{} '{}' exceeds maximum size ({} bytes).",
            label,
            path.display(),
            max_bytes
        ));
    }
    let f = File::open(path)
        .map_err(|e| format!("Failed opening {} '{}': {}", label, path.display(), e))?;
    let mut buf = Vec::new();
    f.take(max_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Failed reading {} '{}': {}", label, path.display(), e))?;
    if buf.len() as u64 > max_bytes {
        return Err(format!("{} '{}' exceeds safety limit.", label, path.display()));
    }
    String::from_utf8(buf).map_err(|e| format!("{} '{}' is not valid UTF-8: {}", label, path.display(), e))
}

pub(crate) fn ensure_non_reparse_subdir(parent: &Path, name: &str, create: bool) -> Result<PathBuf, String> {
    let child = parent.join(name);
    if let Ok(meta) = fs::symlink_metadata(&child) {
        if is_metadata_reparse_point(&meta) || !meta.is_dir() {
            return Err(format!(
                "Managed subdirectory '{}' is a symbolic link, junction, or non-directory.",
                child.display()
            ));
        }
        let canon = fs::canonicalize(&child)
            .map_err(|e| format!("Failed canonicalizing '{}': {}", child.display(), e))?;
        return storage::strip_verbatim_disk_prefix(&canon);
    }
    if create {
        fs::create_dir_all(&child)
            .map_err(|e| format!("Failed creating '{}': {}", child.display(), e))?;
        check_ancestors_and_self_reparse_free(&child, true)?;
        let canon = fs::canonicalize(&child)
            .map_err(|e| format!("Failed canonicalizing '{}': {}", child.display(), e))?;
        return storage::strip_verbatim_disk_prefix(&canon);
    }
    Ok(child)
}

pub fn prepare_model_staging_in_root(
    managed_root: &Path,
    model_id: &str,
    _lock: &ModelOperationLock,
    min_required_disk_bytes: Option<u64>,
) -> Result<ModelStagingWorkspace, String> {
    let entry = lookup_model_entry(model_id)?;
    let canon_root = validate_managed_models_root(managed_root, true)?;
    let disk_req = min_required_disk_bytes.unwrap_or(MIN_REQUIRED_MODEL_FREE_DISK_BYTES);
    let disk = check_available_disk_space(&canon_root, disk_req)?;
    if !disk.sufficient {
        return Err(format!(
            "Insufficient free disk space at '{}': {} bytes available, {} required.",
            disk.path, disk.available_bytes, disk.required_bytes
        ));
    }

    let staging_root = ensure_non_reparse_subdir(&canon_root, STAGING_MODELS_SUBDIR, true)?;
    let dir_name = format!(
        "{}.{}.{}.{}",
        entry.id,
        std::process::id(),
        next_staging_seq(),
        unix_nanos()
    );
    let staging_dir = staging_root.join(dir_name);
    ensure_inside_managed_models_root(&canon_root, &staging_dir)?;
    fs::create_dir(&staging_dir).map_err(|e| {
        format!(
            "Failed creating model staging directory '{}': {}",
            staging_dir.display(),
            e
        )
    })?;

    let state = ModelStagingStateRecord {
        schema_version: MODEL_STAGING_SCHEMA_VERSION,
        model_id: entry.id.to_string(),
        operation: "staged_prepare".to_string(),
        pid: std::process::id(),
        partial_rel_path: None,
        bytes_written: 0,
        interrupted_or_partial: true,
        created_at_unix: unix_now(),
    };
    let state_json = serde_json::to_string_pretty(&state)
        .map_err(|e| format!("Failed serializing staging state: {}", e))?;
    let state_path = staging_dir.join(MODEL_STAGING_STATE_FILENAME);
    fs::write(&state_path, state_json).map_err(|e| {
        let _ = remove_dir_no_follow(&staging_dir);
        format!("Failed writing staging state '{}': {}", state_path.display(), e)
    })?;

    Ok(ModelStagingWorkspace {
        canon_root,
        model_id: entry.id.to_string(),
        staging_dir,
        preserve_as_interrupted: false,
    })
}

/// Promotes a validated staged model artifact into `<models_root>\installed\<model_id>\`,
/// writing `.fpm_model_receipt.json` atomically before finalizing. Any prior installation is
/// preserved intact if validation or promotion fails.
pub fn promote_staged_model_in_root(
    staging: ModelStagingWorkspace,
    artifact_rel_path: &str,
    lock: &ModelOperationLock,
    replace_existing_confirmed: bool,
) -> Result<ModelInspectionResult, String> {
    let entry = lookup_model_entry(&staging.model_id)?;
    promote_staged_model_with_entry_in_root(
        staging,
        artifact_rel_path,
        entry,
        lock,
        replace_existing_confirmed,
    )
}

fn promote_staged_model_with_entry_in_root(
    mut staging: ModelStagingWorkspace,
    artifact_rel_path: &str,
    entry: &ModelCatalogEntry,
    _lock: &ModelOperationLock,
    replace_existing_confirmed: bool,
) -> Result<ModelInspectionResult, String> {
    validate_model_id(entry.id)?;
    if staging.model_id != entry.id {
        return Err(format!(
            "Staging workspace model_id '{}' does not match '{}'.",
            staging.model_id, entry.id
        ));
    }
    let rel_clean = validate_safe_relative_artifact_path(artifact_rel_path)?;
    let canon_root = validate_managed_models_root(&staging.canon_root, true)?;
    let canon_staging = ensure_inside_managed_models_root(&canon_root, &staging.staging_dir)?;
    check_existing_tree_reparse_free(&canon_staging)?;

    let staged_artifact = join_safe_rel_path(&canon_staging, &rel_clean)?;
    ensure_inside_managed_models_root(&canon_root, &staged_artifact)?;
    let artifact_meta = fs::symlink_metadata(&staged_artifact).map_err(|e| {
        format!(
            "Staged artifact '{}' does not exist: {}",
            staged_artifact.display(),
            e
        )
    })?;
    if is_metadata_reparse_point(&artifact_meta) || !artifact_meta.is_file() {
        return Err(format!(
            "Staged artifact '{}' must be a regular non-reparse file.",
            staged_artifact.display()
        ));
    }
    let actual_size = artifact_meta.len();
    if let Some(expected_size) = entry.expected_size_bytes {
        if actual_size != expected_size {
            return Err(format!(
                "Staged model '{}' size mismatch: expected {} bytes, got {}.",
                entry.id, expected_size, actual_size
            ));
        }
    }

    let actual_sha = compute_file_sha256(&staged_artifact)?;
    let (provenance, metadata_status, install_state) = match (
        entry.metadata_verified,
        entry.integrity_mode,
        entry.expected_sha256,
    ) {
        (true, IntegrityMode::VerifiedSha256, Some(exp_sha)) => {
            if !actual_sha.eq_ignore_ascii_case(exp_sha) {
                return Err(format!(
                    "Staged model '{}' SHA-256 verification failed: expected {}, got {}.",
                    entry.id, exp_sha, actual_sha
                ));
            }
            (
                ModelProvenance::VerifiedTrusted,
                ModelMetadataStatus::Verified,
                ModelInstallState::InstalledVerified,
            )
        }
        _ => (
            entry.provenance,
            entry.metadata_status,
            ModelInstallState::InstalledUnverifiedSource,
        ),
    };

    let installed_root = ensure_non_reparse_subdir(&canon_root, INSTALLED_MODELS_SUBDIR, true)?;
    let final_model_dir = installed_root.join(entry.id);
    ensure_inside_managed_models_root(&canon_root, &final_model_dir)?;

    let staging_state_path = canon_staging.join(MODEL_STAGING_STATE_FILENAME);
    if staging_state_path.exists() {
        let meta = fs::symlink_metadata(&staging_state_path)
            .map_err(|e| format!("Failed inspecting staging state: {}", e))?;
        if is_metadata_reparse_point(&meta) {
            return Err("Staging state file is a reparse point.".to_string());
        }
        fs::remove_file(&staging_state_path)
            .map_err(|e| format!("Failed removing staging state before promotion: {}", e))?;
    }

    let resume_state_path = canon_staging.join(MODEL_DOWNLOAD_RESUME_FILENAME);
    if resume_state_path.exists() {
        let meta = fs::symlink_metadata(&resume_state_path)
            .map_err(|e| format!("Failed inspecting download resume metadata: {}", e))?;
        if is_metadata_reparse_point(&meta) {
            return Err("Download resume metadata file is a reparse point.".to_string());
        }
        fs::remove_file(&resume_state_path).map_err(|e| {
            format!(
                "Failed removing download resume metadata before promotion: {}",
                e
            )
        })?;
    }

    let now = unix_now();
    let mut receipt = ModelReceipt {
        schema_version: MODEL_RECEIPT_SCHEMA_VERSION,
        format: MODEL_RECEIPT_FORMAT.to_string(),
        managed_by: APP_IDENTIFIER.to_string(),
        model_id: entry.id.to_string(),
        reference_id: entry.reference_id.map(str::to_string),
        category: entry.category,
        file_format: entry.file_format,
        canonical_model_dir: final_model_dir.to_string_lossy().to_string(),
        installed_rel_path: rel_clean.clone(),
        artifact_size_bytes: actual_size,
        artifact_sha256: actual_sha.clone(),
        artifact_file_hashes: vec![ModelFileHashEntry {
            rel_path: rel_clean,
            size_bytes: actual_size,
            sha256: actual_sha,
        }],
        expected_size_bytes: entry.expected_size_bytes,
        expected_sha256: entry.expected_sha256.map(str::to_string),
        integrity_mode: entry.integrity_mode,
        provenance,
        metadata_status,
        install_state,
        installed_at_unix: now,
        last_verified_unix: Some(now),
        receipt_integrity_sha256: String::new(),
    };
    receipt.receipt_integrity_sha256 = compute_model_receipt_integrity_sha256(&receipt);

    let receipt_json = serde_json::to_string_pretty(&receipt)
        .map_err(|e| format!("Failed serializing model receipt: {}", e))?;
    let staged_receipt_path = canon_staging.join(MODEL_RECEIPT_FILENAME);
    let mut rf = File::create(&staged_receipt_path).map_err(|e| {
        format!(
            "Failed creating staged model receipt '{}': {}",
            staged_receipt_path.display(),
            e
        )
    })?;
    rf.write_all(receipt_json.as_bytes()).map_err(|e| {
        format!(
            "Failed writing staged model receipt '{}': {}",
            staged_receipt_path.display(),
            e
        )
    })?;
    rf.sync_all()
        .map_err(|e| format!("Failed syncing staged model receipt: {}", e))?;
    drop(rf);

    if let Ok(dest_meta) = fs::symlink_metadata(&final_model_dir) {
        if is_metadata_reparse_point(&dest_meta) {
            return Err(format!(
                "Destination '{}' is a symbolic link or Windows reparse point; refusing promotion.",
                final_model_dir.display()
            ));
        }
        if !replace_existing_confirmed {
            return Err(format!(
                "Destination model directory '{}' is already occupied; explicit replacement confirmation is required.",
                final_model_dir.display()
            ));
        }
        check_existing_tree_reparse_free(&final_model_dir)?;

        let backup_dir = installed_root.join(format!(
            ".backup.{}.{}.{}",
            entry.id,
            std::process::id(),
            next_staging_seq()
        ));
        fs::rename(&final_model_dir, &backup_dir).map_err(|e| {
            format!(
                "Unable to move existing model '{}' to temporary backup (files may be in use); existing installation preserved ({}).",
                entry.id, e
            )
        })?;

        if let Err(rename_err) = fs::rename(&canon_staging, &final_model_dir) {
            let rollback_res = fs::rename(&backup_dir, &final_model_dir);
            return match rollback_res {
                Ok(()) => Err(format!(
                    "Failed promoting replacement model '{}' ({}); previous installation was restored cleanly.",
                    entry.id, rename_err
                )),
                Err(rb_err) => Err(format!(
                    "Failed promoting replacement model '{}' ({}) and failed restoring backup '{}' ({}).",
                    entry.id,
                    rename_err,
                    backup_dir.display(),
                    rb_err
                )),
            };
        }

        staging.preserve_as_interrupted = true;
        if let Err(cleanup_err) = remove_dir_no_follow(&backup_dir) {
            let mut insp = inspect_model_with_entry_in_root(&canon_root, entry)?;
            insp.notes.push(format!(
                "Promoted replacement successfully, but backup cleanup reported: {}",
                cleanup_err
            ));
            return Ok(insp);
        }
    } else {
        fs::rename(&canon_staging, &final_model_dir).map_err(|e| {
            format!(
                "Failed promoting staged model '{}' to '{}': {}",
                entry.id,
                final_model_dir.display(),
                e
            )
        })?;
        staging.preserve_as_interrupted = true;
    }

    inspect_model_with_entry_in_root(&canon_root, entry)
}

fn find_staging_dirs_for_model(staging_root: &Path, model_id: &str) -> Vec<String> {
    if !staging_root.is_dir() {
        return Vec::new();
    }
    let Ok(rd) = fs::read_dir(staging_root) else {
        return Vec::new();
    };
    let prefix = format!("{}.", model_id);
    let mut matches = Vec::new();
    for item in rd.flatten() {
        let p = item.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if is_metadata_reparse_point(&meta) || !meta.is_dir() {
            continue;
        }
        let name = item.file_name().to_string_lossy().to_string();
        let state_path = p.join(MODEL_STAGING_STATE_FILENAME);
        let state_matches = read_regular_file_bounded(&state_path, MAX_STAGING_STATE_BYTES, "staging state")
            .ok()
            .and_then(|raw| serde_json::from_str::<ModelStagingStateRecord>(raw.trim_start_matches('\u{feff}')).ok())
            .is_some_and(|st| st.model_id == model_id);

        if state_matches || name.starts_with(&prefix) {
            matches.push(p.to_string_lossy().to_string());
        }
    }
    matches.sort();
    matches
}

pub fn inspect_model_in_root(
    managed_root: &Path,
    model_id: &str,
) -> Result<ModelInspectionResult, String> {
    let entry = lookup_model_entry(model_id)?;
    inspect_model_with_entry_in_root(managed_root, entry)
}

fn inspect_model_with_entry_in_root(
    managed_root: &Path,
    entry: &ModelCatalogEntry,
) -> Result<ModelInspectionResult, String> {
    validate_model_id(entry.id)?;
    let canon_root = validate_managed_models_root(managed_root, false)?;
    let staging_root = canon_root.join(STAGING_MODELS_SUBDIR);
    let interrupted_staging_dirs = find_staging_dirs_for_model(&staging_root, entry.id);
    let interrupted_staging_present = !interrupted_staging_dirs.is_empty();

    let installed_root = canon_root.join(INSTALLED_MODELS_SUBDIR);
    let model_dir = installed_root.join(entry.id);

    let mut issues = Vec::new();
    let mut notes = Vec::new();
    if interrupted_staging_present {
        issues.push(format!(
            "Found {} interrupted or partial staging directory(s) for '{}'; not promoted as installed.",
            interrupted_staging_dirs.len(),
            entry.id
        ));
    }

    if let Ok(root_meta) = fs::symlink_metadata(&installed_root) {
        if is_metadata_reparse_point(&root_meta) || !root_meta.is_dir() {
            issues.push(format!(
                "Installed models directory '{}' is a symlink, junction, or non-directory.",
                installed_root.display()
            ));
            return Ok(ModelInspectionResult {
                model_id: entry.id.to_string(),
                category: entry.category,
                managed_root: canon_root.to_string_lossy().to_string(),
                model_dir: model_dir.to_string_lossy().to_string(),
                install_state: ModelInstallState::Untrusted,
                receipt_present: false,
                receipt: None,
                local_digest_valid: false,
                trusted_provenance: false,
                metadata_verified: entry.metadata_verified,
                integrity_mode: entry.integrity_mode,
                provenance: entry.provenance,
                metadata_status: entry.metadata_status,
                artifact_present: false,
                actual_size_bytes: None,
                actual_sha256: None,
                interrupted_staging_present,
                interrupted_staging_dirs,
                can_delete: false,
                issues,
                notes,
            });
        }
    }

    let dir_meta = match fs::symlink_metadata(&model_dir) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let state = if interrupted_staging_present {
                ModelInstallState::PartialResumable
            } else {
                ModelInstallState::NotInstalled
            };
            return Ok(ModelInspectionResult {
                model_id: entry.id.to_string(),
                category: entry.category,
                managed_root: canon_root.to_string_lossy().to_string(),
                model_dir: model_dir.to_string_lossy().to_string(),
                install_state: state,
                receipt_present: false,
                receipt: None,
                local_digest_valid: false,
                trusted_provenance: false,
                metadata_verified: entry.metadata_verified,
                integrity_mode: entry.integrity_mode,
                provenance: entry.provenance,
                metadata_status: entry.metadata_status,
                artifact_present: false,
                actual_size_bytes: None,
                actual_sha256: None,
                interrupted_staging_present,
                interrupted_staging_dirs,
                can_delete: false,
                issues,
                notes,
            });
        }
        Err(e) => {
            issues.push(format!(
                "Failed inspecting model directory '{}': {}",
                model_dir.display(),
                e
            ));
            return Ok(ModelInspectionResult {
                model_id: entry.id.to_string(),
                category: entry.category,
                managed_root: canon_root.to_string_lossy().to_string(),
                model_dir: model_dir.to_string_lossy().to_string(),
                install_state: ModelInstallState::Untrusted,
                receipt_present: false,
                receipt: None,
                local_digest_valid: false,
                trusted_provenance: false,
                metadata_verified: entry.metadata_verified,
                integrity_mode: entry.integrity_mode,
                provenance: entry.provenance,
                metadata_status: entry.metadata_status,
                artifact_present: false,
                actual_size_bytes: None,
                actual_sha256: None,
                interrupted_staging_present,
                interrupted_staging_dirs,
                can_delete: false,
                issues,
                notes,
            });
        }
    };

    if is_metadata_reparse_point(&dir_meta) || !dir_meta.is_dir() {
        issues.push(format!(
            "Model path '{}' is a symbolic link, NTFS junction, or non-directory.",
            model_dir.display()
        ));
        return Ok(ModelInspectionResult {
            model_id: entry.id.to_string(),
            category: entry.category,
            managed_root: canon_root.to_string_lossy().to_string(),
            model_dir: model_dir.to_string_lossy().to_string(),
            install_state: ModelInstallState::Untrusted,
            receipt_present: false,
            receipt: None,
            local_digest_valid: false,
            trusted_provenance: false,
            metadata_verified: entry.metadata_verified,
            integrity_mode: entry.integrity_mode,
            provenance: entry.provenance,
            metadata_status: entry.metadata_status,
            artifact_present: false,
            actual_size_bytes: None,
            actual_sha256: None,
            interrupted_staging_present,
            interrupted_staging_dirs,
            can_delete: false,
            issues,
            notes,
        });
    }

    if let Err(tree_err) = check_existing_tree_reparse_free(&model_dir) {
        issues.push(tree_err);
        return Ok(ModelInspectionResult {
            model_id: entry.id.to_string(),
            category: entry.category,
            managed_root: canon_root.to_string_lossy().to_string(),
            model_dir: model_dir.to_string_lossy().to_string(),
            install_state: ModelInstallState::Untrusted,
            receipt_present: false,
            receipt: None,
            local_digest_valid: false,
            trusted_provenance: false,
            metadata_verified: entry.metadata_verified,
            integrity_mode: entry.integrity_mode,
            provenance: entry.provenance,
            metadata_status: entry.metadata_status,
            artifact_present: false,
            actual_size_bytes: None,
            actual_sha256: None,
            interrupted_staging_present,
            interrupted_staging_dirs,
            can_delete: false,
            issues,
            notes,
        });
    }

    let canon_model_dir = storage::strip_verbatim_disk_prefix(
        &fs::canonicalize(&model_dir)
            .map_err(|e| format!("Failed canonicalizing '{}': {}", model_dir.display(), e))?,
    )?;
    if !paths_equal_case_insensitive(&canon_model_dir, &model_dir) {
        issues.push("Model directory canonical path mismatch.".to_string());
        return Ok(ModelInspectionResult {
            model_id: entry.id.to_string(),
            category: entry.category,
            managed_root: canon_root.to_string_lossy().to_string(),
            model_dir: canon_model_dir.to_string_lossy().to_string(),
            install_state: ModelInstallState::Untrusted,
            receipt_present: false,
            receipt: None,
            local_digest_valid: false,
            trusted_provenance: false,
            metadata_verified: entry.metadata_verified,
            integrity_mode: entry.integrity_mode,
            provenance: entry.provenance,
            metadata_status: entry.metadata_status,
            artifact_present: false,
            actual_size_bytes: None,
            actual_sha256: None,
            interrupted_staging_present,
            interrupted_staging_dirs,
            can_delete: false,
            issues,
            notes,
        });
    }

    let receipt_path = canon_model_dir.join(MODEL_RECEIPT_FILENAME);
    let raw_receipt = match read_regular_file_bounded(
        &receipt_path,
        MAX_MODEL_RECEIPT_FILE_BYTES,
        "model receipt",
    ) {
        Ok(raw) => raw,
        Err(err) => {
            issues.push(format!("Missing or unreadable {}: {}", MODEL_RECEIPT_FILENAME, err));
            return Ok(ModelInspectionResult {
                model_id: entry.id.to_string(),
                category: entry.category,
                managed_root: canon_root.to_string_lossy().to_string(),
                model_dir: canon_model_dir.to_string_lossy().to_string(),
                install_state: ModelInstallState::Untrusted,
                receipt_present: false,
                receipt: None,
                local_digest_valid: false,
                trusted_provenance: false,
                metadata_verified: entry.metadata_verified,
                integrity_mode: entry.integrity_mode,
                provenance: entry.provenance,
                metadata_status: entry.metadata_status,
                artifact_present: false,
                actual_size_bytes: None,
                actual_sha256: None,
                interrupted_staging_present,
                interrupted_staging_dirs,
                can_delete: false,
                issues,
                notes,
            });
        }
    };

    let receipt = match parse_and_validate_model_receipt_for_entry(&raw_receipt, entry, &canon_model_dir) {
        Ok(r) => r,
        Err(err) => {
            issues.push(err);
            return Ok(ModelInspectionResult {
                model_id: entry.id.to_string(),
                category: entry.category,
                managed_root: canon_root.to_string_lossy().to_string(),
                model_dir: canon_model_dir.to_string_lossy().to_string(),
                install_state: ModelInstallState::Untrusted,
                receipt_present: true,
                receipt: None,
                local_digest_valid: false,
                trusted_provenance: false,
                metadata_verified: entry.metadata_verified,
                integrity_mode: entry.integrity_mode,
                provenance: entry.provenance,
                metadata_status: entry.metadata_status,
                artifact_present: false,
                actual_size_bytes: None,
                actual_sha256: None,
                interrupted_staging_present,
                interrupted_staging_dirs,
                can_delete: false,
                issues,
                notes,
            });
        }
    };

    let artifact_path = match join_safe_rel_path(&canon_model_dir, &receipt.installed_rel_path) {
        Ok(p) => p,
        Err(err) => {
            issues.push(err);
            return Ok(ModelInspectionResult {
                model_id: entry.id.to_string(),
                category: entry.category,
                managed_root: canon_root.to_string_lossy().to_string(),
                model_dir: canon_model_dir.to_string_lossy().to_string(),
                install_state: ModelInstallState::Untrusted,
                receipt_present: true,
                receipt: Some(receipt),
                local_digest_valid: false,
                trusted_provenance: false,
                metadata_verified: entry.metadata_verified,
                integrity_mode: entry.integrity_mode,
                provenance: entry.provenance,
                metadata_status: entry.metadata_status,
                artifact_present: false,
                actual_size_bytes: None,
                actual_sha256: None,
                interrupted_staging_present,
                interrupted_staging_dirs,
                can_delete: false,
                issues,
                notes,
            });
        }
    };

    let artifact_meta = match fs::symlink_metadata(&artifact_path) {
        Ok(m) => m,
        Err(_) => {
            issues.push(format!(
                "Installed model artifact '{}' is missing.",
                artifact_path.display()
            ));
            return Ok(ModelInspectionResult {
                model_id: entry.id.to_string(),
                category: entry.category,
                managed_root: canon_root.to_string_lossy().to_string(),
                model_dir: canon_model_dir.to_string_lossy().to_string(),
                install_state: ModelInstallState::Corrupt,
                receipt_present: true,
                receipt: Some(receipt),
                local_digest_valid: false,
                trusted_provenance: false,
                metadata_verified: entry.metadata_verified,
                integrity_mode: entry.integrity_mode,
                provenance: entry.provenance,
                metadata_status: entry.metadata_status,
                artifact_present: false,
                actual_size_bytes: None,
                actual_sha256: None,
                interrupted_staging_present,
                interrupted_staging_dirs,
                can_delete: true,
                issues,
                notes,
            });
        }
    };

    if is_metadata_reparse_point(&artifact_meta) || !artifact_meta.is_file() {
        issues.push(format!(
            "Installed artifact '{}' is a symlink, junction, or non-file.",
            artifact_path.display()
        ));
        return Ok(ModelInspectionResult {
            model_id: entry.id.to_string(),
            category: entry.category,
            managed_root: canon_root.to_string_lossy().to_string(),
            model_dir: canon_model_dir.to_string_lossy().to_string(),
            install_state: ModelInstallState::Untrusted,
            receipt_present: true,
            receipt: Some(receipt),
            local_digest_valid: false,
            trusted_provenance: false,
            metadata_verified: entry.metadata_verified,
            integrity_mode: entry.integrity_mode,
            provenance: entry.provenance,
            metadata_status: entry.metadata_status,
            artifact_present: true,
            actual_size_bytes: Some(artifact_meta.len()),
            actual_sha256: None,
            interrupted_staging_present,
            interrupted_staging_dirs,
            can_delete: false,
            issues,
            notes,
        });
    }

    let actual_size = artifact_meta.len();
    let actual_sha = match compute_file_sha256(&artifact_path) {
        Ok(h) => h,
        Err(err) => {
            issues.push(err);
            return Ok(ModelInspectionResult {
                model_id: entry.id.to_string(),
                category: entry.category,
                managed_root: canon_root.to_string_lossy().to_string(),
                model_dir: canon_model_dir.to_string_lossy().to_string(),
                install_state: ModelInstallState::Corrupt,
                receipt_present: true,
                receipt: Some(receipt),
                local_digest_valid: false,
                trusted_provenance: false,
                metadata_verified: entry.metadata_verified,
                integrity_mode: entry.integrity_mode,
                provenance: entry.provenance,
                metadata_status: entry.metadata_status,
                artifact_present: true,
                actual_size_bytes: Some(actual_size),
                actual_sha256: None,
                interrupted_staging_present,
                interrupted_staging_dirs,
                can_delete: true,
                issues,
                notes,
            });
        }
    };

    if actual_size != receipt.artifact_size_bytes {
        issues.push(format!(
            "Artifact size mismatch for '{}': receipt records {} bytes, disk has {} bytes.",
            entry.id, receipt.artifact_size_bytes, actual_size
        ));
    }
    if !actual_sha.eq_ignore_ascii_case(&receipt.artifact_sha256) {
        issues.push(format!(
            "Artifact SHA-256 mismatch against local receipt for '{}' (expected {}, got {}).",
            entry.id, receipt.artifact_sha256, actual_sha
        ));
    }

    for fh in &receipt.artifact_file_hashes {
        match join_safe_rel_path(&canon_model_dir, &fh.rel_path) {
            Ok(p) => match fs::symlink_metadata(&p) {
                Ok(m) if !is_metadata_reparse_point(&m) && m.is_file() => {
                    if m.len() != fh.size_bytes {
                        issues.push(format!(
                            "Bundle file '{}' size mismatch (expected {}, got {}).",
                            fh.rel_path, fh.size_bytes, m.len()
                        ));
                    } else if let Ok(h) = compute_file_sha256(&p) {
                        if !h.eq_ignore_ascii_case(&fh.sha256) {
                            issues.push(format!(
                                "Bundle file '{}' SHA-256 mismatch.",
                                fh.rel_path
                            ));
                        }
                    }
                }
                _ => issues.push(format!("Bundle file '{}' is missing or unsafe.", fh.rel_path)),
            },
            Err(e) => issues.push(e),
        }
    }

    let local_digest_valid = issues.iter().all(|i| i.contains("interrupted or partial staging"));
    if !local_digest_valid {
        return Ok(ModelInspectionResult {
            model_id: entry.id.to_string(),
            category: entry.category,
            managed_root: canon_root.to_string_lossy().to_string(),
            model_dir: canon_model_dir.to_string_lossy().to_string(),
            install_state: ModelInstallState::Corrupt,
            receipt_present: true,
            receipt: Some(receipt),
            local_digest_valid: false,
            trusted_provenance: false,
            metadata_verified: entry.metadata_verified,
            integrity_mode: entry.integrity_mode,
            provenance: entry.provenance,
            metadata_status: entry.metadata_status,
            artifact_present: true,
            actual_size_bytes: Some(actual_size),
            actual_sha256: Some(actual_sha),
            interrupted_staging_present,
            interrupted_staging_dirs,
            can_delete: true,
            issues,
            notes,
        });
    }

    // Critical security boundary: valid local digest proves local file consistency against the
    // receipt only; trusted provenance additionally requires verified catalog checksum/signature.
    let trusted_provenance = entry.metadata_verified
        && entry.integrity_mode == IntegrityMode::VerifiedSha256
        && entry
            .expected_sha256
            .is_some_and(|exp| actual_sha.eq_ignore_ascii_case(exp))
        && receipt.provenance == ModelProvenance::VerifiedTrusted;

    let final_state = if trusted_provenance {
        ModelInstallState::InstalledVerified
    } else {
        notes.push(
            "Local file digest matches receipt, but trusted upstream provenance is NOT established (catalog checksum/signature is unavailable or unverified)."
                .to_string(),
        );
        ModelInstallState::InstalledUnverifiedSource
    };

    Ok(ModelInspectionResult {
        model_id: entry.id.to_string(),
        category: entry.category,
        managed_root: canon_root.to_string_lossy().to_string(),
        model_dir: canon_model_dir.to_string_lossy().to_string(),
        install_state: final_state,
        receipt_present: true,
        receipt: Some(receipt),
        local_digest_valid: true,
        trusted_provenance,
        metadata_verified: entry.metadata_verified,
        integrity_mode: entry.integrity_mode,
        provenance: if trusted_provenance {
            ModelProvenance::VerifiedTrusted
        } else {
            entry.provenance
        },
        metadata_status: if trusted_provenance {
            ModelMetadataStatus::Verified
        } else {
            entry.metadata_status
        },
        artifact_present: true,
        actual_size_bytes: Some(actual_size),
        actual_sha256: Some(actual_sha),
        interrupted_staging_present,
        interrupted_staging_dirs,
        can_delete: true,
        issues,
        notes,
    })
}

pub fn scan_managed_models_in_root(
    managed_root: &Path,
) -> Result<ManagedModelsScanReport, String> {
    let canon_root = validate_managed_models_root(managed_root, false)?;
    let root_exists = canon_root.is_dir();
    let mut issues = Vec::new();
    let mut orphaned_install_dirs = Vec::new();
    let mut interrupted_staging_dirs = Vec::new();
    let mut total_installed_bytes = 0u64;

    if root_exists {
        let installed_root = canon_root.join(INSTALLED_MODELS_SUBDIR);
        if let Ok(rd) = fs::read_dir(&installed_root) {
            for item in rd.flatten() {
                let p = item.path();
                let name = item.file_name().to_string_lossy().to_string();
                if name.starts_with(".backup.") {
                    orphaned_install_dirs.push(p.to_string_lossy().to_string());
                    continue;
                }
                if CATALOG_MODELS.iter().all(|m| m.id != name) {
                    orphaned_install_dirs.push(p.to_string_lossy().to_string());
                }
            }
        }
        let staging_root = canon_root.join(STAGING_MODELS_SUBDIR);
        if let Ok(rd) = fs::read_dir(&staging_root) {
            for item in rd.flatten() {
                interrupted_staging_dirs.push(item.path().to_string_lossy().to_string());
            }
        }
    }

    let mut models = Vec::with_capacity(CATALOG_MODELS.len());
    for entry in &CATALOG_MODELS {
        match inspect_model_in_root(&canon_root, entry.id) {
            Ok(insp) => {
                if let Some(sz) = insp.actual_size_bytes {
                    total_installed_bytes = total_installed_bytes.saturating_add(sz);
                }
                models.push(insp);
            }
            Err(err) => issues.push(format!("{}: {}", entry.id, err)),
        }
    }

    let available_disk_bytes = check_available_disk_space(&canon_root, 0)
        .map(|d| d.available_bytes)
        .unwrap_or(0);

    orphaned_install_dirs.sort();
    interrupted_staging_dirs.sort();

    Ok(ManagedModelsScanReport {
        managed_root: canon_root.to_string_lossy().to_string(),
        root_exists,
        available_disk_bytes,
        total_installed_bytes,
        models,
        orphaned_install_dirs,
        interrupted_staging_dirs,
        issues,
    })
}

/// Fail-closed deletion strictly inside canonical `<models_root>\installed\<model_id>\`.
/// Requires `confirmed: true`, an active cross-process lock, canonical containment, reparse-free
/// ancestors/tree, and a verified app-owned `.fpm_model_receipt.json` (never deleting untrusted paths).
pub fn delete_managed_model_in_root(
    managed_root: &Path,
    model_id: &str,
    confirmed: bool,
) -> Result<DeleteModelResult, String> {
    let entry = lookup_model_entry(model_id)?;
    delete_managed_model_with_entry_in_root(managed_root, entry, confirmed)
}

fn delete_managed_model_with_entry_in_root(
    managed_root: &Path,
    entry: &ModelCatalogEntry,
    confirmed: bool,
) -> Result<DeleteModelResult, String> {
    if !confirmed {
        return Err(
            "Explicit confirmation is required before deleting a managed AI model.".to_string(),
        );
    }

    validate_model_id(entry.id)?;
    let canon_root = validate_managed_models_root(managed_root, false)?;
    let _lock = ModelOperationLock::acquire(&canon_root, entry.id)?;

    let insp = inspect_model_with_entry_in_root(&canon_root, entry)?;
    if insp.install_state == ModelInstallState::NotInstalled
        || insp.install_state == ModelInstallState::PartialResumable
    {
        return Err(format!(
            "Managed model '{}' is not installed inside '{}'.",
            entry.id,
            canon_root.display()
        ));
    }
    if insp.install_state == ModelInstallState::Untrusted || !insp.can_delete {
        let reason = if insp.issues.is_empty() {
            "ownership or path safety check failed".to_string()
        } else {
            insp.issues.join(" ")
        };
        return Err(format!(
            "Refusing to delete untrusted model directory for '{}': {}",
            entry.id, reason
        ));
    }

    let target = ensure_inside_managed_models_root(&canon_root, Path::new(&insp.model_dir))?;
    let expected = canon_root.join(INSTALLED_MODELS_SUBDIR).join(entry.id);
    if !paths_equal_case_insensitive(&target, &expected) {
        return Err("Target deletion directory does not match canonical installed model path.".to_string());
    }
    check_existing_tree_reparse_free(&target)?;

    let freed_bytes = insp.actual_size_bytes.unwrap_or(0);
    remove_dir_no_follow(&target)?;

    Ok(DeleteModelResult {
        model_id: entry.id.to_string(),
        deleted: true,
        freed_bytes,
        message: format!(
            "Deleted managed model '{}' ({} bytes freed).",
            entry.id, freed_bytes
        ),
    })
}

pub fn discard_interrupted_staging_in_root(
    managed_root: &Path,
    model_id: &str,
    confirmed: bool,
) -> Result<CleanupStagingResult, String> {
    if !confirmed {
        return Err(
            "Explicit confirmation is required before discarding interrupted staging data."
                .to_string(),
        );
    }

    let entry = lookup_model_entry(model_id)?;
    let canon_root = validate_managed_models_root(managed_root, false)?;
    let _lock = ModelOperationLock::acquire(&canon_root, entry.id)?;

    let staging_root = canon_root.join(STAGING_MODELS_SUBDIR);
    if !staging_root.exists() {
        return Ok(CleanupStagingResult {
            model_id: entry.id.to_string(),
            removed_dirs: 0,
            message: format!("No interrupted staging directories found for '{}'.", entry.id),
        });
    }
    let root_meta = fs::symlink_metadata(&staging_root)
        .map_err(|e| format!("Failed inspecting staging root '{}': {}", staging_root.display(), e))?;
    if is_metadata_reparse_point(&root_meta) || !root_meta.is_dir() {
        return Err("Staging root is a symbolic link, junction, or non-directory.".to_string());
    }

    let dirs = find_staging_dirs_for_model(&staging_root, entry.id);
    let mut removed = 0usize;
    for dir_str in dirs {
        let dir_path = ensure_inside_managed_models_root(&canon_root, Path::new(&dir_str))?;
        remove_dir_no_follow(&dir_path)?;
        removed += 1;
    }

    Ok(CleanupStagingResult {
        model_id: entry.id.to_string(),
        removed_dirs: removed,
        message: format!(
            "Removed {} interrupted staging directory(s) for '{}'.",
            removed, entry.id
        ),
    })
}

pub fn get_managed_models_dir_info_in_root(
    managed_root: &Path,
) -> Result<ManagedModelsDirInfo, String> {
    let canon_root = validate_managed_models_root(managed_root, false)?;
    let root_exists = canon_root.is_dir();
    let installed_dir = canon_root.join(INSTALLED_MODELS_SUBDIR);
    let staging_dir = canon_root.join(STAGING_MODELS_SUBDIR);
    let disk = check_available_disk_space(&canon_root, MIN_REQUIRED_MODEL_FREE_DISK_BYTES)?;

    Ok(ManagedModelsDirInfo {
        managed_root: canon_root.to_string_lossy().to_string(),
        root_exists,
        installed_dir: installed_dir.to_string_lossy().to_string(),
        staging_dir: staging_dir.to_string_lossy().to_string(),
        available_disk_bytes: disk.available_bytes,
        total_disk_bytes: disk.total_bytes,
        min_required_free_bytes: MIN_REQUIRED_MODEL_FREE_DISK_BYTES,
    })
}

fn inspect_single_staging_dir(
    canon_root: &Path,
    dir_path: &Path,
) -> Result<InterruptedStagingEntry, String> {
    let valid_dir = ensure_inside_managed_models_root(canon_root, dir_path)?;
    check_existing_tree_reparse_free(&valid_dir)?;
    let dir_name = valid_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    let state_path = valid_dir.join(MODEL_STAGING_STATE_FILENAME);
    let state_raw =
        read_regular_file_bounded(&state_path, MAX_STAGING_STATE_BYTES, "staging state")?;
    let state: ModelStagingStateRecord =
        serde_json::from_str(state_raw.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("Invalid {}: {}", MODEL_STAGING_STATE_FILENAME, e))?;

    let entry = lookup_model_entry(&state.model_id)?;

    let resume_meta = read_resume_metadata(&valid_dir.join(MODEL_DOWNLOAD_RESUME_FILENAME)).ok();
    let part_path = valid_dir.join("payload.part");
    let partial_file_bytes = match fs::symlink_metadata(&part_path) {
        Ok(m) if !is_metadata_reparse_point(&m) && m.is_file() => m.len(),
        _ => 0,
    };
    let resumable = resume_meta.as_ref().is_some_and(|rm| {
        rm.model_id == entry.id
            && partial_file_bytes > 0
            && partial_file_bytes == rm.bytes_written
            && rm.supports_range != Some(false)
    });

    Ok(InterruptedStagingEntry {
        model_id: entry.id.to_string(),
        staging_dir_name: dir_name,
        operation: sanitize_model_log_text(&state.operation),
        pid: state.pid,
        bytes_written: state.bytes_written,
        partial_file_bytes,
        expected_size_bytes: resume_meta.map(|r| r.expected_size_bytes),
        resumable,
        created_at_unix: state.created_at_unix,
    })
}

pub fn inspect_interrupted_staging_in_root(
    managed_root: &Path,
    model_id: Option<&str>,
) -> Result<InterruptedModelStagingView, String> {
    let filter_entry = match model_id {
        Some(id) => Some(lookup_model_entry(id)?),
        None => None,
    };
    let canon_root = validate_managed_models_root(managed_root, false)?;
    let staging_root = canon_root.join(STAGING_MODELS_SUBDIR);

    let mut entries = Vec::new();
    let mut issues = Vec::new();
    let mut total_partial_bytes = 0u64;

    if staging_root.exists() {
        let root_meta = fs::symlink_metadata(&staging_root)
            .map_err(|e| format!("Failed inspecting staging root '{}': {}", staging_root.display(), e))?;
        if is_metadata_reparse_point(&root_meta) || !root_meta.is_dir() {
            return Err("Staging root is a symbolic link, junction, or non-directory.".to_string());
        }

        let candidate_dirs: Vec<PathBuf> = match filter_entry {
            Some(entry) => find_staging_dirs_for_model(&staging_root, entry.id)
                .into_iter()
                .map(PathBuf::from)
                .collect(),
            None => fs::read_dir(&staging_root)
                .map_err(|e| format!("Failed reading staging directory: {}", e))?
                .flatten()
                .filter_map(|item| {
                    let p = item.path();
                    let meta = fs::symlink_metadata(&p).ok()?;
                    if is_metadata_reparse_point(&meta) || !meta.is_dir() {
                        issues.push(format!(
                            "Skipped unsafe non-directory or reparse entry '{}' in staging root.",
                            item.file_name().to_string_lossy()
                        ));
                        return None;
                    }
                    Some(p)
                })
                .collect(),
        };

        for dir in candidate_dirs {
            match inspect_single_staging_dir(&canon_root, &dir) {
                Ok(item) => {
                    total_partial_bytes = total_partial_bytes.saturating_add(item.partial_file_bytes);
                    entries.push(item);
                }
                Err(e) => {
                    let name = dir
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    issues.push(format!("{}: {}", name, sanitize_model_log_text(&e)));
                }
            }
        }
    }

    entries.sort_by(|a, b| {
        a.model_id
            .cmp(&b.model_id)
            .then_with(|| a.staging_dir_name.cmp(&b.staging_dir_name))
    });

    Ok(InterruptedModelStagingView {
        managed_root: canon_root.to_string_lossy().to_string(),
        filter_model_id: filter_entry.map(|e| e.id.to_string()),
        entries,
        total_partial_bytes,
        issues,
    })
}

// =========================================================================
// Step 3: Streaming HTTPS Download Manager & Integrity Verification
// =========================================================================

pub type ModelProgressCb<'a> = &'a mut dyn FnMut(&str, u8, Option<u64>, Option<u64>, bool);
pub type ModelLogCb<'a> = &'a mut dyn FnMut(&str, &str);

#[derive(Debug, Clone)]
pub struct ModelDownloadConfig {
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub overall_timeout: Duration,
    pub max_artifact_size_bytes: u64,
    pub min_free_disk_margin_bytes: u64,
    pub max_redirects: usize,
    pub max_retries: usize,
    pub replace_existing_confirmed: bool,
    pub preserve_partial_on_cancel: bool,
    pub allowed_redirect_hosts: Vec<String>,
}

impl Default for ModelDownloadConfig {
    fn default() -> Self {
        Self {
            connect_timeout: DEFAULT_DOWNLOAD_CONNECT_TIMEOUT,
            read_timeout: DEFAULT_DOWNLOAD_READ_TIMEOUT,
            overall_timeout: DEFAULT_DOWNLOAD_OVERALL_TIMEOUT,
            max_artifact_size_bytes: DEFAULT_MAX_MODEL_ARTIFACT_BYTES,
            min_free_disk_margin_bytes: MIN_REQUIRED_MODEL_FREE_DISK_BYTES,
            max_redirects: DEFAULT_MAX_DOWNLOAD_REDIRECTS,
            max_retries: DEFAULT_MAX_DOWNLOAD_RETRIES,
            replace_existing_confirmed: false,
            preserve_partial_on_cancel: true,
            allowed_redirect_hosts: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelDownloadErrorKind {
    UnresolvedMetadata,
    ValidationRejected,
    LockContended,
    InsufficientDiskSpace,
    RedirectRejected,
    HttpError(u16),
    InvalidRangeResponse,
    NetworkError,
    SizeMismatch,
    IntegrityMismatch,
    Cancelled,
    TimedOut,
    PromotionFailed,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelDownloadError {
    pub kind: ModelDownloadErrorKind,
    pub message: String,
    pub partial_preserved: bool,
    pub staging_dir: Option<String>,
    pub bytes_written: u64,
}

impl ModelDownloadError {
    pub(crate) fn new(kind: ModelDownloadErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: sanitize_model_log_text(&message.into()),
            partial_preserved: false,
            staging_dir: None,
            bytes_written: 0,
        }
    }

    pub(crate) fn with_partial(
        mut self,
        preserved: bool,
        staging_dir: Option<String>,
        bytes_written: u64,
    ) -> Self {
        self.partial_preserved = preserved;
        self.staging_dir = staging_dir;
        self.bytes_written = bytes_written;
        self
    }
}

impl fmt::Display for ModelDownloadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ModelDownloadError {}

impl From<ModelDownloadError> for String {
    fn from(value: ModelDownloadError) -> Self {
        value.message
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelDownloadResult {
    pub model_id: String,
    pub inspection: ModelInspectionResult,
    pub bytes_downloaded_this_run: u64,
    pub resumed_from_offset: u64,
    pub total_bytes: u64,
    pub actual_sha256: String,
    pub used_range_resume: bool,
    pub restarted_due_to_validator_change: bool,
    pub restarted_due_to_range_ignored: bool,
    pub redirects_followed: usize,
    pub sanitized_source_url: String,
    pub supports_range_observed: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModelDownloadResumeMetadata {
    pub schema_version: u32,
    pub model_id: String,
    pub normalized_url: String,
    pub artifact_rel_path: String,
    pub expected_size_bytes: u64,
    pub expected_sha256: String,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub total_bytes: Option<u64>,
    pub bytes_written: u64,
    pub supports_range: Option<bool>,
    pub updated_at_unix: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ModelOperationDiagnostic {
    timestamp_unix: u64,
    operation: String,
    model_id: String,
    status: String,
    detail: String,
}

pub fn sanitize_model_url_for_log(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    let Some(after_scheme) = trimmed.strip_prefix("https://") else {
        return "[redacted-url]".to_string();
    };
    let no_frag = after_scheme.split('#').next().unwrap_or(after_scheme);
    let no_query = no_frag.split('?').next().unwrap_or(no_frag);
    let (authority, path) = match no_query.find('/') {
        Some(idx) => (&no_query[..idx], &no_query[idx..]),
        None => (no_query, "/"),
    };
    let host_only = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    if host_only.is_empty() || host_only.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return "[redacted-url]".to_string();
    }
    format!("https://{}{}", host_only.to_ascii_lowercase(), path)
}

pub fn sanitize_model_log_text(raw: &str) -> String {
    let mut cleaned = raw.to_string();
    if let Some(local_app) = std::env::var_os("LOCALAPPDATA") {
        let s = local_app.to_string_lossy().to_string();
        if !s.is_empty() {
            cleaned = cleaned.replace(&s, "%LOCALAPPDATA%");
        }
    }
    if let Some(user_profile) = std::env::var_os("USERPROFILE") {
        let s = user_profile.to_string_lossy().to_string();
        if !s.is_empty() {
            cleaned = cleaned.replace(&s, "%USERPROFILE%");
        }
    }

    // Strip query parameters from any URLs before passing through pip-style credential redaction.
    let mut stripped_queries = String::with_capacity(cleaned.len());
    let mut rest = cleaned.as_str();
    while let Some(q_idx) = rest.find('?') {
        let prefix = &rest[..q_idx];
        let is_url_context = prefix.contains("https://") || prefix.contains("http://");
        if is_url_context {
            stripped_queries.push_str(prefix);
            let after_q = &rest[q_idx + 1..];
            let end_idx = after_q
                .find([' ', '\t', '\r', '\n', '"', '\'', ')', ']'])
                .unwrap_or(after_q.len());
            stripped_queries.push_str("?[REDACTED]");
            rest = &after_q[end_idx..];
        } else {
            stripped_queries.push_str(&rest[..q_idx + 1]);
            rest = &rest[q_idx + 1..];
        }
    }
    stripped_queries.push_str(rest);

    let redacted = sanitize_pip_log_line(&stripped_queries);
    let normalized = sanitize_log_text(&redacted, 512);
    if normalized.chars().count() > 512 {
        let mut cut = 0usize;
        for (idx, _) in normalized.char_indices().take(509) {
            cut = idx;
        }
        format!("{}...", &normalized[..cut])
    } else {
        normalized
    }
}

fn emit_model_progress(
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

fn emit_model_log(cb: &mut Option<ModelLogCb<'_>>, level: &str, message: &str) {
    if let Some(f) = cb.as_deref_mut() {
        f(level, &sanitize_model_log_text(message));
    }
}

fn record_model_diagnostic(
    canon_root: &Path,
    operation: &str,
    model_id: &str,
    status: &str,
    detail: &str,
) {
    let logs_dir = canon_root.join(MODEL_LOGS_SUBDIR);
    if let Ok(meta) = fs::symlink_metadata(&logs_dir) {
        if is_metadata_reparse_point(&meta) || !meta.is_dir() {
            return;
        }
    } else if fs::create_dir_all(&logs_dir).is_err() {
        return;
    }

    let log_path = logs_dir.join(MODEL_LOG_FILENAME);
    if let Ok(meta) = fs::symlink_metadata(&log_path) {
        if is_metadata_reparse_point(&meta) || !meta.is_file() {
            return;
        }
        if meta.len() >= MAX_MODEL_DIAGNOSTIC_LOG_BYTES {
            let prev = logs_dir.join("model_operations.prev.jsonl");
            let _ = fs::remove_file(&prev);
            let _ = fs::rename(&log_path, &prev);
        }
    }

    let ev = ModelOperationDiagnostic {
        timestamp_unix: unix_now(),
        operation: operation.to_string(),
        model_id: model_id.to_string(),
        status: status.to_string(),
        detail: sanitize_model_log_text(detail),
    };
    if let Ok(line) = serde_json::to_string(&ev) {
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&log_path) {
            let _ = writeln!(f, "{}", line);
        }
    }
}

#[derive(Debug, Clone)]
struct ResolvedDownloadTarget {
    model_id: String,
    validated_url: ValidatedModelUrl,
    sanitized_url: String,
    allowed_hosts: Vec<String>,
    artifact_rel_path: String,
    expected_size_bytes: u64,
    expected_sha256: String,
}

fn validate_trusted_download_entry(
    entry: &ModelCatalogEntry,
    config: &ModelDownloadConfig,
) -> Result<ResolvedDownloadTarget, ModelDownloadError> {
    validate_model_id(entry.id)
        .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::ValidationRejected, e))?;

    if !entry.metadata_verified
        || entry.integrity_mode != IntegrityMode::VerifiedSha256
        || entry.availability != ModelAvailability::VerifiedSourceReady
    {
        return Err(ModelDownloadError::new(
            ModelDownloadErrorKind::UnresolvedMetadata,
            format!(
                "Remote download for '{}' is disabled: source URL, expected size, and expected SHA-256 metadata remain unresolved or unverified.",
                entry.id
            ),
        ));
    }

    let source = entry.source.as_ref().ok_or_else(|| {
        ModelDownloadError::new(
            ModelDownloadErrorKind::UnresolvedMetadata,
            format!("Model '{}' has no verified download source configured.", entry.id),
        )
    })?;

    let expected_size_bytes = entry.expected_size_bytes.filter(|&s| s > 0).ok_or_else(|| {
        ModelDownloadError::new(
            ModelDownloadErrorKind::UnresolvedMetadata,
            format!("Model '{}' is missing a valid non-zero expected byte size.", entry.id),
        )
    })?;

    if expected_size_bytes > config.max_artifact_size_bytes {
        return Err(ModelDownloadError::new(
            ModelDownloadErrorKind::SizeMismatch,
            format!(
                "Model '{}' expected size ({} bytes) exceeds maximum allowed artifact limit ({} bytes).",
                entry.id, expected_size_bytes, config.max_artifact_size_bytes
            ),
        ));
    }

    let raw_sha = entry.expected_sha256.ok_or_else(|| {
        ModelDownloadError::new(
            ModelDownloadErrorKind::UnresolvedMetadata,
            format!("Model '{}' is missing an expected SHA-256 checksum.", entry.id),
        )
    })?;
    let expected_sha256 = validate_sha256_hex(raw_sha)
        .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::ValidationRejected, e))?;

    let raw_filename = entry.artifact_filename.ok_or_else(|| {
        ModelDownloadError::new(
            ModelDownloadErrorKind::UnresolvedMetadata,
            format!("Model '{}' has no verified target artifact filename.", entry.id),
        )
    })?;
    let artifact_rel_path = validate_safe_relative_artifact_path(raw_filename)
        .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::ValidationRejected, e))?;

    let primary_host = source.host.trim().to_ascii_lowercase();
    if primary_host.is_empty() || is_disallowed_host_literal(&primary_host) {
        return Err(ModelDownloadError::new(
            ModelDownloadErrorKind::ValidationRejected,
            format!("Model '{}' declares an unsafe or empty source host.", entry.id),
        ));
    }

    let validated_url = validate_model_download_url(source.https_url, &[primary_host.as_str()])
        .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::ValidationRejected, e))?;

    let mut allowed_hosts = vec![validated_url.host.clone()];
    for extra in &config.allowed_redirect_hosts {
        let h = extra.trim().to_ascii_lowercase();
        if h.is_empty()
            || h.contains('*')
            || h.contains('/')
            || h.contains(':')
            || h.contains('@')
            || h.chars().any(|c| c.is_control() || c.is_whitespace())
            || is_disallowed_host_literal(&h)
        {
            return Err(ModelDownloadError::new(
                ModelDownloadErrorKind::ValidationRejected,
                format!("Invalid redirect allowlist host '{}'.", extra),
            ));
        }
        if !allowed_hosts.iter().any(|existing| existing == &h) {
            allowed_hosts.push(h);
        }
    }

    let sanitized_url = sanitize_model_url_for_log(&validated_url.normalized_url);

    Ok(ResolvedDownloadTarget {
        model_id: entry.id.to_string(),
        validated_url,
        sanitized_url,
        allowed_hosts,
        artifact_rel_path,
        expected_size_bytes,
        expected_sha256,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedContentRange {
    start: u64,
    end: u64,
    total: u64,
}

pub(crate) fn parse_strict_u64(raw: &str) -> Option<u64> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u64>().ok()
}

fn parse_content_range_header(raw: &str) -> Result<ParsedContentRange, String> {
    let trimmed = raw.trim();
    let Some(rest) = trimmed
        .strip_prefix("bytes ")
        .or_else(|| trimmed.strip_prefix("BYTES "))
        .or_else(|| {
            if trimmed.len() >= 6 && trimmed[..6].eq_ignore_ascii_case("bytes ") {
                Some(&trimmed[6..])
            } else {
                None
            }
        })
    else {
        return Err(format!(
            "Invalid Content-Range unit in '{}': expected 'bytes <start>-<end>/<total>'.",
            sanitize_model_log_text(trimmed)
        ));
    };

    let (range_part, total_part) = rest.trim().split_once('/').ok_or_else(|| {
        format!(
            "Malformed Content-Range header '{}' (missing '/').",
            sanitize_model_log_text(trimmed)
        )
    })?;

    let total = parse_strict_u64(total_part.trim()).ok_or_else(|| {
        format!(
            "Invalid or unknown total length in Content-Range '{}'.",
            sanitize_model_log_text(trimmed)
        )
    })?;

    let (start_part, end_part) = range_part.trim().split_once('-').ok_or_else(|| {
        format!(
            "Malformed byte range span in Content-Range '{}'.",
            sanitize_model_log_text(trimmed)
        )
    })?;

    let start = parse_strict_u64(start_part.trim()).ok_or_else(|| {
        format!(
            "Invalid start byte in Content-Range '{}'.",
            sanitize_model_log_text(trimmed)
        )
    })?;
    let end = parse_strict_u64(end_part.trim()).ok_or_else(|| {
        format!(
            "Invalid end byte in Content-Range '{}'.",
            sanitize_model_log_text(trimmed)
        )
    })?;

    if start > end || end >= total {
        return Err(format!(
            "Out-of-bounds byte span in Content-Range '{}' (start={}, end={}, total={}).",
            sanitize_model_log_text(trimmed),
            start,
            end,
            total
        ));
    }

    Ok(ParsedContentRange { start, end, total })
}

fn sanitize_header_validator(raw: Option<&str>) -> Option<String> {
    let val = raw?.trim();
    if val.is_empty()
        || val.len() > 512
        || val.chars().any(|c| c == '\r' || c == '\n' || c == '\0')
    {
        return None;
    }
    Some(val.to_string())
}

fn is_strong_etag(etag: &str) -> bool {
    let trimmed = etag.trim();
    !trimmed.is_empty()
        && !trimmed.starts_with("W/")
        && !trimmed.starts_with("w/")
        && sanitize_header_validator(Some(trimmed)).is_some()
}

pub(crate) struct OpenedHttpStream {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Box<dyn Read>,
}

impl OpenedHttpStream {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        let target = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(k, _)| k == &target)
            .map(|(_, v)| v.as_str())
    }
}

pub(crate) trait HttpStreamTransport {
    fn open_stream(
        &self,
        url: &ValidatedModelUrl,
        extra_headers: &[(String, String)],
        connect_timeout: Duration,
        read_timeout: Duration,
    ) -> Result<OpenedHttpStream, ModelDownloadError>;
}

#[link(name = "winhttp")]
extern "system" {
    fn WinHttpOpen(
        psz_agent_w: *const u16,
        dw_access_type: u32,
        psz_proxy_w: *const u16,
        psz_proxy_bypass_w: *const u16,
        dw_flags: u32,
    ) -> *mut c_void;
    fn WinHttpConnect(
        h_session: *mut c_void,
        pswz_server_name: *const u16,
        n_server_port: u16,
        dw_reserved: u32,
    ) -> *mut c_void;
    fn WinHttpOpenRequest(
        h_connect: *mut c_void,
        pwsz_verb: *const u16,
        pwsz_object_name: *const u16,
        pwsz_version: *const u16,
        pwsz_referrer: *const u16,
        ppwsz_accept_types: *const *const u16,
        dw_flags: u32,
    ) -> *mut c_void;
    fn WinHttpSetOption(
        h_internet: *mut c_void,
        dw_option: u32,
        lp_buffer: *const c_void,
        dw_buffer_length: u32,
    ) -> i32;
    fn WinHttpSetTimeouts(
        h_internet: *mut c_void,
        n_resolve_timeout: i32,
        n_connect_timeout: i32,
        n_send_timeout: i32,
        n_receive_timeout: i32,
    ) -> i32;
    fn WinHttpAddRequestHeaders(
        h_request: *mut c_void,
        lpsz_headers: *const u16,
        dw_headers_length: u32,
        dw_modifiers: u32,
    ) -> i32;
    fn WinHttpSendRequest(
        h_request: *mut c_void,
        lpsz_headers: *const u16,
        dw_headers_length: u32,
        lp_optional: *const c_void,
        dw_optional_length: u32,
        dw_total_length: u32,
        dw_context: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(h_request: *mut c_void, lp_reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        h_request: *mut c_void,
        dw_info_level: u32,
        pwsz_name: *const u16,
        lp_buffer: *mut c_void,
        lpdw_buffer_length: *mut u32,
        lpdw_index: *mut u32,
    ) -> i32;
    fn WinHttpReadData(
        h_request: *mut c_void,
        lp_buffer: *mut c_void,
        dw_number_of_bytes_to_read: u32,
        lpdw_number_of_bytes_read: *mut u32,
    ) -> i32;
    fn WinHttpCloseHandle(h_internet: *mut c_void) -> i32;
}

const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_OPTION_DISABLE_FEATURE: u32 = 63;
const WINHTTP_DISABLE_REDIRECTS: u32 = 0x0000_0002;
const WINHTTP_ADDREQ_FLAG_ADD: u32 = 0x2000_0000;
const WINHTTP_ADDREQ_FLAG_REPLACE: u32 = 0x8000_0000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_RAW_HEADERS_CRLF: u32 = 22;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
const ERROR_WINHTTP_TIMEOUT: i32 = 12002;

fn to_wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn duration_to_winhttp_ms(dur: Duration) -> i32 {
    let ms = dur.as_millis().clamp(1, i32::MAX as u128);
    ms as i32
}

fn map_winhttp_os_error(context: &str) -> ModelDownloadError {
    let err = std::io::Error::last_os_error();
    if err.raw_os_error() == Some(ERROR_WINHTTP_TIMEOUT) {
        ModelDownloadError::new(
            ModelDownloadErrorKind::TimedOut,
            format!("{} timed out.", context),
        )
    } else {
        ModelDownloadError::new(
            ModelDownloadErrorKind::NetworkError,
            format!("{} failed ({}).", context, err),
        )
    }
}

struct WinHttpHandleGuard(*mut c_void);

impl Drop for WinHttpHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

struct WinHttpStreamReader {
    // Field drop order matters: request -> connect -> session.
    h_req: WinHttpHandleGuard,
    _h_connect: WinHttpHandleGuard,
    _h_session: WinHttpHandleGuard,
}

impl Read for WinHttpStreamReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let to_read = buf.len().min(u32::MAX as usize) as u32;
        let mut bytes_read: u32 = 0;
        let ok = unsafe {
            WinHttpReadData(
                self.h_req.0,
                buf.as_mut_ptr().cast(),
                to_read,
                &mut bytes_read,
            )
        };
        if ok == 0 {
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() == Some(ERROR_WINHTTP_TIMEOUT) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "WinHTTP stream read timed out",
                ));
            }
            return Err(err);
        }
        Ok(bytes_read as usize)
    }
}

fn parse_raw_http_headers(raw_text: &str) -> Vec<(String, String)> {
    let mut headers = Vec::new();
    for line in raw_text.split("\r\n").skip(1) {
        if line.trim().is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if !key.is_empty() {
                headers.push((key, val));
            }
        }
    }
    headers
}

pub(crate) struct WinHttpStreamTransport;

impl HttpStreamTransport for WinHttpStreamTransport {
    fn open_stream(
        &self,
        url: &ValidatedModelUrl,
        extra_headers: &[(String, String)],
        connect_timeout: Duration,
        read_timeout: Duration,
    ) -> Result<OpenedHttpStream, ModelDownloadError> {
        if !url.normalized_url.starts_with("https://")
            || url.port != 443
            || is_disallowed_host_literal(&url.host)
        {
            return Err(ModelDownloadError::new(
                ModelDownloadErrorKind::ValidationRejected,
                "Production model transport strictly requires HTTPS on port 443 for approved public hosts.",
            ));
        }

        let after_scheme = url
            .normalized_url
            .strip_prefix("https://")
            .ok_or_else(|| {
                ModelDownloadError::new(
                    ModelDownloadErrorKind::ValidationRejected,
                    "Invalid HTTPS URL.",
                )
            })?;
        let object_path = match after_scheme.find('/') {
            Some(idx) => &after_scheme[idx..],
            None => "/",
        };

        unsafe {
            let agent = to_wide_z("FlexProductManager-CleanRoom/0.1.0");
            let h_session_ptr = WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                std::ptr::null(),
                std::ptr::null(),
                0,
            );
            if h_session_ptr.is_null() {
                return Err(map_winhttp_os_error("WinHttpOpen"));
            }
            let h_session = WinHttpHandleGuard(h_session_ptr);

            let connect_ms = duration_to_winhttp_ms(connect_timeout);
            let read_ms = duration_to_winhttp_ms(read_timeout);
            if WinHttpSetTimeouts(h_session.0, connect_ms, connect_ms, read_ms, read_ms) == 0 {
                return Err(map_winhttp_os_error("WinHttpSetTimeouts"));
            }

            let host_w = to_wide_z(&url.host);
            let h_connect_ptr = WinHttpConnect(h_session.0, host_w.as_ptr(), url.port, 0);
            if h_connect_ptr.is_null() {
                return Err(map_winhttp_os_error("WinHttpConnect"));
            }
            let h_connect = WinHttpHandleGuard(h_connect_ptr);

            let verb_w = to_wide_z("GET");
            let path_w = to_wide_z(object_path);
            let h_req_ptr = WinHttpOpenRequest(
                h_connect.0,
                verb_w.as_ptr(),
                path_w.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            );
            if h_req_ptr.is_null() {
                return Err(map_winhttp_os_error("WinHttpOpenRequest"));
            }
            let h_req = WinHttpHandleGuard(h_req_ptr);

            let disable_redirects = WINHTTP_DISABLE_REDIRECTS;
            if WinHttpSetOption(
                h_req.0,
                WINHTTP_OPTION_DISABLE_FEATURE,
                (&disable_redirects as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            ) == 0
            {
                return Err(map_winhttp_os_error("WinHttpSetOption(DISABLE_REDIRECTS)"));
            }

            let mut hdrs = String::from("Accept: application/octet-stream, */*\r\nAccept-Encoding: identity\r\n");
            for (k, v) in extra_headers {
                if k.chars().any(|c| c == '\r' || c == '\n' || c == '\0' || c == ':')
                    || v.chars().any(|c| c == '\r' || c == '\n' || c == '\0')
                {
                    return Err(ModelDownloadError::new(
                        ModelDownloadErrorKind::ValidationRejected,
                        "Request header contains invalid control characters.",
                    ));
                }
                hdrs.push_str(&format!("{}: {}\r\n", k, v));
            }
            let hdrs_w = to_wide_z(&hdrs);
            if WinHttpAddRequestHeaders(
                h_req.0,
                hdrs_w.as_ptr(),
                u32::MAX,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            ) == 0
            {
                return Err(map_winhttp_os_error("WinHttpAddRequestHeaders"));
            }

            if WinHttpSendRequest(h_req.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0 {
                return Err(map_winhttp_os_error("WinHttpSendRequest"));
            }
            if WinHttpReceiveResponse(h_req.0, std::ptr::null_mut()) == 0 {
                return Err(map_winhttp_os_error("WinHttpReceiveResponse"));
            }

            let mut status_code: u32 = 0;
            let mut status_size: u32 = std::mem::size_of::<u32>() as u32;
            if WinHttpQueryHeaders(
                h_req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                (&mut status_code as *mut u32).cast(),
                &mut status_size,
                std::ptr::null_mut(),
            ) == 0
            {
                return Err(map_winhttp_os_error("WinHttpQueryHeaders(status)"));
            }

            let mut raw_len_bytes: u32 = 0;
            let _ = WinHttpQueryHeaders(
                h_req.0,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                std::ptr::null(),
                std::ptr::null_mut(),
                &mut raw_len_bytes,
                std::ptr::null_mut(),
            );
            if raw_len_bytes == 0 || raw_len_bytes as usize > MAX_RESPONSE_HEADER_BYTES {
                return Err(ModelDownloadError::new(
                    ModelDownloadErrorKind::NetworkError,
                    "Response headers missing or exceeded maximum header safety bound.",
                ));
            }
            let wide_len = (raw_len_bytes as usize).div_ceil(2);
            let mut hdr_buf = vec![0u16; wide_len];
            if WinHttpQueryHeaders(
                h_req.0,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                std::ptr::null(),
                hdr_buf.as_mut_ptr().cast(),
                &mut raw_len_bytes,
                std::ptr::null_mut(),
            ) == 0
            {
                return Err(map_winhttp_os_error("WinHttpQueryHeaders(raw_headers)"));
            }
            let used_units = (raw_len_bytes as usize / 2).min(hdr_buf.len());
            let raw_text = String::from_utf16_lossy(&hdr_buf[..used_units]);
            let headers = parse_raw_http_headers(raw_text.trim_end_matches('\0'));

            Ok(OpenedHttpStream {
                status: status_code as u16,
                headers,
                body: Box::new(WinHttpStreamReader {
                    h_req,
                    _h_connect: h_connect,
                    _h_session: h_session,
                }),
            })
        }
    }
}

fn read_resume_metadata(path: &Path) -> Result<ModelDownloadResumeMetadata, String> {
    let raw = read_regular_file_bounded(path, MAX_RESUME_METADATA_BYTES, "download resume metadata")?;
    let clean = raw.trim_start_matches('\u{feff}');
    serde_json::from_str::<ModelDownloadResumeMetadata>(clean)
        .map_err(|e| format!("Invalid {}: {}", MODEL_DOWNLOAD_RESUME_FILENAME, e))
}

struct ResumeValidators<'a> {
    etag: Option<&'a str>,
    last_modified: Option<&'a str>,
    total_bytes: Option<u64>,
    supports_range: Option<bool>,
}

fn write_staging_and_resume_state(
    staging_dir: &Path,
    operation: &str,
    target: &ResolvedDownloadTarget,
    bytes_written: u64,
    validators: ResumeValidators<'_>,
) -> Result<(), String> {
    let now = unix_now();
    let staging_state = ModelStagingStateRecord {
        schema_version: MODEL_STAGING_SCHEMA_VERSION,
        model_id: target.model_id.clone(),
        operation: operation.to_string(),
        pid: std::process::id(),
        partial_rel_path: Some("payload.part".to_string()),
        bytes_written,
        interrupted_or_partial: true,
        created_at_unix: now,
    };
    let staging_json = serde_json::to_string_pretty(&staging_state)
        .map_err(|e| format!("Failed serializing staging state: {}", e))?;
    let staging_path = staging_dir.join(MODEL_STAGING_STATE_FILENAME);
    if let Ok(meta) = fs::symlink_metadata(&staging_path) {
        if is_metadata_reparse_point(&meta) || !meta.is_file() {
            return Err("Staging state file is a reparse point or non-file.".to_string());
        }
    }
    fs::write(&staging_path, staging_json)
        .map_err(|e| format!("Failed writing staging state: {}", e))?;

    let resume_state = ModelDownloadResumeMetadata {
        schema_version: MODEL_DOWNLOAD_RESUME_SCHEMA_VERSION,
        model_id: target.model_id.clone(),
        normalized_url: target.validated_url.normalized_url.clone(),
        artifact_rel_path: target.artifact_rel_path.clone(),
        expected_size_bytes: target.expected_size_bytes,
        expected_sha256: target.expected_sha256.clone(),
        etag: validators.etag.map(str::to_string),
        last_modified: validators.last_modified.map(str::to_string),
        total_bytes: validators.total_bytes,
        bytes_written,
        supports_range: validators.supports_range,
        updated_at_unix: now,
    };
    let resume_json = serde_json::to_string_pretty(&resume_state)
        .map_err(|e| format!("Failed serializing download resume state: {}", e))?;
    let resume_path = staging_dir.join(MODEL_DOWNLOAD_RESUME_FILENAME);
    if let Ok(meta) = fs::symlink_metadata(&resume_path) {
        if is_metadata_reparse_point(&meta) || !meta.is_file() {
            return Err("Download resume state file is a reparse point or non-file.".to_string());
        }
    }
    fs::write(&resume_path, resume_json)
        .map_err(|e| format!("Failed writing download resume state: {}", e))?;
    Ok(())
}

fn seed_sha256_from_partial_file(path: &Path, expected_len: u64) -> Result<Sha256, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("Failed inspecting partial file '{}': {}", path.display(), e))?;
    if is_metadata_reparse_point(&meta) || !meta.is_file() {
        return Err("Partial download file must be a regular non-reparse file.".to_string());
    }
    if meta.len() != expected_len {
        return Err(format!(
            "Partial download length mismatch: expected {} bytes, got {}.",
            expected_len,
            meta.len()
        ));
    }
    let f = File::open(path)
        .map_err(|e| format!("Failed opening partial file '{}': {}", path.display(), e))?;
    let mut reader = BufReader::with_capacity(DOWNLOAD_CHUNK_SIZE_BYTES, f);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; DOWNLOAD_CHUNK_SIZE_BYTES];
    let mut hashed = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Failed hashing existing partial file: {}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        hashed = hashed.saturating_add(n as u64);
    }
    if hashed != expected_len {
        return Err(format!(
            "Partial file read length mismatch: expected {}, read {}.",
            expected_len, hashed
        ));
    }
    Ok(hasher)
}

fn check_cancelled(flag: Option<&AtomicBool>) -> bool {
    flag.is_some_and(|f| f.load(Ordering::Acquire))
}

struct PreparedDownloadStaging {
    workspace: ModelStagingWorkspace,
    resume_offset: u64,
    resume_etag: Option<String>,
    resume_last_modified: Option<String>,
    resume_total_bytes: Option<u64>,
    supports_range_observed: Option<bool>,
}

fn select_or_prepare_download_staging(
    canon_root: &Path,
    entry: &ModelCatalogEntry,
    target: &ResolvedDownloadTarget,
    lock: &ModelOperationLock,
    min_free_margin: u64,
) -> Result<PreparedDownloadStaging, ModelDownloadError> {
    let staging_root = canon_root.join(STAGING_MODELS_SUBDIR);
    let existing_dirs = find_staging_dirs_for_model(&staging_root, entry.id);

    let mut chosen: Option<(PathBuf, u64, ModelDownloadResumeMetadata)> = None;
    let mut stale_dirs: Vec<PathBuf> = Vec::new();

    for dir_str in existing_dirs {
        let dir_path = PathBuf::from(&dir_str);
        if ensure_inside_managed_models_root(canon_root, &dir_path).is_err()
            || check_existing_tree_reparse_free(&dir_path).is_err()
        {
            return Err(ModelDownloadError::new(
                ModelDownloadErrorKind::ValidationRejected,
                format!(
                    "Existing staging directory for '{}' failed containment or reparse-point safety verification.",
                    entry.id
                ),
            ));
        }

        let resume_path = dir_path.join(MODEL_DOWNLOAD_RESUME_FILENAME);
        let part_path = dir_path.join("payload.part");
        let valid_resume = read_resume_metadata(&resume_path).ok().and_then(|meta| {
            if meta.schema_version != MODEL_DOWNLOAD_RESUME_SCHEMA_VERSION
                || meta.model_id != target.model_id
                || meta.normalized_url != target.validated_url.normalized_url
                || meta.artifact_rel_path != target.artifact_rel_path
                || meta.expected_size_bytes != target.expected_size_bytes
                || !meta
                    .expected_sha256
                    .eq_ignore_ascii_case(&target.expected_sha256)
            {
                return None;
            }
            let part_meta = fs::symlink_metadata(&part_path).ok()?;
            if is_metadata_reparse_point(&part_meta) || !part_meta.is_file() {
                return None;
            }
            let part_len = part_meta.len();
            if part_len == 0
                || part_len != meta.bytes_written
                || part_len > target.expected_size_bytes
            {
                return None;
            }
            Some((part_len, meta))
        });

        if let Some((part_len, meta)) = valid_resume {
            let replace = match &chosen {
                None => true,
                Some((_, best_len, best_meta)) => {
                    meta.updated_at_unix > best_meta.updated_at_unix
                        || (meta.updated_at_unix == best_meta.updated_at_unix
                            && part_len > *best_len)
                }
            };
            if replace {
                if let Some((prev_dir, _, _)) = chosen.take() {
                    stale_dirs.push(prev_dir);
                }
                chosen = Some((dir_path, part_len, meta));
            } else {
                stale_dirs.push(dir_path);
            }
        } else {
            stale_dirs.push(dir_path);
        }
    }

    for stale in stale_dirs {
        let _ = remove_dir_no_follow(&stale);
    }

    if let Some((dir_path, part_len, meta)) = chosen {
        let remaining = target.expected_size_bytes.saturating_sub(part_len);
        let required_disk = remaining.saturating_add(min_free_margin);
        let disk = check_available_disk_space(canon_root, required_disk).map_err(|e| {
            ModelDownloadError::new(ModelDownloadErrorKind::InsufficientDiskSpace, e)
                .with_partial(true, Some(dir_path.to_string_lossy().to_string()), part_len)
        })?;
        if !disk.sufficient {
            return Err(ModelDownloadError::new(
                ModelDownloadErrorKind::InsufficientDiskSpace,
                format!(
                    "Insufficient free disk space: {} bytes available, {} required.",
                    disk.available_bytes, disk.required_bytes
                ),
            )
            .with_partial(true, Some(dir_path.to_string_lossy().to_string()), part_len));
        }

        let workspace = ModelStagingWorkspace {
            canon_root: canon_root.to_path_buf(),
            model_id: entry.id.to_string(),
            staging_dir: dir_path,
            preserve_as_interrupted: false,
        };
        return Ok(PreparedDownloadStaging {
            workspace,
            resume_offset: part_len,
            resume_etag: meta.etag.filter(|e| is_strong_etag(e)),
            resume_last_modified: meta
                .last_modified
                .and_then(|lm| sanitize_header_validator(Some(&lm))),
            resume_total_bytes: meta.total_bytes,
            supports_range_observed: meta.supports_range,
        });
    }

    let required_disk = target
        .expected_size_bytes
        .saturating_add(min_free_margin);
    let workspace =
        prepare_model_staging_in_root(canon_root, entry.id, lock, Some(required_disk)).map_err(
            |e| {
                let kind = if e.to_ascii_lowercase().contains("insufficient free disk space") {
                    ModelDownloadErrorKind::InsufficientDiskSpace
                } else {
                    ModelDownloadErrorKind::ValidationRejected
                };
                ModelDownloadError::new(kind, e)
            },
        )?;

    Ok(PreparedDownloadStaging {
        workspace,
        resume_offset: 0,
        resume_etag: None,
        resume_last_modified: None,
        resume_total_bytes: None,
        supports_range_observed: None,
    })
}

fn truncate_partial_to_zero(
    part_path: &Path,
    staging_dir: &Path,
    target: &ResolvedDownloadTarget,
    supports_range: Option<bool>,
) -> Result<(), ModelDownloadError> {
    if let Ok(meta) = fs::symlink_metadata(part_path) {
        if is_metadata_reparse_point(&meta) || !meta.is_file() {
            return Err(ModelDownloadError::new(
                ModelDownloadErrorKind::ValidationRejected,
                "Partial staging file is a reparse point or non-file.",
            ));
        }
    }
    let f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(part_path)
        .map_err(|e| {
            ModelDownloadError::new(
                ModelDownloadErrorKind::NetworkError,
                format!("Failed resetting partial download file: {}", e),
            )
        })?;
    drop(f);
    write_staging_and_resume_state(
        staging_dir,
        "download_restarted",
        target,
        0,
        ResumeValidators {
            etag: None,
            last_modified: None,
            total_bytes: None,
            supports_range,
        },
    )
    .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::ValidationRejected, e))?;
    Ok(())
}

/// Production download entrypoint using the static allowlisted catalog (`CATALOG_MODELS`)
/// and native WinHTTP HTTPS-only transport. Fails closed when catalog metadata or
/// source/checksum provenance is unresolved.
pub fn download_managed_model_in_root(
    managed_root: &Path,
    model_id: &str,
    config: &ModelDownloadConfig,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<ModelProgressCb<'_>>,
    log_cb: Option<ModelLogCb<'_>>,
) -> Result<ModelDownloadResult, ModelDownloadError> {
    let entry = lookup_model_entry(model_id)
        .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::ValidationRejected, e))?;
    let transport = WinHttpStreamTransport;
    download_model_with_entry_and_transport_in_root(
        managed_root,
        entry,
        config,
        &transport,
        cancel_flag,
        progress_cb,
        log_cb,
    )
}

pub fn download_managed_model(
    model_id: &str,
    config: &ModelDownloadConfig,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<ModelProgressCb<'_>>,
    log_cb: Option<ModelLogCb<'_>>,
) -> Result<ModelDownloadResult, ModelDownloadError> {
    let root = default_managed_models_root()
        .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::ValidationRejected, e))?;
    download_managed_model_in_root(&root, model_id, config, cancel_flag, progress_cb, log_cb)
}

fn download_model_with_entry_and_transport_in_root(
    managed_root: &Path,
    entry: &ModelCatalogEntry,
    config: &ModelDownloadConfig,
    transport: &dyn HttpStreamTransport,
    cancel_flag: Option<&AtomicBool>,
    mut progress_cb: Option<ModelProgressCb<'_>>,
    mut log_cb: Option<ModelLogCb<'_>>,
) -> Result<ModelDownloadResult, ModelDownloadError> {
    let target = validate_trusted_download_entry(entry, config)?;

    if check_cancelled(cancel_flag) {
        emit_model_progress(&mut progress_cb, "Download cancelled", 0, Some(0), Some(target.expected_size_bytes), true);
        return Err(ModelDownloadError::new(
            ModelDownloadErrorKind::Cancelled,
            format!("Download of '{}' was cancelled before starting.", target.model_id),
        ));
    }

    let canon_root = validate_managed_models_root(managed_root, true)
        .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::ValidationRejected, e))?;

    let lock = ModelOperationLock::acquire(&canon_root, &target.model_id)
        .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::LockContended, e))?;

    if !config.replace_existing_confirmed {
        let existing_dir = canon_root.join(INSTALLED_MODELS_SUBDIR).join(&target.model_id);
        if fs::symlink_metadata(&existing_dir).is_ok() {
            return Err(ModelDownloadError::new(
                ModelDownloadErrorKind::PromotionFailed,
                format!(
                    "Model '{}' is already installed; explicit replacement confirmation is required before overwriting.",
                    target.model_id
                ),
            ));
        }
    }

    emit_model_progress(
        &mut progress_cb,
        "Preparing model staging workspace",
        1,
        Some(0),
        Some(target.expected_size_bytes),
        false,
    );

    let PreparedDownloadStaging {
        workspace: mut staging,
        mut resume_offset,
        mut resume_etag,
        mut resume_last_modified,
        mut resume_total_bytes,
        mut supports_range_observed,
    } = select_or_prepare_download_staging(
        &canon_root,
        entry,
        &target,
        &lock,
        config.min_free_disk_margin_bytes,
    )?;

    let part_path = staging.staging_dir.join("payload.part");
    let staging_dir_str = staging.staging_dir.to_string_lossy().to_string();
    let initial_resume_offset = resume_offset;

    emit_model_log(
        &mut log_cb,
        "info",
        &format!(
            "Starting model '{}' download from {} (expected {} bytes, resume_offset={}).",
            target.model_id, target.sanitized_url, target.expected_size_bytes, resume_offset
        ),
    );

    let mut bytes_downloaded_this_run = 0u64;
    let mut used_range_resume = false;
    let mut restarted_due_to_validator_change = false;
    let mut restarted_due_to_range_ignored = false;
    let mut redirects_followed = 0usize;
    let mut actual_sha256: Option<String> = None;

    // If an interrupted staging already contains the exact expected byte count, verify its hash
    // directly before making any network request.
    if resume_offset == target.expected_size_bytes {
        let existing_hash = compute_file_sha256(&part_path)
            .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::IntegrityMismatch, e))?;
        if existing_hash.eq_ignore_ascii_case(&target.expected_sha256) {
            actual_sha256 = Some(existing_hash);
        } else {
            truncate_partial_to_zero(
                &part_path,
                &staging.staging_dir,
                &target,
                supports_range_observed,
            )?;
            resume_offset = 0;
            resume_etag = None;
            resume_last_modified = None;
            resume_total_bytes = None;
        }
    }

    let deadline = Instant::now() + config.overall_timeout;
    let allowed_host_refs: Vec<&str> = target.allowed_hosts.iter().map(String::as_str).collect();
    let mut did_restart_from_zero = false;
    let mut retries_used = 0usize;

    if actual_sha256.is_none() {
        loop {
            if check_cancelled(cancel_flag) {
                let preserved = config.preserve_partial_on_cancel && resume_offset > 0;
                if preserved {
                    let _ = write_staging_and_resume_state(
                        &staging.staging_dir,
                        "download_cancelled",
                        &target,
                        resume_offset,
                        ResumeValidators {
                            etag: resume_etag.as_deref(),
                            last_modified: resume_last_modified.as_deref(),
                            total_bytes: resume_total_bytes,
                            supports_range: supports_range_observed,
                        },
                    );
                    staging.preserve_interrupted_state();
                }
                emit_model_progress(
                    &mut progress_cb,
                    "Download cancelled",
                    100,
                    Some(resume_offset),
                    Some(target.expected_size_bytes),
                    true,
                );
                record_model_diagnostic(
                    &canon_root,
                    "download",
                    &target.model_id,
                    "cancelled",
                    "Download cancelled by caller.",
                );
                return Err(ModelDownloadError::new(
                    ModelDownloadErrorKind::Cancelled,
                    format!("Download of '{}' was cancelled.", target.model_id),
                )
                .with_partial(preserved, Some(staging_dir_str), resume_offset));
            }

            let now = Instant::now();
            if now >= deadline {
                let preserved = resume_offset > 0;
                if preserved {
                    let _ = write_staging_and_resume_state(
                        &staging.staging_dir,
                        "download_timed_out",
                        &target,
                        resume_offset,
                        ResumeValidators {
                            etag: resume_etag.as_deref(),
                            last_modified: resume_last_modified.as_deref(),
                            total_bytes: resume_total_bytes,
                            supports_range: supports_range_observed,
                        },
                    );
                    staging.preserve_interrupted_state();
                }
                emit_model_progress(
                    &mut progress_cb,
                    "Download timed out",
                    100,
                    Some(resume_offset),
                    Some(target.expected_size_bytes),
                    true,
                );
                record_model_diagnostic(
                    &canon_root,
                    "download",
                    &target.model_id,
                    "timed_out",
                    "Overall download timeout exceeded.",
                );
                return Err(ModelDownloadError::new(
                    ModelDownloadErrorKind::TimedOut,
                    format!("Download of '{}' exceeded overall timeout.", target.model_id),
                )
                .with_partial(preserved, Some(staging_dir_str), resume_offset));
            }

            // Follow redirects manually, validating every hop with `validate_redirect_target`.
            let mut current_url = target.validated_url.clone();
            let mut hops_this_attempt = 0usize;
            let opened: Option<OpenedHttpStream> = loop {
                if check_cancelled(cancel_flag) {
                    let preserved = config.preserve_partial_on_cancel && resume_offset > 0;
                    if preserved {
                        let _ = write_staging_and_resume_state(
                            &staging.staging_dir,
                            "download_cancelled",
                            &target,
                            resume_offset,
                            ResumeValidators {
                                etag: resume_etag.as_deref(),
                                last_modified: resume_last_modified.as_deref(),
                                total_bytes: resume_total_bytes,
                                supports_range: supports_range_observed,
                            },
                        );
                        staging.preserve_interrupted_state();
                    }
                    emit_model_progress(
                        &mut progress_cb,
                        "Download cancelled",
                        100,
                        Some(resume_offset),
                        Some(target.expected_size_bytes),
                        true,
                    );
                    return Err(ModelDownloadError::new(
                        ModelDownloadErrorKind::Cancelled,
                        format!("Download of '{}' was cancelled.", target.model_id),
                    )
                    .with_partial(preserved, Some(staging_dir_str), resume_offset));
                }

                let remaining_overall = deadline.saturating_duration_since(Instant::now());
                if remaining_overall.is_zero() {
                    let preserved = resume_offset > 0;
                    if preserved {
                        staging.preserve_interrupted_state();
                    }
                    return Err(ModelDownloadError::new(
                        ModelDownloadErrorKind::TimedOut,
                        format!("Download of '{}' exceeded overall timeout.", target.model_id),
                    )
                    .with_partial(preserved, Some(staging_dir_str), resume_offset));
                }

                let mut req_headers = Vec::new();
                if resume_offset > 0 {
                    req_headers.push((
                        "Range".to_string(),
                        format!("bytes={}-", resume_offset),
                    ));
                    if let Some(ref etag) = resume_etag {
                        req_headers.push(("If-Range".to_string(), etag.clone()));
                    } else if let Some(ref lm) = resume_last_modified {
                        req_headers.push(("If-Range".to_string(), lm.clone()));
                    }
                }

                let eff_connect = config.connect_timeout.min(remaining_overall);
                let eff_read = config.read_timeout.min(remaining_overall);

                emit_model_progress(
                    &mut progress_cb,
                    if resume_offset > 0 {
                        "Resuming partial model download"
                    } else {
                        "Connecting to model download host"
                    },
                    ((resume_offset.saturating_mul(95)) / target.expected_size_bytes)
                        .clamp(2, 95) as u8,
                    Some(resume_offset),
                    Some(target.expected_size_bytes),
                    false,
                );

                let stream = match transport.open_stream(
                    &current_url,
                    &req_headers,
                    eff_connect,
                    eff_read,
                ) {
                    Ok(s) => s,
                    Err(err) => {
                        let retryable = matches!(
                            err.kind,
                            ModelDownloadErrorKind::NetworkError | ModelDownloadErrorKind::TimedOut
                        );
                        if retryable
                            && retries_used < config.max_retries
                            && Instant::now() < deadline
                            && !check_cancelled(cancel_flag)
                        {
                            retries_used += 1;
                            emit_model_log(
                                &mut log_cb,
                                "warn",
                                &format!(
                                    "Transient transfer error for '{}' (retry {}/{}): {}",
                                    target.model_id, retries_used, config.max_retries, err.message
                                ),
                            );
                            break None;
                        }
                        let preserved = resume_offset > 0;
                        if preserved {
                            let _ = write_staging_and_resume_state(
                                &staging.staging_dir,
                                "download_interrupted",
                                &target,
                                resume_offset,
                                ResumeValidators {
                                    etag: resume_etag.as_deref(),
                                    last_modified: resume_last_modified.as_deref(),
                                    total_bytes: resume_total_bytes,
                                    supports_range: supports_range_observed,
                                },
                            );
                            staging.preserve_interrupted_state();
                        }
                        return Err(err.with_partial(
                            preserved,
                            Some(staging_dir_str),
                            resume_offset,
                        ));
                    }
                };

                match stream.status {
                    301 | 302 | 303 | 307 | 308 => {
                        if hops_this_attempt >= config.max_redirects {
                            let preserved = resume_offset > 0;
                            if preserved {
                                staging.preserve_interrupted_state();
                            }
                            return Err(ModelDownloadError::new(
                                ModelDownloadErrorKind::RedirectRejected,
                                format!(
                                    "Download of '{}' exceeded maximum redirect limit ({}).",
                                    target.model_id, config.max_redirects
                                ),
                            )
                            .with_partial(
                                preserved,
                                Some(staging_dir_str),
                                resume_offset,
                            ));
                        }
                        let location = stream
                            .header("location")
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| {
                                ModelDownloadError::new(
                                    ModelDownloadErrorKind::RedirectRejected,
                                    format!(
                                        "HTTP {} redirect missing Location header.",
                                        stream.status
                                    ),
                                )
                            })?;
                        let next_url = validate_redirect_target(location, &allowed_host_refs)
                            .map_err(|e| {
                                ModelDownloadError::new(
                                    ModelDownloadErrorKind::RedirectRejected,
                                    format!("Redirect rejected: {}", e),
                                )
                            })?;
                        emit_model_log(
                            &mut log_cb,
                            "info",
                            &format!(
                                "Validated redirect hop {} for '{}' to {}.",
                                hops_this_attempt + 1,
                                target.model_id,
                                sanitize_model_url_for_log(&next_url.normalized_url)
                            ),
                        );
                        current_url = next_url;
                        hops_this_attempt += 1;
                        redirects_followed += 1;
                    }
                    _ => break Some(stream),
                }
            };

            let mut stream = match opened {
                None => continue,
                Some(s) => s,
            };

            if let Some(enc) = stream.header("content-encoding") {
                let enc_trim = enc.trim();
                if !enc_trim.is_empty() && !enc_trim.eq_ignore_ascii_case("identity") {
                    return Err(ModelDownloadError::new(
                        ModelDownloadErrorKind::ValidationRejected,
                        format!(
                            "Unsupported Content-Encoding '{}' for binary model transfer.",
                            sanitize_model_log_text(enc_trim)
                        ),
                    ));
                }
            }

            let resp_raw_etag = sanitize_header_validator(stream.header("etag"));
            let resp_strong_etag = resp_raw_etag.as_deref().filter(|e| is_strong_etag(e)).map(str::to_string);
            let resp_weak_etag = resp_raw_etag.as_deref().is_some_and(|e| !is_strong_etag(e));
            let resp_last_modified = sanitize_header_validator(stream.header("last-modified"));
            let declared_content_length: Option<u64> = match stream.header("content-length") {
                Some(raw_cl) => {
                    let parsed = parse_strict_u64(raw_cl.trim()).ok_or_else(|| {
                        ModelDownloadError::new(
                            ModelDownloadErrorKind::SizeMismatch,
                            format!(
                                "Invalid Content-Length header '{}'.",
                                sanitize_model_log_text(raw_cl)
                            ),
                        )
                    })?;
                    Some(parsed)
                }
                None => None,
            };

            let mut active_offset = resume_offset;

            match stream.status {
                206 => {
                    if active_offset == 0 {
                        return Err(ModelDownloadError::new(
                            ModelDownloadErrorKind::InvalidRangeResponse,
                            "Server returned unexpected 206 Partial Content for a non-range request.",
                        ));
                    }

                    let raw_cr = stream.header("content-range").ok_or_else(|| {
                        ModelDownloadError::new(
                            ModelDownloadErrorKind::InvalidRangeResponse,
                            "Server returned 206 Partial Content without a Content-Range header.",
                        )
                    })?;
                    let cr = parse_content_range_header(raw_cr).map_err(|e| {
                        ModelDownloadError::new(ModelDownloadErrorKind::InvalidRangeResponse, e)
                    })?;

                    if cr.start != active_offset {
                        return Err(ModelDownloadError::new(
                            ModelDownloadErrorKind::InvalidRangeResponse,
                            format!(
                                "Invalid Content-Range start offset: requested {}, server sent {}.",
                                active_offset, cr.start
                            ),
                        ));
                    }

                    let range_len = cr
                        .end
                        .checked_sub(cr.start)
                        .and_then(|d| d.checked_add(1))
                        .ok_or_else(|| {
                            ModelDownloadError::new(
                                ModelDownloadErrorKind::InvalidRangeResponse,
                                "Overflow computing Content-Range span.",
                            )
                        })?;

                    if let Some(cl) = declared_content_length {
                        if cl != range_len {
                            return Err(ModelDownloadError::new(
                                ModelDownloadErrorKind::InvalidRangeResponse,
                                format!(
                                    "206 Content-Length ({}) does not match Content-Range span ({} bytes).",
                                    cl, range_len
                                ),
                            ));
                        }
                    }

                    let etag_changed = match (&resume_etag, &resp_strong_etag, resp_weak_etag) {
                        (_, _, true) => true,
                        (Some(prev), Some(curr), false) => prev != curr,
                        (Some(_), None, false) => true,
                        (None, _, false) => false,
                    };
                    let lm_changed = match (&resume_last_modified, &resp_last_modified) {
                        (Some(prev), Some(curr)) => prev != curr,
                        (Some(_), None) if resume_etag.is_none() => true,
                        _ => false,
                    };
                    let total_changed = resume_total_bytes.is_some_and(|prev| prev != cr.total);

                    if etag_changed || lm_changed || total_changed {
                        if did_restart_from_zero {
                            return Err(ModelDownloadError::new(
                                ModelDownloadErrorKind::InvalidRangeResponse,
                                "Remote representation validator changed repeatedly; aborting unsafe resume.",
                            ));
                        }
                        emit_model_log(
                            &mut log_cb,
                            "warn",
                            &format!(
                                "Remote validator changed for '{}'; discarding partial file and restarting from byte 0.",
                                target.model_id
                            ),
                        );
                        drop(stream);
                        truncate_partial_to_zero(
                            &part_path,
                            &staging.staging_dir,
                            &target,
                            supports_range_observed,
                        )?;
                        resume_offset = 0;
                        resume_etag = None;
                        resume_last_modified = None;
                        resume_total_bytes = None;
                        did_restart_from_zero = true;
                        restarted_due_to_validator_change = true;
                        continue;
                    }

                    if cr.total > config.max_artifact_size_bytes
                        || cr.total != target.expected_size_bytes
                    {
                        return Err(ModelDownloadError::new(
                            ModelDownloadErrorKind::SizeMismatch,
                            format!(
                                "Remote 206 total length ({} bytes) does not match expected size ({} bytes).",
                                cr.total, target.expected_size_bytes
                            ),
                        ));
                    }

                    if let Some(new_etag) = resp_strong_etag.clone() {
                        resume_etag = Some(new_etag);
                    }
                    if let Some(new_lm) = resp_last_modified.clone() {
                        resume_last_modified = Some(new_lm);
                    }
                    resume_total_bytes = Some(cr.total);
                    supports_range_observed = Some(true);
                    used_range_resume = true;
                }
                200 => {
                    if let Some(cl) = declared_content_length {
                        if cl > config.max_artifact_size_bytes || cl != target.expected_size_bytes {
                            return Err(ModelDownloadError::new(
                                ModelDownloadErrorKind::SizeMismatch,
                                format!(
                                    "Server Content-Length ({} bytes) does not match expected model size ({} bytes).",
                                    cl, target.expected_size_bytes
                                ),
                            ));
                        }
                    }

                    if active_offset > 0 {
                        let sent_if_range =
                            resume_etag.is_some() || resume_last_modified.is_some();
                        let validators_changed = resume_etag
                            .as_ref()
                            .is_some_and(|prev| resp_strong_etag.as_ref() != Some(prev))
                            || resume_last_modified
                                .as_ref()
                                .is_some_and(|prev| resp_last_modified.as_ref() != Some(prev));
                        if sent_if_range && validators_changed {
                            restarted_due_to_validator_change = true;
                        } else {
                            restarted_due_to_range_ignored = true;
                            supports_range_observed = Some(false);
                        }
                        emit_model_log(
                            &mut log_cb,
                            "warn",
                            &format!(
                                "Server returned 200 OK instead of 206 for '{}'; truncating partial file and restarting from byte 0.",
                                target.model_id
                            ),
                        );
                        truncate_partial_to_zero(
                            &part_path,
                            &staging.staging_dir,
                            &target,
                            supports_range_observed,
                        )?;
                        active_offset = 0;
                        did_restart_from_zero = true;
                    } else if let Some(accept_ranges) = stream.header("accept-ranges") {
                        if accept_ranges.trim().eq_ignore_ascii_case("bytes") && !resp_weak_etag {
                            supports_range_observed = Some(true);
                        } else if accept_ranges.trim().eq_ignore_ascii_case("none") {
                            supports_range_observed = Some(false);
                        }
                    }

                    resume_etag = if resp_weak_etag { None } else { resp_strong_etag };
                    resume_last_modified = resp_last_modified;
                    resume_total_bytes = declared_content_length;
                }
                416 if active_offset > 0 && !did_restart_from_zero => {
                    drop(stream);
                    truncate_partial_to_zero(
                        &part_path,
                        &staging.staging_dir,
                        &target,
                        supports_range_observed,
                    )?;
                    resume_offset = 0;
                    resume_etag = None;
                    resume_last_modified = None;
                    resume_total_bytes = None;
                    did_restart_from_zero = true;
                    continue;
                }
                other => {
                    let preserved = active_offset > 0;
                    if preserved {
                        staging.preserve_interrupted_state();
                    }
                    return Err(ModelDownloadError::new(
                        ModelDownloadErrorKind::HttpError(other),
                        format!(
                            "Model download failed with unexpected HTTP status {}.",
                            other
                        ),
                    )
                    .with_partial(preserved, Some(staging_dir_str), active_offset));
                }
            }

            // Re-verify disk space for the remaining bytes before writing to disk.
            let remaining_needed = target.expected_size_bytes.saturating_sub(active_offset);
            let req_disk = remaining_needed.saturating_add(config.min_free_disk_margin_bytes);
            let disk = check_available_disk_space(&canon_root, req_disk).map_err(|e| {
                ModelDownloadError::new(ModelDownloadErrorKind::InsufficientDiskSpace, e)
            })?;
            if !disk.sufficient {
                let preserved = active_offset > 0;
                if preserved {
                    staging.preserve_interrupted_state();
                }
                return Err(ModelDownloadError::new(
                    ModelDownloadErrorKind::InsufficientDiskSpace,
                    format!(
                        "Insufficient free disk space: {} bytes available, {} required.",
                        disk.available_bytes, disk.required_bytes
                    ),
                )
                .with_partial(preserved, Some(staging_dir_str), active_offset));
            }

            let mut hasher = if active_offset > 0 {
                seed_sha256_from_partial_file(&part_path, active_offset).map_err(|e| {
                    ModelDownloadError::new(ModelDownloadErrorKind::ValidationRejected, e)
                })?
            } else {
                Sha256::new()
            };

            let mut out_file = if active_offset > 0 {
                let mut f = OpenOptions::new()
                    .write(true)
                    .open(&part_path)
                    .map_err(|e| {
                        ModelDownloadError::new(
                            ModelDownloadErrorKind::NetworkError,
                            format!("Failed opening partial file for resume: {}", e),
                        )
                    })?;
                f.set_len(active_offset).map_err(|e| {
                    ModelDownloadError::new(
                        ModelDownloadErrorKind::NetworkError,
                        format!("Failed preparing partial file length: {}", e),
                    )
                })?;
                f.seek(SeekFrom::Start(active_offset)).map_err(|e| {
                    ModelDownloadError::new(
                        ModelDownloadErrorKind::NetworkError,
                        format!("Failed seeking partial file offset: {}", e),
                    )
                })?;
                f
            } else {
                OpenOptions::new()
                    .create(true)
                    .write(true)
                    .truncate(true)
                    .open(&part_path)
                    .map_err(|e| {
                        ModelDownloadError::new(
                            ModelDownloadErrorKind::NetworkError,
                            format!("Failed creating staged partial file: {}", e),
                        )
                    })?
            };

            write_staging_and_resume_state(
                &staging.staging_dir,
                "downloading",
                &target,
                active_offset,
                ResumeValidators {
                    etag: resume_etag.as_deref(),
                    last_modified: resume_last_modified.as_deref(),
                    total_bytes: resume_total_bytes,
                    supports_range: supports_range_observed,
                },
            )
            .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::ValidationRejected, e))?;

            let max_allowed_bytes = config
                .max_artifact_size_bytes
                .min(target.expected_size_bytes);
            let mut bytes_written_total = active_offset;
            let mut bytes_received_this_response = 0u64;
            let mut last_persisted_bytes = active_offset;
            let mut buf = [0u8; DOWNLOAD_CHUNK_SIZE_BYTES];

            let stream_outcome: Result<(), ModelDownloadError> = loop {
                if check_cancelled(cancel_flag) {
                    break Err(ModelDownloadError::new(
                        ModelDownloadErrorKind::Cancelled,
                        format!("Download of '{}' was cancelled.", target.model_id),
                    ));
                }
                if Instant::now() >= deadline {
                    break Err(ModelDownloadError::new(
                        ModelDownloadErrorKind::TimedOut,
                        format!("Download of '{}' exceeded overall timeout.", target.model_id),
                    ));
                }

                match stream.body.read(&mut buf) {
                    Ok(0) => break Ok(()),
                    Ok(n) => {
                        if check_cancelled(cancel_flag) {
                            break Err(ModelDownloadError::new(
                                ModelDownloadErrorKind::Cancelled,
                                format!("Download of '{}' was cancelled.", target.model_id),
                            ));
                        }
                        if Instant::now() >= deadline {
                            break Err(ModelDownloadError::new(
                                ModelDownloadErrorKind::TimedOut,
                                format!("Download of '{}' exceeded overall timeout.", target.model_id),
                            ));
                        }

                        let next_total = bytes_written_total.saturating_add(n as u64);
                        if next_total > max_allowed_bytes {
                            break Err(ModelDownloadError::new(
                                ModelDownloadErrorKind::SizeMismatch,
                                format!(
                                    "Received bytes ({}) exceeded expected/maximum artifact size ({} bytes).",
                                    next_total, max_allowed_bytes
                                ),
                            ));
                        }

                        if let Err(e) = out_file.write_all(&buf[..n]) {
                            break Err(ModelDownloadError::new(
                                ModelDownloadErrorKind::NetworkError,
                                format!("Failed writing model chunk to staging: {}", e),
                            ));
                        }
                        hasher.update(&buf[..n]);
                        bytes_written_total = next_total;
                        bytes_received_this_response =
                            bytes_received_this_response.saturating_add(n as u64);
                        bytes_downloaded_this_run =
                            bytes_downloaded_this_run.saturating_add(n as u64);

                        if bytes_written_total.saturating_sub(last_persisted_bytes) >= 256 * 1024 {
                            let _ = out_file.flush();
                            let _ = write_staging_and_resume_state(
                                &staging.staging_dir,
                                "downloading",
                                &target,
                                bytes_written_total,
                                ResumeValidators {
                                    etag: resume_etag.as_deref(),
                                    last_modified: resume_last_modified.as_deref(),
                                    total_bytes: resume_total_bytes,
                                    supports_range: supports_range_observed,
                                },
                            );
                            last_persisted_bytes = bytes_written_total;
                        }

                        let pct = ((bytes_written_total.saturating_mul(95))
                            / target.expected_size_bytes)
                            .clamp(2, 95) as u8;
                        emit_model_progress(
                            &mut progress_cb,
                            "Downloading model artifact",
                            pct,
                            Some(bytes_written_total),
                            Some(target.expected_size_bytes),
                            false,
                        );
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
                        break Err(ModelDownloadError::new(
                            ModelDownloadErrorKind::TimedOut,
                            format!("Download stream read timed out: {}", e),
                        ));
                    }
                    Err(e) => {
                        break Err(ModelDownloadError::new(
                            ModelDownloadErrorKind::NetworkError,
                            format!("Download stream read failed: {}", e),
                        ));
                    }
                }
            };

            let _ = out_file.flush();
            let _ = out_file.sync_all();
            drop(out_file);

            if let Err(err) = stream_outcome {
                match err.kind {
                    ModelDownloadErrorKind::Cancelled => {
                        let preserved = config.preserve_partial_on_cancel && bytes_written_total > 0;
                        if preserved {
                            let _ = write_staging_and_resume_state(
                                &staging.staging_dir,
                                "download_cancelled",
                                &target,
                                bytes_written_total,
                                ResumeValidators {
                                    etag: resume_etag.as_deref(),
                                    last_modified: resume_last_modified.as_deref(),
                                    total_bytes: resume_total_bytes,
                                    supports_range: supports_range_observed,
                                },
                            );
                            staging.preserve_interrupted_state();
                        }
                        emit_model_progress(
                            &mut progress_cb,
                            "Download cancelled",
                            100,
                            Some(bytes_written_total),
                            Some(target.expected_size_bytes),
                            true,
                        );
                        record_model_diagnostic(
                            &canon_root,
                            "download",
                            &target.model_id,
                            "cancelled",
                            "Download cancelled during streaming.",
                        );
                        return Err(err.with_partial(
                            preserved,
                            Some(staging_dir_str),
                            bytes_written_total,
                        ));
                    }
                    ModelDownloadErrorKind::TimedOut | ModelDownloadErrorKind::NetworkError => {
                        resume_offset = bytes_written_total;
                        let can_retry = retries_used < config.max_retries
                            && Instant::now() < deadline
                            && !check_cancelled(cancel_flag)
                            && (resume_offset == 0 || supports_range_observed != Some(false));
                        if can_retry {
                            retries_used += 1;
                            let _ = write_staging_and_resume_state(
                                &staging.staging_dir,
                                "download_retrying",
                                &target,
                                resume_offset,
                                ResumeValidators {
                                    etag: resume_etag.as_deref(),
                                    last_modified: resume_last_modified.as_deref(),
                                    total_bytes: resume_total_bytes,
                                    supports_range: supports_range_observed,
                                },
                            );
                            continue;
                        }
                        let preserved = bytes_written_total > 0;
                        if preserved {
                            let _ = write_staging_and_resume_state(
                                &staging.staging_dir,
                                if err.kind == ModelDownloadErrorKind::TimedOut {
                                    "download_timed_out"
                                } else {
                                    "download_interrupted"
                                },
                                &target,
                                bytes_written_total,
                                ResumeValidators {
                                    etag: resume_etag.as_deref(),
                                    last_modified: resume_last_modified.as_deref(),
                                    total_bytes: resume_total_bytes,
                                    supports_range: supports_range_observed,
                                },
                            );
                            staging.preserve_interrupted_state();
                        }
                        emit_model_progress(
                            &mut progress_cb,
                            "Download interrupted",
                            100,
                            Some(bytes_written_total),
                            Some(target.expected_size_bytes),
                            true,
                        );
                        record_model_diagnostic(
                            &canon_root,
                            "download",
                            &target.model_id,
                            "interrupted",
                            &err.message,
                        );
                        return Err(err.with_partial(
                            preserved,
                            Some(staging_dir_str),
                            bytes_written_total,
                        ));
                    }
                    _ => {
                        // Security or size violation: do not preserve oversized/corrupt staging.
                        record_model_diagnostic(
                            &canon_root,
                            "download",
                            &target.model_id,
                            "failed",
                            &err.message,
                        );
                        return Err(err);
                    }
                }
            }

            if let Some(cl) = declared_content_length {
                if bytes_received_this_response != cl {
                    let preserved = bytes_written_total > 0;
                    if preserved {
                        let _ = write_staging_and_resume_state(
                            &staging.staging_dir,
                            "download_truncated",
                            &target,
                            bytes_written_total,
                            ResumeValidators {
                                etag: resume_etag.as_deref(),
                                last_modified: resume_last_modified.as_deref(),
                                total_bytes: resume_total_bytes,
                                supports_range: supports_range_observed,
                            },
                        );
                        staging.preserve_interrupted_state();
                    }
                    return Err(ModelDownloadError::new(
                        ModelDownloadErrorKind::NetworkError,
                        format!(
                            "Truncated HTTP response for '{}': declared {} bytes, received {} bytes.",
                            target.model_id, cl, bytes_received_this_response
                        ),
                    )
                    .with_partial(preserved, Some(staging_dir_str), bytes_written_total));
                }
            }

            if bytes_written_total != target.expected_size_bytes {
                record_model_diagnostic(
                    &canon_root,
                    "download",
                    &target.model_id,
                    "size_mismatch",
                    &format!(
                        "Expected {} bytes, received {}.",
                        target.expected_size_bytes, bytes_written_total
                    ),
                );
                return Err(ModelDownloadError::new(
                    ModelDownloadErrorKind::SizeMismatch,
                    format!(
                        "Downloaded size mismatch for '{}': expected {} bytes, got {} bytes.",
                        target.model_id, target.expected_size_bytes, bytes_written_total
                    ),
                ));
            }

            emit_model_progress(
                &mut progress_cb,
                "Verifying SHA-256 integrity",
                97,
                Some(bytes_written_total),
                Some(target.expected_size_bytes),
                false,
            );

            let computed_sha = hex::encode(hasher.finalize());
            if !computed_sha.eq_ignore_ascii_case(&target.expected_sha256) {
                record_model_diagnostic(
                    &canon_root,
                    "download",
                    &target.model_id,
                    "integrity_mismatch",
                    "Downloaded artifact SHA-256 did not match expected checksum.",
                );
                return Err(ModelDownloadError::new(
                    ModelDownloadErrorKind::IntegrityMismatch,
                    format!(
                        "SHA-256 verification failed for '{}': expected {}, got {}.",
                        target.model_id, target.expected_sha256, computed_sha
                    ),
                ));
            }

            actual_sha256 = Some(computed_sha);
            break;
        }
    }

    if check_cancelled(cancel_flag) {
        let preserved = config.preserve_partial_on_cancel;
        if preserved {
            let _ = write_staging_and_resume_state(
                &staging.staging_dir,
                "download_cancelled",
                &target,
                target.expected_size_bytes,
                ResumeValidators {
                    etag: resume_etag.as_deref(),
                    last_modified: resume_last_modified.as_deref(),
                    total_bytes: resume_total_bytes,
                    supports_range: supports_range_observed,
                },
            );
            staging.preserve_interrupted_state();
        }
        return Err(ModelDownloadError::new(
            ModelDownloadErrorKind::Cancelled,
            format!("Download of '{}' was cancelled before promotion.", target.model_id),
        )
        .with_partial(preserved, Some(staging_dir_str), target.expected_size_bytes));
    }

    let final_sha256 = actual_sha256.ok_or_else(|| {
        ModelDownloadError::new(
            ModelDownloadErrorKind::IntegrityMismatch,
            "Missing verified SHA-256 digest before promotion.",
        )
    })?;

    emit_model_progress(
        &mut progress_cb,
        "Promoting verified model",
        99,
        Some(target.expected_size_bytes),
        Some(target.expected_size_bytes),
        false,
    );

    let staged_artifact_path = join_safe_rel_path(&staging.staging_dir, &target.artifact_rel_path)
        .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::PromotionFailed, e))?;
    ensure_inside_managed_models_root(&canon_root, &staged_artifact_path)
        .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::PromotionFailed, e))?;
    if let Some(parent) = staged_artifact_path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            ModelDownloadError::new(
                ModelDownloadErrorKind::PromotionFailed,
                format!("Failed creating staged artifact directory: {}", e),
            )
        })?;
        check_existing_tree_reparse_free(&staging.staging_dir)
            .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::PromotionFailed, e))?;
    }
    fs::rename(&part_path, &staged_artifact_path).map_err(|e| {
        ModelDownloadError::new(
            ModelDownloadErrorKind::PromotionFailed,
            format!("Failed finalizing staged artifact filename: {}", e),
        )
    })?;

    let inspection = promote_staged_model_with_entry_in_root(
        staging,
        &target.artifact_rel_path,
        entry,
        &lock,
        config.replace_existing_confirmed,
    )
    .map_err(|e| ModelDownloadError::new(ModelDownloadErrorKind::PromotionFailed, e))?;

    emit_model_progress(
        &mut progress_cb,
        "Download complete",
        100,
        Some(target.expected_size_bytes),
        Some(target.expected_size_bytes),
        true,
    );
    emit_model_log(
        &mut log_cb,
        "info",
        &format!(
            "Downloaded and verified '{}' ({} bytes, sha256={}...).",
            target.model_id,
            target.expected_size_bytes,
            &final_sha256[..12]
        ),
    );
    record_model_diagnostic(
        &canon_root,
        "download",
        &target.model_id,
        "succeeded",
        &format!(
            "Verified and promoted {} bytes from {}.",
            target.expected_size_bytes, target.sanitized_url
        ),
    );

    Ok(ModelDownloadResult {
        model_id: target.model_id,
        inspection,
        bytes_downloaded_this_run,
        resumed_from_offset: initial_resume_offset,
        total_bytes: target.expected_size_bytes,
        actual_sha256: final_sha256,
        used_range_resume,
        restarted_due_to_validator_change,
        restarted_due_to_range_ignored,
        redirects_followed,
        sanitized_source_url: target.sanitized_url,
        supports_range_observed,
    })
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn download_with_test_entry_and_loopback_in_root(
    managed_root: &Path,
    entry: &ModelCatalogEntry,
    config: &ModelDownloadConfig,
    routes: Vec<(&str, u16, u16)>,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<ModelProgressCb<'_>>,
    log_cb: Option<ModelLogCb<'_>>,
) -> Result<ModelDownloadResult, ModelDownloadError> {
    let transport = tests::TestLoopbackTransport::new(routes);
    download_model_with_entry_and_transport_in_root(
        managed_root,
        entry,
        config,
        &transport,
        cancel_flag,
        progress_cb,
        log_cb,
    )
}

#[cfg(test)]
pub(crate) use tests::TestLoopbackTransport;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_1_approved_catalog_entries_and_exact_ids() {
        assert_eq!(CATALOG_MODELS.len(), 16);
        assert_eq!(list_models_by_category(ModelCategory::Whisper).len(), 10);
        assert_eq!(list_models_by_category(ModelCategory::Rembg).len(), 4);
        assert_eq!(list_models_by_category(ModelCategory::ImageDiffusion).len(), 2);

        validate_catalog_entries(&CATALOG_MODELS).expect("static catalog validates cleanly");

        let expected_refs: HashSet<&str> = [
            "turbo",
            "large",
            "medium",
            "medium.en",
            "small",
            "small.en",
            "base",
            "base.en",
            "tiny",
            "tiny.en",
            "u2net",
            "u2netp",
            "isnet-general-use",
            "silueta",
            "hf:stabilityai/sd-turbo",
            "hf:runwayml/stable-diffusion-v1-5",
        ]
        .into_iter()
        .collect();

        let actual_refs: HashSet<&str> = CATALOG_MODELS
            .iter()
            .filter_map(|m| m.reference_id)
            .collect();
        assert_eq!(actual_refs, expected_refs);

        assert_eq!(
            lookup_model_entry("whisper-turbo").unwrap().artifact_filename,
            Some("large-v3-turbo.pt")
        );
        assert_eq!(
            lookup_model_entry("whisper-large").unwrap().artifact_filename,
            Some("large-v3.pt")
        );
        assert_eq!(lookup_model_entry("u2net").unwrap().file_format, ModelFileFormat::Onnx);
        assert_eq!(
            lookup_model_entry("hf-stabilityai-sd-turbo")
                .unwrap()
                .file_format,
            ModelFileFormat::DiffusersBundle
        );
    }

    #[test]
    fn test_2_duplicate_id_rejection() {
        let dup = [CATALOG_MODELS[0].clone(), CATALOG_MODELS[0].clone()];
        let err = validate_catalog_entries(&dup).expect_err("duplicate ID must fail");
        assert!(err.contains("Duplicate model identifier"));
    }

    #[test]
    fn test_3_unknown_model_id_rejection() {
        for bad in [
            "",
            "   ",
            "nonexistent-model",
            "ffmpeg",
            "bin:ffmpeg",
            "qwen3-asr",
            "hf:stabilityai/sd-turbo",
            "../whisper-turbo",
            "CON",
            "NUL",
            "-whisper",
        ] {
            assert!(
                lookup_model_entry(bad).is_err(),
                "expected '{}' to be rejected",
                bad
            );
        }
    }

    #[test]
    fn test_4_invalid_model_category_rejection() {
        assert_eq!(ModelCategory::parse("whisper").unwrap(), ModelCategory::Whisper);
        assert_eq!(ModelCategory::parse("rembg").unwrap(), ModelCategory::Rembg);
        assert_eq!(
            ModelCategory::parse("image_diffusion").unwrap(),
            ModelCategory::ImageDiffusion
        );
        for bad in ["", "stt", "helper_binary", "audio", "unknown"] {
            assert!(ModelCategory::parse(bad).is_err());
        }
    }

    #[test]
    fn test_5_invalid_url_schemes_and_local_paths() {
        let hosts = ["downloads.example.org"];
        for bad in [
            "",
            "http://downloads.example.org/model.pt",
            "ftp://downloads.example.org/model.pt",
            "file:///C:/models/model.pt",
            "javascript:alert(1)",
            "\\\\server\\share\\model.pt",
            "\\\\.\\PhysicalDrive0",
            "C:\\Users\\Test\\model.pt",
            "https://downloads.example.org/path#fragment",
        ] {
            assert!(
                validate_model_download_url(bad, &hosts).is_err(),
                "expected '{}' to be rejected",
                bad
            );
        }
    }

    #[test]
    fn test_6_embedded_credential_rejection() {
        let hosts = ["downloads.example.org"];
        assert!(validate_model_download_url(
            "https://user:secret@downloads.example.org/model.pt",
            &hosts
        )
        .is_err());
        assert!(validate_model_download_url(
            "https://token@downloads.example.org/model.pt",
            &hosts
        )
        .is_err());
    }

    #[test]
    fn test_7_host_allowlist_and_redirect_enforcement() {
        let hosts = ["cdn.example.org"];
        let ok = validate_model_download_url("https://CDN.example.org/weights/m.onnx", &hosts)
            .expect("allowlisted host should pass");
        assert_eq!(ok.host, "cdn.example.org");
        assert_eq!(ok.port, 443);

        for blocked in [
            "https://evil.example.org/weights/m.onnx",
            "https://cdn.example.org.evil.com/weights/m.onnx",
            "https://127.0.0.1/weights/m.onnx",
            "https://localhost/weights/m.onnx",
            "https://10.0.0.5/weights/m.onnx",
            "https://192.168.1.2/weights/m.onnx",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/weights/m.onnx",
        ] {
            assert!(
                validate_model_download_url(blocked, &hosts).is_err(),
                "expected host '{}' to be rejected",
                blocked
            );
            assert!(
                validate_redirect_target(blocked, &hosts).is_err(),
                "expected redirect '{}' to be rejected",
                blocked
            );
        }

        assert!(validate_redirect_target("http://cdn.example.org/m.onnx", &hosts).is_err());
        assert!(validate_redirect_target("/relative/path", &hosts).is_err());
    }

    #[test]
    fn test_8_unexpected_port_rejection() {
        let hosts = ["cdn.example.org"];
        assert!(validate_model_download_url("https://cdn.example.org:443/model.onnx", &hosts).is_ok());
        for bad_port in [
            "https://cdn.example.org:8443/model.onnx",
            "https://cdn.example.org:8080/model.onnx",
            "https://cdn.example.org:0/model.onnx",
            "https://cdn.example.org:abc/model.onnx",
        ] {
            assert!(
                validate_model_download_url(bad_port, &hosts).is_err(),
                "expected port URL '{}' to be rejected",
                bad_port
            );
        }
    }

    #[test]
    fn test_9_10_and_14_integrity_missing_checksum_and_no_false_verified_states() {
        for entry in &CATALOG_MODELS {
            assert!(entry.expected_sha256.is_none());
            assert!(entry.expected_size_bytes.is_none());
            assert!(entry.source.is_none());
            assert!(!entry.metadata_verified);
            assert_ne!(entry.provenance, ModelProvenance::VerifiedTrusted);
            assert_ne!(entry.integrity_mode, IntegrityMode::VerifiedSha256);
            assert_ne!(entry.metadata_status, ModelMetadataStatus::Verified);
            assert_ne!(entry.availability, ModelAvailability::VerifiedSourceReady);
        }

        assert!(validate_sha256_hex("not-a-hash").is_err());
        assert!(validate_sha256_hex(&"a".repeat(64)).is_ok());

        let mut spoofed = CATALOG_MODELS[0].clone();
        spoofed.metadata_verified = true;
        assert!(validate_catalog_entries(&[spoofed]).is_err());
    }

    #[test]
    fn test_11_unknown_compatibility_metadata_stays_unknown() {
        for entry in &CATALOG_MODELS {
            assert!(!entry.compatibility.verified);
            assert!(entry.compatibility.python_min_version.is_none());
            assert!(entry.compatibility.python_max_version.is_none());
            assert_eq!(entry.compatibility.gpu_requirement, RequirementState::Unknown);
            assert_eq!(entry.compatibility.cuda_requirement, RequirementState::Unknown);
            assert!(entry.compatibility.min_ram_mb.is_none());
            assert!(entry.compatibility.min_storage_bytes.is_none());
        }
    }

    #[test]
    fn test_12_and_13_module_dependencies_and_feature_relationships() {
        let rels = build_model_feature_relationships().expect("relationships build");
        assert_eq!(rels.len(), 16);
        for rel in &rels {
            assert!(!rel.relationship_verified_against_reference);
            for &m in rel.required_python_modules {
                assert!(
                    python_manager::lookup_module_spec(m).is_ok(),
                    "unknown module '{}' referenced by '{}'",
                    m,
                    rel.model_id
                );
            }
        }

        let captions_models = list_models_for_feature("captions").expect("captions feature");
        assert_eq!(captions_models.len(), 10);
        let bgremove_models = list_models_for_feature("bgremove").expect("bgremove feature");
        assert_eq!(bgremove_models.len(), 4);
        let imagen_models = list_models_for_feature("imagen").expect("imagen feature");
        assert_eq!(imagen_models.len(), 2);
        assert!(list_models_for_feature("unknown-feature").is_err());
    }

    fn fresh_temp_models_base(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fpm_step2_{}_{}_{}",
            label,
            std::process::id(),
            next_staging_seq()
        ));
        let _ = remove_dir_no_follow(&dir);
        fs::create_dir_all(&dir).unwrap();
        storage::strip_verbatim_disk_prefix(&fs::canonicalize(&dir).unwrap()).unwrap()
    }

    #[cfg(windows)]
    fn create_dir_junction(link_dir: &Path, target_dir: &Path) {
        let cmd_exe = storage::resolve_system_executable("cmd").unwrap();
        let status = std::process::Command::new(cmd_exe)
            .args([
                "/C",
                "mklink",
                "/J",
                &link_dir.to_string_lossy(),
                &target_dir.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J failed");
    }

    #[test]
    fn test_step2_1_path_traversal_unc_device_and_invalid_model_ids() {
        let base = fresh_temp_models_base("paths");
        let root = base.join("models");
        let canon = validate_managed_models_root(&root, true).unwrap();

        for bad in [
            "\\\\server\\share\\models",
            "\\\\.\\PhysicalDrive0",
            "C:\\temp\\..\\escape\\models",
            "relative\\models",
        ] {
            assert!(
                validate_managed_models_root(Path::new(bad), false).is_err(),
                "expected managed root '{}' to fail",
                bad
            );
        }

        // Containment check rejects outside path and traversal
        let outside = base.join("outside_dir");
        assert!(ensure_inside_managed_models_root(&canon, &outside).is_err());
        assert!(ensure_inside_managed_models_root(&canon, &canon.join("..").join("escape")).is_err());
        assert!(ensure_inside_managed_models_root(&canon, &canon).is_err());

        // Safe relative artifact path validation rejects traversal, backslashes, reserved names
        assert!(validate_safe_relative_artifact_path("large-v3-turbo.pt").is_ok());
        assert!(validate_safe_relative_artifact_path("unet/diffusion_pytorch_model.safetensors").is_ok());
        for bad_rel in [
            "",
            "../evil.pt",
            "sub/../../evil.pt",
            "\\absolute\\win.pt",
            "/leading/slash.pt",
            "C:drive.pt",
            "CON",
            "NUL.pt",
        ] {
            assert!(
                validate_safe_relative_artifact_path(bad_rel).is_err(),
                "expected relative path '{}' to fail",
                bad_rel
            );
        }

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_step2_2_reparse_point_and_junction_rejection() {
        let base = fresh_temp_models_base("reparse");
        let target = base.join("external_target");
        fs::create_dir_all(&target).unwrap();
        let junction_root = base.join("junction_models");

        #[cfg(windows)]
        {
            create_dir_junction(&junction_root, &target);
            assert!(validate_managed_models_root(&junction_root, false).is_err());

            // Junction nested inside installed/<model_id> marks inspection Untrusted & blocks deletion
            let real_root = validate_managed_models_root(&base.join("real_models"), true).unwrap();
            let installed_dir = real_root.join(INSTALLED_MODELS_SUBDIR);
            fs::create_dir_all(&installed_dir).unwrap();
            let junc_model = installed_dir.join("u2net");
            fs::write(target.join("sentinel.txt"), b"external").unwrap();
            create_dir_junction(&junc_model, &target);

            let insp = inspect_model_in_root(&real_root, "u2net").unwrap();
            assert_eq!(insp.install_state, ModelInstallState::Untrusted);
            assert!(!insp.can_delete);
            let del_err = delete_managed_model_in_root(&real_root, "u2net", true).unwrap_err();
            assert!(del_err.contains("untrusted"));
            assert!(target.join("sentinel.txt").is_file());
        }

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_step2_3_cross_process_model_lock_helper_entrypoint() {
        if std::env::var("FPM_MODEL_LOCK_HELPER").as_deref() != Ok("1") {
            return;
        }
        let root_str = std::env::var("FPM_TEST_MODEL_LOCK_ROOT").unwrap();
        let model_id = std::env::var("FPM_TEST_MODEL_LOCK_ID").unwrap();
        let mode = std::env::var("FPM_TEST_MODEL_LOCK_MODE").unwrap();
        let root = validate_managed_models_root(Path::new(&root_str), true).unwrap();

        match mode.as_str() {
            "hold" => {
                let _lock = ModelOperationLock::acquire(&root, &model_id)
                    .expect("helper must acquire model lock");
                println!("MODEL_LOCK_ACQUIRED");
                let _ = std::io::stdout().flush();
                let mut buf = [0u8; 8];
                let _ = std::io::stdin().read(&mut buf);
            }
            "try_once" => match ModelOperationLock::acquire(&root, &model_id) {
                Ok(_) => std::process::exit(0),
                Err(e) => {
                    eprintln!("CONTENDED: {}", e);
                    std::process::exit(42);
                }
            },
            other => panic!("unexpected lock mode '{}'", other),
        }
    }

    #[test]
    fn test_step2_3_cross_process_model_lock_contention_and_release() {
        let base = fresh_temp_models_base("lock");
        let root = validate_managed_models_root(&base.join("models"), true).unwrap();
        let exe = std::env::current_exe().unwrap();

        // Spawn Child 1 holding exclusive OS lock on 'u2net'
        let mut holder = std::process::Command::new(&exe)
            .args([
                "--exact",
                "model_manager::tests::test_step2_3_cross_process_model_lock_helper_entrypoint",
                "--nocapture",
            ])
            .env("FPM_MODEL_LOCK_HELPER", "1")
            .env("FPM_TEST_MODEL_LOCK_ROOT", root.to_string_lossy().as_ref())
            .env("FPM_TEST_MODEL_LOCK_ID", "u2net")
            .env("FPM_TEST_MODEL_LOCK_MODE", "hold")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();

        let holder_stdout = holder.stdout.take().unwrap();
        let mut reader = std::io::BufReader::new(holder_stdout);
        let mut line = String::new();
        use std::io::BufRead;
        loop {
            line.clear();
            let n = reader.read_line(&mut line).unwrap();
            if n == 0 || line.contains("MODEL_LOCK_ACQUIRED") {
                break;
            }
        }
        assert!(line.contains("MODEL_LOCK_ACQUIRED"));

        // Second independent OS process fails closed with exit code 42 while Child 1 holds lock
        let contender = std::process::Command::new(&exe)
            .args([
                "--exact",
                "model_manager::tests::test_step2_3_cross_process_model_lock_helper_entrypoint",
                "--nocapture",
            ])
            .env("FPM_MODEL_LOCK_HELPER", "1")
            .env("FPM_TEST_MODEL_LOCK_ROOT", root.to_string_lossy().as_ref())
            .env("FPM_TEST_MODEL_LOCK_ID", "u2net")
            .env("FPM_TEST_MODEL_LOCK_MODE", "try_once")
            .output()
            .unwrap();
        assert_eq!(contender.status.code(), Some(42));

        // Kill holder unexpectedly -> OS releases handle immediately -> parent reacquires cleanly
        let _ = holder.kill();
        let _ = holder.wait();

        let _reacquired = ModelOperationLock::acquire(&root, "u2net")
            .expect("OS lock must release cleanly after holder termination");
        // Another model_id remains independently lockable
        let _other = ModelOperationLock::acquire(&root, "whisper-tiny").unwrap();

        drop(_reacquired);
        drop(_other);
        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_step2_4_5_6_and_8_staging_promotion_receipt_tampering_and_unverified_provenance() {
        let base = fresh_temp_models_base("stage_receipt");
        let root = validate_managed_models_root(&base.join("models"), true).unwrap();

        // 1. Interrupted staging is NEVER reported as installed
        {
            let lock = ModelOperationLock::acquire(&root, "whisper-tiny").unwrap();
            let mut staging = prepare_model_staging_in_root(&root, "whisper-tiny", &lock, None).unwrap();
            fs::write(staging.staging_dir.join("tiny.pt"), b"partial-bytes").unwrap();
            staging.preserve_interrupted_state();
        }
        let interrupted = inspect_model_in_root(&root, "whisper-tiny").unwrap();
        assert_eq!(interrupted.install_state, ModelInstallState::PartialResumable);
        assert!(interrupted.interrupted_staging_present);
        assert!(!interrupted.artifact_present);

        // Recover interrupted staging cleanly with confirmation gate
        assert!(discard_interrupted_staging_in_root(&root, "whisper-tiny", false).is_err());
        let cleaned = discard_interrupted_staging_in_root(&root, "whisper-tiny", true).unwrap();
        assert_eq!(cleaned.removed_dirs, 1);

        // 2. Promote complete staged artifact -> receipt valid, local digest valid, BUT
        // provenance remains NOT trusted because Step 1 catalog lacks verified checksum.
        let lock = ModelOperationLock::acquire(&root, "whisper-tiny").unwrap();
        let staging = prepare_model_staging_in_root(&root, "whisper-tiny", &lock, None).unwrap();
        fs::write(staging.staging_dir.join("tiny.pt"), b"synthetic-whisper-weights-v1").unwrap();
        let promoted = promote_staged_model_in_root(staging, "tiny.pt", &lock, false).unwrap();

        assert_eq!(promoted.install_state, ModelInstallState::InstalledUnverifiedSource);
        assert!(promoted.receipt_present);
        assert!(promoted.local_digest_valid);
        assert!(!promoted.trusted_provenance);
        assert!(!promoted.metadata_verified);
        assert!(promoted.can_delete);

        // 3. Occupied destination refuses overwrite without replace_existing_confirmed=true,
        // preserving existing installed payload intact
        let staging2 = prepare_model_staging_in_root(&root, "whisper-tiny", &lock, None).unwrap();
        fs::write(staging2.staging_dir.join("tiny.pt"), b"newer-bytes").unwrap();
        let occ_err = promote_staged_model_in_root(staging2, "tiny.pt", &lock, false).unwrap_err();
        assert!(occ_err.contains("already occupied"));
        let still_v1 = inspect_model_in_root(&root, "whisper-tiny").unwrap();
        assert_eq!(
            still_v1.actual_sha256, promoted.actual_sha256,
            "failed promotion must preserve existing installed weights"
        );

        // 4. Tampering with artifact weights -> Corrupt (detected despite valid receipt schema)
        let model_dir = PathBuf::from(&promoted.model_dir);
        fs::write(model_dir.join("tiny.pt"), b"corrupted-payload").unwrap();
        let corrupt = inspect_model_in_root(&root, "whisper-tiny").unwrap();
        assert_eq!(corrupt.install_state, ModelInstallState::Corrupt);
        assert!(!corrupt.local_digest_valid);
        assert!(!corrupt.trusted_provenance);

        // 5. Tampering with receipt / unknown field / spoofed provenance -> Untrusted & blocks deletion
        let receipt_path = model_dir.join(MODEL_RECEIPT_FILENAME);
        let mut raw_val: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&receipt_path).unwrap()).unwrap();
        raw_val["extra_unexpected_field"] = serde_json::json!("tampered");
        fs::write(&receipt_path, serde_json::to_string_pretty(&raw_val).unwrap()).unwrap();
        let untrusted = inspect_model_in_root(&root, "whisper-tiny").unwrap();
        assert_eq!(untrusted.install_state, ModelInstallState::Untrusted);
        assert!(!untrusted.can_delete);

        // Also test receipt claiming verified_trusted without catalog verification -> rejected
        let mut spoofed_receipt = promoted.receipt.clone().unwrap();
        spoofed_receipt.provenance = ModelProvenance::VerifiedTrusted;
        spoofed_receipt.install_state = ModelInstallState::InstalledVerified;
        spoofed_receipt.receipt_integrity_sha256 =
            compute_model_receipt_integrity_sha256(&spoofed_receipt);
        let spoof_json = serde_json::to_string_pretty(&spoofed_receipt).unwrap();
        assert!(parse_and_validate_model_receipt(&spoof_json, "whisper-tiny", &model_dir).is_err());

        drop(lock);
        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_step2_7_deletion_confirmation_and_containment() {
        let base = fresh_temp_models_base("delete");
        let root = validate_managed_models_root(&base.join("models"), true).unwrap();
        let outside_file = base.join("outside.txt");
        fs::write(&outside_file, b"keep-me").unwrap();

        {
            let lock = ModelOperationLock::acquire(&root, "u2net").unwrap();
            let staging = prepare_model_staging_in_root(&root, "u2net", &lock, None).unwrap();
            fs::write(staging.staging_dir.join("u2net.onnx"), b"synthetic-onnx-bytes").unwrap();
            promote_staged_model_in_root(staging, "u2net.onnx", &lock, false).unwrap();
        }

        // Unconfirmed deletion fails closed
        assert!(delete_managed_model_in_root(&root, "u2net", false).is_err());
        assert!(inspect_model_in_root(&root, "u2net").unwrap().artifact_present);

        // Unknown / path traversal ID fails closed without touching outside files
        assert!(delete_managed_model_in_root(&root, "../outside", true).is_err());
        assert!(outside_file.is_file());

        // Confirmed deletion of verified owned model removes directory cleanly
        let del = delete_managed_model_in_root(&root, "u2net", true).unwrap();
        assert!(del.deleted);
        assert_eq!(del.freed_bytes, 20);
        assert_eq!(
            inspect_model_in_root(&root, "u2net").unwrap().install_state,
            ModelInstallState::NotInstalled
        );
        assert!(outside_file.is_file());

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_step2_8_scan_orphans_default_root_and_confirmed_replacement() {
        let default_root = default_managed_models_root().expect("default LocalAppData models root");
        let lower = default_root.to_string_lossy().to_ascii_lowercase();
        assert!(lower.ends_with("\\com.independent.flexproductmanager\\models"));

        let base = fresh_temp_models_base("scan_replace");
        let root = validate_managed_models_root(&base.join("models"), true).unwrap();

        {
            let lock = ModelOperationLock::acquire(&root, "silueta").unwrap();
            let s1 = prepare_model_staging_in_root(&root, "silueta", &lock, None).unwrap();
            fs::write(s1.staging_dir.join("silueta.onnx"), b"v1-bytes").unwrap();
            let r1 = promote_staged_model_in_root(s1, "silueta.onnx", &lock, false).unwrap();
            assert_eq!(r1.actual_size_bytes, Some(8));

            // Confirmed replacement swaps cleanly via backup & cleans backup
            let s2 = prepare_model_staging_in_root(&root, "silueta", &lock, None).unwrap();
            fs::write(s2.staging_dir.join("silueta.onnx"), b"v2-longer-bytes").unwrap();
            let r2 = promote_staged_model_in_root(s2, "silueta.onnx", &lock, true).unwrap();
            assert_eq!(r2.actual_size_bytes, Some(15));
        }

        // Create an orphan folder inside installed/ and ensure scan reports it without deleting
        let orphan_dir = root.join(INSTALLED_MODELS_SUBDIR).join("unmanaged_orphan");
        fs::create_dir_all(&orphan_dir).unwrap();
        let report = scan_managed_models_in_root(&root).unwrap();
        assert_eq!(report.models.len(), 16);
        assert_eq!(report.total_installed_bytes, 15);
        assert_eq!(report.orphaned_install_dirs.len(), 1);
        assert!(orphan_dir.is_dir());

        let _ = remove_dir_no_follow(&base);
    }

    // =========================================================================
    // Step 3: Synthetic Local HTTP Server Tests (Test-Only Loopback Transport)
    // =========================================================================

    pub(crate) struct TestLoopbackTransport {
        routes: std::collections::HashMap<(String, u16), u16>,
    }

    impl TestLoopbackTransport {
        pub(crate) fn new(routes: Vec<(&str, u16, u16)>) -> Self {
            let mut map = std::collections::HashMap::new();
            for (host, vport, local_port) in routes {
                map.insert((host.to_ascii_lowercase(), vport), local_port);
            }
            Self { routes: map }
        }
    }

    impl HttpStreamTransport for TestLoopbackTransport {
        fn open_stream(
            &self,
            url: &ValidatedModelUrl,
            extra_headers: &[(String, String)],
            connect_timeout: Duration,
            read_timeout: Duration,
        ) -> Result<OpenedHttpStream, ModelDownloadError> {
            let local_port = *self
                .routes
                .get(&(url.host.to_ascii_lowercase(), url.port))
                .ok_or_else(|| {
                    ModelDownloadError::new(
                        ModelDownloadErrorKind::NetworkError,
                        format!(
                            "Test loopback transport has no route for {}:{}",
                            url.host, url.port
                        ),
                    )
                })?;

            let addr: std::net::SocketAddr = format!("127.0.0.1:{}", local_port).parse().unwrap();
            let mut stream =
                std::net::TcpStream::connect_timeout(&addr, connect_timeout).map_err(|e| {
                    let kind = if e.kind() == std::io::ErrorKind::TimedOut {
                        ModelDownloadErrorKind::TimedOut
                    } else {
                        ModelDownloadErrorKind::NetworkError
                    };
                    ModelDownloadError::new(kind, format!("Test connect failed: {}", e))
                })?;
            let _ = stream.set_read_timeout(Some(read_timeout));
            let _ = stream.set_write_timeout(Some(read_timeout));

            let after_scheme = url
                .normalized_url
                .strip_prefix("https://")
                .unwrap_or(&url.normalized_url);
            let path_and_query = match after_scheme.find('/') {
                Some(idx) => &after_scheme[idx..],
                None => "/",
            };

            let mut req = format!(
                "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nAccept-Encoding: identity\r\n",
                path_and_query, url.host
            );
            for (k, v) in extra_headers {
                req.push_str(&format!("{}: {}\r\n", k, v));
            }
            req.push_str("\r\n");

            stream.write_all(req.as_bytes()).map_err(|e| {
                ModelDownloadError::new(
                    ModelDownloadErrorKind::NetworkError,
                    format!("Test write failed: {}", e),
                )
            })?;
            let _ = stream.flush();

            let mut hdr_buf = Vec::new();
            let mut tmp = [0u8; 2048];
            let hdr_end = loop {
                if let Some(pos) = hdr_buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos;
                }
                if hdr_buf.len() >= MAX_RESPONSE_HEADER_BYTES {
                    return Err(ModelDownloadError::new(
                        ModelDownloadErrorKind::NetworkError,
                        "Test response headers exceeded cap.",
                    ));
                }
                let n = stream.read(&mut tmp).map_err(|e| {
                    let kind = if e.kind() == std::io::ErrorKind::TimedOut
                        || e.kind() == std::io::ErrorKind::WouldBlock
                    {
                        ModelDownloadErrorKind::TimedOut
                    } else {
                        ModelDownloadErrorKind::NetworkError
                    };
                    ModelDownloadError::new(kind, format!("Test header read failed: {}", e))
                })?;
                if n == 0 {
                    return Err(ModelDownloadError::new(
                        ModelDownloadErrorKind::NetworkError,
                        "Test server closed connection before sending headers.",
                    ));
                }
                hdr_buf.extend_from_slice(&tmp[..n]);
            };

            let hdr_text = std::str::from_utf8(&hdr_buf[..hdr_end]).map_err(|_| {
                ModelDownloadError::new(
                    ModelDownloadErrorKind::NetworkError,
                    "Non-UTF8 test HTTP headers.",
                )
            })?;
            let mut lines = hdr_text.split("\r\n");
            let status_line = lines.next().unwrap_or("");
            let status = status_line
                .split_whitespace()
                .nth(1)
                .and_then(|s| s.parse::<u16>().ok())
                .ok_or_else(|| {
                    ModelDownloadError::new(
                        ModelDownloadErrorKind::NetworkError,
                        format!("Invalid test HTTP status line '{}'", status_line),
                    )
                })?;
            let mut headers = Vec::new();
            for line in lines {
                if let Some((k, v)) = line.split_once(':') {
                    headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
                }
            }

            let leftover = hdr_buf[hdr_end + 4..].to_vec();
            let body: Box<dyn Read> = Box::new(std::io::Cursor::new(leftover).chain(stream));
            Ok(OpenedHttpStream {
                status,
                headers,
                body,
            })
        }
    }

    fn sha256_hex_bytes(data: &[u8]) -> String {
        hex::encode(Sha256::digest(data))
    }

    fn deterministic_payload(len: usize, seed: u8) -> Vec<u8> {
        let mut out = Vec::with_capacity(len);
        for i in 0..len {
            out.push(((i.wrapping_mul(31) ^ (i >> 5)) as u8).wrapping_add(seed));
        }
        out
    }

    fn make_synthetic_entry(
        model_id: &'static str,
        filename: &'static str,
        host: &'static str,
        https_url: &'static str,
        expected_size: u64,
        expected_sha: &'static str,
    ) -> ModelCatalogEntry {
        let mut entry = lookup_model_entry(model_id).unwrap().clone();
        entry.artifact_filename = Some(filename);
        entry.expected_size_bytes = Some(expected_size);
        entry.expected_sha256 = Some(expected_sha);
        entry.source = Some(ModelSourceMetadata {
            host,
            https_url,
            supports_range: None,
            manifest_signed: false,
        });
        entry.integrity_mode = IntegrityMode::VerifiedSha256;
        entry.provenance = ModelProvenance::VerifiedTrusted;
        entry.metadata_status = ModelMetadataStatus::Verified;
        entry.metadata_verified = true;
        entry.availability = ModelAvailability::VerifiedSourceReady;
        entry
    }

    fn read_http_request(sock: &mut std::net::TcpStream) -> String {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 2048];
        loop {
            if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() >= 16384 {
                break;
            }
            match sock.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&tmp[..n]),
                Err(_) => break,
            }
        }
        String::from_utf8_lossy(&buf).to_string()
    }

    #[test]
    fn test_step3_1_production_catalog_unresolved_fails_closed() {
        let base = fresh_temp_models_base("step3_prod_unresolved");
        let root = validate_managed_models_root(&base.join("models"), true).unwrap();
        let cfg = ModelDownloadConfig::default();

        for entry in &CATALOG_MODELS {
            let err = download_managed_model_in_root(&root, entry.id, &cfg, None, None, None)
                .unwrap_err();
            assert_eq!(err.kind, ModelDownloadErrorKind::UnresolvedMetadata);
            let insp = inspect_model_in_root(&root, entry.id).unwrap();
            assert_eq!(insp.install_state, ModelInstallState::NotInstalled);
            assert!(!insp.artifact_present);
        }

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_step3_2_successful_streaming_and_sanitized_progress() {
        let base = fresh_temp_models_base("step3_stream");
        let root = validate_managed_models_root(&base.join("models"), true).unwrap();
        let payload = deterministic_payload(320 * 1024, 7);
        let expected_sha = sha256_hex_bytes(&payload);
        let expected_sha_leaked: &'static str = Box::leak(expected_sha.clone().into_boxed_str());

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let payload_srv = payload.clone();

        let srv = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let req = read_http_request(&mut sock);
            assert!(req.contains("GET /weights/tiny.pt?token=supersecret123 HTTP/1.1"));
            assert!(req.contains("Host: cdn-test.example.invalid"));
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"v1-stream\"\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                payload_srv.len()
            );
            sock.write_all(hdr.as_bytes()).unwrap();
            for chunk in payload_srv.chunks(32 * 1024) {
                sock.write_all(chunk).unwrap();
            }
            let _ = sock.flush();
        });

        let entry = make_synthetic_entry(
            "whisper-tiny",
            "tiny.pt",
            "cdn-test.example.invalid",
            "https://cdn-test.example.invalid/weights/tiny.pt?token=supersecret123",
            payload.len() as u64,
            expected_sha_leaked,
        );
        let transport = TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
        let cfg = ModelDownloadConfig::default();

        struct RecordedProgress {
            stage: String,
            pct: u8,
            done: bool,
        }
        let mut progress_events: Vec<RecordedProgress> = Vec::new();
        let mut logs: Vec<(String, String)> = Vec::new();
        let mut prog_cb = |stage: &str, pct: u8, _got: Option<u64>, _total: Option<u64>, done: bool| {
            progress_events.push(RecordedProgress {
                stage: stage.to_string(),
                pct,
                done,
            });
        };
        let mut log_cb = |lvl: &str, msg: &str| {
            logs.push((lvl.to_string(), msg.to_string()));
        };

        let res = download_model_with_entry_and_transport_in_root(
            &root,
            &entry,
            &cfg,
            &transport,
            None,
            Some(&mut prog_cb),
            Some(&mut log_cb),
        )
        .unwrap();

        srv.join().unwrap();

        assert_eq!(res.bytes_downloaded_this_run, payload.len() as u64);
        assert_eq!(res.resumed_from_offset, 0);
        assert_eq!(res.actual_sha256, expected_sha);
        assert!(!res.used_range_resume);
        assert_eq!(res.supports_range_observed, Some(true));
        assert_eq!(
            res.sanitized_source_url,
            "https://cdn-test.example.invalid/weights/tiny.pt"
        );
        assert_eq!(
            res.inspection.install_state,
            ModelInstallState::InstalledVerified
        );
        assert!(res.inspection.trusted_provenance);

        let installed_bytes =
            fs::read(PathBuf::from(&res.inspection.model_dir).join("tiny.pt")).unwrap();
        assert_eq!(installed_bytes, payload);

        // Progress monotonicity & credential/query sanitization checks
        assert!(progress_events.last().unwrap().done);
        assert_eq!(progress_events.last().unwrap().pct, 100);
        let mut prev_pct = 0u8;
        for ev in &progress_events {
            assert!(ev.pct >= prev_pct);
            prev_pct = ev.pct;
            assert!(!ev.stage.contains("supersecret123"));
        }
        for (_, msg) in &logs {
            assert!(!msg.contains("supersecret123"));
        }
        let log_file = fs::read_to_string(root.join(MODEL_LOGS_SUBDIR).join(MODEL_LOG_FILENAME))
            .unwrap();
        assert!(!log_file.contains("supersecret123"));

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_step3_3_range_resume_with_etag_and_last_modified() {
        let base = fresh_temp_models_base("step3_range_resume");
        let root = validate_managed_models_root(&base.join("models"), true).unwrap();
        let payload = deterministic_payload(256 * 1024, 19);
        let expected_sha = sha256_hex_bytes(&payload);
        let expected_sha_leaked: &'static str = Box::leak(expected_sha.clone().into_boxed_str());

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let payload_srv = payload.clone();
        let cancel_flag = AtomicBool::new(false);

        let srv = std::thread::spawn(move || {
            // Connection 1: send first 128 KB slowly so client cancels cleanly
            let (mut s1, _) = listener.accept().unwrap();
            let req1 = read_http_request(&mut s1);
            assert!(!req1.contains("Range:"));
            let hdr1 = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"etag-v1\"\r\nLast-Modified: Wed, 21 Oct 2025 07:28:00 GMT\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                payload_srv.len()
            );
            s1.write_all(hdr1.as_bytes()).unwrap();
            s1.write_all(&payload_srv[..128 * 1024]).unwrap();
            let _ = s1.flush();
            std::thread::sleep(Duration::from_millis(250));
            drop(s1);

            // Connection 2: expect Range + If-Range and respond with 206 Partial Content
            let (mut s2, _) = listener.accept().unwrap();
            let req2 = read_http_request(&mut s2);
            let range_line = req2
                .lines()
                .find(|l| l.to_ascii_lowercase().starts_with("range:"))
                .expect("Range header missing")
                .to_string();
            let offset: usize = range_line
                .split('=')
                .nth(1)
                .unwrap()
                .trim_end_matches('-')
                .parse()
                .unwrap();
            assert!(offset >= 64 * 1024 && offset < payload_srv.len());
            assert!(req2.contains("If-Range: \"etag-v1\""));

            let remaining = payload_srv.len() - offset;
            let hdr2 = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nETag: \"etag-v1\"\r\nLast-Modified: Wed, 21 Oct 2025 07:28:00 GMT\r\nConnection: close\r\n\r\n",
                remaining,
                offset,
                payload_srv.len() - 1,
                payload_srv.len()
            );
            s2.write_all(hdr2.as_bytes()).unwrap();
            s2.write_all(&payload_srv[offset..]).unwrap();
            let _ = s2.flush();
        });

        let entry = make_synthetic_entry(
            "u2net",
            "u2net.onnx",
            "cdn-test.example.invalid",
            "https://cdn-test.example.invalid/u2net.onnx",
            payload.len() as u64,
            expected_sha_leaked,
        );
        let transport = TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
        let cfg = ModelDownloadConfig {
            max_retries: 0,
            ..Default::default()
        };

        let mut prog_cb = |_s: &str, _p: u8, got: Option<u64>, _t: Option<u64>, _d: bool| {
            if got.unwrap_or(0) >= 128 * 1024 {
                cancel_flag.store(true, Ordering::Release);
            }
        };

        let err1 = download_model_with_entry_and_transport_in_root(
            &root,
            &entry,
            &cfg,
            &transport,
            Some(&cancel_flag),
            Some(&mut prog_cb),
            None,
        )
        .unwrap_err();
        assert_eq!(err1.kind, ModelDownloadErrorKind::Cancelled);
        assert!(err1.partial_preserved);
        assert!(err1.bytes_written >= 128 * 1024);

        let partial_insp = inspect_model_in_root(&root, "u2net").unwrap();
        assert_eq!(partial_insp.install_state, ModelInstallState::PartialResumable);
        assert!(!partial_insp.artifact_present);

        // Resume second attempt
        let res2 = download_model_with_entry_and_transport_in_root(
            &root,
            &entry,
            &cfg,
            &transport,
            None,
            None,
            None,
        )
        .unwrap();
        srv.join().unwrap();

        assert!(res2.used_range_resume);
        assert_eq!(res2.resumed_from_offset, err1.bytes_written);
        assert_eq!(
            res2.bytes_downloaded_this_run,
            payload.len() as u64 - err1.bytes_written
        );
        assert_eq!(res2.actual_sha256, expected_sha);
        assert_eq!(
            res2.inspection.install_state,
            ModelInstallState::InstalledVerified
        );

        let installed_bytes =
            fs::read(PathBuf::from(&res2.inspection.model_dir).join("u2net.onnx")).unwrap();
        assert_eq!(installed_bytes, payload);

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_step3_4_server_ignoring_range_truncates_and_restarts() {
        let base = fresh_temp_models_base("step3_ignore_range");
        let root = validate_managed_models_root(&base.join("models"), true).unwrap();
        let payload = deterministic_payload(192 * 1024, 33);
        let expected_sha = sha256_hex_bytes(&payload);
        let expected_sha_leaked: &'static str = Box::leak(expected_sha.clone().into_boxed_str());

        let entry = make_synthetic_entry(
            "u2netp",
            "u2netp.onnx",
            "cdn-test.example.invalid",
            "https://cdn-test.example.invalid/u2netp.onnx",
            payload.len() as u64,
            expected_sha_leaked,
        );
        let cfg = ModelDownloadConfig {
            max_retries: 0,
            ..Default::default()
        };
        let target = validate_trusted_download_entry(&entry, &cfg).unwrap();

        // Seed partial staging (64 KB of garbage that must be truncated when server sends 200 OK)
        {
            let lock = ModelOperationLock::acquire(&root, "u2netp").unwrap();
            let mut ws = prepare_model_staging_in_root(&root, "u2netp", &lock, None).unwrap();
            fs::write(ws.staging_dir.join("payload.part"), vec![0xAA; 64 * 1024]).unwrap();
            write_staging_and_resume_state(
                &ws.staging_dir,
                "download_cancelled",
                &target,
                64 * 1024,
                ResumeValidators {
                    etag: Some("\"etag-ignore\""),
                    last_modified: None,
                    total_bytes: Some(payload.len() as u64),
                    supports_range: None,
                },
            )
            .unwrap();
            ws.preserve_interrupted_state();
        }

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let payload_srv = payload.clone();

        let srv = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let req = read_http_request(&mut s);
            assert!(req.contains("Range: bytes=65536-"));
            // Server ignores Range and replies 200 OK with matching ETag and full body
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"etag-ignore\"\r\nConnection: close\r\n\r\n",
                payload_srv.len()
            );
            s.write_all(hdr.as_bytes()).unwrap();
            s.write_all(&payload_srv).unwrap();
            let _ = s.flush();
        });

        let transport = TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
        let res = download_model_with_entry_and_transport_in_root(
            &root,
            &entry,
            &cfg,
            &transport,
            None,
            None,
            None,
        )
        .unwrap();
        srv.join().unwrap();

        assert!(!res.used_range_resume);
        assert!(res.restarted_due_to_range_ignored);
        assert_eq!(res.supports_range_observed, Some(false));
        assert_eq!(res.bytes_downloaded_this_run, payload.len() as u64);
        assert_eq!(res.actual_sha256, expected_sha);

        let installed =
            fs::read(PathBuf::from(&res.inspection.model_dir).join("u2netp.onnx")).unwrap();
        assert_eq!(installed, payload);

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_step3_5_changed_etag_and_last_modified_safely_restart() {
        // Part A: Changed ETag on 206 triggers safe restart from byte 0
        {
            let base = fresh_temp_models_base("step3_changed_etag");
            let root = validate_managed_models_root(&base.join("models"), true).unwrap();
            let payload_v2 = deterministic_payload(160 * 1024, 55);
            let sha_v2 = sha256_hex_bytes(&payload_v2);
            let sha_v2_leaked: &'static str = Box::leak(sha_v2.clone().into_boxed_str());

            let entry = make_synthetic_entry(
                "silueta",
                "silueta.onnx",
                "cdn-test.example.invalid",
                "https://cdn-test.example.invalid/silueta.onnx",
                payload_v2.len() as u64,
                sha_v2_leaked,
            );
            let cfg = ModelDownloadConfig {
                max_retries: 0,
                ..Default::default()
            };
            let target = validate_trusted_download_entry(&entry, &cfg).unwrap();

            {
                let lock = ModelOperationLock::acquire(&root, "silueta").unwrap();
                let mut ws = prepare_model_staging_in_root(&root, "silueta", &lock, None).unwrap();
                fs::write(ws.staging_dir.join("payload.part"), vec![0x11; 64 * 1024]).unwrap();
                write_staging_and_resume_state(
                    &ws.staging_dir,
                    "download_cancelled",
                    &target,
                    64 * 1024,
                    ResumeValidators {
                        etag: Some("\"v1\""),
                        last_modified: None,
                        total_bytes: Some(payload_v2.len() as u64),
                        supports_range: Some(true),
                    },
                )
                .unwrap();
                ws.preserve_interrupted_state();
            }

            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let p_srv = payload_v2.clone();
            let srv = std::thread::spawn(move || {
                // Request 1: sends 206 with changed ETag "v2"
                let (mut s1, _) = listener.accept().unwrap();
                let req1 = read_http_request(&mut s1);
                assert!(req1.contains("Range: bytes=65536-"));
                let rem = p_srv.len() - 65536;
                let hdr1 = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes 65536-{}/{}\r\nETag: \"v2\"\r\nConnection: close\r\n\r\n",
                    rem,
                    p_srv.len() - 1,
                    p_srv.len()
                );
                let _ = s1.write_all(hdr1.as_bytes());
                let _ = s1.write_all(&p_srv[65536..]);
                drop(s1);

                // Request 2: fresh request without Range -> full v2 payload
                let (mut s2, _) = listener.accept().unwrap();
                let req2 = read_http_request(&mut s2);
                assert!(!req2.contains("Range:"));
                let hdr2 = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"v2\"\r\nConnection: close\r\n\r\n",
                    p_srv.len()
                );
                s2.write_all(hdr2.as_bytes()).unwrap();
                s2.write_all(&p_srv).unwrap();
                let _ = s2.flush();
            });

            let transport =
                TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
            let res = download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &cfg,
                &transport,
                None,
                None,
                None,
            )
            .unwrap();
            srv.join().unwrap();

            assert!(res.restarted_due_to_validator_change);
            assert!(!res.used_range_resume);
            assert_eq!(res.actual_sha256, sha_v2);
            assert_eq!(
                fs::read(PathBuf::from(&res.inspection.model_dir).join("silueta.onnx")).unwrap(),
                payload_v2
            );
            let _ = remove_dir_no_follow(&base);
        }

        // Part B: Changed Last-Modified on 206 triggers safe restart from byte 0
        {
            let base = fresh_temp_models_base("step3_changed_lm");
            let root = validate_managed_models_root(&base.join("models"), true).unwrap();
            let payload_v2 = deterministic_payload(140 * 1024, 77);
            let sha_v2 = sha256_hex_bytes(&payload_v2);
            let sha_v2_leaked: &'static str = Box::leak(sha_v2.clone().into_boxed_str());

            let entry = make_synthetic_entry(
                "whisper-base",
                "base.pt",
                "cdn-test.example.invalid",
                "https://cdn-test.example.invalid/base.pt",
                payload_v2.len() as u64,
                sha_v2_leaked,
            );
            let cfg = ModelDownloadConfig {
                max_retries: 0,
                ..Default::default()
            };
            let target = validate_trusted_download_entry(&entry, &cfg).unwrap();

            {
                let lock = ModelOperationLock::acquire(&root, "whisper-base").unwrap();
                let mut ws =
                    prepare_model_staging_in_root(&root, "whisper-base", &lock, None).unwrap();
                fs::write(ws.staging_dir.join("payload.part"), vec![0x22; 64 * 1024]).unwrap();
                write_staging_and_resume_state(
                    &ws.staging_dir,
                    "download_cancelled",
                    &target,
                    64 * 1024,
                    ResumeValidators {
                        etag: None,
                        last_modified: Some("Wed, 21 Oct 2025 07:28:00 GMT"),
                        total_bytes: Some(payload_v2.len() as u64),
                        supports_range: Some(true),
                    },
                )
                .unwrap();
                ws.preserve_interrupted_state();
            }

            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let p_srv = payload_v2.clone();
            let srv = std::thread::spawn(move || {
                let (mut s1, _) = listener.accept().unwrap();
                let req1 = read_http_request(&mut s1);
                assert!(req1.contains("If-Range: Wed, 21 Oct 2025 07:28:00 GMT"));
                let rem = p_srv.len() - 65536;
                let hdr1 = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes 65536-{}/{}\r\nLast-Modified: Thu, 22 Oct 2025 08:00:00 GMT\r\nConnection: close\r\n\r\n",
                    rem,
                    p_srv.len() - 1,
                    p_srv.len()
                );
                let _ = s1.write_all(hdr1.as_bytes());
                drop(s1);

                let (mut s2, _) = listener.accept().unwrap();
                let req2 = read_http_request(&mut s2);
                assert!(!req2.contains("Range:"));
                let hdr2 = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nLast-Modified: Thu, 22 Oct 2025 08:00:00 GMT\r\nConnection: close\r\n\r\n",
                    p_srv.len()
                );
                s2.write_all(hdr2.as_bytes()).unwrap();
                s2.write_all(&p_srv).unwrap();
                let _ = s2.flush();
            });

            let transport =
                TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
            let res = download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &cfg,
                &transport,
                None,
                None,
                None,
            )
            .unwrap();
            srv.join().unwrap();

            assert!(res.restarted_due_to_validator_change);
            assert_eq!(res.actual_sha256, sha_v2);
            let _ = remove_dir_no_follow(&base);
        }
    }

    #[test]
    fn test_step3_6_invalid_content_range_rejected() {
        let base = fresh_temp_models_base("step3_bad_cr");
        let root = validate_managed_models_root(&base.join("models"), true).unwrap();
        let payload = deterministic_payload(128 * 1024, 9);
        let sha = sha256_hex_bytes(&payload);
        let sha_leaked: &'static str = Box::leak(sha.into_boxed_str());

        let entry = make_synthetic_entry(
            "whisper-small",
            "small.pt",
            "cdn-test.example.invalid",
            "https://cdn-test.example.invalid/small.pt",
            payload.len() as u64,
            sha_leaked,
        );
        let cfg = ModelDownloadConfig {
            max_retries: 0,
            ..Default::default()
        };
        let target = validate_trusted_download_entry(&entry, &cfg).unwrap();

        let bad_headers = [
            "Content-Range: bytes 0-131071/131072\r\nContent-Length: 131072\r\n", // wrong start
            "Content-Range: bytes 65536-65000/131072\r\nContent-Length: 65536\r\n", // start > end
            "Content-Range: bytes 65536-131071/*\r\nContent-Length: 65536\r\n", // unknown total
            "Content-Range: items 65536-131071/131072\r\nContent-Length: 65536\r\n", // non-bytes unit
            "Content-Length: 65536\r\n", // missing Content-Range on 206
        ];

        for bad_hdr in bad_headers {
            {
                let lock = ModelOperationLock::acquire(&root, "whisper-small").unwrap();
                let mut ws =
                    prepare_model_staging_in_root(&root, "whisper-small", &lock, None).unwrap();
                fs::write(ws.staging_dir.join("payload.part"), vec![0x55; 64 * 1024]).unwrap();
                write_staging_and_resume_state(
                    &ws.staging_dir,
                    "download_cancelled",
                    &target,
                    64 * 1024,
                    ResumeValidators {
                        etag: Some("\"cr-test\""),
                        last_modified: None,
                        total_bytes: Some(payload.len() as u64),
                        supports_range: Some(true),
                    },
                )
                .unwrap();
                ws.preserve_interrupted_state();
            }

            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let bad_owned = bad_hdr.to_string();
            let srv = std::thread::spawn(move || {
                let (mut s, _) = listener.accept().unwrap();
                let _ = read_http_request(&mut s);
                let resp = format!(
                    "HTTP/1.1 206 Partial Content\r\n{}ETag: \"cr-test\"\r\nConnection: close\r\n\r\n",
                    bad_owned
                );
                let _ = s.write_all(resp.as_bytes());
            });

            let transport =
                TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
            let err = download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &cfg,
                &transport,
                None,
                None,
                None,
            )
            .unwrap_err();
            srv.join().unwrap();
            assert_eq!(err.kind, ModelDownloadErrorKind::InvalidRangeResponse);
            let insp = inspect_model_in_root(&root, "whisper-small").unwrap();
            assert!(!insp.artifact_present);

            let _ = discard_interrupted_staging_in_root(&root, "whisper-small", true);
        }

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_step3_7_and_8_redirects_unapproved_hosts_and_http_downgrades() {
        let base = fresh_temp_models_base("step3_redirects");
        let root = validate_managed_models_root(&base.join("models"), true).unwrap();
        let payload = deterministic_payload(96 * 1024, 11);
        let sha = sha256_hex_bytes(&payload);
        let sha_leaked: &'static str = Box::leak(sha.clone().into_boxed_str());

        let entry = make_synthetic_entry(
            "whisper-medium",
            "medium.pt",
            "cdn1.test.invalid",
            "https://cdn1.test.invalid/medium.pt",
            payload.len() as u64,
            sha_leaked,
        );

        // 1. Valid allowlisted HTTPS redirect (cdn1 -> cdn2) succeeds
        {
            let l1 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let p1 = l1.local_addr().unwrap().port();
            let l2 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let p2 = l2.local_addr().unwrap().port();
            let p_srv = payload.clone();

            let t1 = std::thread::spawn(move || {
                let (mut s, _) = l1.accept().unwrap();
                let _ = read_http_request(&mut s);
                let resp = "HTTP/1.1 302 Found\r\nLocation: https://cdn2.test.invalid/mirror/medium.pt\r\nConnection: close\r\n\r\n";
                s.write_all(resp.as_bytes()).unwrap();
            });
            let t2 = std::thread::spawn(move || {
                let (mut s, _) = l2.accept().unwrap();
                let req = read_http_request(&mut s);
                assert!(req.contains("GET /mirror/medium.pt HTTP/1.1"));
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    p_srv.len()
                );
                s.write_all(hdr.as_bytes()).unwrap();
                s.write_all(&p_srv).unwrap();
            });

            let transport = TestLoopbackTransport::new(vec![
                ("cdn1.test.invalid", 443, p1),
                ("cdn2.test.invalid", 443, p2),
            ]);
            let cfg = ModelDownloadConfig {
                allowed_redirect_hosts: vec!["cdn2.test.invalid".to_string()],
                ..Default::default()
            };
            let res = download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &cfg,
                &transport,
                None,
                None,
                None,
            )
            .unwrap();
            t1.join().unwrap();
            t2.join().unwrap();
            assert_eq!(res.redirects_followed, 1);
            assert_eq!(res.actual_sha256, sha);
            delete_managed_model_with_entry_in_root(&root, &entry, true).unwrap();
        }

        // 2. Rejected redirects: unapproved host, HTTP downgrade, SSRF loopback, relative path, missing Location
        let bad_locations = [
            "Location: https://evil.example.invalid/medium.pt\r\n",
            "Location: http://cdn1.test.invalid/medium.pt\r\n",
            "Location: https://127.0.0.1/medium.pt\r\n",
            "Location: https://cdn1.test.invalid:8443/medium.pt\r\n",
            "Location: /relative/medium.pt\r\n",
            "", // missing Location
        ];
        for bad_loc in bad_locations {
            let l1 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let p1 = l1.local_addr().unwrap().port();
            let loc_owned = bad_loc.to_string();
            let t1 = std::thread::spawn(move || {
                let (mut s, _) = l1.accept().unwrap();
                let _ = read_http_request(&mut s);
                let resp = format!("HTTP/1.1 302 Found\r\n{}Connection: close\r\n\r\n", loc_owned);
                let _ = s.write_all(resp.as_bytes());
            });
            let transport = TestLoopbackTransport::new(vec![("cdn1.test.invalid", 443, p1)]);
            let cfg = ModelDownloadConfig::default();
            let err = download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &cfg,
                &transport,
                None,
                None,
                None,
            )
            .unwrap_err();
            t1.join().unwrap();
            assert_eq!(err.kind, ModelDownloadErrorKind::RedirectRejected);
            assert_eq!(
                inspect_model_in_root(&root, "whisper-medium")
                    .unwrap()
                    .install_state,
                ModelInstallState::NotInstalled
            );
        }

        // 3. Exceeding max_redirects fails closed
        {
            let l1 = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let p1 = l1.local_addr().unwrap().port();
            let t1 = std::thread::spawn(move || {
                for _ in 0..3 {
                    let (mut s, _) = l1.accept().unwrap();
                    let _ = read_http_request(&mut s);
                    let _ = s.write_all(b"HTTP/1.1 302 Found\r\nLocation: https://cdn1.test.invalid/loop\r\nConnection: close\r\n\r\n");
                }
            });
            let transport = TestLoopbackTransport::new(vec![("cdn1.test.invalid", 443, p1)]);
            let cfg = ModelDownloadConfig {
                max_redirects: 2,
                ..Default::default()
            };
            let err = download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &cfg,
                &transport,
                None,
                None,
                None,
            )
            .unwrap_err();
            t1.join().unwrap();
            assert_eq!(err.kind, ModelDownloadErrorKind::RedirectRejected);
        }

        // 4. Direct HTTP downgrade URL or unapproved initial host rejected before network I/O
        let http_entry = make_synthetic_entry(
            "whisper-medium",
            "medium.pt",
            "cdn1.test.invalid",
            "http://cdn1.test.invalid/medium.pt",
            payload.len() as u64,
            sha_leaked,
        );
        let unapproved_entry = make_synthetic_entry(
            "whisper-medium",
            "medium.pt",
            "127.0.0.1",
            "https://127.0.0.1/medium.pt",
            payload.len() as u64,
            sha_leaked,
        );
        let cfg = ModelDownloadConfig::default();
        assert_eq!(
            download_model_with_entry_and_transport_in_root(
                &root,
                &http_entry,
                &cfg,
                &WinHttpStreamTransport,
                None,
                None,
                None
            )
            .unwrap_err()
            .kind,
            ModelDownloadErrorKind::ValidationRejected
        );
        assert_eq!(
            download_model_with_entry_and_transport_in_root(
                &root,
                &unapproved_entry,
                &cfg,
                &WinHttpStreamTransport,
                None,
                None,
                None
            )
            .unwrap_err()
            .kind,
            ModelDownloadErrorKind::ValidationRejected
        );

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_step3_9_and_10_wrong_sha256_wrong_size_max_limit_and_disk_space() {
        let base = fresh_temp_models_base("step3_integrity_size");
        let root = validate_managed_models_root(&base.join("models"), true).unwrap();
        let good_payload = deterministic_payload(128 * 1024, 3);
        let good_sha = sha256_hex_bytes(&good_payload);
        let good_sha_leaked: &'static str = Box::leak(good_sha.clone().into_boxed_str());

        let entry = make_synthetic_entry(
            "isnet-general-use",
            "isnet.onnx",
            "cdn-test.example.invalid",
            "https://cdn-test.example.invalid/isnet.onnx",
            good_payload.len() as u64,
            good_sha_leaked,
        );

        // Install valid v1 first
        {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let p_srv = good_payload.clone();
            let t = std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let _ = read_http_request(&mut s);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    p_srv.len()
                );
                s.write_all(hdr.as_bytes()).unwrap();
                s.write_all(&p_srv).unwrap();
            });
            let transport = TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
            download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &ModelDownloadConfig::default(),
                &transport,
                None,
                None,
                None,
            )
            .unwrap();
            t.join().unwrap();
        }

        // Wrong SHA-256 (exact expected size, tampered bytes) -> IntegrityMismatch & preserves v1
        {
            let bad_payload = deterministic_payload(128 * 1024, 99);
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let t = std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let _ = read_http_request(&mut s);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    bad_payload.len()
                );
                s.write_all(hdr.as_bytes()).unwrap();
                s.write_all(&bad_payload).unwrap();
            });
            let transport = TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
            let cfg = ModelDownloadConfig {
                replace_existing_confirmed: true,
                ..Default::default()
            };
            let err = download_model_with_entry_and_transport_in_root(
                &root, &entry, &cfg, &transport, None, None, None,
            )
            .unwrap_err();
            t.join().unwrap();
            assert_eq!(err.kind, ModelDownloadErrorKind::IntegrityMismatch);

            let still_v1 = inspect_model_with_entry_in_root(&root, &entry).unwrap();
            assert_eq!(still_v1.install_state, ModelInstallState::InstalledVerified);
            assert_eq!(still_v1.actual_sha256.as_deref(), Some(good_sha.as_str()));
        }

        delete_managed_model_with_entry_in_root(&root, &entry, true).unwrap();

        // Wrong declared Content-Length -> SizeMismatch
        {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let t = std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let _ = read_http_request(&mut s);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 999999\r\nConnection: close\r\n\r\n");
            });
            let transport = TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
            let err = download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &ModelDownloadConfig::default(),
                &transport,
                None,
                None,
                None,
            )
            .unwrap_err();
            t.join().unwrap();
            assert_eq!(err.kind, ModelDownloadErrorKind::SizeMismatch);
        }

        // Streamed overflow without Content-Length -> SizeMismatch
        {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let t = std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let _ = read_http_request(&mut s);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
                let _ = s.write_all(&vec![0x77; 200 * 1024]);
            });
            let transport = TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
            let err = download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &ModelDownloadConfig::default(),
                &transport,
                None,
                None,
                None,
            )
            .unwrap_err();
            t.join().unwrap();
            assert_eq!(err.kind, ModelDownloadErrorKind::SizeMismatch);
        }

        // Exceeds configured max_artifact_size_bytes -> SizeMismatch before network
        {
            let cfg = ModelDownloadConfig {
                max_artifact_size_bytes: 64 * 1024,
                ..Default::default()
            };
            let err = download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &cfg,
                &WinHttpStreamTransport,
                None,
                None,
                None,
            )
            .unwrap_err();
            assert_eq!(err.kind, ModelDownloadErrorKind::SizeMismatch);
        }

        // Insufficient disk space -> InsufficientDiskSpace
        {
            let cfg = ModelDownloadConfig {
                min_free_disk_margin_bytes: u64::MAX / 2,
                ..Default::default()
            };
            let err = download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &cfg,
                &WinHttpStreamTransport,
                None,
                None,
                None,
            )
            .unwrap_err();
            assert_eq!(err.kind, ModelDownloadErrorKind::InsufficientDiskSpace);
        }

        assert_eq!(
            inspect_model_in_root(&root, "isnet-general-use")
                .unwrap()
                .install_state,
            ModelInstallState::NotInstalled
        );
        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_step3_11_timeout_cancellation_and_partial_cleanup_recovery() {
        let base = fresh_temp_models_base("step3_timeout_cancel");
        let root = validate_managed_models_root(&base.join("models"), true).unwrap();
        let payload = deterministic_payload(192 * 1024, 42);
        let sha = sha256_hex_bytes(&payload);
        let sha_leaked: &'static str = Box::leak(sha.into_boxed_str());

        let entry = make_synthetic_entry(
            "whisper-large",
            "large-v3.pt",
            "cdn-test.example.invalid",
            "https://cdn-test.example.invalid/large-v3.pt",
            payload.len() as u64,
            sha_leaked,
        );

        // 1. Read/overall timeout -> TimedOut & never installed
        {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let t = std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let _ = read_http_request(&mut s);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 196608\r\nConnection: close\r\n\r\n");
                let _ = s.write_all(&vec![0x10; 16 * 1024]);
                let _ = s.flush();
                std::thread::sleep(Duration::from_millis(500));
            });
            let transport = TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
            let cfg = ModelDownloadConfig {
                read_timeout: Duration::from_millis(120),
                overall_timeout: Duration::from_millis(200),
                max_retries: 0,
                ..Default::default()
            };
            let err = download_model_with_entry_and_transport_in_root(
                &root, &entry, &cfg, &transport, None, None, None,
            )
            .unwrap_err();
            t.join().unwrap();
            assert_eq!(err.kind, ModelDownloadErrorKind::TimedOut);
            let insp = inspect_model_in_root(&root, "whisper-large").unwrap();
            assert_eq!(insp.install_state, ModelInstallState::PartialResumable);
            assert!(!insp.artifact_present);

            // Cleanup via Step 2 API
            let cleaned = discard_interrupted_staging_in_root(&root, "whisper-large", true).unwrap();
            assert_eq!(cleaned.removed_dirs, 1);
            assert_eq!(
                inspect_model_in_root(&root, "whisper-large")
                    .unwrap()
                    .install_state,
                ModelInstallState::NotInstalled
            );
        }

        // 2. Cancellation with preserve_partial_on_cancel = false cleans up completely
        {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let p_srv = payload.clone();
            let t = std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let _ = read_http_request(&mut s);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    p_srv.len()
                );
                let _ = s.write_all(hdr.as_bytes());
                let _ = s.write_all(&p_srv[..64 * 1024]);
                let _ = s.flush();
                std::thread::sleep(Duration::from_millis(250));
            });
            let transport = TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
            let cfg = ModelDownloadConfig {
                preserve_partial_on_cancel: false,
                max_retries: 0,
                ..Default::default()
            };
            let cancel = AtomicBool::new(false);
            let mut prog = |_s: &str, _p: u8, got: Option<u64>, _t: Option<u64>, _d: bool| {
                if got.unwrap_or(0) >= 64 * 1024 {
                    cancel.store(true, Ordering::Release);
                }
            };
            let err = download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &cfg,
                &transport,
                Some(&cancel),
                Some(&mut prog),
                None,
            )
            .unwrap_err();
            t.join().unwrap();
            assert_eq!(err.kind, ModelDownloadErrorKind::Cancelled);
            assert!(!err.partial_preserved);
            assert_eq!(
                inspect_model_in_root(&root, "whisper-large")
                    .unwrap()
                    .install_state,
                ModelInstallState::NotInstalled
            );
        }

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_step3_12_concurrent_lock_contention_and_truncated_stream() {
        let base = fresh_temp_models_base("step3_concurrency_trunc");
        let root = validate_managed_models_root(&base.join("models"), true).unwrap();
        let payload = deterministic_payload(128 * 1024, 61);
        let sha = sha256_hex_bytes(&payload);
        let sha_leaked: &'static str = Box::leak(sha.clone().into_boxed_str());

        let entry = make_synthetic_entry(
            "whisper-turbo",
            "large-v3-turbo.pt",
            "cdn-test.example.invalid",
            "https://cdn-test.example.invalid/large-v3-turbo.pt",
            payload.len() as u64,
            sha_leaked,
        );

        // 1. Concurrent download attempt on same model_id fails closed with LockContended
        {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let p_srv = payload.clone();
            let (tx_mid, rx_mid) = std::sync::mpsc::channel::<()>();
            let (tx_go, rx_go) = std::sync::mpsc::channel::<()>();

            let srv = std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let _ = read_http_request(&mut s);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    p_srv.len()
                );
                s.write_all(hdr.as_bytes()).unwrap();
                s.write_all(&p_srv[..64 * 1024]).unwrap();
                let _ = s.flush();
                let _ = tx_mid.send(());
                let _ = rx_go.recv();
                s.write_all(&p_srv[64 * 1024..]).unwrap();
                let _ = s.flush();
            });

            let root_t1 = root.clone();
            let entry_t1 = entry.clone();
            let t1 = std::thread::spawn(move || {
                let transport =
                    TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
                download_model_with_entry_and_transport_in_root(
                    &root_t1,
                    &entry_t1,
                    &ModelDownloadConfig::default(),
                    &transport,
                    None,
                    None,
                    None,
                )
            });

            rx_mid.recv().unwrap();

            // Contender must fail immediately with LockContended
            let err2 = download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &ModelDownloadConfig::default(),
                &WinHttpStreamTransport,
                None,
                None,
                None,
            )
            .unwrap_err();
            assert_eq!(err2.kind, ModelDownloadErrorKind::LockContended);

            let _ = tx_go.send(());
            let res1 = t1.join().unwrap().unwrap();
            srv.join().unwrap();
            assert_eq!(res1.actual_sha256, sha);
            delete_managed_model_with_entry_in_root(&root, &entry, true).unwrap();
        }

        // 1b. Cross-process OS lock held by another process blocks download with LockContended
        {
            let exe = std::env::current_exe().unwrap();
            let mut holder = std::process::Command::new(&exe)
                .args([
                    "--exact",
                    "model_manager::tests::test_step2_3_cross_process_model_lock_helper_entrypoint",
                    "--nocapture",
                ])
                .env("FPM_MODEL_LOCK_HELPER", "1")
                .env("FPM_TEST_MODEL_LOCK_ROOT", root.to_string_lossy().as_ref())
                .env("FPM_TEST_MODEL_LOCK_ID", "whisper-turbo")
                .env("FPM_TEST_MODEL_LOCK_MODE", "hold")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();

            let holder_stdout = holder.stdout.take().unwrap();
            let mut reader = std::io::BufReader::new(holder_stdout);
            let mut line = String::new();
            use std::io::BufRead;
            loop {
                line.clear();
                let n = reader.read_line(&mut line).unwrap();
                if n == 0 || line.contains("MODEL_LOCK_ACQUIRED") {
                    break;
                }
            }
            assert!(line.contains("MODEL_LOCK_ACQUIRED"));

            let err_xproc = download_model_with_entry_and_transport_in_root(
                &root,
                &entry,
                &ModelDownloadConfig::default(),
                &WinHttpStreamTransport,
                None,
                None,
                None,
            )
            .unwrap_err();
            assert_eq!(err_xproc.kind, ModelDownloadErrorKind::LockContended);

            let _ = holder.kill();
            let _ = holder.wait();
        }

        // 2. Truncated TCP stream mid-transfer NEVER becomes an installed model
        {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let p_srv = payload.clone();
            let srv = std::thread::spawn(move || {
                let (mut s, _) = l.accept().unwrap();
                let _ = read_http_request(&mut s);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                    p_srv.len()
                );
                s.write_all(hdr.as_bytes()).unwrap();
                s.write_all(&p_srv[..40_000]).unwrap();
                let _ = s.flush();
                drop(s);
            });
            let transport =
                TestLoopbackTransport::new(vec![("cdn-test.example.invalid", 443, port)]);
            let cfg = ModelDownloadConfig {
                max_retries: 0,
                ..Default::default()
            };
            let err = download_model_with_entry_and_transport_in_root(
                &root, &entry, &cfg, &transport, None, None, None,
            )
            .unwrap_err();
            srv.join().unwrap();
            assert_eq!(err.kind, ModelDownloadErrorKind::NetworkError);
            assert!(err.partial_preserved);

            let insp = inspect_model_in_root(&root, "whisper-turbo").unwrap();
            assert_eq!(insp.install_state, ModelInstallState::PartialResumable);
            assert!(!insp.artifact_present);
            assert!(!insp.trusted_provenance);
        }

        let _ = remove_dir_no_follow(&base);
    }
}

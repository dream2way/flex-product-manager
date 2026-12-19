use crate::addons::validate_package_id;
use crate::model_manager::{
    ensure_non_reparse_subdir, join_safe_rel_path, sanitize_model_log_text,
    validate_model_download_url, validate_safe_relative_artifact_path, validate_sha256_hex,
    HttpStreamTransport, IntegrityMode, ModelAvailability, ModelDownloadConfig,
    ModelMetadataStatus, ModelProvenance, WinHttpStreamTransport,
};
use crate::panels::is_metadata_reparse_point;
use crate::python_environment::{
    check_ancestors_and_self_reparse_free, check_available_disk_space,
    check_existing_tree_reparse_free, compute_file_sha256,
    create_named_environment_from_interpreter_in_root, create_named_environment_from_path_in_root,
    ensure_inside_managed_root_for, inspect_environment_in_root, list_environments_in_root,
    next_staging_seq, paths_equal_case_insensitive, prepare_repair_environment_in_root,
    reject_raw_dot_segments, remove_dir_no_follow, remove_environment_in_root,
    resolve_windows_local_appdata, unix_now, validate_environment_id, validate_managed_root_for,
    CreateEnvironmentResult, EnvironmentInspectionResult, EnvironmentStatus, ManagedResourceLock,
    RemoveEnvironmentResult, RepairEnvironmentResult, APP_IDENTIFIER, MIN_REQUIRED_FREE_DISK_BYTES,
};
use crate::python_manager::{validate_python_candidate_path, ManagedPythonInterpreter};
use crate::python_packages::{
    ensure_pip_bootstrapped_in_venv, probe_installed_distributions,
    run_streaming_python_subprocess_with_env, run_streaming_python_subprocess_with_env_policy,
    PackageLogCb, PackageProgressCb, SubprocessStatus, DEFAULT_ENSUREPIP_TIMEOUT,
    DEFAULT_PIP_OPERATION_TIMEOUT,
};
use crate::remote_acquisition::{stream_verified_https_spec_to_file, VerifiedStreamSpec};
use crate::storage::{self, canonicalize_existing_or_ancestor, validate_windows_local_path};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const STT_CATALOG_SCHEMA_VERSION: u32 = 1;
pub const STT_DEPENDENCY_SPEC_VERSION: u32 = 1;
pub const STT_RECEIPT_SCHEMA_VERSION: u32 = 1;
pub const STT_RECEIPT_FORMAT: &str = "fpm-stt-receipt-v1";
pub const STT_RECEIPT_INTEGRITY_DOMAIN: &str = "FPM-STT-RECEIPT-V1";
pub const STT_RECEIPT_FILENAME: &str = ".fpm_stt_receipt.json";
pub const STT_MODELS_MANAGED_DIRNAME: &str = "stt_models";
pub const STT_ENGINES_SUBDIR: &str = "stt_engines";
pub const STT_STAGING_SUBDIR: &str = ".staging";
pub const STT_LOGS_SUBDIR: &str = ".logs";
pub const STT_LOG_FILENAME: &str = "stt_provisioning.jsonl";
pub const MAX_STT_SCAN_ENTRIES: usize = 256;
pub const MAX_STT_RECEIPT_BYTES: u64 = 512 * 1024;
pub const DEFAULT_STT_RUNNER_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_STT_LOG_BYTES: u64 = 1024 * 1024;

/// Fixed, compiled-in clean-room runner verification script executed via `python -I -c`.
/// Never reads external scripts, never enables `trust_remote_code=True`, and outputs bounded JSON.
const CLEANROOM_STT_RUNNER_SCRIPT: &str = r#"
import json, os, pathlib, sys
op_mode = os.environ.get("FPM_STT_MODE", "")
cache_env = os.environ.get("FPM_STT_CACHE_ENV", "")
cache_dir = os.environ.get(cache_env, "") if cache_env else ""
engine_id = os.environ.get("FPM_STT_ENGINE_ID", "")
offline = os.environ.get("HF_HUB_OFFLINE")
trust = os.environ.get("FPM_TRUST_REMOTE_CODE", "")
if trust != "0":
    sys.stderr.write("trust_remote_code must remain disabled\n")
    sys.exit(2)
if op_mode not in ("prefetch_download", "offline_verification"):
    sys.stderr.write("invalid STT runner mode\n")
    sys.exit(4)
if op_mode == "offline_verification" and offline != "1":
    sys.stderr.write("HF_HUB_OFFLINE=1 required in offline verification mode\n")
    sys.exit(5)
if op_mode == "prefetch_download" and offline == "1":
    sys.stderr.write("HF_HUB_OFFLINE=1 must not be set in prefetch mode\n")
    sys.exit(6)
if not cache_dir or not pathlib.Path(cache_dir).is_dir():
    sys.stderr.write("cache directory missing\n")
    sys.exit(3)
print(json.dumps({"engine_id": engine_id, "mode": op_mode, "cache_env": cache_env, "hf_hub_offline": offline, "trust_remote_code": False, "ok": True}))
"#;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttEngineDiscoveryState {
    ProvisioningNotImplemented,
    GatedAccessUnavailable,
    ExistingCacheDetectedUnverified,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SttEngineCatalogEntry {
    pub id: &'static str,
    pub display_name: &'static str,
    pub provider: &'static str,
    pub gated: bool,
    pub terms_url: Option<&'static str>,
    pub huggingface_repos: &'static [&'static str],
    pub reference_package_hints: &'static [&'static str],
    pub package_pins_verified: bool,
    pub reference_size_note: Option<&'static str>,
    pub expected_size_bytes: Option<u64>,
    pub expected_sha256: Option<&'static str>,
    pub requires_isolated_env: bool,
    pub provisioning_enabled: bool,
    pub huggingface_auth_supported: bool,
    pub provenance: ModelProvenance,
    pub metadata_status: ModelMetadataStatus,
    pub integrity_mode: IntegrityMode,
    pub availability: ModelAvailability,
    pub notes: &'static str,
}

pub const STT_ENGINE_CATALOG: [SttEngineCatalogEntry; 5] = [
    SttEngineCatalogEntry {
        id: "qwen3-asr",
        display_name: "Qwen3-ASR 0.6B",
        provider: "Alibaba",
        gated: false,
        terms_url: None,
        huggingface_repos: &["Qwen/Qwen3-ASR-0.6B", "Qwen/Qwen3-ForcedAligner-0.6B"],
        reference_package_hints: &["qwen-asr==0.0.6", "transformers==4.57.6", "accelerate==1.12.0"],
        package_pins_verified: false,
        reference_size_note: Some("Reference notes ~1.9 GB + 1.9 GB aligner across 30 languages; exact byte size and SHA-256 remain unresolved."),
        expected_size_bytes: None,
        expected_sha256: None,
        requires_isolated_env: true,
        provisioning_enabled: false,
        huggingface_auth_supported: false,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        notes: "Catalog and read-only discovery only; isolated venv provisioning and model prefetch are not enabled in Milestone 6 Step 1.",
    },
    SttEngineCatalogEntry {
        id: "moonshine",
        display_name: "Moonshine Medium",
        provider: "Moonshine AI",
        gated: false,
        terms_url: None,
        huggingface_repos: &[],
        reference_package_hints: &["moonshine-voice"],
        package_pins_verified: false,
        reference_size_note: Some("Reference notes ~420 MB across 10 languages; exact byte size and SHA-256 remain unresolved."),
        expected_size_bytes: None,
        expected_sha256: None,
        requires_isolated_env: true,
        provisioning_enabled: false,
        huggingface_auth_supported: false,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        notes: "Catalog and read-only discovery only; isolated venv provisioning and cache prefetch remain disabled in Step 1.",
    },
    SttEngineCatalogEntry {
        id: "canary",
        display_name: "NVIDIA Canary 1B v2",
        provider: "NVIDIA",
        gated: false,
        terms_url: None,
        huggingface_repos: &["nvidia/canary-1b-v2"],
        reference_package_hints: &[],
        package_pins_verified: false,
        reference_size_note: Some("Reference notes ~4 GB across 25 European languages; exact PyPI dependencies, byte size, and SHA-256 remain unresolved."),
        expected_size_bytes: None,
        expected_sha256: None,
        requires_isolated_env: true,
        provisioning_enabled: false,
        huggingface_auth_supported: false,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        notes: "Catalog and read-only discovery only; clean-room runtime package dependencies remain unresolved.",
    },
    SttEngineCatalogEntry {
        id: "indicconformer",
        display_name: "AI4Bharat IndicConformer 600M",
        provider: "AI4Bharat",
        gated: true,
        terms_url: Some("https://huggingface.co/ai4bharat/indic-conformer-600m-multilingual"),
        huggingface_repos: &["ai4bharat/indic-conformer-600m-multilingual"],
        reference_package_hints: &[],
        package_pins_verified: false,
        reference_size_note: Some("Reference notes ~2.4 GB across 22 Indian languages; gated Hugging Face access required."),
        expected_size_bytes: None,
        expected_sha256: None,
        requires_isolated_env: true,
        provisioning_enabled: false,
        huggingface_auth_supported: false,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        notes: "Gated Hugging Face model; token storage and gated model provisioning are intentionally excluded.",
    },
    SttEngineCatalogEntry {
        id: "sravaani",
        display_name: "SraVaani 1.0",
        provider: "IISc / ARTPARK",
        gated: true,
        terms_url: Some("https://huggingface.co/ARTPARK-IISc/SraVaani-1.0"),
        huggingface_repos: &["ARTPARK-IISc/SraVaani-1.0"],
        reference_package_hints: &[],
        package_pins_verified: false,
        reference_size_note: Some("Reference notes ~900 MB across 63 Indian languages; gated Hugging Face access required."),
        expected_size_bytes: None,
        expected_sha256: None,
        requires_isolated_env: true,
        provisioning_enabled: false,
        huggingface_auth_supported: false,
        provenance: ModelProvenance::Unresolved,
        metadata_status: ModelMetadataStatus::Unresolved,
        integrity_mode: IntegrityMode::SignedManifestPending,
        availability: ModelAvailability::UnavailableUnresolvedSource,
        notes: "Gated Hugging Face model; token storage and gated model provisioning are intentionally excluded.",
    },
];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SttEngineDiscoveryStatus {
    pub engine_id: String,
    pub display_name: String,
    pub provider: String,
    pub gated: bool,
    pub terms_url: Option<String>,
    pub huggingface_repos: Vec<String>,
    pub discovery_state: SttEngineDiscoveryState,
    pub ready_for_inference: bool,
    pub provisioning_enabled: bool,
    pub huggingface_auth_supported: bool,
    pub expected_cache_dir: String,
    pub cache_dir_exists: bool,
    pub detected_cache_file_count: usize,
    pub provenance: ModelProvenance,
    pub availability: ModelAvailability,
    pub diagnostic_note: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SttDiscoveryReport {
    pub schema_version: u32,
    pub stt_models_dir: String,
    pub stt_models_dir_exists: bool,
    pub python_envs_root: String,
    pub valid_managed_env_count: usize,
    pub truncated: bool,
    pub skipped_reparse_entries: usize,
    pub engines: Vec<SttEngineDiscoveryStatus>,
    pub scan_warnings: Vec<String>,
}

pub fn list_stt_engine_catalog() -> &'static [SttEngineCatalogEntry] {
    &STT_ENGINE_CATALOG
}

pub fn validate_stt_engine_id(raw_id: &str) -> Result<String, String> {
    if raw_id.trim() != raw_id {
        return Err("STT engine identifier cannot contain leading or trailing whitespace.".to_string());
    }
    validate_package_id(raw_id)?;
    if STT_ENGINE_CATALOG.iter().any(|e| e.id == raw_id) {
        Ok(raw_id.to_string())
    } else {
        Err(format!(
            "Unknown STT engine identifier '{}': rejected by Milestone 6 allowlist.",
            raw_id
        ))
    }
}

pub fn lookup_stt_engine(engine_id: &str) -> Result<&'static SttEngineCatalogEntry, String> {
    let id = validate_stt_engine_id(engine_id)?;
    STT_ENGINE_CATALOG
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| format!("Unknown STT engine '{}'.", id))
}

pub fn validate_stt_catalog_entries(entries: &[SttEngineCatalogEntry]) -> Result<(), String> {
    let mut seen_ids = HashSet::new();
    for entry in entries {
        validate_package_id(entry.id)?;
        if !seen_ids.insert(entry.id.to_ascii_lowercase()) {
            return Err(format!("Duplicate STT engine ID '{}'.", entry.id));
        }
        if entry.display_name.trim().is_empty() || entry.provider.trim().is_empty() {
            return Err(format!(
                "STT engine '{}' must declare non-empty display_name and provider.",
                entry.id
            ));
        }
        if entry.gated && entry.terms_url.is_none() {
            return Err(format!(
                "Gated STT engine '{}' must preserve its reference terms URL.",
                entry.id
            ));
        }
        if entry.provisioning_enabled || entry.huggingface_auth_supported {
            return Err(format!(
                "STT engine '{}' must remain non-provisioning in Step 1.",
                entry.id
            ));
        }
        if (entry.expected_sha256.is_none() || !entry.package_pins_verified)
            && (entry.provenance == ModelProvenance::VerifiedTrusted
                || entry.metadata_status == ModelMetadataStatus::Verified
                || entry.availability == ModelAvailability::VerifiedSourceReady)
        {
            return Err(format!(
                "STT engine '{}' claims verified provenance or availability without verified pins and SHA-256.",
                entry.id
            ));
        }
    }
    Ok(())
}

fn validate_readonly_stt_models_dir(stt_models_dir: &Path) -> Result<(PathBuf, bool), String> {
    let raw = stt_models_dir.to_string_lossy();
    reject_raw_dot_segments(&raw)?;
    let validated = storage::validate_windows_local_path(&raw)?;
    check_ancestors_and_self_reparse_free(&validated, true)?;

    if !validated.exists() {
        let canon = canonicalize_existing_or_ancestor(&validated)?;
        return Ok((canon, false));
    }

    let meta = fs::symlink_metadata(&validated).map_err(|e| {
        format!(
            "Failed inspecting STT models directory '{}': {}",
            validated.display(),
            e
        )
    })?;
    if is_metadata_reparse_point(&meta) {
        return Err(format!(
            "Refusing STT models directory '{}': path is a symlink or junction reparse point.",
            validated.display()
        ));
    }
    if !meta.is_dir() {
        return Err(format!(
            "STT models path '{}' exists as a file, not a directory.",
            validated.display()
        ));
    }
    let canon = fs::canonicalize(&validated).map_err(|e| {
        format!(
            "Failed canonicalizing STT models directory '{}': {}",
            validated.display(),
            e
        )
    })?;
    let clean = storage::strip_verbatim_disk_prefix(&canon)?;
    check_ancestors_and_self_reparse_free(&clean, true)?;
    Ok((clean, true))
}

fn count_bounded_files_depth_one(
    dir: &Path,
    skipped_reparse: &mut usize,
    truncated: &mut bool,
) -> (bool, usize) {
    if !dir.exists() {
        return (false, 0);
    }
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return (false, 0);
    };
    if is_metadata_reparse_point(&meta) || !meta.is_dir() {
        *skipped_reparse += 1;
        return (false, 0);
    }

    let Ok(rd) = fs::read_dir(dir) else {
        return (true, 0);
    };
    let mut files = 0usize;
    let mut examined = 0usize;
    for entry in rd.flatten() {
        examined += 1;
        if examined > MAX_STT_SCAN_ENTRIES {
            *truncated = true;
            break;
        }
        let Ok(cmeta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if is_metadata_reparse_point(&cmeta) {
            *skipped_reparse += 1;
            continue;
        }
        if cmeta.is_file() {
            files += 1;
        }
    }
    (true, files)
}

/// Read-only discovery of STT engine catalog state and any existing local cache directory presence.
/// Does NOT create directories, create virtual environments, install pip packages, access Hugging Face credentials,
/// invoke external Python helper scripts, or download model weights.
pub fn scan_stt_engines_readonly(
    stt_models_dir: &Path,
    python_envs_root: &Path,
) -> Result<SttDiscoveryReport, String> {
    let (canon_models_dir, stt_models_dir_exists) = validate_readonly_stt_models_dir(stt_models_dir)?;
    let canon_envs_root = validate_managed_root_for(python_envs_root, false, "Python environment")?;

    let mut scan_warnings = Vec::new();
    let valid_managed_env_count = if canon_envs_root.is_dir() {
        match list_environments_in_root(&canon_envs_root) {
            Ok(envs) => envs
                .into_iter()
                .filter(|e| e.status == EnvironmentStatus::Valid)
                .count(),
            Err(e) => {
                scan_warnings.push(sanitize_model_log_text(&e));
                0
            }
        }
    } else {
        0
    };

    let mut truncated = false;
    let mut skipped_reparse_entries = 0usize;
    let mut engines = Vec::with_capacity(STT_ENGINE_CATALOG.len());

    let engine_cache_base = canon_models_dir.join("stt_engines");
    let mut cache_base_safe = stt_models_dir_exists;
    if cache_base_safe && engine_cache_base.exists() {
        match fs::symlink_metadata(&engine_cache_base) {
            Ok(meta) => {
                if is_metadata_reparse_point(&meta) || !meta.is_dir() {
                    skipped_reparse_entries += 1;
                    cache_base_safe = false;
                    scan_warnings.push(sanitize_model_log_text(&format!(
                        "Skipped unsafe reparse point or non-directory at '{}'.",
                        engine_cache_base.display()
                    )));
                }
            }
            Err(e) => {
                cache_base_safe = false;
                scan_warnings.push(sanitize_model_log_text(&format!(
                    "Unable to inspect '{}': {}",
                    engine_cache_base.display(),
                    e
                )));
            }
        }
    }

    for entry in &STT_ENGINE_CATALOG {
        let engine_dir = engine_cache_base.join(entry.id);
        let (cache_dir_exists, detected_cache_file_count) = if cache_base_safe {
            count_bounded_files_depth_one(
                &engine_dir,
                &mut skipped_reparse_entries,
                &mut truncated,
            )
        } else {
            (false, 0)
        };

        let discovery_state = if entry.gated {
            SttEngineDiscoveryState::GatedAccessUnavailable
        } else if cache_dir_exists && detected_cache_file_count > 0 {
            SttEngineDiscoveryState::ExistingCacheDetectedUnverified
        } else {
            SttEngineDiscoveryState::ProvisioningNotImplemented
        };

        let diagnostic_note = if entry.gated {
            "Gated Hugging Face model; credential storage and weight provisioning remain disabled in Milestone 6 Step 1."
        } else if cache_dir_exists {
            "Existing directory detected without verified provisioning receipt; engine is NOT marked ready without verified environment and checksums."
        } else {
            "Not provisioned; isolated venv creation, pip package pins, and model weight downloads remain disabled in Step 1."
        };

        engines.push(SttEngineDiscoveryStatus {
            engine_id: entry.id.to_string(),
            display_name: entry.display_name.to_string(),
            provider: entry.provider.to_string(),
            gated: entry.gated,
            terms_url: entry.terms_url.map(str::to_string),
            huggingface_repos: entry
                .huggingface_repos
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            discovery_state,
            ready_for_inference: false,
            provisioning_enabled: entry.provisioning_enabled,
            huggingface_auth_supported: entry.huggingface_auth_supported,
            expected_cache_dir: engine_dir.to_string_lossy().to_string(),
            cache_dir_exists,
            detected_cache_file_count,
            provenance: entry.provenance,
            availability: entry.availability,
            diagnostic_note: diagnostic_note.to_string(),
        });
    }

    if truncated {
        scan_warnings.push(format!(
            "STT cache directory file counting reached bounded limit of {} entries.",
            MAX_STT_SCAN_ENTRIES
        ));
    }

    Ok(SttDiscoveryReport {
        schema_version: STT_CATALOG_SCHEMA_VERSION,
        stt_models_dir: canon_models_dir.to_string_lossy().to_string(),
        stt_models_dir_exists,
        python_envs_root: canon_envs_root.to_string_lossy().to_string(),
        valid_managed_env_count,
        truncated,
        skipped_reparse_entries,
        engines,
        scan_warnings,
    })
}

// =========================================================================
// Phase 4B Milestone 6 - Step 4B: STT Provisioning Foundation
// =========================================================================

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttEngineStack {
    Qwen,
    Moonshine,
    Hf,
}

impl SttEngineStack {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Qwen => "qwen",
            Self::Moonshine => "moonshine",
            Self::Hf => "hf",
        }
    }

    pub fn cache_env_var(self) -> &'static str {
        match self {
            Self::Moonshine => "FLEX_MOONSHINE_CACHE",
            Self::Qwen | Self::Hf => "HF_HOME",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttEngineTier {
    Top,
    India,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttComputeBackend {
    Cpu,
    Cuda,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttTorchPolicy {
    CpuOnlyBaseline,
}

impl SttTorchPolicy {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CpuOnlyBaseline => "cpu_only_baseline",
        }
    }

    pub fn cuda_supported(self) -> bool {
        false
    }

    pub fn compute_backend(self) -> SttComputeBackend {
        SttComputeBackend::Cpu
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttDependencyVerificationState {
    VerifiedReady,
    DependencyUnverified,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttReceiptVerificationStatus {
    Verified,
    MetadataPending,
    DependencyUnverified,
    IntegrityFailed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttProvisioningErrorKind {
    InvalidEngineId,
    GatedAccessUnavailable,
    DependencyUnverified,
    UnsupportedComputeBackend,
    MetadataPending,
    ValidationRejected,
    LockContended,
    InsufficientDiskSpace,
    EnvironmentError,
    PackageInstallFailed,
    RunnerFailed,
    SizeMismatch,
    IntegrityMismatch,
    Cancelled,
    TimedOut,
    PromotionFailed,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SttProvisioningError {
    pub kind: SttProvisioningErrorKind,
    pub message: String,
}

impl SttProvisioningError {
    pub(crate) fn new(kind: SttProvisioningErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: sanitize_stt_log_text(&message.into()),
        }
    }
}

impl fmt::Display for SttProvisioningError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for SttProvisioningError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SttPackageRequirement {
    pub pip_name: &'static str,
    pub pinned_version: Option<&'static str>,
    pub is_torch_family: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SttEngineSpecification {
    pub id: &'static str,
    pub env_id: &'static str,
    pub display_name: &'static str,
    pub tier: SttEngineTier,
    pub stack: SttEngineStack,
    pub gated: bool,
    pub spec_version: u32,
    pub packages: &'static [SttPackageRequirement],
}

const QWEN_PACKAGES: [SttPackageRequirement; 4] = [
    SttPackageRequirement {
        pip_name: "qwen-asr",
        pinned_version: Some("0.0.6"),
        is_torch_family: false,
    },
    SttPackageRequirement {
        pip_name: "torch",
        pinned_version: None,
        is_torch_family: true,
    },
    SttPackageRequirement {
        pip_name: "transformers",
        pinned_version: Some("4.57.6"),
        is_torch_family: false,
    },
    SttPackageRequirement {
        pip_name: "accelerate",
        pinned_version: Some("1.12.0"),
        is_torch_family: false,
    },
];

const MOONSHINE_PACKAGES: [SttPackageRequirement; 1] = [SttPackageRequirement {
    pip_name: "moonshine-voice",
    pinned_version: None,
    is_torch_family: false,
}];

const HF_STACK_PACKAGES: [SttPackageRequirement; 9] = [
    SttPackageRequirement {
        pip_name: "torch",
        pinned_version: None,
        is_torch_family: true,
    },
    SttPackageRequirement {
        pip_name: "torchaudio",
        pinned_version: None,
        is_torch_family: true,
    },
    SttPackageRequirement {
        pip_name: "transformers",
        pinned_version: None,
        is_torch_family: false,
    },
    SttPackageRequirement {
        pip_name: "soundfile",
        pinned_version: None,
        is_torch_family: false,
    },
    SttPackageRequirement {
        pip_name: "librosa",
        pinned_version: None,
        is_torch_family: false,
    },
    SttPackageRequirement {
        pip_name: "sentencepiece",
        pinned_version: None,
        is_torch_family: false,
    },
    SttPackageRequirement {
        pip_name: "huggingface_hub",
        pinned_version: None,
        is_torch_family: false,
    },
    SttPackageRequirement {
        pip_name: "onnxruntime",
        pinned_version: Some("1.20.1"),
        is_torch_family: false,
    },
    SttPackageRequirement {
        pip_name: "onnx",
        pinned_version: Some("1.20.1"),
        is_torch_family: false,
    },
];

pub const STT_ENGINE_SPECIFICATIONS: [SttEngineSpecification; 5] = [
    SttEngineSpecification {
        id: "qwen3-asr",
        env_id: "stt-qwen3-asr",
        display_name: "Qwen3-ASR 0.6B",
        tier: SttEngineTier::Top,
        stack: SttEngineStack::Qwen,
        gated: false,
        spec_version: STT_DEPENDENCY_SPEC_VERSION,
        packages: &QWEN_PACKAGES,
    },
    SttEngineSpecification {
        id: "moonshine",
        env_id: "stt-moonshine",
        display_name: "Moonshine Medium",
        tier: SttEngineTier::Top,
        stack: SttEngineStack::Moonshine,
        gated: false,
        spec_version: STT_DEPENDENCY_SPEC_VERSION,
        packages: &MOONSHINE_PACKAGES,
    },
    SttEngineSpecification {
        id: "canary",
        env_id: "stt-canary",
        display_name: "NVIDIA Canary 1B v2",
        tier: SttEngineTier::Top,
        stack: SttEngineStack::Hf,
        gated: false,
        spec_version: STT_DEPENDENCY_SPEC_VERSION,
        packages: &HF_STACK_PACKAGES,
    },
    SttEngineSpecification {
        id: "indicconformer",
        env_id: "stt-indicconformer",
        display_name: "AI4Bharat IndicConformer 600M",
        tier: SttEngineTier::India,
        stack: SttEngineStack::Hf,
        gated: true,
        spec_version: STT_DEPENDENCY_SPEC_VERSION,
        packages: &HF_STACK_PACKAGES,
    },
    SttEngineSpecification {
        id: "sravaani",
        env_id: "stt-sravaani",
        display_name: "SraVaani 1.0",
        tier: SttEngineTier::India,
        stack: SttEngineStack::Hf,
        gated: true,
        spec_version: STT_DEPENDENCY_SPEC_VERSION,
        packages: &HF_STACK_PACKAGES,
    },
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SttInstalledDependencyRecord {
    pub pip_name: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SttDependencyEvaluation {
    pub engine_id: String,
    pub environment_id: String,
    pub stack: SttEngineStack,
    pub spec_version: u32,
    pub torch_policy: SttTorchPolicy,
    pub verification_state: SttDependencyVerificationState,
    pub verified_pinned_packages: Vec<SttInstalledDependencyRecord>,
    pub unresolved_packages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SttCustomPackagePin {
    pub pip_name: String,
    pub pinned_version: Option<String>,
    pub is_torch_family: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SttCustomDependencySpec {
    pub spec_version: u32,
    pub packages: Vec<SttCustomPackagePin>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SttPipWheelSource<'a> {
    DefaultPyPi,
    OfflineWheelDir(&'a Path),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SttPrefetchArtifactSpec {
    pub relative_path: String,
    pub download_url: String,
    pub expected_size_bytes: u64,
    pub expected_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SttPrefetchMetadata {
    pub model_repository: Option<String>,
    pub model_revision: Option<String>,
    pub trust_remote_code: bool,
    pub allowed_hosts: Vec<String>,
    pub artifacts: Vec<SttPrefetchArtifactSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SttVerifiedArtifactRecord {
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SttProvisioningReceipt {
    pub schema_version: u32,
    pub format: String,
    pub engine_id: String,
    pub environment_id: String,
    pub package_spec_version: u32,
    pub installed_dependencies: Vec<SttInstalledDependencyRecord>,
    pub torch_policy: String,
    pub model_repository: Option<String>,
    pub model_revision: Option<String>,
    pub artifacts: Vec<SttVerifiedArtifactRecord>,
    pub total_size_bytes: u64,
    pub verification_status: SttReceiptVerificationStatus,
    pub created_at_unix: u64,
    pub verified_at_unix: Option<u64>,
    pub integrity_sha256: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SttProvisioningInspection {
    pub engine_id: String,
    pub environment_id: String,
    pub gated: bool,
    pub dependency_state: SttDependencyVerificationState,
    pub unresolved_packages: Vec<String>,
    pub torch_policy: SttTorchPolicy,
    pub environment_status: Option<EnvironmentStatus>,
    pub environment_path: Option<String>,
    pub model_dir: String,
    pub model_dir_exists: bool,
    pub receipt: Option<SttProvisioningReceipt>,
    pub verification_status: SttReceiptVerificationStatus,
    pub ready_for_inference: bool,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SttPrefetchResult {
    pub engine_id: String,
    pub environment_id: String,
    pub promoted_model_dir: String,
    pub total_size_bytes: u64,
    pub redirects_followed: usize,
    pub runner_verified: bool,
    pub receipt: SttProvisioningReceipt,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SttRemoveModelsResult {
    pub engine_id: String,
    pub model_dir: String,
    pub removed: bool,
    pub message: String,
}

// -------------------------------------------------------------------------
// Step 4C: Multi-Dimensional Readiness Inventory & Action Result Contracts
// -------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttEnvironmentIntegrityState {
    Missing,
    Valid,
    Incomplete,
    Damaged,
    Untrusted,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttPackageInstallState {
    NotInstalled,
    Verified,
    Incomplete,
    Failed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttModelDownloadState {
    NotDownloaded,
    MetadataPending,
    Interrupted,
    Downloaded,
    Failed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttModelIntegrityState {
    Missing,
    Verified,
    Invalid,
    Corrupt,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttGatedAccessState {
    NotRequired,
    UnavailableGated,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttActionOutcomeKind {
    Completed,
    BlockedDependencyUnverified,
    BlockedGatedAccess,
    BlockedMetadataPending,
    Cancelled,
    TimedOut,
    Failed,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SttEngineProvisioningStatus {
    pub engine_id: String,
    pub environment_id: String,
    pub display_name: String,
    pub provider: String,
    pub tier: SttEngineTier,
    pub stack: SttEngineStack,
    pub gated: bool,
    pub terms_url: Option<String>,
    pub huggingface_repos: Vec<String>,
    pub torch_policy: SttTorchPolicy,
    pub verified_pinned_packages: Vec<SttInstalledDependencyRecord>,
    pub unresolved_packages: Vec<String>,
    pub environment_integrity: SttEnvironmentIntegrityState,
    pub environment_path: Option<String>,
    pub dependency_verification: SttDependencyVerificationState,
    pub package_installation: SttPackageInstallState,
    pub model_download: SttModelDownloadState,
    pub model_integrity: SttModelIntegrityState,
    pub gated_access: SttGatedAccessState,
    pub engine_ready: bool,
    pub package_install_allowed: bool,
    pub prefetch_allowed: bool,
    pub repair_allowed: bool,
    pub remove_allowed: bool,
    pub model_dir: String,
    pub model_dir_exists: bool,
    pub receipt: Option<SttProvisioningReceipt>,
    pub issues: Vec<String>,
    pub recovery_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SttProvisioningInventoryReport {
    pub schema_version: u32,
    pub managed_stt_root: String,
    pub managed_stt_root_exists: bool,
    pub python_envs_root: String,
    pub active_python_path: Option<String>,
    pub active_python_ready: bool,
    pub engines: Vec<SttEngineProvisioningStatus>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SttProvisionActionResult {
    pub operation_id: String,
    pub engine_id: String,
    pub executed: bool,
    pub outcome: SttActionOutcomeKind,
    pub message: String,
    pub status: SttEngineProvisioningStatus,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SttPrefetchActionResult {
    pub operation_id: String,
    pub engine_id: String,
    pub executed: bool,
    pub outcome: SttActionOutcomeKind,
    pub message: String,
    pub prefetch: Option<SttPrefetchResult>,
    pub status: SttEngineProvisioningStatus,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SttRemoveEngineResult {
    pub engine_id: String,
    pub environment_id: String,
    pub env_removed: bool,
    pub models_removed: bool,
    pub message: String,
    pub status: SttEngineProvisioningStatus,
}

pub trait SttCredentialProvider {
    fn provider_name(&self) -> &'static str;
    fn is_storage_approved(&self) -> bool;
    fn has_huggingface_token(&self) -> Result<bool, SttProvisioningError>;
    fn resolve_huggingface_token(&self) -> Result<Option<String>, SttProvisioningError>;
}

/// Fail-closed credential provider used in Step 4B until Windows Credential Manager
/// or DPAPI storage receives explicit approval.
#[derive(Debug, Clone, Copy, Default)]
pub struct DisabledSttCredentialProvider;

impl SttCredentialProvider for DisabledSttCredentialProvider {
    fn provider_name(&self) -> &'static str {
        "disabled_pending_dpapi_approval"
    }

    fn is_storage_approved(&self) -> bool {
        false
    }

    fn has_huggingface_token(&self) -> Result<bool, SttProvisioningError> {
        Ok(false)
    }

    fn resolve_huggingface_token(&self) -> Result<Option<String>, SttProvisioningError> {
        Err(SttProvisioningError::new(
            SttProvisioningErrorKind::GatedAccessUnavailable,
            "Hugging Face credential storage is disabled pending explicit Windows Credential Manager/DPAPI approval.",
        ))
    }
}

/// Redacts Hugging Face token patterns (`hf_...`), env assignments, URL credentials/queries,
/// and user paths from STT logs, progress strings, and error messages.
pub fn sanitize_stt_log_text(raw: &str) -> String {
    let mut cleaned = raw.to_string();
    for marker in ["HF_TOKEN=", "HUGGING_FACE_HUB_TOKEN="] {
        let mut out = String::with_capacity(cleaned.len());
        let mut cursor = 0usize;
        let upper = cleaned.to_ascii_uppercase();
        while let Some(rel_idx) = upper[cursor..].find(marker) {
            let idx = cursor + rel_idx;
            let after = idx + marker.len();
            let end_rel = cleaned[after..]
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ';' | ',' | ')'))
                .unwrap_or(cleaned.len() - after);
            out.push_str(&cleaned[cursor..after]);
            out.push_str("[REDACTED_HF_TOKEN]");
            cursor = after + end_rel;
        }
        out.push_str(&cleaned[cursor..]);
        cleaned = out;
    }

    let mut out = String::with_capacity(cleaned.len());
    let mut rest = cleaned.as_str();
    while let Some(idx) = rest.find("hf_") {
        let prefix_ok = idx == 0
            || !rest[..idx]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        let after = &rest[idx + 3..];
        let token_len = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        if prefix_ok && token_len >= 8 {
            out.push_str(&rest[..idx]);
            out.push_str("[REDACTED_HF_TOKEN]");
            rest = &after[token_len..];
        } else {
            out.push_str(&rest[..idx + 3]);
            rest = after;
        }
    }
    out.push_str(rest);
    sanitize_model_log_text(&out)
}

pub fn lookup_stt_engine_spec(
    engine_id: &str,
) -> Result<&'static SttEngineSpecification, SttProvisioningError> {
    let valid_id = validate_stt_engine_id(engine_id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::InvalidEngineId, e))?;
    STT_ENGINE_SPECIFICATIONS
        .iter()
        .find(|s| s.id == valid_id)
        .ok_or_else(|| {
            SttProvisioningError::new(
                SttProvisioningErrorKind::InvalidEngineId,
                format!("Unknown STT engine '{}'.", valid_id),
            )
        })
}

pub fn stt_engine_env_id(engine_id: &str) -> Result<String, SttProvisioningError> {
    let spec = lookup_stt_engine_spec(engine_id)?;
    validate_environment_id(spec.env_id).map_err(|e| {
        SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e)
    })?;
    Ok(spec.env_id.to_string())
}

pub fn default_managed_stt_root() -> Result<PathBuf, SttProvisioningError> {
    let local_appdata = resolve_windows_local_appdata().map_err(|e| {
        SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e)
    })?;
    let root = local_appdata
        .join(APP_IDENTIFIER)
        .join(STT_MODELS_MANAGED_DIRNAME);
    validate_managed_root_for(&root, false, "STT model")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))
}

fn ensure_engine_not_gated_blocked(
    spec: &SttEngineSpecification,
    catalog: &SttEngineCatalogEntry,
    credential_provider: &dyn SttCredentialProvider,
) -> Result<(), SttProvisioningError> {
    if spec.gated || catalog.gated {
        if !catalog.huggingface_auth_supported || !credential_provider.is_storage_approved() {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::GatedAccessUnavailable,
                format!(
                    "STT engine '{}' is a gated Hugging Face model and remains unavailable in Step 4B until Windows Credential Manager/DPAPI storage is explicitly approved.",
                    spec.id
                ),
            ));
        }
        let has_tok = credential_provider.has_huggingface_token()?;
        if !has_tok {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::GatedAccessUnavailable,
                format!(
                    "STT engine '{}' requires an approved Hugging Face token.",
                    spec.id
                ),
            ));
        }
    }
    Ok(())
}

fn validate_pin_version_string(raw: &str) -> Result<String, SttProvisioningError> {
    let trimmed = raw.trim();
    if trimmed != raw || trimmed.is_empty() || trimmed.len() > 64 {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            "Pinned package version must be 1-64 non-empty characters.",
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("+cu") || lower.contains("cuda") || lower.contains("rocm") {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::UnsupportedComputeBackend,
            format!(
                "CUDA/ROCm wheel tag '{}' is rejected under the CPU-only baseline policy.",
                trimmed
            ),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            format!("Invalid characters in pinned package version '{}'.", trimmed),
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_pip_package_name(raw: &str) -> Result<String, SttProvisioningError> {
    let trimmed = raw.trim();
    if trimmed != raw || trimmed.is_empty() || trimmed.starts_with('-') || trimmed.len() > 64 {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            format!("Invalid pip package name '{}'.", raw),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            format!("Disallowed characters in pip package name '{}'.", raw),
        ));
    }
    Ok(trimmed.to_string())
}

pub fn evaluate_engine_dependencies(engine_id: &str) -> Result<SttDependencyEvaluation, SttProvisioningError> {
    let spec = lookup_stt_engine_spec(engine_id)?;
    let custom = SttCustomDependencySpec {
        spec_version: spec.spec_version,
        packages: spec
            .packages
            .iter()
            .map(|p| SttCustomPackagePin {
                pip_name: p.pip_name.to_string(),
                pinned_version: p.pinned_version.map(str::to_string),
                is_torch_family: p.is_torch_family,
            })
            .collect(),
    };
    evaluate_custom_dependency_spec(spec, &custom)
}

fn evaluate_custom_dependency_spec(
    spec: &SttEngineSpecification,
    custom: &SttCustomDependencySpec,
) -> Result<SttDependencyEvaluation, SttProvisioningError> {
    if custom.packages.is_empty() {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::DependencyUnverified,
            format!("STT engine '{}' declares no dependency packages.", spec.id),
        ));
    }
    let mut verified_pinned_packages = Vec::new();
    let mut unresolved_packages = Vec::new();
    let mut seen = HashSet::new();

    for pkg in &custom.packages {
        let name = validate_pip_package_name(&pkg.pip_name)?;
        let norm = name.to_ascii_lowercase().replace('_', "-");
        if !seen.insert(norm) {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::ValidationRejected,
                format!("Duplicate package '{}' in STT dependency spec.", name),
            ));
        }
        match pkg.pinned_version.as_deref() {
            Some(ver) => {
                let clean_ver = validate_pin_version_string(ver)?;
                verified_pinned_packages.push(SttInstalledDependencyRecord {
                    pip_name: name,
                    version: clean_ver,
                });
            }
            None => {
                unresolved_packages.push(name);
            }
        }
    }

    let verification_state = if unresolved_packages.is_empty() {
        SttDependencyVerificationState::VerifiedReady
    } else {
        SttDependencyVerificationState::DependencyUnverified
    };

    Ok(SttDependencyEvaluation {
        engine_id: spec.id.to_string(),
        environment_id: spec.env_id.to_string(),
        stack: spec.stack,
        spec_version: custom.spec_version,
        torch_policy: SttTorchPolicy::CpuOnlyBaseline,
        verification_state,
        verified_pinned_packages,
        unresolved_packages,
    })
}

pub fn check_compute_backend_policy(
    backend: SttComputeBackend,
) -> Result<SttTorchPolicy, SttProvisioningError> {
    match backend {
        SttComputeBackend::Cpu => Ok(SttTorchPolicy::CpuOnlyBaseline),
        SttComputeBackend::Cuda => Err(SttProvisioningError::new(
            SttProvisioningErrorKind::UnsupportedComputeBackend,
            "CUDA PyTorch installation is unavailable until Python compatibility, CUDA requirements, and exact wheel versions are verified.",
        )),
    }
}

pub fn build_stt_pip_install_args(
    engine_id: &str,
    custom_spec: Option<&SttCustomDependencySpec>,
    backend: SttComputeBackend,
    source: &SttPipWheelSource<'_>,
    credential_provider: &dyn SttCredentialProvider,
) -> Result<Vec<String>, SttProvisioningError> {
    let spec = lookup_stt_engine_spec(engine_id)?;
    let catalog = lookup_stt_engine(spec.id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::InvalidEngineId, e))?;
    ensure_engine_not_gated_blocked(spec, catalog, credential_provider)?;
    let _policy = check_compute_backend_policy(backend)?;

    let eval = match custom_spec {
        Some(cs) => evaluate_custom_dependency_spec(spec, cs)?,
        None => evaluate_engine_dependencies(spec.id)?,
    };

    if eval.verification_state != SttDependencyVerificationState::VerifiedReady {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::DependencyUnverified,
            format!(
                "Cannot install dependencies for '{}' while unpinned/unresolved packages exist: {}",
                spec.id,
                eval.unresolved_packages.join(", ")
            ),
        ));
    }

    let mut args = vec![
        "-I".to_string(),
        "-m".to_string(),
        "pip".to_string(),
        "install".to_string(),
        "--no-input".to_string(),
        "--disable-pip-version-check".to_string(),
    ];

    if let SttPipWheelSource::OfflineWheelDir(wheel_dir) = source {
        let validated_dir =
            validate_windows_local_path(&wheel_dir.to_string_lossy()).map_err(|e| {
                SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e)
            })?;
        let meta = fs::symlink_metadata(&validated_dir).map_err(|e| {
            SttProvisioningError::new(
                SttProvisioningErrorKind::ValidationRejected,
                format!(
                    "Offline wheel directory '{}' does not exist: {}",
                    validated_dir.display(),
                    e
                ),
            )
        })?;
        if is_metadata_reparse_point(&meta) || !meta.is_dir() {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::ValidationRejected,
                format!(
                    "Offline wheel directory '{}' cannot be a symlink, junction, or non-directory.",
                    validated_dir.display()
                ),
            ));
        }
        args.push("--no-index".to_string());
        args.push("--find-links".to_string());
        args.push(validated_dir.to_string_lossy().to_string());
    }

    args.push("--upgrade-strategy".to_string());
    args.push("only-if-needed".to_string());

    for rec in &eval.verified_pinned_packages {
        args.push(format!("{}=={}", rec.pip_name, rec.version));
    }

    validate_stt_pip_command_args(spec.id, &eval.verified_pinned_packages, &args)?;
    Ok(args)
}

pub fn validate_stt_pip_command_args(
    engine_id: &str,
    allowed_pins: &[SttInstalledDependencyRecord],
    args: &[String],
) -> Result<(), SttProvisioningError> {
    let _spec = lookup_stt_engine_spec(engine_id)?;
    if args.len() < 4 || args[0] != "-I" || args[1] != "-m" || args[2] != "pip" || args[3] != "install" {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            "STT pip commands must execute isolated '-I -m pip install'.",
        ));
    }

    let allowed_exact: HashSet<String> = allowed_pins
        .iter()
        .map(|p| format!("{}=={}", p.pip_name.to_ascii_lowercase(), p.version.to_ascii_lowercase()))
        .collect();

    let mut i = 4usize;
    let mut saw_find_links = false;
    let mut saw_no_index = false;
    let mut target_count = 0usize;

    while i < args.len() {
        let arg = &args[i];
        let lower = arg.to_ascii_lowercase();

        for forbidden in [
            "--trusted-host",
            "--insecure",
            "--cert",
            "--client-cert",
            "--proxy",
            "--index-url",
            "--extra-index-url",
            "--editable",
            "--requirement",
            "--user",
            "--target",
            "--prefix",
            "--root",
            "--break-system-packages",
            "--upgrade",
            "--force-reinstall",
            "--ignore-installed",
        ] {
            if lower == forbidden || lower.starts_with(&format!("{}=", forbidden)) {
                return Err(SttProvisioningError::new(
                    SttProvisioningErrorKind::ValidationRejected,
                    format!("Rejected disallowed pip option '{}'.", arg),
                ));
            }
        }
        if matches!(arg.as_str(), "-e" | "-r" | "-U" | "-t" | "-i") {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::ValidationRejected,
                format!("Rejected disallowed short pip option '{}'.", arg),
            ));
        }
        if lower.contains("http://") || lower.contains("https://") || lower.contains("+cu") {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::ValidationRejected,
                format!("Rejected URL or CUDA wheel specifier '{}'.", arg),
            ));
        }

        if lower == "--no-index" {
            saw_no_index = true;
        } else if lower == "--find-links" {
            saw_find_links = true;
            let Some(dir_arg) = args.get(i + 1) else {
                return Err(SttProvisioningError::new(
                    SttProvisioningErrorKind::ValidationRejected,
                    "--find-links requires a local directory path.",
                ));
            };
            let validated_dir = validate_windows_local_path(dir_arg).map_err(|e| {
                SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e)
            })?;
            let meta = fs::symlink_metadata(&validated_dir).map_err(|e| {
                SttProvisioningError::new(
                    SttProvisioningErrorKind::ValidationRejected,
                    format!("Offline wheel directory '{}' inaccessible: {}", validated_dir.display(), e),
                )
            })?;
            if is_metadata_reparse_point(&meta) || !meta.is_dir() {
                return Err(SttProvisioningError::new(
                    SttProvisioningErrorKind::ValidationRejected,
                    "Offline wheel directory must be a regular non-reparse directory.",
                ));
            }
            i += 2;
            continue;
        } else if lower == "--upgrade-strategy" {
            let Some(strategy) = args.get(i + 1) else {
                return Err(SttProvisioningError::new(
                    SttProvisioningErrorKind::ValidationRejected,
                    "--upgrade-strategy requires a value.",
                ));
            };
            if strategy != "only-if-needed" {
                return Err(SttProvisioningError::new(
                    SttProvisioningErrorKind::ValidationRejected,
                    format!("Unsupported pip upgrade strategy '{}'.", strategy),
                ));
            }
            i += 2;
            continue;
        } else if !arg.starts_with('-') {
            if !allowed_exact.contains(&lower) {
                return Err(SttProvisioningError::new(
                    SttProvisioningErrorKind::ValidationRejected,
                    format!(
                        "Rejected unallowlisted or unpinned STT package argument '{}'.",
                        arg
                    ),
                ));
            }
            target_count += 1;
        } else if !matches!(arg.as_str(), "--no-input" | "--disable-pip-version-check") {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::ValidationRejected,
                format!("Rejected unapproved pip flag '{}'.", arg),
            ));
        }
        i += 1;
    }

    if saw_find_links && !saw_no_index {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            "--find-links requires --no-index.",
        ));
    }
    if target_count == 0 {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            "STT pip command must target at least one allowlisted pinned package.",
        ));
    }
    Ok(())
}

// -------------------------------------------------------------------------
// Dedicated per-engine virtual environment lifecycle
// -------------------------------------------------------------------------

pub fn create_stt_engine_environment_in_root(
    envs_root: &Path,
    engine_id: &str,
    base_interpreter: &ManagedPythonInterpreter,
    credential_provider: &dyn SttCredentialProvider,
) -> Result<CreateEnvironmentResult, SttProvisioningError> {
    let spec = lookup_stt_engine_spec(engine_id)?;
    let catalog = lookup_stt_engine(spec.id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::InvalidEngineId, e))?;
    ensure_engine_not_gated_blocked(spec, catalog, credential_provider)?;

    create_named_environment_from_interpreter_in_root(envs_root, spec.env_id, base_interpreter)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))
}

pub fn create_stt_engine_environment_from_path_in_root(
    envs_root: &Path,
    engine_id: &str,
    base_interpreter_path: &str,
    credential_provider: &dyn SttCredentialProvider,
) -> Result<CreateEnvironmentResult, SttProvisioningError> {
    let spec = lookup_stt_engine_spec(engine_id)?;
    let catalog = lookup_stt_engine(spec.id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::InvalidEngineId, e))?;
    ensure_engine_not_gated_blocked(spec, catalog, credential_provider)?;

    create_named_environment_from_path_in_root(envs_root, spec.env_id, base_interpreter_path)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))
}

pub fn inspect_stt_engine_environment_in_root(
    envs_root: &Path,
    engine_id: &str,
) -> Result<EnvironmentInspectionResult, SttProvisioningError> {
    let env_id = stt_engine_env_id(engine_id)?;
    inspect_environment_in_root(envs_root, &env_id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))
}

pub fn repair_stt_engine_environment_in_root(
    envs_root: &Path,
    engine_id: &str,
    override_base_interpreter_path: Option<&str>,
    credential_provider: &dyn SttCredentialProvider,
) -> Result<RepairEnvironmentResult, SttProvisioningError> {
    let spec = lookup_stt_engine_spec(engine_id)?;
    let catalog = lookup_stt_engine(spec.id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::InvalidEngineId, e))?;
    ensure_engine_not_gated_blocked(spec, catalog, credential_provider)?;

    prepare_repair_environment_in_root(envs_root, spec.env_id, override_base_interpreter_path)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))
}

pub fn remove_stt_engine_environment_in_root(
    envs_root: &Path,
    engine_id: &str,
    confirmed: bool,
) -> Result<RemoveEnvironmentResult, SttProvisioningError> {
    if !confirmed {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            "Explicit confirmation is required before removing an STT Python environment.",
        ));
    }
    let env_id = stt_engine_env_id(engine_id)?;
    remove_environment_in_root(envs_root, &env_id, confirmed)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))
}

// -------------------------------------------------------------------------
// Engine-specific pip installation (fails closed when pins are unresolved)
// -------------------------------------------------------------------------

pub fn install_stt_dependencies_in_root(
    envs_root: &Path,
    engine_id: &str,
    backend: SttComputeBackend,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<PackageProgressCb<'_>>,
    log_cb: Option<PackageLogCb<'_>>,
) -> Result<Vec<SttInstalledDependencyRecord>, SttProvisioningError> {
    let provider = DisabledSttCredentialProvider;
    install_stt_dependencies_with_spec_in_root(
        envs_root,
        engine_id,
        None,
        backend,
        &SttPipWheelSource::DefaultPyPi,
        &provider,
        DEFAULT_PIP_OPERATION_TIMEOUT,
        cancel_flag,
        progress_cb,
        log_cb,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn install_stt_dependencies_with_spec_in_root(
    envs_root: &Path,
    engine_id: &str,
    custom_spec: Option<&SttCustomDependencySpec>,
    backend: SttComputeBackend,
    source: &SttPipWheelSource<'_>,
    credential_provider: &dyn SttCredentialProvider,
    timeout: Duration,
    cancel_flag: Option<&AtomicBool>,
    mut progress_cb: Option<PackageProgressCb<'_>>,
    mut log_cb: Option<PackageLogCb<'_>>,
) -> Result<Vec<SttInstalledDependencyRecord>, SttProvisioningError> {
    let spec = lookup_stt_engine_spec(engine_id)?;
    let pip_args =
        build_stt_pip_install_args(spec.id, custom_spec, backend, source, credential_provider)?;

    let eval = match custom_spec {
        Some(cs) => evaluate_custom_dependency_spec(spec, cs)?,
        None => evaluate_engine_dependencies(spec.id)?,
    };

    let canon_envs_root = validate_managed_root_for(envs_root, false, "Python environment")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))?;
    let _lock = ManagedResourceLock::acquire_with_validated_id(
        &canon_envs_root,
        &format!("stt-pkg-{}", spec.env_id),
        "STT package",
    )
    .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::LockContended, e))?;

    let env_insp = inspect_environment_in_root(&canon_envs_root, spec.env_id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))?;
    if env_insp.status != EnvironmentStatus::Valid {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::EnvironmentError,
            format!(
                "STT environment '{}' is not valid (status={:?}): {}",
                spec.env_id,
                env_insp.status,
                env_insp.issues.join("; ")
            ),
        ));
    }

    if cancel_flag.is_some_and(|f| f.load(Ordering::Acquire)) {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::Cancelled,
            format!("STT dependency installation for '{}' cancelled before starting.", spec.id),
        ));
    }

    let canon_env = PathBuf::from(&env_insp.environment_path);
    let env_python = validate_python_candidate_path(
        &canon_env.join("Scripts").join("python.exe").to_string_lossy(),
    )
    .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))?;

    let (has_pip, _has_ssl, _ca_cnt) =
        crate::python_packages::check_venv_pip_and_ssl(&env_python, &canon_env).map_err(|e| {
            SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e)
        })?;

    if !has_pip {
        if let Some(f) = progress_cb.as_deref_mut() {
            f("Bootstrapping pip inside STT environment...", 10, None, None, false);
        }
        match ensure_pip_bootstrapped_in_venv(
            &env_python,
            &canon_env,
            DEFAULT_ENSUREPIP_TIMEOUT.min(timeout),
            cancel_flag,
            &mut log_cb,
        ) {
            Ok(SubprocessStatus::Exited(0)) => {}
            Ok(SubprocessStatus::Cancelled) => {
                return Err(SttProvisioningError::new(
                    SttProvisioningErrorKind::Cancelled,
                    "Cancelled while bootstrapping pip for STT environment.",
                ));
            }
            Ok(SubprocessStatus::TimedOut) => {
                return Err(SttProvisioningError::new(
                    SttProvisioningErrorKind::TimedOut,
                    "Timed out while bootstrapping pip for STT environment.",
                ));
            }
            Ok(SubprocessStatus::Exited(_)) => unreachable!(),
            Err(e) => {
                return Err(SttProvisioningError::new(
                    SttProvisioningErrorKind::PackageInstallFailed,
                    e,
                ));
            }
        }
    }

    if let Some(f) = progress_cb.as_deref_mut() {
        f(
            &sanitize_stt_log_text(&format!("Installing pinned STT packages for '{}'...", spec.id)),
            30,
            None,
            None,
            false,
        );
    }

    let extra_env = [("PYTHONUNBUFFERED", "1")];
    let (status, tail) = run_streaming_python_subprocess_with_env(
        &env_python,
        &pip_args,
        &canon_env,
        &extra_env,
        timeout,
        cancel_flag,
        &mut log_cb,
    )
    .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::PackageInstallFailed, e))?;

    match status {
        SubprocessStatus::Exited(0) => {}
        SubprocessStatus::Cancelled => {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::Cancelled,
                format!("Cancelled pip install for STT engine '{}'.", spec.id),
            ));
        }
        SubprocessStatus::TimedOut => {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::TimedOut,
                format!("Timed out during pip install for STT engine '{}'.", spec.id),
            ));
        }
        SubprocessStatus::Exited(code) => {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::PackageInstallFailed,
                format!(
                    "pip install for '{}' failed with exit code {}: {}",
                    spec.id,
                    code,
                    tail.last().cloned().unwrap_or_default()
                ),
            ));
        }
    }

    let installed_dists = probe_installed_distributions(&env_python, &canon_env)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::PackageInstallFailed, e))?;
    let normalized_dists: HashSet<String> = installed_dists
        .into_iter()
        .map(|d| d.to_ascii_lowercase().replace('_', "-"))
        .collect();

    for req in &eval.verified_pinned_packages {
        let norm = req.pip_name.to_ascii_lowercase().replace('_', "-");
        if !normalized_dists.contains(&norm) {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::PackageInstallFailed,
                format!(
                    "Post-install probe did not find required package '{}' in '{}'.",
                    req.pip_name, spec.env_id
                ),
            ));
        }
    }

    if let Some(f) = progress_cb {
        f("STT dependencies verified", 100, None, None, true);
    }

    Ok(eval.verified_pinned_packages)
}

// -------------------------------------------------------------------------
// Clean-room isolated prefetch runner, verified staging, and receipts
// -------------------------------------------------------------------------

struct SttStagingGuard {
    staging_dir: PathBuf,
    promoted: bool,
}

impl Drop for SttStagingGuard {
    fn drop(&mut self) {
        if !self.promoted && self.staging_dir.exists() {
            let _ = remove_dir_no_follow(&self.staging_dir);
        }
    }
}

pub fn compute_stt_receipt_integrity_sha256(receipt: &SttProvisioningReceipt) -> String {
    let mut hasher = Sha256::new();
    hasher.update(STT_RECEIPT_INTEGRITY_DOMAIN.as_bytes());
    hasher.update(b"\n");
    hasher.update(receipt.schema_version.to_string().as_bytes());
    hasher.update(b"\n");
    hasher.update(receipt.format.as_bytes());
    hasher.update(b"\n");
    hasher.update(receipt.engine_id.as_bytes());
    hasher.update(b"\n");
    hasher.update(receipt.environment_id.as_bytes());
    hasher.update(b"\n");
    hasher.update(receipt.package_spec_version.to_string().as_bytes());
    hasher.update(b"\n");
    hasher.update(receipt.torch_policy.as_bytes());
    hasher.update(b"\n");
    hasher.update(receipt.model_repository.as_deref().unwrap_or("").as_bytes());
    hasher.update(b"\n");
    hasher.update(receipt.model_revision.as_deref().unwrap_or("").as_bytes());
    hasher.update(b"\n");
    hasher.update(receipt.total_size_bytes.to_string().as_bytes());
    hasher.update(b"\n");
    hasher.update(receipt.created_at_unix.to_string().as_bytes());
    hasher.update(b"\n");
    hasher.update(
        receipt
            .verified_at_unix
            .map(|v| v.to_string())
            .unwrap_or_default()
            .as_bytes(),
    );
    hasher.update(b"\n");
    for dep in &receipt.installed_dependencies {
        hasher.update(dep.pip_name.as_bytes());
        hasher.update(b"==");
        hasher.update(dep.version.as_bytes());
        hasher.update(b"\n");
    }
    for art in &receipt.artifacts {
        hasher.update(art.relative_path.as_bytes());
        hasher.update(b":");
        hasher.update(art.size_bytes.to_string().as_bytes());
        hasher.update(b":");
        hasher.update(art.sha256.to_ascii_lowercase().as_bytes());
        hasher.update(b"\n");
    }
    hex::encode(hasher.finalize())
}

fn write_stt_receipt_atomically(
    engine_dir: &Path,
    receipt: &SttProvisioningReceipt,
) -> Result<(), SttProvisioningError> {
    let receipt_path = engine_dir.join(STT_RECEIPT_FILENAME);
    let tmp_path = engine_dir.join(format!(
        ".fpm_stt_receipt.{}.{}.tmp",
        std::process::id(),
        next_staging_seq()
    ));
    let json = serde_json::to_string_pretty(receipt).map_err(|e| {
        SttProvisioningError::new(
            SttProvisioningErrorKind::PromotionFailed,
            format!("Failed serializing STT receipt: {}", e),
        )
    })?;

    {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|e| {
                SttProvisioningError::new(
                    SttProvisioningErrorKind::PromotionFailed,
                    format!("Failed creating temporary STT receipt: {}", e),
                )
            })?;
        f.write_all(json.as_bytes()).map_err(|e| {
            SttProvisioningError::new(
                SttProvisioningErrorKind::PromotionFailed,
                format!("Failed writing temporary STT receipt: {}", e),
            )
        })?;
        f.sync_all().map_err(|e| {
            SttProvisioningError::new(
                SttProvisioningErrorKind::PromotionFailed,
                format!("Failed syncing temporary STT receipt: {}", e),
            )
        })?;
    }

    if receipt_path.exists() {
        let _ = fs::remove_file(&receipt_path);
    }
    fs::rename(&tmp_path, &receipt_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        SttProvisioningError::new(
            SttProvisioningErrorKind::PromotionFailed,
            format!("Failed committing STT receipt: {}", e),
        )
    })
}

pub fn parse_and_validate_stt_receipt(
    receipt_path: &Path,
    expected_engine_id: &str,
    expected_env_id: &str,
) -> Result<SttProvisioningReceipt, SttProvisioningError> {
    let meta = fs::symlink_metadata(receipt_path).map_err(|e| {
        SttProvisioningError::new(
            SttProvisioningErrorKind::IntegrityMismatch,
            format!("STT receipt missing or inaccessible: {}", e),
        )
    })?;
    if is_metadata_reparse_point(&meta) || !meta.is_file() {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::IntegrityMismatch,
            "STT receipt must be a regular non-reparse file.",
        ));
    }
    if meta.len() > MAX_STT_RECEIPT_BYTES {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::IntegrityMismatch,
            "STT receipt exceeds maximum allowed size.",
        ));
    }

    let raw = fs::read_to_string(receipt_path).map_err(|e| {
        SttProvisioningError::new(
            SttProvisioningErrorKind::IntegrityMismatch,
            format!("Failed reading STT receipt: {}", e),
        )
    })?;
    let receipt: SttProvisioningReceipt = serde_json::from_str(&raw).map_err(|e| {
        SttProvisioningError::new(
            SttProvisioningErrorKind::IntegrityMismatch,
            format!("Invalid STT receipt JSON: {}", e),
        )
    })?;

    if receipt.schema_version != STT_RECEIPT_SCHEMA_VERSION || receipt.format != STT_RECEIPT_FORMAT {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::IntegrityMismatch,
            "Unsupported STT receipt schema version or format.",
        ));
    }
    if receipt.engine_id != expected_engine_id || receipt.environment_id != expected_env_id {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::IntegrityMismatch,
            "STT receipt engine_id or environment_id mismatch.",
        ));
    }

    let expected_integrity = compute_stt_receipt_integrity_sha256(&receipt);
    if !receipt
        .integrity_sha256
        .eq_ignore_ascii_case(&expected_integrity)
    {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::IntegrityMismatch,
            "STT receipt integrity_sha256 verification failed.",
        ));
    }
    Ok(receipt)
}

fn validate_prefetch_metadata(
    spec: &SttEngineSpecification,
    catalog: &SttEngineCatalogEntry,
    meta: &SttPrefetchMetadata,
) -> Result<(), SttProvisioningError> {
    if meta.trust_remote_code {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            "Refusing trust_remote_code=true without an engine-specific security review.",
        ));
    }
    if !catalog.huggingface_repos.is_empty() {
        let Some(ref repo) = meta.model_repository else {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::MetadataPending,
                format!("STT engine '{}' requires an explicit model_repository.", spec.id),
            ));
        };
        if !catalog.huggingface_repos.iter().any(|r| r == repo) {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::ValidationRejected,
                format!(
                    "Model repository '{}' does not match catalog repos for '{}'.",
                    repo, spec.id
                ),
            ));
        }
        let rev_ok = meta
            .model_revision
            .as_deref()
            .map(str::trim)
            .is_some_and(|r| !r.is_empty());
        if !rev_ok {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::MetadataPending,
                format!(
                    "STT engine '{}' requires an explicit pinned model_revision.",
                    spec.id
                ),
            ));
        }
    }

    if meta.allowed_hosts.is_empty() || meta.artifacts.is_empty() {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::MetadataPending,
            format!(
                "STT engine '{}' prefetch metadata has no approved hosts or verified artifact list.",
                spec.id
            ),
        ));
    }

    let allowed_refs: Vec<&str> = meta.allowed_hosts.iter().map(String::as_str).collect();
    let mut seen_paths = HashSet::new();
    for art in &meta.artifacts {
        let rel = validate_safe_relative_artifact_path(&art.relative_path).map_err(|e| {
            SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e)
        })?;
        if !seen_paths.insert(rel.to_ascii_lowercase()) {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::ValidationRejected,
                format!("Duplicate artifact path '{}' in STT prefetch metadata.", rel),
            ));
        }
        if art.expected_size_bytes == 0 {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::ValidationRejected,
                format!("Artifact '{}' expected_size_bytes must be > 0.", rel),
            ));
        }
        validate_sha256_hex(&art.expected_sha256).map_err(|e| {
            SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e)
        })?;
        validate_model_download_url(&art.download_url, &allowed_refs).map_err(|e| {
            SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e)
        })?;
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SttRunnerMode {
    /// Prefetch / download mode: does not set `HF_HUB_OFFLINE=1` (removes any inherited value),
    /// while network transport remains restricted to the approved HTTPS download mechanism.
    PrefetchDownload,
    /// Offline inference / verification mode: enforces `HF_HUB_OFFLINE=1`.
    OfflineVerification,
}

impl SttRunnerMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PrefetchDownload => "prefetch_download",
            Self::OfflineVerification => "offline_verification",
        }
    }
}

const STT_SCRUBBED_POLICY_ENV_VARS: &[&str] = &[
    "HF_HUB_OFFLINE",
    "HF_HUB_ENABLE_HF_TRANSFER",
    "HF_ENDPOINT",
    "HF_HOME",
    "HF_HUB_CACHE",
    "HF_TOKEN",
    "HUGGING_FACE_HUB_TOKEN",
    "FLEX_MOONSHINE_CACHE",
    "FPM_STT_MODE",
    "FPM_STT_CACHE_ENV",
    "FPM_STT_ENGINE_ID",
    "FPM_TRUST_REMOTE_CODE",
    "TRUST_REMOTE_CODE",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "REQUESTS_CA_BUNDLE",
    "SSL_CERT_FILE",
    "CURL_CA_BUNDLE",
];

fn validate_user_runner_env(user_env: &[(&str, &str)]) -> Result<(), SttProvisioningError> {
    for (raw_key, raw_val) in user_env {
        let key = raw_key.trim();
        if key.is_empty()
            || key != *raw_key
            || !key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::ValidationRejected,
                format!("Invalid environment variable name '{}'.", raw_key),
            ));
        }
        if raw_val.chars().any(|c| c.is_control()) {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::ValidationRejected,
                format!("Control characters are not allowed in environment variable '{}'.", key),
            ));
        }
        let upper = key.to_ascii_uppercase();
        if STT_SCRUBBED_POLICY_ENV_VARS
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&upper))
            || upper.starts_with("HF_")
            || upper.starts_with("HUGGING_FACE_")
            || upper.starts_with("FPM_")
            || upper.starts_with("PIP_")
            || upper.starts_with("PYTHON")
            || upper == "VIRTUAL_ENV"
            || upper == "PATH"
        {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::ValidationRejected,
                format!(
                    "Caller-supplied environment variable '{}' cannot override STT security or mode policy.",
                    key
                ),
            ));
        }
    }
    Ok(())
}

/// Runs the clean-room, isolated Python STT runner (`python -I -c ...`) in an explicit
/// operation mode (`PrefetchDownload` or `OfflineVerification`) with bounded stdout/stderr,
/// explicit timeout, cancellation, `PYTHONUNBUFFERED=1`, `FPM_TRUST_REMOTE_CODE=0`,
/// and engine-specific cache directory (`HF_HOME` or `FLEX_MOONSHINE_CACHE`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_cleanroom_stt_runner(
    spec: &SttEngineSpecification,
    env_python: &Path,
    working_dir: &Path,
    cache_dir: &Path,
    mode: SttRunnerMode,
    timeout: Duration,
    cancel_flag: Option<&AtomicBool>,
    log_cb: &mut Option<PackageLogCb<'_>>,
) -> Result<String, SttProvisioningError> {
    run_cleanroom_stt_runner_with_user_env(
        spec,
        env_python,
        working_dir,
        cache_dir,
        mode,
        &[],
        timeout,
        cancel_flag,
        log_cb,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_cleanroom_stt_runner_with_user_env(
    spec: &SttEngineSpecification,
    env_python: &Path,
    working_dir: &Path,
    cache_dir: &Path,
    mode: SttRunnerMode,
    user_env: &[(&str, &str)],
    timeout: Duration,
    cancel_flag: Option<&AtomicBool>,
    log_cb: &mut Option<PackageLogCb<'_>>,
) -> Result<String, SttProvisioningError> {
    let catalog = lookup_stt_engine(spec.id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::InvalidEngineId, e))?;
    let disabled_provider = DisabledSttCredentialProvider;
    ensure_engine_not_gated_blocked(spec, catalog, &disabled_provider)?;
    validate_user_runner_env(user_env)?;

    let valid_cache = validate_windows_local_path(&cache_dir.to_string_lossy())
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;
    let cache_meta = fs::symlink_metadata(&valid_cache).map_err(|e| {
        SttProvisioningError::new(
            SttProvisioningErrorKind::RunnerFailed,
            format!("STT cache directory inaccessible: {}", e),
        )
    })?;
    if is_metadata_reparse_point(&cache_meta) || !cache_meta.is_dir() {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            "STT cache directory must be a regular non-reparse directory.",
        ));
    }

    let cache_var = spec.stack.cache_env_var();
    let cache_val = valid_cache.to_string_lossy().to_string();
    let args = vec![
        "-I".to_string(),
        "-c".to_string(),
        CLEANROOM_STT_RUNNER_SCRIPT.to_string(),
    ];

    let mut extra_env: Vec<(&str, &str)> = Vec::with_capacity(user_env.len() + 6);
    extra_env.extend_from_slice(user_env);
    extra_env.push(("PYTHONUNBUFFERED", "1"));
    extra_env.push(("FPM_STT_MODE", mode.as_str()));
    extra_env.push(("FPM_STT_CACHE_ENV", cache_var));
    extra_env.push((cache_var, cache_val.as_str()));
    extra_env.push(("FPM_STT_ENGINE_ID", spec.id));
    extra_env.push(("FPM_TRUST_REMOTE_CODE", "0"));
    if mode == SttRunnerMode::OfflineVerification {
        extra_env.push(("HF_HUB_OFFLINE", "1"));
    }

    let (status, tail) = run_streaming_python_subprocess_with_env_policy(
        env_python,
        &args,
        working_dir,
        STT_SCRUBBED_POLICY_ENV_VARS,
        &extra_env,
        timeout,
        cancel_flag,
        log_cb,
    )
    .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::RunnerFailed, e))?;

    match status {
        SubprocessStatus::Exited(0) => {
            let ok_line = tail
                .iter()
                .rev()
                .find(|l| l.contains("\"ok\": true"))
                .cloned();
            let Some(json_line) = ok_line else {
                return Err(SttProvisioningError::new(
                    SttProvisioningErrorKind::RunnerFailed,
                    "Clean-room STT runner exited 0 without valid verification JSON output.",
                ));
            };
            Ok(json_line)
        }
        SubprocessStatus::Cancelled => Err(SttProvisioningError::new(
            SttProvisioningErrorKind::Cancelled,
            format!("Clean-room STT runner for '{}' was cancelled.", spec.id),
        )),
        SubprocessStatus::TimedOut => Err(SttProvisioningError::new(
            SttProvisioningErrorKind::TimedOut,
            format!("Clean-room STT runner for '{}' timed out.", spec.id),
        )),
        SubprocessStatus::Exited(code) => Err(SttProvisioningError::new(
            SttProvisioningErrorKind::RunnerFailed,
            format!(
                "Clean-room STT runner for '{}' failed with exit code {}: {}",
                spec.id,
                code,
                tail.last().cloned().unwrap_or_default()
            ),
        )),
    }
}

fn record_stt_diagnostic(
    canon_stt_root: &Path,
    operation: &str,
    engine_id: &str,
    status: &str,
    detail: &str,
) {
    let logs_dir = canon_stt_root.join(STT_LOGS_SUBDIR);
    if let Ok(meta) = fs::symlink_metadata(&logs_dir) {
        if is_metadata_reparse_point(&meta) || !meta.is_dir() {
            return;
        }
    } else if fs::create_dir_all(&logs_dir).is_err() {
        return;
    }

    let log_path = logs_dir.join(STT_LOG_FILENAME);
    if let Ok(meta) = fs::symlink_metadata(&log_path) {
        if is_metadata_reparse_point(&meta) || !meta.is_file() {
            return;
        }
        if meta.len() >= MAX_STT_LOG_BYTES {
            let prev = logs_dir.join("stt_provisioning.prev.jsonl");
            let _ = fs::remove_file(&prev);
            let _ = fs::rename(&log_path, &prev);
        }
    }

    #[derive(Serialize)]
    struct SttDiagEvent<'a> {
        timestamp_unix: u64,
        operation: &'a str,
        engine_id: &'a str,
        status: &'a str,
        detail: String,
    }

    let ev = SttDiagEvent {
        timestamp_unix: unix_now(),
        operation,
        engine_id,
        status,
        detail: sanitize_stt_log_text(detail),
    };
    if let Ok(line) = serde_json::to_string(&ev) {
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&log_path) {
            let _ = writeln!(f, "{}", line);
        }
    }
}

/// Production prefetch entry point. Always fails closed with `GatedAccessUnavailable`
/// for gated engines and `MetadataPending` when verified model metadata is unavailable.
pub fn prefetch_stt_engine_in_roots(
    stt_root: &Path,
    envs_root: &Path,
    engine_id: &str,
    cancel_flag: Option<&AtomicBool>,
) -> Result<SttPrefetchResult, SttProvisioningError> {
    let provider = DisabledSttCredentialProvider;
    let transport = WinHttpStreamTransport;
    let config = ModelDownloadConfig::default();
    prefetch_stt_engine_with_spec_in_roots(
        stt_root,
        envs_root,
        engine_id,
        None,
        None,
        SttComputeBackend::Cpu,
        &provider,
        &transport,
        &config,
        DEFAULT_STT_RUNNER_TIMEOUT,
        cancel_flag,
        None,
        None,
        true,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prefetch_stt_engine_with_spec_in_roots(
    stt_root: &Path,
    envs_root: &Path,
    engine_id: &str,
    prefetch_metadata: Option<&SttPrefetchMetadata>,
    custom_dep_spec: Option<&SttCustomDependencySpec>,
    backend: SttComputeBackend,
    credential_provider: &dyn SttCredentialProvider,
    transport: &dyn HttpStreamTransport,
    download_config: &ModelDownloadConfig,
    runner_timeout: Duration,
    cancel_flag: Option<&AtomicBool>,
    mut progress_cb: Option<PackageProgressCb<'_>>,
    mut log_cb: Option<PackageLogCb<'_>>,
    run_python_runner: bool,
) -> Result<SttPrefetchResult, SttProvisioningError> {
    let spec = lookup_stt_engine_spec(engine_id)?;
    let catalog = lookup_stt_engine(spec.id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::InvalidEngineId, e))?;

    ensure_engine_not_gated_blocked(spec, catalog, credential_provider)?;
    let torch_policy = check_compute_backend_policy(backend)?;

    let dep_eval = match custom_dep_spec {
        Some(cs) => evaluate_custom_dependency_spec(spec, cs)?,
        None => evaluate_engine_dependencies(spec.id)?,
    };
    if dep_eval.verification_state != SttDependencyVerificationState::VerifiedReady {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::DependencyUnverified,
            format!(
                "STT engine '{}' dependencies remain unverified (unresolved pins: {}).",
                spec.id,
                dep_eval.unresolved_packages.join(", ")
            ),
        ));
    }

    let Some(meta) = prefetch_metadata else {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::MetadataPending,
            format!(
                "Verified model filenames, revisions, and SHA-256 metadata for '{}' are not configured (metadata_pending); production downloads remain disabled.",
                spec.id
            ),
        ));
    };
    validate_prefetch_metadata(spec, catalog, meta)?;

    if cancel_flag.is_some_and(|f| f.load(Ordering::Acquire)) {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::Cancelled,
            format!("Prefetch for '{}' cancelled before starting.", spec.id),
        ));
    }

    let canon_envs_root = validate_managed_root_for(envs_root, false, "Python environment")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))?;
    let env_insp = inspect_environment_in_root(&canon_envs_root, spec.env_id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))?;
    if env_insp.status != EnvironmentStatus::Valid {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::EnvironmentError,
            format!(
                "STT engine environment '{}' must be valid before prefetch (status={:?}).",
                spec.env_id, env_insp.status
            ),
        ));
    }

    let canon_stt_root = validate_managed_root_for(stt_root, true, "STT model")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;
    let _lock = ManagedResourceLock::acquire_with_validated_id(
        &canon_stt_root,
        &format!("stt_model_{}", spec.id),
        "STT model",
    )
    .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::LockContended, e))?;

    let total_expected_bytes = meta
        .artifacts
        .iter()
        .try_fold(0u64, |acc, a| acc.checked_add(a.expected_size_bytes))
        .ok_or_else(|| {
            SttProvisioningError::new(
                SttProvisioningErrorKind::ValidationRejected,
                "Artifact size sum overflow.",
            )
        })?;
    let required_disk = total_expected_bytes.saturating_add(MIN_REQUIRED_FREE_DISK_BYTES);
    let disk_status = check_available_disk_space(&canon_stt_root, required_disk)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;
    if !disk_status.sufficient {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::InsufficientDiskSpace,
            format!(
                "Insufficient free disk space for '{}': {} available, {} required.",
                spec.id, disk_status.available_bytes, disk_status.required_bytes
            ),
        ));
    }

    let engines_parent = ensure_non_reparse_subdir(&canon_stt_root, STT_ENGINES_SUBDIR, true)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::PromotionFailed, e))?;
    let staging_parent = ensure_non_reparse_subdir(&canon_stt_root, STT_STAGING_SUBDIR, true)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::PromotionFailed, e))?;
    let staging_dir = staging_parent.join(format!(
        "{}-{}-{}",
        spec.id,
        std::process::id(),
        next_staging_seq()
    ));
    fs::create_dir(&staging_dir).map_err(|e| {
        SttProvisioningError::new(
            SttProvisioningErrorKind::PromotionFailed,
            format!("Failed creating STT staging directory: {}", e),
        )
    })?;
    let mut staging_guard = SttStagingGuard {
        staging_dir: staging_dir.clone(),
        promoted: false,
    };

    let weights_dir = ensure_non_reparse_subdir(&staging_dir, "weights", true)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::PromotionFailed, e))?;

    let allowed_refs: Vec<&str> = meta.allowed_hosts.iter().map(String::as_str).collect();
    let allowed_owned = meta.allowed_hosts.clone();
    let mut verified_artifacts = Vec::with_capacity(meta.artifacts.len());
    let mut total_redirects = 0usize;

    let transfer_res = (|| -> Result<(), SttProvisioningError> {
        for (idx, art) in meta.artifacts.iter().enumerate() {
            let rel = validate_safe_relative_artifact_path(&art.relative_path).map_err(|e| {
                SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e)
            })?;
            let validated_url = validate_model_download_url(&art.download_url, &allowed_refs)
                .map_err(|e| {
                    SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e)
                })?;

            let dest_path = join_safe_rel_path(&weights_dir, &rel).map_err(|e| {
                SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e)
            })?;
            ensure_inside_managed_root_for(&canon_stt_root, &dest_path, "STT model staging")
                .map_err(|e| {
                    SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e)
                })?;
            if let Some(parent) = dest_path.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    SttProvisioningError::new(
                        SttProvisioningErrorKind::PromotionFailed,
                        format!("Failed creating staged artifact directory: {}", e),
                    )
                })?;
                check_existing_tree_reparse_free(&weights_dir).map_err(|e| {
                    SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e)
                })?;
            }

            let part_path = staging_dir.join(format!("part_{}.tmp", idx));
            let stream_spec = VerifiedStreamSpec {
                resource_id: spec.id,
                validated_url: &validated_url,
                allowed_hosts: &allowed_owned,
                expected_size_bytes: art.expected_size_bytes,
                expected_sha256: &art.expected_sha256,
            };

            let mut inner_progress = |stage: &str, pct: u8, got: Option<u64>, tot: Option<u64>, _done: bool| {
                if let Some(f) = progress_cb.as_deref_mut() {
                    f(&sanitize_stt_log_text(stage), pct.min(90), got, tot, false);
                }
            };
            let mut inner_log = |lvl: &str, msg: &str| {
                if let Some(f) = log_cb.as_deref_mut() {
                    f(lvl, &sanitize_stt_log_text(msg));
                }
            };
            let mut prog_opt: Option<crate::model_manager::ModelProgressCb<'_>> =
                Some(&mut inner_progress);
            let mut log_opt: Option<crate::model_manager::ModelLogCb<'_>> = Some(&mut inner_log);

            let (_sha, redirects) = stream_verified_https_spec_to_file(
                &stream_spec,
                &part_path,
                download_config,
                transport,
                cancel_flag,
                &mut prog_opt,
                &mut log_opt,
            )
            .map_err(|err| {
                use crate::remote_acquisition::AcquisitionErrorKind;
                let kind = match err.kind {
                    AcquisitionErrorKind::Cancelled => SttProvisioningErrorKind::Cancelled,
                    AcquisitionErrorKind::TimedOut => SttProvisioningErrorKind::TimedOut,
                    AcquisitionErrorKind::SizeMismatch => SttProvisioningErrorKind::SizeMismatch,
                    AcquisitionErrorKind::IntegrityMismatch => {
                        SttProvisioningErrorKind::IntegrityMismatch
                    }
                    AcquisitionErrorKind::LockContended => SttProvisioningErrorKind::LockContended,
                    AcquisitionErrorKind::InsufficientDiskSpace => {
                        SttProvisioningErrorKind::InsufficientDiskSpace
                    }
                    _ => SttProvisioningErrorKind::ValidationRejected,
                };
                SttProvisioningError::new(kind, err.message)
            })?;

            total_redirects += redirects;
            fs::rename(&part_path, &dest_path).map_err(|e| {
                SttProvisioningError::new(
                    SttProvisioningErrorKind::PromotionFailed,
                    format!("Failed moving verified artifact into staging weights: {}", e),
                )
            })?;

            let actual_meta = fs::symlink_metadata(&dest_path).map_err(|e| {
                SttProvisioningError::new(
                    SttProvisioningErrorKind::IntegrityMismatch,
                    format!("Failed verifying staged artifact metadata: {}", e),
                )
            })?;
            if is_metadata_reparse_point(&actual_meta) || !actual_meta.is_file() {
                return Err(SttProvisioningError::new(
                    SttProvisioningErrorKind::IntegrityMismatch,
                    "Staged STT artifact must be a regular non-reparse file.",
                ));
            }
            if actual_meta.len() != art.expected_size_bytes {
                return Err(SttProvisioningError::new(
                    SttProvisioningErrorKind::SizeMismatch,
                    format!(
                        "Staged artifact '{}' size mismatch: expected {}, got {}.",
                        rel,
                        art.expected_size_bytes,
                        actual_meta.len()
                    ),
                ));
            }
            let disk_sha = compute_file_sha256(&dest_path).map_err(|e| {
                SttProvisioningError::new(SttProvisioningErrorKind::IntegrityMismatch, e)
            })?;
            if !disk_sha.eq_ignore_ascii_case(&art.expected_sha256) {
                return Err(SttProvisioningError::new(
                    SttProvisioningErrorKind::IntegrityMismatch,
                    format!(
                        "Staged artifact '{}' SHA-256 mismatch after move.",
                        rel
                    ),
                ));
            }

            verified_artifacts.push(SttVerifiedArtifactRecord {
                relative_path: rel,
                size_bytes: actual_meta.len(),
                sha256: disk_sha,
            });
        }

        if run_python_runner {
            let canon_env = PathBuf::from(&env_insp.environment_path);
            let env_python = validate_python_candidate_path(
                &canon_env.join("Scripts").join("python.exe").to_string_lossy(),
            )
            .map_err(|e| {
                SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e)
            })?;
            let _runner_out = run_cleanroom_stt_runner(
                spec,
                &env_python,
                &staging_dir,
                &weights_dir,
                SttRunnerMode::OfflineVerification,
                runner_timeout,
                cancel_flag,
                &mut log_cb,
            )?;
        }

        Ok(())
    })();

    if let Err(err) = transfer_res {
        record_stt_diagnostic(&canon_stt_root, "prefetch", spec.id, "failed", &err.message);
        return Err(err);
    }

    let now = unix_now();
    let mut receipt = SttProvisioningReceipt {
        schema_version: STT_RECEIPT_SCHEMA_VERSION,
        format: STT_RECEIPT_FORMAT.to_string(),
        engine_id: spec.id.to_string(),
        environment_id: spec.env_id.to_string(),
        package_spec_version: dep_eval.spec_version,
        installed_dependencies: dep_eval.verified_pinned_packages,
        torch_policy: torch_policy.as_str().to_string(),
        model_repository: meta.model_repository.clone(),
        model_revision: meta.model_revision.clone(),
        artifacts: verified_artifacts,
        total_size_bytes: total_expected_bytes,
        verification_status: SttReceiptVerificationStatus::Verified,
        created_at_unix: now,
        verified_at_unix: Some(now),
        integrity_sha256: String::new(),
    };
    receipt.integrity_sha256 = compute_stt_receipt_integrity_sha256(&receipt);
    write_stt_receipt_atomically(&staging_dir, &receipt)?;

    let final_engine_dir = engines_parent.join(spec.id);
    ensure_inside_managed_root_for(&canon_stt_root, &final_engine_dir, "STT model")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;

    if final_engine_dir.exists() || fs::symlink_metadata(&final_engine_dir).is_ok() {
        let backup_dir = staging_parent.join(format!(
            "{}-backup-{}-{}",
            spec.id,
            std::process::id(),
            next_staging_seq()
        ));
        fs::rename(&final_engine_dir, &backup_dir).map_err(|e| {
            SttProvisioningError::new(
                SttProvisioningErrorKind::PromotionFailed,
                format!("Failed rotating previous STT engine directory: {}", e),
            )
        })?;
        if let Err(e) = fs::rename(&staging_dir, &final_engine_dir) {
            let _ = fs::rename(&backup_dir, &final_engine_dir);
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::PromotionFailed,
                format!("Failed promoting staged STT engine directory: {}", e),
            ));
        }
        let _ = remove_dir_no_follow(&backup_dir);
    } else {
        fs::rename(&staging_dir, &final_engine_dir).map_err(|e| {
            SttProvisioningError::new(
                SttProvisioningErrorKind::PromotionFailed,
                format!("Failed promoting staged STT engine directory: {}", e),
            )
        })?;
    }
    staging_guard.promoted = true;

    // Post-promotion verification of receipt and all files on disk.
    let verified_receipt = inspect_stt_engine_receipt_in_root(&canon_stt_root, spec.id)?;
    record_stt_diagnostic(
        &canon_stt_root,
        "prefetch",
        spec.id,
        "ok",
        &format!("Promoted verified STT artifacts ({} bytes)", total_expected_bytes),
    );
    if let Some(f) = progress_cb {
        f(
            "STT model artifacts verified and promoted",
            100,
            Some(total_expected_bytes),
            Some(total_expected_bytes),
            true,
        );
    }

    Ok(SttPrefetchResult {
        engine_id: spec.id.to_string(),
        environment_id: spec.env_id.to_string(),
        promoted_model_dir: final_engine_dir.to_string_lossy().to_string(),
        total_size_bytes: total_expected_bytes,
        redirects_followed: total_redirects,
        runner_verified: run_python_runner,
        receipt: verified_receipt,
    })
}

pub fn inspect_stt_engine_receipt_in_root(
    stt_root: &Path,
    engine_id: &str,
) -> Result<SttProvisioningReceipt, SttProvisioningError> {
    let spec = lookup_stt_engine_spec(engine_id)?;
    let canon_stt_root = validate_managed_root_for(stt_root, false, "STT model")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;
    let engine_dir = canon_stt_root.join(STT_ENGINES_SUBDIR).join(spec.id);
    ensure_inside_managed_root_for(&canon_stt_root, &engine_dir, "STT model")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;

    let meta = fs::symlink_metadata(&engine_dir).map_err(|e| {
        SttProvisioningError::new(
            SttProvisioningErrorKind::IntegrityMismatch,
            format!("STT engine directory '{}' missing: {}", spec.id, e),
        )
    })?;
    if is_metadata_reparse_point(&meta) || !meta.is_dir() {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            "STT engine directory cannot be a symlink, junction, or non-directory.",
        ));
    }

    let receipt = parse_and_validate_stt_receipt(
        &engine_dir.join(STT_RECEIPT_FILENAME),
        spec.id,
        spec.env_id,
    )?;
    if receipt.verification_status != SttReceiptVerificationStatus::Verified
        || receipt.verified_at_unix.is_none()
        || receipt.artifacts.is_empty()
    {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::IntegrityMismatch,
            "STT receipt is not in a verified complete state.",
        ));
    }

    let weights_dir = ensure_non_reparse_subdir(&engine_dir, "weights", false)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::IntegrityMismatch, e))?;
    let mut sum_bytes = 0u64;
    for art in &receipt.artifacts {
        let rel = validate_safe_relative_artifact_path(&art.relative_path).map_err(|e| {
            SttProvisioningError::new(SttProvisioningErrorKind::IntegrityMismatch, e)
        })?;
        let file_path = join_safe_rel_path(&weights_dir, &rel).map_err(|e| {
            SttProvisioningError::new(SttProvisioningErrorKind::IntegrityMismatch, e)
        })?;
        let fmeta = fs::symlink_metadata(&file_path).map_err(|e| {
            SttProvisioningError::new(
                SttProvisioningErrorKind::IntegrityMismatch,
                format!("Verified STT artifact '{}' missing: {}", rel, e),
            )
        })?;
        if is_metadata_reparse_point(&fmeta) || !fmeta.is_file() || fmeta.len() != art.size_bytes {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::SizeMismatch,
                format!("Verified STT artifact '{}' size or file check failed.", rel),
            ));
        }
        let actual_sha = compute_file_sha256(&file_path).map_err(|e| {
            SttProvisioningError::new(SttProvisioningErrorKind::IntegrityMismatch, e)
        })?;
        if !actual_sha.eq_ignore_ascii_case(&art.sha256) {
            return Err(SttProvisioningError::new(
                SttProvisioningErrorKind::IntegrityMismatch,
                format!("Verified STT artifact '{}' SHA-256 mismatch.", rel),
            ));
        }
        sum_bytes = sum_bytes.saturating_add(fmeta.len());
    }
    if sum_bytes != receipt.total_size_bytes {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::SizeMismatch,
            "STT receipt total_size_bytes does not match verified artifacts.",
        ));
    }
    Ok(receipt)
}

pub fn remove_stt_engine_models_in_root(
    stt_root: &Path,
    engine_id: &str,
    confirmed: bool,
) -> Result<SttRemoveModelsResult, SttProvisioningError> {
    if !confirmed {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            "Explicit confirmation is required before removing STT model weights.",
        ));
    }
    let spec = lookup_stt_engine_spec(engine_id)?;
    let canon_stt_root = validate_managed_root_for(stt_root, false, "STT model")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;
    let _lock = ManagedResourceLock::acquire_with_validated_id(
        &canon_stt_root,
        &format!("stt_model_{}", spec.id),
        "STT model",
    )
    .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::LockContended, e))?;

    let engine_dir = canon_stt_root.join(STT_ENGINES_SUBDIR).join(spec.id);
    ensure_inside_managed_root_for(&canon_stt_root, &engine_dir, "STT model")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;

    let Ok(meta) = fs::symlink_metadata(&engine_dir) else {
        return Ok(SttRemoveModelsResult {
            engine_id: spec.id.to_string(),
            model_dir: engine_dir.to_string_lossy().to_string(),
            removed: false,
            message: format!("No managed STT model directory exists for '{}'.", spec.id),
        });
    };
    if is_metadata_reparse_point(&meta) || !meta.is_dir() {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            "Refusing removal: STT engine directory is a symlink, junction, or non-directory.",
        ));
    }
    if engine_dir
        .parent()
        .and_then(|p| p.parent())
        .map(|p| !paths_equal_case_insensitive(p, &canon_stt_root))
        .unwrap_or(true)
    {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            "Refusing removal outside managed STT root.",
        ));
    }

    remove_dir_no_follow(&engine_dir).map_err(|e| {
        SttProvisioningError::new(SttProvisioningErrorKind::PromotionFailed, e)
    })?;
    record_stt_diagnostic(&canon_stt_root, "remove", spec.id, "ok", "Removed STT model directory.");

    Ok(SttRemoveModelsResult {
        engine_id: spec.id.to_string(),
        model_dir: engine_dir.to_string_lossy().to_string(),
        removed: true,
        message: format!("Removed managed STT model weights for '{}'.", spec.id),
    })
}

pub fn inspect_stt_engine_provisioning_in_roots(
    stt_root: &Path,
    envs_root: &Path,
    engine_id: &str,
) -> Result<SttProvisioningInspection, SttProvisioningError> {
    let spec = lookup_stt_engine_spec(engine_id)?;
    let dep_eval = evaluate_engine_dependencies(spec.id)?;
    let canon_stt_root = validate_managed_root_for(stt_root, false, "STT model")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;
    let canon_envs_root = validate_managed_root_for(envs_root, false, "Python environment")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))?;

    let mut issues = Vec::new();
    let env_insp = if canon_envs_root.join(spec.env_id).exists() {
        match inspect_environment_in_root(&canon_envs_root, spec.env_id) {
            Ok(i) => Some(i),
            Err(e) => {
                issues.push(sanitize_stt_log_text(&e));
                None
            }
        }
    } else {
        None
    };

    let model_dir = canon_stt_root.join(STT_ENGINES_SUBDIR).join(spec.id);
    let model_dir_exists = model_dir.exists();
    let mut receipt = None;
    let verification_status = if spec.gated {
        issues.push(
            "Gated Hugging Face engine remains unavailable until DPAPI/Credential Manager approval."
                .to_string(),
        );
        SttReceiptVerificationStatus::MetadataPending
    } else if model_dir_exists {
        match inspect_stt_engine_receipt_in_root(&canon_stt_root, spec.id) {
            Ok(r) => {
                receipt = Some(r);
                SttReceiptVerificationStatus::Verified
            }
            Err(e) => {
                issues.push(e.message);
                SttReceiptVerificationStatus::IntegrityFailed
            }
        }
    } else if dep_eval.verification_state == SttDependencyVerificationState::DependencyUnverified {
        SttReceiptVerificationStatus::DependencyUnverified
    } else {
        SttReceiptVerificationStatus::MetadataPending
    };

    let env_valid = env_insp
        .as_ref()
        .is_some_and(|i| i.status == EnvironmentStatus::Valid);
    let ready_for_inference = !spec.gated
        && env_valid
        && dep_eval.verification_state == SttDependencyVerificationState::VerifiedReady
        && verification_status == SttReceiptVerificationStatus::Verified;

    Ok(SttProvisioningInspection {
        engine_id: spec.id.to_string(),
        environment_id: spec.env_id.to_string(),
        gated: spec.gated,
        dependency_state: dep_eval.verification_state,
        unresolved_packages: dep_eval.unresolved_packages,
        torch_policy: dep_eval.torch_policy,
        environment_status: env_insp.as_ref().map(|i| i.status),
        environment_path: env_insp.map(|i| i.environment_path),
        model_dir: model_dir.to_string_lossy().to_string(),
        model_dir_exists,
        receipt,
        verification_status,
        ready_for_inference,
        issues,
    })
}

fn has_interrupted_staging_for_engine(canon_stt_root: &Path, engine_id: &str) -> bool {
    let staging_parent = canon_stt_root.join(STT_STAGING_SUBDIR);
    let Ok(meta) = fs::symlink_metadata(&staging_parent) else {
        return false;
    };
    if is_metadata_reparse_point(&meta) || !meta.is_dir() {
        return false;
    }
    let prefix = format!("{}-", engine_id);
    let Ok(rd) = fs::read_dir(&staging_parent) else {
        return false;
    };
    for entry in rd.flatten().take(MAX_STT_SCAN_ENTRIES) {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(&prefix) {
            return true;
        }
    }
    false
}

fn build_engine_provisioning_status_from_roots(
    canon_stt_root: &Path,
    canon_envs_root: &Path,
    spec: &SttEngineSpecification,
    catalog: &SttEngineCatalogEntry,
    custom_dep_spec: Option<&SttCustomDependencySpec>,
    has_verified_prefetch_metadata: bool,
) -> Result<SttEngineProvisioningStatus, SttProvisioningError> {
    let dep_eval = match custom_dep_spec {
        Some(cs) => evaluate_custom_dependency_spec(spec, cs)?,
        None => evaluate_engine_dependencies(spec.id)?,
    };

    let mut issues = Vec::new();
    let env_dir = canon_envs_root.join(spec.env_id);
    let env_exists = fs::symlink_metadata(&env_dir).is_ok();
    let env_insp = if env_exists {
        match inspect_environment_in_root(canon_envs_root, spec.env_id) {
            Ok(i) => {
                for issue in &i.issues {
                    issues.push(sanitize_stt_log_text(issue));
                }
                Some(i)
            }
            Err(e) => {
                issues.push(sanitize_stt_log_text(&e));
                None
            }
        }
    } else {
        None
    };

    let environment_integrity = match env_insp.as_ref().map(|i| i.status) {
        None if env_exists => SttEnvironmentIntegrityState::Untrusted,
        None => SttEnvironmentIntegrityState::Missing,
        Some(EnvironmentStatus::Valid) => SttEnvironmentIntegrityState::Valid,
        Some(EnvironmentStatus::Incomplete) => SttEnvironmentIntegrityState::Incomplete,
        Some(EnvironmentStatus::Damaged) => SttEnvironmentIntegrityState::Damaged,
        Some(EnvironmentStatus::Untrusted) => SttEnvironmentIntegrityState::Untrusted,
    };

    let model_dir = canon_stt_root.join(STT_ENGINES_SUBDIR).join(spec.id);
    let model_dir_meta = fs::symlink_metadata(&model_dir).ok();
    let model_dir_exists = model_dir_meta.is_some();
    let interrupted_staging = has_interrupted_staging_for_engine(canon_stt_root, spec.id);

    let mut receipt: Option<SttProvisioningReceipt> = None;
    let mut receipt_err: Option<SttProvisioningError> = None;
    if model_dir_exists {
        match inspect_stt_engine_receipt_in_root(canon_stt_root, spec.id) {
            Ok(r) => receipt = Some(r),
            Err(e) => {
                issues.push(e.message.clone());
                receipt_err = Some(e);
            }
        }
    }

    let gated_access = if spec.gated || catalog.gated {
        SttGatedAccessState::UnavailableGated
    } else {
        SttGatedAccessState::NotRequired
    };

    let package_installation = if spec.gated {
        SttPackageInstallState::NotInstalled
    } else if let Some(ref r) = receipt {
        if r.verification_status == SttReceiptVerificationStatus::Verified
            && dep_eval.verification_state == SttDependencyVerificationState::VerifiedReady
            && environment_integrity == SttEnvironmentIntegrityState::Valid
        {
            SttPackageInstallState::Verified
        } else {
            SttPackageInstallState::Incomplete
        }
    } else if environment_integrity == SttEnvironmentIntegrityState::Incomplete
        || environment_integrity == SttEnvironmentIntegrityState::Damaged
    {
        SttPackageInstallState::Incomplete
    } else {
        SttPackageInstallState::NotInstalled
    };

    let model_integrity = if let Some(ref r) = receipt {
        if r.verification_status == SttReceiptVerificationStatus::Verified {
            SttModelIntegrityState::Verified
        } else {
            SttModelIntegrityState::Invalid
        }
    } else if let Some(ref err) = receipt_err {
        match err.kind {
            SttProvisioningErrorKind::SizeMismatch | SttProvisioningErrorKind::IntegrityMismatch => {
                SttModelIntegrityState::Corrupt
            }
            _ => SttModelIntegrityState::Invalid,
        }
    } else {
        SttModelIntegrityState::Missing
    };

    let model_download = if receipt.is_some() && model_integrity == SttModelIntegrityState::Verified {
        SttModelDownloadState::Downloaded
    } else if interrupted_staging {
        issues.push("Interrupted STT staging files detected; partial data was not promoted.".to_string());
        SttModelDownloadState::Interrupted
    } else if model_dir_exists && receipt_err.is_some() {
        SttModelDownloadState::Failed
    } else if !has_verified_prefetch_metadata {
        SttModelDownloadState::MetadataPending
    } else {
        SttModelDownloadState::NotDownloaded
    };

    if spec.gated {
        issues.push(
            "Gated Hugging Face model remains unavailable until Windows Credential Manager/DPAPI storage is approved."
                .to_string(),
        );
    } else if dep_eval.verification_state == SttDependencyVerificationState::DependencyUnverified {
        issues.push(format!(
            "Dependency installation is blocked until unresolved package pins are verified: {}.",
            dep_eval.unresolved_packages.join(", ")
        ));
    }

    let engine_ready = !spec.gated
        && environment_integrity == SttEnvironmentIntegrityState::Valid
        && dep_eval.verification_state == SttDependencyVerificationState::VerifiedReady
        && package_installation == SttPackageInstallState::Verified
        && model_download == SttModelDownloadState::Downloaded
        && model_integrity == SttModelIntegrityState::Verified;

    let package_install_allowed =
        !spec.gated && dep_eval.verification_state == SttDependencyVerificationState::VerifiedReady;
    let prefetch_allowed = package_install_allowed && has_verified_prefetch_metadata;
    let repair_allowed = !spec.gated && env_exists;
    let remove_allowed = !spec.gated && (env_exists || model_dir_exists);

    let recovery_hint = if spec.gated {
        Some("Accept the model terms on Hugging Face; gated provisioning stays disabled until Credential Manager/DPAPI approval.".to_string())
    } else if dep_eval.verification_state == SttDependencyVerificationState::DependencyUnverified {
        Some("Unpinned package versions must be verified and pinned under the CPU-only baseline before installation is permitted.".to_string())
    } else if environment_integrity == SttEnvironmentIntegrityState::Damaged
        || environment_integrity == SttEnvironmentIntegrityState::Untrusted
    {
        Some("Use Repair Environment to rebuild the isolated venv cleanly in staging.".to_string())
    } else if model_integrity == SttModelIntegrityState::Corrupt
        || model_integrity == SttModelIntegrityState::Invalid
    {
        Some("Remove corrupted model files and re-run verified prefetch once metadata is available.".to_string())
    } else if !has_verified_prefetch_metadata {
        Some("Model artifact manifest/SHA-256 metadata is pending; production downloads remain disabled.".to_string())
    } else {
        None
    };

    Ok(SttEngineProvisioningStatus {
        engine_id: spec.id.to_string(),
        environment_id: spec.env_id.to_string(),
        display_name: catalog.display_name.to_string(),
        provider: catalog.provider.to_string(),
        tier: spec.tier,
        stack: spec.stack,
        gated: spec.gated,
        terms_url: catalog.terms_url.map(str::to_string),
        huggingface_repos: catalog
            .huggingface_repos
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        torch_policy: dep_eval.torch_policy,
        verified_pinned_packages: dep_eval.verified_pinned_packages,
        unresolved_packages: dep_eval.unresolved_packages,
        environment_integrity,
        environment_path: env_insp.map(|i| i.environment_path),
        dependency_verification: dep_eval.verification_state,
        package_installation,
        model_download,
        model_integrity,
        gated_access,
        engine_ready,
        package_install_allowed,
        prefetch_allowed,
        repair_allowed,
        remove_allowed,
        model_dir: model_dir.to_string_lossy().to_string(),
        model_dir_exists,
        receipt,
        issues,
        recovery_hint,
    })
}

/// Strictly read-only Step 4C inventory across all 5 STT engines.
pub fn inspect_stt_provisioning_inventory_in_roots(
    stt_root: &Path,
    envs_root: &Path,
    active_python_path: Option<&str>,
) -> Result<SttProvisioningInventoryReport, SttProvisioningError> {
    let canon_stt_root = validate_managed_root_for(stt_root, false, "STT model")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;
    let canon_envs_root = validate_managed_root_for(envs_root, false, "Python environment")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))?;

    let mut warnings = Vec::new();
    let (active_python_clean, active_python_ready) = match active_python_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => match validate_python_candidate_path(raw) {
            Ok(p) => (Some(p.to_string_lossy().to_string()), true),
            Err(e) => {
                warnings.push(sanitize_stt_log_text(&e));
                (None, false)
            }
        },
        None => (None, false),
    };

    let mut engines = Vec::with_capacity(STT_ENGINE_SPECIFICATIONS.len());
    for spec in &STT_ENGINE_SPECIFICATIONS {
        let catalog = lookup_stt_engine(spec.id)
            .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::InvalidEngineId, e))?;
        engines.push(build_engine_provisioning_status_from_roots(
            &canon_stt_root,
            &canon_envs_root,
            spec,
            catalog,
            None,
            false,
        )?);
    }

    Ok(SttProvisioningInventoryReport {
        schema_version: STT_CATALOG_SCHEMA_VERSION,
        managed_stt_root: canon_stt_root.to_string_lossy().to_string(),
        managed_stt_root_exists: canon_stt_root.is_dir(),
        python_envs_root: canon_envs_root.to_string_lossy().to_string(),
        active_python_path: active_python_clean,
        active_python_ready,
        engines,
        warnings,
    })
}

pub fn inspect_stt_engine_status_in_roots(
    stt_root: &Path,
    envs_root: &Path,
    engine_id: &str,
) -> Result<SttEngineProvisioningStatus, SttProvisioningError> {
    let spec = lookup_stt_engine_spec(engine_id)?;
    let catalog = lookup_stt_engine(spec.id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::InvalidEngineId, e))?;
    let canon_stt_root = validate_managed_root_for(stt_root, false, "STT model")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;
    let canon_envs_root = validate_managed_root_for(envs_root, false, "Python environment")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))?;
    build_engine_provisioning_status_from_roots(
        &canon_stt_root,
        &canon_envs_root,
        spec,
        catalog,
        None,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn provision_stt_engine_action_in_roots(
    stt_root: &Path,
    envs_root: &Path,
    engine_id: &str,
    operation_id: &str,
    base_interpreter: Option<&ManagedPythonInterpreter>,
    custom_dep_spec: Option<&SttCustomDependencySpec>,
    wheel_source: &SttPipWheelSource<'_>,
    backend: SttComputeBackend,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<PackageProgressCb<'_>>,
    log_cb: Option<PackageLogCb<'_>>,
) -> Result<SttProvisionActionResult, SttProvisioningError> {
    let spec = lookup_stt_engine_spec(engine_id)?;
    let catalog = lookup_stt_engine(spec.id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::InvalidEngineId, e))?;
    let canon_stt_root = validate_managed_root_for(stt_root, false, "STT model")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;
    let canon_envs_root = validate_managed_root_for(envs_root, false, "Python environment")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))?;

    let provider = DisabledSttCredentialProvider;
    if let Err(err) = ensure_engine_not_gated_blocked(spec, catalog, &provider) {
        let status = build_engine_provisioning_status_from_roots(
            &canon_stt_root,
            &canon_envs_root,
            spec,
            catalog,
            custom_dep_spec,
            false,
        )?;
        return Ok(SttProvisionActionResult {
            operation_id: operation_id.to_string(),
            engine_id: spec.id.to_string(),
            executed: false,
            outcome: SttActionOutcomeKind::BlockedGatedAccess,
            message: err.message,
            status,
        });
    }

    let dep_eval = match custom_dep_spec {
        Some(cs) => evaluate_custom_dependency_spec(spec, cs)?,
        None => evaluate_engine_dependencies(spec.id)?,
    };
    if dep_eval.verification_state != SttDependencyVerificationState::VerifiedReady {
        let status = build_engine_provisioning_status_from_roots(
            &canon_stt_root,
            &canon_envs_root,
            spec,
            catalog,
            custom_dep_spec,
            false,
        )?;
        return Ok(SttProvisionActionResult {
            operation_id: operation_id.to_string(),
            engine_id: spec.id.to_string(),
            executed: false,
            outcome: SttActionOutcomeKind::BlockedDependencyUnverified,
            message: format!(
                "Provisioning for '{}' blocked: unpinned packages remain unverified ({}).",
                spec.id,
                dep_eval.unresolved_packages.join(", ")
            ),
            status,
        });
    }

    let _policy = check_compute_backend_policy(backend)?;

    if !canon_envs_root.join(spec.env_id).exists() {
        let interp = base_interpreter.ok_or_else(|| {
            SttProvisioningError::new(
                SttProvisioningErrorKind::EnvironmentError,
                "No validated base Python 3 interpreter selected for STT environment creation.",
            )
        })?;
        create_stt_engine_environment_in_root(&canon_envs_root, spec.id, interp, &provider)?;
    }

    install_stt_dependencies_with_spec_in_root(
        &canon_envs_root,
        spec.id,
        custom_dep_spec,
        backend,
        wheel_source,
        &provider,
        DEFAULT_PIP_OPERATION_TIMEOUT,
        cancel_flag,
        progress_cb,
        log_cb,
    )?;

    let status = build_engine_provisioning_status_from_roots(
        &canon_stt_root,
        &canon_envs_root,
        spec,
        catalog,
        custom_dep_spec,
        false,
    )?;
    Ok(SttProvisionActionResult {
        operation_id: operation_id.to_string(),
        engine_id: spec.id.to_string(),
        executed: true,
        outcome: SttActionOutcomeKind::Completed,
        message: format!(
            "Provisioned isolated environment '{}' and verified pinned packages for '{}' (model weights remain separate).",
            spec.env_id, spec.id
        ),
        status,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prefetch_stt_engine_action_in_roots(
    stt_root: &Path,
    envs_root: &Path,
    engine_id: &str,
    operation_id: &str,
    prefetch_metadata: Option<&SttPrefetchMetadata>,
    custom_dep_spec: Option<&SttCustomDependencySpec>,
    backend: SttComputeBackend,
    transport: &dyn HttpStreamTransport,
    download_config: &ModelDownloadConfig,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<PackageProgressCb<'_>>,
    log_cb: Option<PackageLogCb<'_>>,
) -> Result<SttPrefetchActionResult, SttProvisioningError> {
    let spec = lookup_stt_engine_spec(engine_id)?;
    let catalog = lookup_stt_engine(spec.id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::InvalidEngineId, e))?;
    let canon_stt_root = validate_managed_root_for(stt_root, false, "STT model")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;
    let canon_envs_root = validate_managed_root_for(envs_root, false, "Python environment")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))?;

    let provider = DisabledSttCredentialProvider;
    if let Err(err) = ensure_engine_not_gated_blocked(spec, catalog, &provider) {
        let status = build_engine_provisioning_status_from_roots(
            &canon_stt_root,
            &canon_envs_root,
            spec,
            catalog,
            custom_dep_spec,
            prefetch_metadata.is_some(),
        )?;
        return Ok(SttPrefetchActionResult {
            operation_id: operation_id.to_string(),
            engine_id: spec.id.to_string(),
            executed: false,
            outcome: SttActionOutcomeKind::BlockedGatedAccess,
            message: err.message,
            prefetch: None,
            status,
        });
    }

    let dep_eval = match custom_dep_spec {
        Some(cs) => evaluate_custom_dependency_spec(spec, cs)?,
        None => evaluate_engine_dependencies(spec.id)?,
    };
    if dep_eval.verification_state != SttDependencyVerificationState::VerifiedReady {
        let status = build_engine_provisioning_status_from_roots(
            &canon_stt_root,
            &canon_envs_root,
            spec,
            catalog,
            custom_dep_spec,
            prefetch_metadata.is_some(),
        )?;
        return Ok(SttPrefetchActionResult {
            operation_id: operation_id.to_string(),
            engine_id: spec.id.to_string(),
            executed: false,
            outcome: SttActionOutcomeKind::BlockedDependencyUnverified,
            message: format!(
                "Prefetch for '{}' blocked: dependency pins remain unverified ({}).",
                spec.id,
                dep_eval.unresolved_packages.join(", ")
            ),
            prefetch: None,
            status,
        });
    }

    if prefetch_metadata.is_none() {
        let status = build_engine_provisioning_status_from_roots(
            &canon_stt_root,
            &canon_envs_root,
            spec,
            catalog,
            custom_dep_spec,
            false,
        )?;
        return Ok(SttPrefetchActionResult {
            operation_id: operation_id.to_string(),
            engine_id: spec.id.to_string(),
            executed: false,
            outcome: SttActionOutcomeKind::BlockedMetadataPending,
            message: format!(
                "Prefetch for '{}' blocked: verified model artifact metadata and SHA-256 hashes remain pending.",
                spec.id
            ),
            prefetch: None,
            status,
        });
    }

    let res = prefetch_stt_engine_with_spec_in_roots(
        &canon_stt_root,
        &canon_envs_root,
        spec.id,
        prefetch_metadata,
        custom_dep_spec,
        backend,
        &provider,
        transport,
        download_config,
        DEFAULT_STT_RUNNER_TIMEOUT,
        cancel_flag,
        progress_cb,
        log_cb,
        true,
    )?;

    let status = build_engine_provisioning_status_from_roots(
        &canon_stt_root,
        &canon_envs_root,
        spec,
        catalog,
        custom_dep_spec,
        true,
    )?;
    Ok(SttPrefetchActionResult {
        operation_id: operation_id.to_string(),
        engine_id: spec.id.to_string(),
        executed: true,
        outcome: SttActionOutcomeKind::Completed,
        message: format!(
            "Prefetched and verified '{}' ({} bytes).",
            spec.id, res.total_size_bytes
        ),
        prefetch: Some(res),
        status,
    })
}

pub fn remove_stt_engine_all_in_roots(
    stt_root: &Path,
    envs_root: &Path,
    engine_id: &str,
    confirmed: bool,
) -> Result<SttRemoveEngineResult, SttProvisioningError> {
    if !confirmed {
        return Err(SttProvisioningError::new(
            SttProvisioningErrorKind::ValidationRejected,
            "Explicit confirmation is required before removing an STT engine environment or models.",
        ));
    }
    let spec = lookup_stt_engine_spec(engine_id)?;
    let catalog = lookup_stt_engine(spec.id)
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::InvalidEngineId, e))?;
    let canon_stt_root = validate_managed_root_for(stt_root, false, "STT model")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::ValidationRejected, e))?;
    let canon_envs_root = validate_managed_root_for(envs_root, false, "Python environment")
        .map_err(|e| SttProvisioningError::new(SttProvisioningErrorKind::EnvironmentError, e))?;

    let env_removed = if canon_envs_root.join(spec.env_id).exists() {
        remove_stt_engine_environment_in_root(&canon_envs_root, spec.id, true)?.removed
    } else {
        false
    };
    let models_removed = if canon_stt_root.join(STT_ENGINES_SUBDIR).join(spec.id).exists() {
        remove_stt_engine_models_in_root(&canon_stt_root, spec.id, true)?.removed
    } else {
        false
    };

    let status = build_engine_provisioning_status_from_roots(
        &canon_stt_root,
        &canon_envs_root,
        spec,
        catalog,
        None,
        false,
    )?;

    Ok(SttRemoveEngineResult {
        engine_id: spec.id.to_string(),
        environment_id: spec.env_id.to_string(),
        env_removed,
        models_removed,
        message: if env_removed || models_removed {
            format!(
                "Removed STT resources for '{}' (env_removed={}, models_removed={}).",
                spec.id, env_removed, models_removed
            )
        } else {
            format!("No managed STT environment or model files existed for '{}'.", spec.id)
        },
        status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fpm_stt_{}_{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn catalog_has_exact_5_entries_with_gated_flags_and_no_provisioning() {
        validate_stt_catalog_entries(&STT_ENGINE_CATALOG).expect("catalog valid");
        assert_eq!(STT_ENGINE_CATALOG.len(), 5);

        for id in ["qwen3-asr", "moonshine", "canary", "indicconformer", "sravaani"] {
            let entry = lookup_stt_engine(id).expect("entry exists");
            assert!(!entry.provisioning_enabled);
            assert!(!entry.huggingface_auth_supported);
            assert_eq!(entry.provenance, ModelProvenance::Unresolved);
            assert_eq!(entry.availability, ModelAvailability::UnavailableUnresolvedSource);
        }

        assert!(!lookup_stt_engine("qwen3-asr").unwrap().gated);
        assert!(!lookup_stt_engine("moonshine").unwrap().gated);
        assert!(!lookup_stt_engine("canary").unwrap().gated);
        assert!(lookup_stt_engine("indicconformer").unwrap().gated);
        assert!(lookup_stt_engine("sravaani").unwrap().gated);

        assert!(validate_stt_engine_id("").is_err());
        assert!(validate_stt_engine_id("../qwen3-asr").is_err());
        assert!(validate_stt_engine_id("whisper").is_err());
    }

    #[test]
    fn rejects_duplicate_id_and_traversal_paths() {
        let mut dup = STT_ENGINE_CATALOG[0..2].to_vec();
        dup[1].id = dup[0].id;
        assert!(validate_stt_catalog_entries(&dup).is_err());

        assert!(scan_stt_engines_readonly(
            Path::new("C:\\Models\\..\\Secret"),
            Path::new("C:\\Envs")
        )
        .is_err());
        assert!(scan_stt_engines_readonly(
            Path::new("\\\\server\\share\\stt"),
            Path::new("C:\\Envs")
        )
        .is_err());
    }

    #[test]
    fn missing_directories_do_not_trigger_creation_and_never_mark_ready() {
        let root = temp_dir("missing_stt");
        let models_dir = root.join("stt_models");
        let envs_dir = root.join("python_envs");

        let report = scan_stt_engines_readonly(&models_dir, &envs_dir).expect("scan completes");
        assert!(!report.stt_models_dir_exists);
        assert!(!models_dir.exists());
        assert!(!envs_dir.exists());
        assert_eq!(report.valid_managed_env_count, 0);
        assert_eq!(report.engines.len(), 5);
        assert!(report.engines.iter().all(|e| !e.ready_for_inference));

        // Even if an unmanaged cache folder and file exist, ready_for_inference must stay false.
        let qwen_dir = models_dir.join("stt_engines").join("qwen3-asr");
        fs::create_dir_all(&qwen_dir).unwrap();
        fs::write(qwen_dir.join("dummy.safetensors"), b"data").unwrap();

        let report2 = scan_stt_engines_readonly(&models_dir, &envs_dir).expect("scan completes");
        let qwen = report2
            .engines
            .iter()
            .find(|e| e.engine_id == "qwen3-asr")
            .unwrap();
        assert!(qwen.cache_dir_exists);
        assert_eq!(qwen.detected_cache_file_count, 1);
        assert!(!qwen.ready_for_inference);
        assert_eq!(
            qwen.discovery_state,
            SttEngineDiscoveryState::ExistingCacheDetectedUnverified
        );

        let indic = report2
            .engines
            .iter()
            .find(|e| e.engine_id == "indicconformer")
            .unwrap();
        assert!(indic.gated);
        assert_eq!(
            indic.discovery_state,
            SttEngineDiscoveryState::GatedAccessUnavailable
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn rejects_reparse_point_stt_root_and_skips_child_junction() {
        let root = temp_dir("reparse_stt");
        let target = root.join("target");
        fs::create_dir_all(&target).unwrap();
        let junction = root.join("junc_models");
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

        let envs = root.join("envs");
        assert!(scan_stt_engines_readonly(&junction, &envs).is_err());

        // Reparse point engine dir inside valid models root must be skipped safely.
        let safe_models = root.join("safe_models");
        let engines_sub = safe_models.join("stt_engines");
        fs::create_dir_all(&engines_sub).unwrap();
        let child_junc = engines_sub.join("moonshine");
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
        fs::write(target.join("model.onnx"), b"fake").unwrap();

        let report = scan_stt_engines_readonly(&safe_models, &envs).expect("skips junction engine");
        assert_eq!(report.skipped_reparse_entries, 1);
        let moon = report
            .engines
            .iter()
            .find(|e| e.engine_id == "moonshine")
            .unwrap();
        assert!(!moon.cache_dir_exists);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn enforces_bounded_stt_cache_scan_without_side_effects() {
        assert!(validate_stt_engine_id(" qwen3-asr ").is_err());

        let root = temp_dir("bounded_stt");
        let models_dir = root.join("models");
        let canary_dir = models_dir.join("stt_engines").join("canary");
        fs::create_dir_all(&canary_dir).unwrap();
        for i in 0..(MAX_STT_SCAN_ENTRIES + 10) {
            fs::write(canary_dir.join(format!("chunk_{:03}.bin", i)), b"0").unwrap();
        }
        // Nested subdirectories inside an engine cache must not be recursively walked.
        let qwen_nested = models_dir.join("stt_engines").join("qwen3-asr").join("nested");
        fs::create_dir_all(&qwen_nested).unwrap();
        fs::write(qwen_nested.join("deep_weight.bin"), b"1").unwrap();

        let sentinel = models_dir.join("sentinel.txt");
        fs::write(&sentinel, b"keep-me").unwrap();

        let envs_dir = root.join("envs");
        let report = scan_stt_engines_readonly(&models_dir, &envs_dir).expect("bounded stt scan");
        assert!(report.truncated);
        assert!(!envs_dir.exists());
        assert_eq!(fs::read(&sentinel).unwrap(), b"keep-me");
        let qwen = report
            .engines
            .iter()
            .find(|e| e.engine_id == "qwen3-asr")
            .unwrap();
        assert_eq!(qwen.detected_cache_file_count, 0);
        assert_eq!(qwen.discovery_state, SttEngineDiscoveryState::ProvisioningNotImplemented);

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn rejects_reparse_point_stt_engines_parent_dir() {
        let root = temp_dir("reparse_stt_parent");
        let target = root.join("target");
        let target_qwen = target.join("qwen3-asr");
        fs::create_dir_all(&target_qwen).unwrap();
        fs::write(target_qwen.join("weights.bin"), b"x").unwrap();

        let models_dir = root.join("models");
        fs::create_dir_all(&models_dir).unwrap();
        let stt_engines_junc = models_dir.join("stt_engines");
        let out = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &stt_engines_junc.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .output()
            .unwrap();
        assert!(out.status.success());

        let envs = root.join("envs");
        let report = scan_stt_engines_readonly(&models_dir, &envs).expect("skips stt_engines junction");
        assert!(report.skipped_reparse_entries >= 1);
        assert!(report.engines.iter().all(|e| !e.cache_dir_exists));

        let _ = fs::remove_dir_all(&root);
    }

    // =========================================================================
    // Step 4B Tests: STT Provisioning Foundation (Synthetic / Local Only)
    // =========================================================================

    fn first_ready_host_python() -> Option<ManagedPythonInterpreter> {
        let report = crate::python_manager::discover_python_interpreters_detailed();
        report
            .interpreters
            .into_iter()
            .find(|i| i.supported_python && i.has_venv && !i.is_embedded_pth && !i.is_venv)
    }

    fn write_minimal_synthetic_wheel(
        wheel_dir: &Path,
        dist_name: &str,
        import_name: &str,
        version: &str,
    ) {
        fs::create_dir_all(wheel_dir).unwrap();
        let norm_dist = dist_name.replace('-', "_");
        let whl_name = format!("{}-{}-py3-none-any.whl", norm_dist, version);
        let whl_path = wheel_dir.join(whl_name);
        let file = fs::File::create(&whl_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();

        zip.start_file(format!("{}/__init__.py", import_name), opts)
            .unwrap();
        use std::io::Write as _;
        zip.write_all(format!("__version__ = '{}'\n", version).as_bytes())
            .unwrap();

        let dist_info = format!("{}-{}.dist-info", norm_dist, version);
        zip.start_file(format!("{}/METADATA", dist_info), opts)
            .unwrap();
        zip.write_all(
            format!("Metadata-Version: 2.1\nName: {}\nVersion: {}\n", dist_name, version)
                .as_bytes(),
        )
        .unwrap();

        zip.start_file(format!("{}/WHEEL", dist_info), opts).unwrap();
        zip.write_all(b"Wheel-Version: 1.0\nGenerator: fpm-test\nRoot-Is-Purelib: true\nTag: py3-none-any\n")
            .unwrap();

        zip.start_file(format!("{}/RECORD", dist_info), opts).unwrap();
        zip.write_all(b"").unwrap();
        zip.finish().unwrap();
    }

    fn spawn_loopback_http_server(
        responses: Vec<Vec<u8>>,
        delay_before_body: Option<Duration>,
    ) -> (u16, std::thread::JoinHandle<()>) {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            for resp in responses {
                let Ok((mut sock, _)) = listener.accept() else {
                    break;
                };
                let mut req_buf = [0u8; 2048];
                let _ = sock.read(&mut req_buf);
                if let Some(d) = delay_before_body {
                    std::thread::sleep(d);
                }
                let _ = sock.write_all(&resp);
                let _ = sock.flush();
            }
        });
        (port, handle)
    }

    fn build_http_200_response(body: &[u8], content_length_override: Option<usize>) -> Vec<u8> {
        let cl = content_length_override.unwrap_or(body.len());
        let mut out = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
            cl
        )
        .into_bytes();
        out.extend_from_slice(body);
        out
    }

    fn sha256_hex_bytes(data: &[u8]) -> String {
        hex::encode(Sha256::digest(data))
    }

    #[test]
    fn step4b_five_engine_definitions_and_stable_env_ids() {
        assert_eq!(STT_ENGINE_SPECIFICATIONS.len(), 5);
        let expected = [
            ("qwen3-asr", "stt-qwen3-asr", SttEngineStack::Qwen, false),
            ("moonshine", "stt-moonshine", SttEngineStack::Moonshine, false),
            ("canary", "stt-canary", SttEngineStack::Hf, false),
            ("indicconformer", "stt-indicconformer", SttEngineStack::Hf, true),
            ("sravaani", "stt-sravaani", SttEngineStack::Hf, true),
        ];
        let mut env_ids = HashSet::new();
        for (id, expected_env, stack, gated) in expected {
            let spec = lookup_stt_engine_spec(id).unwrap();
            assert_eq!(spec.env_id, expected_env);
            assert_eq!(spec.stack, stack);
            assert_eq!(spec.gated, gated);
            assert_eq!(stt_engine_env_id(id).unwrap(), expected_env);
            assert!(validate_environment_id(expected_env).is_ok());
            assert!(env_ids.insert(expected_env));
        }

        // Cache env var matches Step 4A contract
        assert_eq!(SttEngineStack::Qwen.cache_env_var(), "HF_HOME");
        assert_eq!(SttEngineStack::Hf.cache_env_var(), "HF_HOME");
        assert_eq!(SttEngineStack::Moonshine.cache_env_var(), "FLEX_MOONSHINE_CACHE");

        // Dedicated managed root sits under %LOCALAPPDATA%\com.independent.flexproductmanager\stt_models
        let root_suffix = format!("{}{}{}", APP_IDENTIFIER, std::path::MAIN_SEPARATOR, STT_MODELS_MANAGED_DIRNAME);
        if let Ok(managed_root) = default_managed_stt_root() {
            assert!(managed_root.to_string_lossy().ends_with(&root_suffix));
        }
    }

    #[test]
    fn step4b_dependency_pins_missing_pin_rejection_and_cpu_only_policy() {
        // qwen3-asr preserves exact 3 verified pins and records `torch` as unresolved
        let qwen_eval = evaluate_engine_dependencies("qwen3-asr").unwrap();
        assert_eq!(
            qwen_eval.verification_state,
            SttDependencyVerificationState::DependencyUnverified
        );
        assert_eq!(
            qwen_eval.verified_pinned_packages,
            vec![
                SttInstalledDependencyRecord {
                    pip_name: "qwen-asr".to_string(),
                    version: "0.0.6".to_string(),
                },
                SttInstalledDependencyRecord {
                    pip_name: "transformers".to_string(),
                    version: "4.57.6".to_string(),
                },
                SttInstalledDependencyRecord {
                    pip_name: "accelerate".to_string(),
                    version: "1.12.0".to_string(),
                },
            ]
        );
        assert_eq!(qwen_eval.unresolved_packages, vec!["torch".to_string()]);
        assert_eq!(qwen_eval.torch_policy, SttTorchPolicy::CpuOnlyBaseline);

        // moonshine records `moonshine-voice` as unresolved
        let moon_eval = evaluate_engine_dependencies("moonshine").unwrap();
        assert_eq!(
            moon_eval.verification_state,
            SttDependencyVerificationState::DependencyUnverified
        );
        assert!(moon_eval.verified_pinned_packages.is_empty());
        assert_eq!(moon_eval.unresolved_packages, vec!["moonshine-voice".to_string()]);

        // canary preserves onnxruntime==1.20.1 & onnx==1.20.1 and flags the 7 unpinned HF deps
        let canary_eval = evaluate_engine_dependencies("canary").unwrap();
        assert_eq!(
            canary_eval.verification_state,
            SttDependencyVerificationState::DependencyUnverified
        );
        assert_eq!(canary_eval.verified_pinned_packages.len(), 2);
        assert_eq!(canary_eval.unresolved_packages.len(), 7);

        // Production install must fail closed for unpinned packages
        let root = temp_dir("dep_fail_closed");
        let err = install_stt_dependencies_in_root(
            &root,
            "qwen3-asr",
            SttComputeBackend::Cpu,
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(err.kind, SttProvisioningErrorKind::DependencyUnverified);
        assert!(err.message.contains("torch"));

        // CUDA policy must fail closed
        let cuda_err = check_compute_backend_policy(SttComputeBackend::Cuda).unwrap_err();
        assert_eq!(cuda_err.kind, SttProvisioningErrorKind::UnsupportedComputeBackend);

        let provider = DisabledSttCredentialProvider;
        let cuda_build_err = build_stt_pip_install_args(
            "moonshine",
            Some(&SttCustomDependencySpec {
                spec_version: 1,
                packages: vec![SttCustomPackagePin {
                    pip_name: "moonshine-voice".to_string(),
                    pinned_version: Some("0.1.0".to_string()),
                    is_torch_family: false,
                }],
            }),
            SttComputeBackend::Cuda,
            &SttPipWheelSource::DefaultPyPi,
            &provider,
        )
        .unwrap_err();
        assert_eq!(cuda_build_err.kind, SttProvisioningErrorKind::UnsupportedComputeBackend);

        // +cu CUDA wheel tags rejected
        let cu_tag_err = build_stt_pip_install_args(
            "qwen3-asr",
            Some(&SttCustomDependencySpec {
                spec_version: 1,
                packages: vec![SttCustomPackagePin {
                    pip_name: "torch".to_string(),
                    pinned_version: Some("2.5.1+cu124".to_string()),
                    is_torch_family: true,
                }],
            }),
            SttComputeBackend::Cpu,
            &SttPipWheelSource::DefaultPyPi,
            &provider,
        )
        .unwrap_err();
        assert_eq!(cu_tag_err.kind, SttProvisioningErrorKind::UnsupportedComputeBackend);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn step4b_dependency_allowlist_and_unknown_package_rejection() {
        let allowed = vec![SttInstalledDependencyRecord {
            pip_name: "moonshine-voice".to_string(),
            version: "0.1.0".to_string(),
        }];

        // Valid isolated args pass
        let ok_args = vec![
            "-I".to_string(),
            "-m".to_string(),
            "pip".to_string(),
            "install".to_string(),
            "--no-input".to_string(),
            "--disable-pip-version-check".to_string(),
            "--upgrade-strategy".to_string(),
            "only-if-needed".to_string(),
            "moonshine-voice==0.1.0".to_string(),
        ];
        assert!(validate_stt_pip_command_args("moonshine", &allowed, &ok_args).is_ok());

        // Reject --upgrade, --extra-index-url, unknown package, unpinned package, and HTTP URL
        for bad_extra in [
            "--upgrade",
            "-U",
            "--extra-index-url",
            "--index-url",
            "--trusted-host",
            "evil-pkg==1.0.0",
            "moonshine-voice",
            "https://evil.example/pkg.whl",
        ] {
            let mut bad_args = ok_args.clone();
            bad_args.push(bad_extra.to_string());
            assert!(
                validate_stt_pip_command_args("moonshine", &allowed, &bad_args).is_err(),
                "expected rejection for '{}'",
                bad_extra
            );
        }

        // Reject unknown engine ID
        assert_eq!(
            lookup_stt_engine_spec("whisper").unwrap_err().kind,
            SttProvisioningErrorKind::InvalidEngineId
        );
    }

    #[test]
    fn step4b_gated_engines_fail_closed_and_secret_redaction() {
        let provider = DisabledSttCredentialProvider;
        assert!(!provider.is_storage_approved());
        assert!(!provider.has_huggingface_token().unwrap());
        assert_eq!(
            provider.resolve_huggingface_token().unwrap_err().kind,
            SttProvisioningErrorKind::GatedAccessUnavailable
        );

        let root = temp_dir("gated_fail");
        let stt_root = root.join("stt_models");
        let envs_root = root.join("python_envs");

        for gated_id in ["indicconformer", "sravaani"] {
            let env_err = create_stt_engine_environment_from_path_in_root(
                &envs_root,
                gated_id,
                r"C:\NonExistent\python.exe",
                &provider,
            )
            .unwrap_err();
            assert_eq!(env_err.kind, SttProvisioningErrorKind::GatedAccessUnavailable);

            let pip_err = install_stt_dependencies_in_root(
                &envs_root,
                gated_id,
                SttComputeBackend::Cpu,
                None,
                None,
                None,
            )
            .unwrap_err();
            assert_eq!(pip_err.kind, SttProvisioningErrorKind::GatedAccessUnavailable);

            let pre_err =
                prefetch_stt_engine_in_roots(&stt_root, &envs_root, gated_id, None).unwrap_err();
            assert_eq!(pre_err.kind, SttProvisioningErrorKind::GatedAccessUnavailable);
        }

        // Secret redaction removes hf_ tokens, HF_TOKEN=..., HUGGING_FACE_HUB_TOKEN=..., Bearer ..., and query params
        let raw_secret = "Error HF_TOKEN=hf_SecretToken1234567890 HUGGING_FACE_HUB_TOKEN=hf_AnotherSecret9999 Bearer hf_BearerSecret1234 https://huggingface.co/file.bin?token=abc123";
        let sanitized = sanitize_stt_log_text(raw_secret);
        assert!(!sanitized.contains("hf_SecretToken1234567890"));
        assert!(!sanitized.contains("hf_AnotherSecret9999"));
        assert!(!sanitized.contains("hf_BearerSecret1234"));
        assert!(!sanitized.contains("abc123"));
        assert!(sanitized.contains("[REDACTED"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn step4b_dedicated_venv_lifecycle_and_general_env_isolation() {
        let root = temp_dir("stt_venv_lifecycle");
        let envs_root = root.join("python_envs");
        let provider = DisabledSttCredentialProvider;

        // Arbitrary/non-existent Python executable must be rejected
        let bad_py = create_stt_engine_environment_from_path_in_root(
            &envs_root,
            "moonshine",
            r"C:\DoesNotExist\arbitrary_python.exe",
            &provider,
        )
        .unwrap_err();
        assert_eq!(bad_py.kind, SttProvisioningErrorKind::EnvironmentError);

        let Some(host_py) = first_ready_host_python() else {
            let _ = fs::remove_dir_all(&root);
            return;
        };

        // Seed a general-purpose environment that must remain untouched by STT operations
        let general = crate::python_environment::create_environment_from_interpreter_in_root(
            &envs_root,
            &host_py,
            Some("general"),
        )
        .unwrap();
        let general_marker = PathBuf::from(&general.environment_path).join("general_marker.txt");
        fs::write(&general_marker, b"keep-general").unwrap();

        // Create two separate dedicated STT environments with deterministic IDs
        let moon_env = create_stt_engine_environment_in_root(
            &envs_root,
            "moonshine",
            &host_py,
            &provider,
        )
        .unwrap();
        assert_eq!(moon_env.env_id, "stt-moonshine");
        let qwen_env = create_stt_engine_environment_in_root(
            &envs_root,
            "qwen3-asr",
            &host_py,
            &provider,
        )
        .unwrap();
        assert_eq!(qwen_env.env_id, "stt-qwen3-asr");
        assert_ne!(moon_env.environment_path, qwen_env.environment_path);

        let insp = inspect_stt_engine_environment_in_root(&envs_root, "moonshine").unwrap();
        assert_eq!(insp.status, EnvironmentStatus::Valid);

        // Repair works on dedicated STT env
        let repaired =
            repair_stt_engine_environment_in_root(&envs_root, "moonshine", None, &provider)
                .unwrap();
        assert!(repaired.repaired);
        assert_eq!(repaired.env_id, "stt-moonshine");

        // Unconfirmed removal rejected; confirmed removal deletes only stt-moonshine
        assert!(remove_stt_engine_environment_in_root(&envs_root, "moonshine", false).is_err());
        let removed = remove_stt_engine_environment_in_root(&envs_root, "moonshine", true).unwrap();
        assert!(removed.removed);
        assert!(!Path::new(&moon_env.environment_path).exists());

        // Sibling qwen3-asr and general-purpose environment remain valid and untouched
        assert_eq!(
            inspect_stt_engine_environment_in_root(&envs_root, "qwen3-asr")
                .unwrap()
                .status,
            EnvironmentStatus::Valid
        );
        assert_eq!(
            crate::python_environment::inspect_environment_in_root(&envs_root, &general.env_id)
                .unwrap()
                .status,
            EnvironmentStatus::Valid
        );
        assert_eq!(fs::read(&general_marker).unwrap(), b"keep-general");

        let _ = remove_dir_all_safe(&root);
    }

    fn remove_dir_all_safe(dir: &Path) -> Result<(), String> {
        remove_dir_no_follow(dir)
    }

    #[test]
    fn step4b_offline_wheel_install_cancel_timeout_and_lock_contention() {
        let Some(host_py) = first_ready_host_python() else {
            return;
        };

        let root = temp_dir("stt_pip_exec");
        let envs_root = root.join("python_envs");
        let wheel_dir = root.join("wheels");
        write_minimal_synthetic_wheel(&wheel_dir, "moonshine-voice", "moonshine_voice", "0.1.0");

        let provider = DisabledSttCredentialProvider;
        let created =
            create_stt_engine_environment_in_root(&envs_root, "moonshine", &host_py, &provider)
                .unwrap();
        assert_eq!(created.env_id, "stt-moonshine");

        let custom_spec = SttCustomDependencySpec {
            spec_version: 1,
            packages: vec![SttCustomPackagePin {
                pip_name: "moonshine-voice".to_string(),
                pinned_version: Some("0.1.0".to_string()),
                is_torch_family: false,
            }],
        };

        // 1. Lock contention rejected cleanly
        let canon_envs = validate_managed_root_for(&envs_root, false, "Python environment").unwrap();
        let held_lock = ManagedResourceLock::acquire_with_validated_id(
            &canon_envs,
            "stt-pkg-stt-moonshine",
            "STT package",
        )
        .unwrap();
        let lock_err = install_stt_dependencies_with_spec_in_root(
            &envs_root,
            "moonshine",
            Some(&custom_spec),
            SttComputeBackend::Cpu,
            &SttPipWheelSource::OfflineWheelDir(&wheel_dir),
            &provider,
            Duration::from_secs(60),
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(lock_err.kind, SttProvisioningErrorKind::LockContended);
        drop(held_lock);

        // 2. Pre-cancelled install fails cleanly with Cancelled
        let cancel_flag = AtomicBool::new(true);
        let cancel_err = install_stt_dependencies_with_spec_in_root(
            &envs_root,
            "moonshine",
            Some(&custom_spec),
            SttComputeBackend::Cpu,
            &SttPipWheelSource::OfflineWheelDir(&wheel_dir),
            &provider,
            Duration::from_secs(60),
            Some(&cancel_flag),
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(cancel_err.kind, SttProvisioningErrorKind::Cancelled);

        // 3. Tiny timeout triggers TimedOut
        let timeout_err = install_stt_dependencies_with_spec_in_root(
            &envs_root,
            "moonshine",
            Some(&custom_spec),
            SttComputeBackend::Cpu,
            &SttPipWheelSource::OfflineWheelDir(&wheel_dir),
            &provider,
            Duration::from_millis(1),
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(timeout_err.kind, SttProvisioningErrorKind::TimedOut);

        // 4. Successful offline wheelhouse install + isolated distribution probe
        let installed = install_stt_dependencies_with_spec_in_root(
            &envs_root,
            "moonshine",
            Some(&custom_spec),
            SttComputeBackend::Cpu,
            &SttPipWheelSource::OfflineWheelDir(&wheel_dir),
            &provider,
            Duration::from_secs(60),
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].pip_name, "moonshine-voice");
        assert_eq!(installed[0].version, "0.1.0");

        let _ = remove_dir_no_follow(&root);
    }

    #[test]
    fn step4b_prefetch_metadata_validation_and_runner_verification() {
        let root = temp_dir("stt_prefetch_meta");
        let stt_root = root.join("stt_models");
        let envs_root = root.join("python_envs");
        let provider = DisabledSttCredentialProvider;

        // Production prefetch fails closed (DependencyUnverified / MetadataPending)
        let prod_err =
            prefetch_stt_engine_in_roots(&stt_root, &envs_root, "moonshine", None).unwrap_err();
        assert!(matches!(
            prod_err.kind,
            SttProvisioningErrorKind::DependencyUnverified
                | SttProvisioningErrorKind::MetadataPending
        ));

        let Some(host_py) = first_ready_host_python() else {
            let _ = remove_dir_no_follow(&root);
            return;
        };

        create_stt_engine_environment_in_root(&envs_root, "moonshine", &host_py, &provider).unwrap();
        let dep_spec = SttCustomDependencySpec {
            spec_version: 1,
            packages: vec![SttCustomPackagePin {
                pip_name: "moonshine-voice".to_string(),
                pinned_version: Some("0.1.0".to_string()),
                is_torch_family: false,
            }],
        };

        let payload = b"SYNTHETIC_MOONSHINE_ONNX_WEIGHTS_V1";
        let sha = sha256_hex_bytes(payload);
        let (port, server_handle) =
            spawn_loopback_http_server(vec![build_http_200_response(payload, None)], None);
        let transport = crate::model_manager::TestLoopbackTransport::new(vec![(
            "models.example.invalid",
            443,
            port,
        )]);

        // When dependencies are pinned but model metadata is absent, prefetch retains MetadataPending
        let meta_pending_err = prefetch_stt_engine_with_spec_in_roots(
            &stt_root,
            &envs_root,
            "moonshine",
            None,
            Some(&dep_spec),
            SttComputeBackend::Cpu,
            &provider,
            &transport,
            &ModelDownloadConfig::default(),
            DEFAULT_STT_RUNNER_TIMEOUT,
            None,
            None,
            None,
            true,
        )
        .unwrap_err();
        assert_eq!(meta_pending_err.kind, SttProvisioningErrorKind::MetadataPending);

        // trust_remote_code=true must be rejected
        let trust_err = prefetch_stt_engine_with_spec_in_roots(
            &stt_root,
            &envs_root,
            "moonshine",
            Some(&SttPrefetchMetadata {
                model_repository: None,
                model_revision: Some("v1".to_string()),
                trust_remote_code: true,
                allowed_hosts: vec!["models.example.invalid".to_string()],
                artifacts: vec![SttPrefetchArtifactSpec {
                    relative_path: "encoder.onnx".to_string(),
                    download_url: "https://models.example.invalid/encoder.onnx".to_string(),
                    expected_size_bytes: payload.len() as u64,
                    expected_sha256: sha.clone(),
                }],
            }),
            Some(&dep_spec),
            SttComputeBackend::Cpu,
            &provider,
            &transport,
            &ModelDownloadConfig::default(),
            DEFAULT_STT_RUNNER_TIMEOUT,
            None,
            None,
            None,
            true,
        )
        .unwrap_err();
        assert_eq!(trust_err.kind, SttProvisioningErrorKind::ValidationRejected);

        // Successful synthetic loopback prefetch + clean-room runner verification + receipt
        let mut runner_logs = Vec::new();
        let mut log_cb = |lvl: &str, msg: &str| {
            runner_logs.push(format!("{}: {}", lvl, msg));
        };
        let res = prefetch_stt_engine_with_spec_in_roots(
            &stt_root,
            &envs_root,
            "moonshine",
            Some(&SttPrefetchMetadata {
                model_repository: None,
                model_revision: Some("rev-test-1".to_string()),
                trust_remote_code: false,
                allowed_hosts: vec!["models.example.invalid".to_string()],
                artifacts: vec![SttPrefetchArtifactSpec {
                    relative_path: "encoder.onnx".to_string(),
                    download_url: "https://models.example.invalid/encoder.onnx".to_string(),
                    expected_size_bytes: payload.len() as u64,
                    expected_sha256: sha.clone(),
                }],
            }),
            Some(&dep_spec),
            SttComputeBackend::Cpu,
            &provider,
            &transport,
            &ModelDownloadConfig::default(),
            DEFAULT_STT_RUNNER_TIMEOUT,
            None,
            None,
            Some(&mut log_cb),
            true,
        )
        .unwrap();
        let _ = server_handle.join();

        assert_eq!(res.engine_id, "moonshine");
        assert_eq!(res.environment_id, "stt-moonshine");
        assert!(res.runner_verified);
        assert_eq!(res.receipt.torch_policy, "cpu_only_baseline");
        assert_eq!(res.receipt.verification_status, SttReceiptVerificationStatus::Verified);
        assert!(runner_logs.iter().any(|l| l.contains("FLEX_MOONSHINE_CACHE")));

        // Receipt integrity inspection passes, and tampering fails closed
        assert!(inspect_stt_engine_receipt_in_root(&stt_root, "moonshine").is_ok());
        let promoted_weight = PathBuf::from(&res.promoted_model_dir)
            .join("weights")
            .join("encoder.onnx");
        fs::write(&promoted_weight, b"TAMPERED_BYTES_WITH_DIFFERENT_LEN").unwrap();
        assert!(inspect_stt_engine_receipt_in_root(&stt_root, "moonshine").is_err());

        // Confirmed model removal works while unconfirmed is rejected
        assert!(remove_stt_engine_models_in_root(&stt_root, "moonshine", false).is_err());
        let rm = remove_stt_engine_models_in_root(&stt_root, "moonshine", true).unwrap();
        assert!(rm.removed);
        assert!(!Path::new(&res.promoted_model_dir).exists());

        let _ = remove_dir_no_follow(&root);
    }

    #[test]
    fn step4b_prefetch_mismatch_cancel_timeout_cleanup_and_no_partial_promotion() {
        let Some(host_py) = first_ready_host_python() else {
            return;
        };

        let root = temp_dir("stt_prefetch_failures");
        let stt_root = root.join("stt_models");
        let envs_root = root.join("python_envs");
        let provider = DisabledSttCredentialProvider;
        create_stt_engine_environment_in_root(&envs_root, "qwen3-asr", &host_py, &provider)
            .unwrap();

        let dep_spec = SttCustomDependencySpec {
            spec_version: 1,
            packages: vec![SttCustomPackagePin {
                pip_name: "qwen-asr".to_string(),
                pinned_version: Some("0.0.6".to_string()),
                is_torch_family: false,
            }],
        };

        let payload = b"QWEN_SYNTHETIC_WEIGHT_BYTES";
        let valid_sha = sha256_hex_bytes(payload);
        let wrong_sha = "0".repeat(64);
        let (port, server_handle) = spawn_loopback_http_server(
            vec![
                build_http_200_response(payload, None),
                build_http_200_response(b"SHORT", Some(payload.len())),
                build_http_200_response(payload, None),
            ],
            None,
        );
        let transport = crate::model_manager::TestLoopbackTransport::new(vec![(
            "models.example.invalid",
            443,
            port,
        )]);

        let make_meta = |sha: String| SttPrefetchMetadata {
            model_repository: Some("Qwen/Qwen3-ASR-0.6B".to_string()),
            model_revision: Some("main-rev-1".to_string()),
            trust_remote_code: false,
            allowed_hosts: vec!["models.example.invalid".to_string()],
            artifacts: vec![SttPrefetchArtifactSpec {
                relative_path: "model.safetensors".to_string(),
                download_url: "https://models.example.invalid/model.safetensors".to_string(),
                expected_size_bytes: payload.len() as u64,
                expected_sha256: sha,
            }],
        };

        // 1. SHA-256 mismatch must fail and leave zero promoted directory and clean staging
        let sha_err = prefetch_stt_engine_with_spec_in_roots(
            &stt_root,
            &envs_root,
            "qwen3-asr",
            Some(&make_meta(wrong_sha)),
            Some(&dep_spec),
            SttComputeBackend::Cpu,
            &provider,
            &transport,
            &ModelDownloadConfig::default(),
            DEFAULT_STT_RUNNER_TIMEOUT,
            None,
            None,
            None,
            false,
        )
        .unwrap_err();
        assert_eq!(sha_err.kind, SttProvisioningErrorKind::IntegrityMismatch);
        assert!(!stt_root.join(STT_ENGINES_SUBDIR).join("qwen3-asr").exists());

        // 2. Truncated / size mismatch must fail and clean staging
        let trunc_err = prefetch_stt_engine_with_spec_in_roots(
            &stt_root,
            &envs_root,
            "qwen3-asr",
            Some(&make_meta(valid_sha.clone())),
            Some(&dep_spec),
            SttComputeBackend::Cpu,
            &provider,
            &transport,
            &ModelDownloadConfig::default(),
            DEFAULT_STT_RUNNER_TIMEOUT,
            None,
            None,
            None,
            false,
        )
        .unwrap_err();
        assert!(matches!(
            trunc_err.kind,
            SttProvisioningErrorKind::SizeMismatch | SttProvisioningErrorKind::ValidationRejected
        ));
        assert!(!stt_root.join(STT_ENGINES_SUBDIR).join("qwen3-asr").exists());

        // 3. Cancellation leaves zero partial promotion
        let cancel_flag = AtomicBool::new(true);
        let cancel_err = prefetch_stt_engine_with_spec_in_roots(
            &stt_root,
            &envs_root,
            "qwen3-asr",
            Some(&make_meta(valid_sha.clone())),
            Some(&dep_spec),
            SttComputeBackend::Cpu,
            &provider,
            &transport,
            &ModelDownloadConfig::default(),
            DEFAULT_STT_RUNNER_TIMEOUT,
            Some(&cancel_flag),
            None,
            None,
            false,
        )
        .unwrap_err();
        assert_eq!(cancel_err.kind, SttProvisioningErrorKind::Cancelled);

        // 4. Lock contention on STT model root rejected cleanly
        let canon_stt = validate_managed_root_for(&stt_root, true, "STT model").unwrap();
        let held = ManagedResourceLock::acquire_with_validated_id(
            &canon_stt,
            "stt_model_qwen3-asr",
            "STT model",
        )
        .unwrap();
        let lock_err = prefetch_stt_engine_with_spec_in_roots(
            &stt_root,
            &envs_root,
            "qwen3-asr",
            Some(&make_meta(valid_sha)),
            Some(&dep_spec),
            SttComputeBackend::Cpu,
            &provider,
            &transport,
            &ModelDownloadConfig::default(),
            DEFAULT_STT_RUNNER_TIMEOUT,
            None,
            None,
            None,
            false,
        )
        .unwrap_err();
        assert_eq!(lock_err.kind, SttProvisioningErrorKind::LockContended);
        drop(held);

        // Staging dir has zero leftover subdirectories
        let staging_leftovers: Vec<_> = fs::read_dir(stt_root.join(STT_STAGING_SUBDIR))
            .unwrap()
            .flatten()
            .collect();
        assert!(staging_leftovers.is_empty());

        drop(server_handle);
        let _ = remove_dir_no_follow(&root);
    }

    #[test]
    fn step4b1_runner_network_modes_policy_override_cancel_timeout_and_no_partial_promotion() {
        let Some(host_py) = first_ready_host_python() else {
            return;
        };

        let root = temp_dir("stt_step4b1_modes");
        let stt_root = root.join("stt_models");
        let envs_root = root.join("python_envs");
        let cache_dir = root.join("cache");
        fs::create_dir_all(&cache_dir).unwrap();

        let provider = DisabledSttCredentialProvider;
        let created =
            create_stt_engine_environment_in_root(&envs_root, "qwen3-asr", &host_py, &provider)
                .unwrap();
        let env_dir = PathBuf::from(&created.environment_path);
        let env_python = env_dir.join("Scripts").join("python.exe");
        let spec = lookup_stt_engine_spec("qwen3-asr").unwrap();

        // 1. PrefetchDownload mode must NOT set HF_HUB_OFFLINE=1 and must preserve FPM_TRUST_REMOTE_CODE=0
        let prefetch_json = run_cleanroom_stt_runner(
            spec,
            &env_python,
            &env_dir,
            &cache_dir,
            SttRunnerMode::PrefetchDownload,
            DEFAULT_STT_RUNNER_TIMEOUT,
            None,
            &mut None,
        )
        .unwrap();
        let parsed_prefetch: serde_json::Value = serde_json::from_str(&prefetch_json).unwrap();
        assert_eq!(parsed_prefetch["mode"], "prefetch_download");
        assert!(parsed_prefetch["hf_hub_offline"].is_null());
        assert_eq!(parsed_prefetch["trust_remote_code"], false);
        assert_eq!(parsed_prefetch["cache_env"], "HF_HOME");
        assert_eq!(parsed_prefetch["ok"], true);

        // 2. OfflineVerification mode MUST enforce HF_HUB_OFFLINE=1 and FPM_TRUST_REMOTE_CODE=0
        let offline_json = run_cleanroom_stt_runner(
            spec,
            &env_python,
            &env_dir,
            &cache_dir,
            SttRunnerMode::OfflineVerification,
            DEFAULT_STT_RUNNER_TIMEOUT,
            None,
            &mut None,
        )
        .unwrap();
        let parsed_offline: serde_json::Value = serde_json::from_str(&offline_json).unwrap();
        assert_eq!(parsed_offline["mode"], "offline_verification");
        assert_eq!(parsed_offline["hf_hub_offline"], "1");
        assert_eq!(parsed_offline["trust_remote_code"], false);
        assert_eq!(parsed_offline["ok"], true);

        // 3. User-supplied environment variables cannot override mode, offline flag, trust policy, proxies, or endpoints
        for (bad_k, bad_v) in [
            ("HF_HUB_OFFLINE", "1"),
            ("HF_HUB_OFFLINE", "0"),
            ("FPM_STT_MODE", "prefetch_download"),
            ("FPM_TRUST_REMOTE_CODE", "1"),
            ("TRUST_REMOTE_CODE", "1"),
            ("HF_ENDPOINT", "http://evil.invalid"),
            ("HTTP_PROXY", "http://proxy.invalid:8080"),
            ("HTTPS_PROXY", "http://proxy.invalid:8080"),
            ("HF_TOKEN", "hf_FakeLeakToken12345"),
            ("PYTHONPATH", "C:\\evil"),
        ] {
            let err = run_cleanroom_stt_runner_with_user_env(
                spec,
                &env_python,
                &env_dir,
                &cache_dir,
                SttRunnerMode::PrefetchDownload,
                &[(bad_k, bad_v)],
                DEFAULT_STT_RUNNER_TIMEOUT,
                None,
                &mut None,
            )
            .unwrap_err();
            assert_eq!(
                err.kind,
                SttProvisioningErrorKind::ValidationRejected,
                "expected ValidationRejected for override {}={}",
                bad_k,
                bad_v
            );
        }

        // Gated engines remain rejected by run_cleanroom_stt_runner in both modes
        for gated_id in ["indicconformer", "sravaani"] {
            let gated_spec = lookup_stt_engine_spec(gated_id).unwrap();
            let err = run_cleanroom_stt_runner(
                gated_spec,
                &env_python,
                &env_dir,
                &cache_dir,
                SttRunnerMode::PrefetchDownload,
                DEFAULT_STT_RUNNER_TIMEOUT,
                None,
                &mut None,
            )
            .unwrap_err();
            assert_eq!(err.kind, SttProvisioningErrorKind::GatedAccessUnavailable);
        }

        // 4. Cancellation and timeout remain functional in runner
        let cancel_flag = AtomicBool::new(true);
        let cancel_err = run_cleanroom_stt_runner(
            spec,
            &env_python,
            &env_dir,
            &cache_dir,
            SttRunnerMode::PrefetchDownload,
            DEFAULT_STT_RUNNER_TIMEOUT,
            Some(&cancel_flag),
            &mut None,
        )
        .unwrap_err();
        assert_eq!(cancel_err.kind, SttProvisioningErrorKind::Cancelled);

        let timeout_err = run_cleanroom_stt_runner(
            spec,
            &env_python,
            &env_dir,
            &cache_dir,
            SttRunnerMode::OfflineVerification,
            Duration::from_millis(1),
            None,
            &mut None,
        )
        .unwrap_err();
        assert_eq!(timeout_err.kind, SttProvisioningErrorKind::TimedOut);

        // 5. Runner timeout inside prefetch_stt_engine_with_spec_in_roots leaves zero partial model promotion
        let payload = b"QWEN_RUNNER_TIMEOUT_NO_PROMOTE";
        let sha = sha256_hex_bytes(payload);
        let (port, server_handle) =
            spawn_loopback_http_server(vec![build_http_200_response(payload, None)], None);
        let transport = crate::model_manager::TestLoopbackTransport::new(vec![(
            "models.example.invalid",
            443,
            port,
        )]);
        let dep_spec = SttCustomDependencySpec {
            spec_version: 1,
            packages: vec![SttCustomPackagePin {
                pip_name: "qwen-asr".to_string(),
                pinned_version: Some("0.0.6".to_string()),
                is_torch_family: false,
            }],
        };
        let runner_timeout_err = prefetch_stt_engine_with_spec_in_roots(
            &stt_root,
            &envs_root,
            "qwen3-asr",
            Some(&SttPrefetchMetadata {
                model_repository: Some("Qwen/Qwen3-ASR-0.6B".to_string()),
                model_revision: Some("main-rev-1".to_string()),
                trust_remote_code: false,
                allowed_hosts: vec!["models.example.invalid".to_string()],
                artifacts: vec![SttPrefetchArtifactSpec {
                    relative_path: "model.safetensors".to_string(),
                    download_url: "https://models.example.invalid/model.safetensors".to_string(),
                    expected_size_bytes: payload.len() as u64,
                    expected_sha256: sha,
                }],
            }),
            Some(&dep_spec),
            SttComputeBackend::Cpu,
            &provider,
            &transport,
            &ModelDownloadConfig::default(),
            Duration::from_millis(1),
            None,
            None,
            None,
            true,
        )
        .unwrap_err();
        let _ = server_handle.join();
        assert_eq!(runner_timeout_err.kind, SttProvisioningErrorKind::TimedOut);
        assert!(!stt_root.join(STT_ENGINES_SUBDIR).join("qwen3-asr").exists());
        let staging_leftovers: Vec<_> = fs::read_dir(stt_root.join(STT_STAGING_SUBDIR))
            .unwrap()
            .flatten()
            .collect();
        assert!(staging_leftovers.is_empty());

        let _ = remove_dir_no_follow(&root);
    }
}

use crate::python_environment::{EnvironmentInspectionResult, EnvironmentStatus};
use crate::python_manager::{ManagedPythonInterpreter, RejectedPythonCandidate};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub cep_debug_mode: bool,
    pub stt_models_dir: String,
    pub active_python_path: Option<String>,
    pub confirmed_permissions: HashMap<String, bool>,
    pub show_all_whisper: bool,
    pub last_page: String,
    pub technical_drawer_open: bool,
    pub catalog_server_url: Option<String>,
    /// Optional explicit SPKI ECDSA P-256 *public* verification key for a pinned local dev server.
    /// Private signing keys are never stored in desktop settings or source code.
    pub trusted_public_key_b64: Option<String>,
}

pub fn default_stt_models_dir() -> String {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("FlexProductManager")
        .join("stt_models")
        .to_string_lossy()
        .to_string()
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            cep_debug_mode: true,
            stt_models_dir: default_stt_models_dir(),
            active_python_path: None,
            confirmed_permissions: HashMap::new(),
            show_all_whisper: false,
            last_page: "home".to_string(),
            technical_drawer_open: false,
            catalog_server_url: None,
            trusted_public_key_b64: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StorageInfo {
    pub settings_path: String,
    pub persisted_on_disk: bool,
    pub settings: AppSettings,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeEnvInfo {
    pub os: String,
    pub arch: String,
    pub app_version: String,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackendLogEvent {
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackendProgressEvent {
    pub job_id: String,
    pub target_id: Option<String>,
    pub stage: String,
    pub pct: u8,
    pub got_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PythonCommandError {
    pub code: String,
    pub message: String,
    pub recoverable: bool,
    pub recovery_hint: Option<String>,
}

impl fmt::Display for PythonCommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl PythonCommandError {
    pub fn new(
        code: impl Into<String>,
        message: impl Into<String>,
        recoverable: bool,
        recovery_hint: Option<String>,
    ) -> Self {
        Self {
            code: code.into(),
            message: sanitize_error_text(&message.into()),
            recoverable,
            recovery_hint,
        }
    }

    pub fn from_backend_error(raw: impl AsRef<str>) -> Self {
        let msg = sanitize_error_text(raw.as_ref());
        let lower = msg.to_ascii_lowercase();

        if lower.contains("confirmation is required") || lower.contains("explicit confirmation") {
            return Self::new(
                "confirmation_required",
                msg,
                true,
                Some("Confirm the requested action explicitly before retrying.".to_string()),
            );
        }
        if lower.contains("already in progress") || lower.contains("cross-process lock") {
            return Self::new(
                "lock_contended",
                msg,
                true,
                Some("Wait for the active operation on this environment to finish and retry.".to_string()),
            );
        }
        if lower.contains("untrusted") || lower.contains("tamper") || lower.contains("reparse") || lower.contains("sha-256 mismatch") {
            return Self::new(
                "untrusted_environment",
                msg,
                false,
                Some("Inspect the environment or create a fresh managed environment instead of mutating an untrusted folder.".to_string()),
            );
        }
        if lower.contains("mutual exclusion") {
            return Self::new(
                "mutual_exclusion",
                msg,
                true,
                Some("Uninstall the conflicting variant or use a separate managed environment.".to_string()),
            );
        }
        if lower.contains("insufficient free disk space") {
            return Self::new(
                "insufficient_disk_space",
                msg,
                true,
                Some("Free disk space on the Local AppData drive and retry.".to_string()),
            );
        }
        if lower.contains("does not exist") || lower.contains("not found") {
            return Self::new(
                "not_found",
                msg,
                true,
                Some("Refresh the environment/interpreter list and verify the target exists.".to_string()),
            );
        }
        if lower.contains("unsupported") || lower.contains("requires 64-bit") || lower.contains("incompatible") || lower.contains("embedded") || lower.contains("store") {
            return Self::new(
                "incompatible_interpreter",
                msg,
                true,
                Some("Select a compatible 64-bit Python 3.9+ base interpreter.".to_string()),
            );
        }
        if lower.contains("rejected")
            || lower.contains("invalid")
            || lower.contains("cannot be empty")
            || lower.contains("cannot contain")
            || lower.contains("cannot start with")
            || lower.contains("may contain only")
            || lower.contains("must be")
            || lower.contains("must begin and end")
            || lower.contains("disallowed")
            || lower.contains("unknown python")
            || lower.contains("traversal")
            || lower.contains("unc ")
            || lower.contains("reserved")
        {
            return Self::new("invalid_input", msg, true, None);
        }

        Self::new("operation_failed", msg, true, None)
    }
}

impl From<String> for PythonCommandError {
    fn from(value: String) -> Self {
        Self::from_backend_error(value)
    }
}

fn sanitize_error_text(raw: &str) -> String {
    let mut cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if let Some(local_app) = std::env::var_os("LOCALAPPDATA") {
        let local_str = local_app.to_string_lossy().to_string();
        if !local_str.is_empty() {
            cleaned = cleaned.replace(&local_str, "%LOCALAPPDATA%");
        }
    }
    if let Some(user_profile) = std::env::var_os("USERPROFILE") {
        let up_str = user_profile.to_string_lossy().to_string();
        if !up_str.is_empty() {
            cleaned = cleaned.replace(&up_str, "%USERPROFILE%");
        }
    }
    let redacted = crate::python_packages::sanitize_pip_log_line(&cleaned);
    let trimmed = redacted.trim();
    if trimmed.len() > 600 {
        format!("{}...", &trimmed[..600])
    } else {
        trimmed.to_string()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PythonInterpreterDiscoveryView {
    pub selected_executable: Option<String>,
    pub selected_interpreter_valid: Option<bool>,
    pub selected_interpreter_error: Option<String>,
    pub interpreters: Vec<ManagedPythonInterpreter>,
    pub rejected_candidates: Vec<RejectedPythonCandidate>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PythonInterpreterSelectionResult {
    pub selected_executable: Option<String>,
    pub interpreter: Option<ManagedPythonInterpreter>,
    pub settings_info: StorageInfo,
    pub preserved_environments_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManagedPythonEnvironmentSummary {
    pub env_id: String,
    pub environment_path: String,
    pub environment_status: EnvironmentStatus,
    pub environment_healthy: bool,
    pub receipt_present: bool,
    pub base_interpreter_path: Option<String>,
    pub base_python_version: Option<String>,
    pub base_arch_bits: Option<u8>,
    pub probed_version: Option<String>,
    pub probed_arch_bits: Option<u8>,
    pub can_repair: bool,
    pub can_remove: bool,
    pub issues: Vec<String>,
    pub notes: Vec<String>,
}

impl From<EnvironmentInspectionResult> for ManagedPythonEnvironmentSummary {
    fn from(insp: EnvironmentInspectionResult) -> Self {
        let environment_healthy = insp.status == EnvironmentStatus::Valid;
        let base_interpreter_path = insp
            .receipt
            .as_ref()
            .map(|r| r.base_interpreter_path.clone());
        let base_python_version = insp
            .receipt
            .as_ref()
            .map(|r| r.base_python_version.clone());
        let base_arch_bits = insp.receipt.as_ref().map(|r| r.base_arch_bits);

        Self {
            env_id: insp.env_id,
            environment_path: insp.environment_path,
            environment_status: insp.status,
            environment_healthy,
            receipt_present: insp.receipt_present,
            base_interpreter_path,
            base_python_version,
            base_arch_bits,
            probed_version: insp.probed_version,
            probed_arch_bits: insp.probed_arch_bits,
            can_repair: insp.can_repair,
            can_remove: insp.can_remove,
            issues: insp.issues,
            notes: insp.notes,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CancelPythonOperationResult {
    pub operation_id: String,
    pub found: bool,
    pub cancelled: bool,
    pub message: String,
}

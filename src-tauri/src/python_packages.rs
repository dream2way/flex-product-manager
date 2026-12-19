use crate::panels::is_metadata_reparse_point;
use crate::python_environment::{
    check_available_disk_space, check_existing_tree_reparse_free, compute_file_sha256,
    ensure_inside_managed_root, inspect_environment_in_root, paths_equal_case_insensitive,
    read_and_validate_receipt_file, sanitize_log_text, unix_now, validate_environment_id,
    validate_managed_root, EnvironmentInspectionResult, EnvironmentOperationLock,
    EnvironmentStatus, VenvReceipt, MIN_REQUIRED_FREE_DISK_BYTES,
};
use crate::python_manager::{
    list_feature_groups, list_feature_modules, lookup_feature_group, lookup_module_spec,
    probe_interpreter_modules, resolve_group_module_specs, validate_python_candidate_path,
    ModuleProbeStatus, PythonFeatureGroupSpec, PythonModuleSpec,
};
use crate::storage::validate_windows_local_path;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const PACKAGE_STATE_FILENAME: &str = ".fpm_packages_state.json";
pub const PACKAGE_STATE_SCHEMA_VERSION: u32 = 1;
pub const DEFAULT_PIP_OPERATION_TIMEOUT: Duration = Duration::from_secs(300);
pub const DEFAULT_ENSUREPIP_TIMEOUT: Duration = Duration::from_secs(60);

const DEFAULT_DIST_PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_PIP_STDOUT_BYTES: u64 = 1024 * 1024;
const MAX_PIP_STDERR_BYTES: u64 = 256 * 1024;
const MAX_PACKAGE_STATE_BYTES: u64 = 256 * 1024;
const MAX_DIAGNOSTIC_LOG_BYTES: u64 = 1024 * 1024;
const LOGS_DIRNAME: &str = ".logs";
const PACKAGE_LOG_FILENAME: &str = "python_packages.jsonl";

const INSTALLED_DISTS_PROBE_SCRIPT: &str = r#"
import importlib.metadata, json
names = []
for dist in importlib.metadata.distributions():
    name = dist.metadata.get("Name") if dist.metadata else None
    if name:
        names.append(str(name))
print(json.dumps(sorted(set(names))))
"#;

pub type PackageProgressCb<'a> = &'a mut dyn FnMut(&str, u8, Option<u64>, Option<u64>, bool);
pub type PackageLogCb<'a> = &'a mut dyn FnMut(&str, &str);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModuleInstallState {
    Missing,
    Installed,
    ImportFailed,
    Incompatible,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PackageHealthStatus {
    Healthy,
    VerificationRequired,
    PartialFailure,
    EnvironmentInvalid,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OperationOutcome {
    Succeeded,
    PartialFailure,
    Failed,
    Cancelled,
    TimedOut,
}

#[derive(Debug, Clone, Serialize)]
pub struct PackageModuleStatus {
    pub id: String,
    pub import_name: String,
    pub pip_name: String,
    pub display_name: String,
    pub requires_64bit: bool,
    pub state: ModuleInstallState,
    pub installed: bool,
    pub import_ok: bool,
    pub installed_version: Option<String>,
    pub error: Option<String>,
    pub heavy_download_note: Option<String>,
    pub conflict_note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GroupPackageStatus {
    pub id: String,
    pub label: String,
    pub description: String,
    pub requires_64bit: bool,
    pub package_mappings_verified: bool,
    pub verification_note: String,
    pub functional: bool,
    pub modules: Vec<PackageModuleStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackageFailureRecord {
    pub module_id: String,
    pub pip_name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackageStateRecord {
    pub schema_version: u32,
    pub env_id: String,
    pub operation_in_progress: bool,
    pub last_operation: Option<String>,
    pub last_operation_status: String,
    pub requires_verification: bool,
    pub requested_modules: Vec<String>,
    pub completed_modules: Vec<String>,
    pub failed_modules: Vec<PackageFailureRecord>,
    pub updated_at_unix: u64,
    pub last_verified_unix: Option<u64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PackageTargetResult {
    pub module_id: String,
    pub import_name: String,
    pub pip_name: String,
    pub pip_attempted: bool,
    pub pip_succeeded: bool,
    pub import_verified: bool,
    pub state: ModuleInstallState,
    pub installed_version: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PackageOperationResult {
    pub env_id: String,
    pub environment_path: String,
    pub operation: String,
    pub group_id: Option<String>,
    pub package_mappings_verified: Option<bool>,
    pub verification_note: Option<String>,
    pub outcome: OperationOutcome,
    pub all_succeeded: bool,
    pub environment_healthy: bool,
    pub package_operation_incomplete: bool,
    pub environment_ready: bool,
    pub requires_verification: bool,
    pub requested_modules: Vec<String>,
    pub completed_modules: Vec<String>,
    pub failed_modules: Vec<PackageFailureRecord>,
    pub target_results: Vec<PackageTargetResult>,
    pub environment_status_after: EnvironmentStatus,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentPackagesOverview {
    pub env_id: String,
    pub environment_path: String,
    pub environment_status: EnvironmentStatus,
    pub environment_healthy: bool,
    pub package_health: PackageHealthStatus,
    pub package_operation_incomplete: bool,
    pub environment_ready: bool,
    pub requires_verification: bool,
    pub operation_in_progress: bool,
    pub last_operation_status: String,
    pub last_verified_unix: Option<u64>,
    pub requested_modules: Vec<String>,
    pub completed_modules: Vec<String>,
    pub failed_modules: Vec<PackageFailureRecord>,
    pub modules: Vec<PackageModuleStatus>,
    pub groups: Vec<GroupPackageStatus>,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PackageDiagnosticEvent {
    timestamp_unix: u64,
    operation: String,
    env_id: String,
    status: String,
    detail: String,
}

#[derive(Debug, Clone)]
enum PipSource<'a> {
    DefaultPyPi,
    #[allow(dead_code)]
    OfflineWheelDir(&'a Path),
}

#[derive(Debug, Clone)]
struct PipExecOptions<'a> {
    source: PipSource<'a>,
    timeout: Duration,
    ensurepip_timeout: Duration,
    require_ssl_for_online: bool,
}

impl<'a> Default for PipExecOptions<'a> {
    fn default() -> Self {
        Self {
            source: PipSource::DefaultPyPi,
            timeout: DEFAULT_PIP_OPERATION_TIMEOUT,
            ensurepip_timeout: DEFAULT_ENSUREPIP_TIMEOUT,
            require_ssl_for_online: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SubprocessStatus {
    Exited(i32),
    Cancelled,
    TimedOut,
}

fn emit_progress(
    cb: &mut Option<PackageProgressCb<'_>>,
    stage: &str,
    pct: u8,
    got: Option<u64>,
    total: Option<u64>,
    done: bool,
) {
    if let Some(f) = cb.as_deref_mut() {
        f(stage, pct, got, total, done);
    }
}

fn emit_log(cb: &mut Option<PackageLogCb<'_>>, level: &str, message: &str) {
    if let Some(f) = cb.as_deref_mut() {
        f(level, message);
    }
}

pub fn sanitize_pip_log_line(raw: &str) -> String {
    let base = sanitize_log_text(raw, 512);
    let mut out = base;
    // Redact any embedded user:pass@ credentials in URLs if pip prints mirror/proxy text.
    let mut cursor = 0usize;
    while cursor < out.len() {
        let Some(rel_scheme) = out[cursor..].find("://") else {
            break;
        };
        let after_scheme = cursor + rel_scheme + 3;
        let rest = &out[after_scheme..];
        let next_delim = rest.find(['/', ' ', '"', '\'']).unwrap_or(rest.len());
        let authority = &rest[..next_delim];
        if let Some(at_pos) = authority.find('@') {
            let mut replaced = String::with_capacity(out.len());
            replaced.push_str(&out[..after_scheme]);
            replaced.push_str("[REDACTED]@");
            replaced.push_str(&rest[at_pos + 1..]);
            out = replaced;
            cursor = after_scheme + "[REDACTED]@".len();
        } else {
            cursor = after_scheme;
        }
    }
    for marker in ["authorization:", "bearer ", "password=", "token=", "api_key="] {
        let lower = out.to_ascii_lowercase();
        if let Some(idx) = lower.find(marker) {
            let keep = &out[..idx + marker.len()];
            out = format!("{}[REDACTED]", keep);
        }
    }
    out
}

fn record_package_diagnostic(
    canon_root: &Path,
    operation: &str,
    env_id: &str,
    status: &str,
    detail: &str,
) {
    let logs_dir = canon_root.join(LOGS_DIRNAME);
    if let Ok(meta) = fs::symlink_metadata(&logs_dir) {
        if is_metadata_reparse_point(&meta) || !meta.is_dir() {
            return;
        }
    } else if fs::create_dir_all(&logs_dir).is_err() {
        return;
    }

    let log_path = logs_dir.join(PACKAGE_LOG_FILENAME);
    if let Ok(meta) = fs::symlink_metadata(&log_path) {
        if is_metadata_reparse_point(&meta) || !meta.is_file() {
            return;
        }
        if meta.len() >= MAX_DIAGNOSTIC_LOG_BYTES {
            let prev = logs_dir.join("python_packages.prev.jsonl");
            let _ = fs::remove_file(&prev);
            let _ = fs::rename(&log_path, &prev);
        }
    }

    let ev = PackageDiagnosticEvent {
        timestamp_unix: unix_now(),
        operation: operation.to_string(),
        env_id: env_id.to_string(),
        status: status.to_string(),
        detail: sanitize_pip_log_line(detail),
    };
    if let Ok(line) = serde_json::to_string(&ev) {
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&log_path) {
            let _ = writeln!(f, "{}", line);
        }
    }
}

fn reject_unsafe_identifier_chars(raw: &str, kind: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed != raw {
        return Err(format!(
            "{} identifier cannot be empty or contain surrounding whitespace.",
            kind
        ));
    }
    if trimmed.starts_with('-') {
        return Err(format!(
            "{} identifier '{}' cannot start with '-' (CLI flag injection rejected).",
            kind, raw
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!(
            "{} identifier '{}' contains disallowed characters (URLs, versions, paths, and shell metacharacters are rejected).",
            kind, raw
        ));
    }
    Ok(trimmed.to_string())
}

pub fn resolve_allowlisted_module(module_id: &str) -> Result<&'static PythonModuleSpec, String> {
    let clean = reject_unsafe_identifier_chars(module_id, "Python module")?;
    lookup_module_spec(&clean)
}

pub fn resolve_allowlisted_group(group_id: &str) -> Result<&'static PythonFeatureGroupSpec, String> {
    let clean = reject_unsafe_identifier_chars(group_id, "Python feature group")?;
    lookup_feature_group(&clean)
}

fn normalize_pep503_name(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .replace(['_', '.'], "-")
}

pub fn check_package_mutual_exclusion(
    installed_dist_names: &[String],
    target: &PythonModuleSpec,
) -> Result<(), String> {
    let normalized: HashSet<String> = installed_dist_names
        .iter()
        .map(|n| normalize_pep503_name(n))
        .collect();

    if target.pip_name.eq_ignore_ascii_case("onnxruntime")
        && normalized.contains("onnxruntime-gpu")
    {
        return Err(
            "Mutual exclusion violation: 'onnxruntime-gpu' is already installed in this environment; refusing to install 'onnxruntime'."
                .to_string(),
        );
    }
    if target.pip_name.eq_ignore_ascii_case("opencv-python")
        && normalized.contains("opencv-python-headless")
    {
        return Err(
            "Mutual exclusion violation: 'opencv-python-headless' is already installed in this environment; refusing to install 'opencv-python'."
                .to_string(),
        );
    }
    Ok(())
}

pub fn validate_pip_command_args(args: &[String]) -> Result<(), String> {
    if args.len() < 4 {
        return Err("Invalid pip argument array: too few arguments.".to_string());
    }
    if args[0] != "-I" || args[1] != "-m" || args[2] != "pip" {
        return Err("Pip commands must run in isolated mode via '-I -m pip'.".to_string());
    }

    let subcmd = args[3].as_str();
    if subcmd != "install" && subcmd != "uninstall" {
        return Err(format!("Unsupported pip subcommand '{}'.", subcmd));
    }

    let mut i = 4usize;
    let mut saw_find_links = false;
    let mut saw_no_index = false;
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
                return Err(format!(
                    "Rejected disallowed or insecure pip option '{}'.",
                    arg
                ));
            }
        }
        if arg == "-e" || arg == "-r" || arg == "-U" || arg == "-t" || arg == "-i" {
            return Err(format!("Rejected disallowed short pip option '{}'.", arg));
        }
        if lower.contains("http://") {
            return Err(format!(
                "Insecure plaintext HTTP URL rejected in pip arguments: '{}'.",
                arg
            ));
        }

        if lower == "--no-index" {
            saw_no_index = true;
        } else if lower == "--find-links" {
            saw_find_links = true;
            let Some(dir_arg) = args.get(i + 1) else {
                return Err("--find-links requires a local directory path.".to_string());
            };
            let validated_dir = validate_windows_local_path(dir_arg)?;
            let meta = fs::symlink_metadata(&validated_dir).map_err(|e| {
                format!(
                    "Offline wheel directory '{}' is inaccessible: {}",
                    validated_dir.display(),
                    e
                )
            })?;
            if is_metadata_reparse_point(&meta) || !meta.is_dir() {
                return Err(format!(
                    "Offline wheel directory '{}' must be a regular non-reparse directory.",
                    validated_dir.display()
                ));
            }
            i += 2;
            continue;
        } else if lower == "--upgrade-strategy" {
            let Some(strategy) = args.get(i + 1) else {
                return Err("--upgrade-strategy requires a value.".to_string());
            };
            if strategy != "only-if-needed" {
                return Err(format!(
                    "Unsupported pip upgrade strategy '{}': only 'only-if-needed' is allowed.",
                    strategy
                ));
            }
            i += 2;
            continue;
        } else if !arg.starts_with('-') {
            // Package argument must exactly match an allowlisted pip_name (no versions/URLs/paths)
            if !list_feature_modules()
                .iter()
                .any(|m| m.pip_name.eq_ignore_ascii_case(arg))
            {
                return Err(format!(
                    "Rejected non-allowlisted pip target argument '{}'.",
                    arg
                ));
            }
        } else if !matches!(
            arg.as_str(),
            "--no-input" | "--disable-pip-version-check" | "-y"
        ) {
            return Err(format!("Rejected unapproved pip flag '{}'.", arg));
        }
        i += 1;
    }

    if saw_find_links && !saw_no_index {
        return Err("--find-links is only allowed together with --no-index for offline wheels.".to_string());
    }

    Ok(())
}

fn build_pip_install_args(
    spec: &PythonModuleSpec,
    source: &PipSource<'_>,
) -> Result<Vec<String>, String> {
    let mut args = vec![
        "-I".to_string(),
        "-m".to_string(),
        "pip".to_string(),
        "install".to_string(),
        "--no-input".to_string(),
        "--disable-pip-version-check".to_string(),
    ];

    if let PipSource::OfflineWheelDir(wheel_dir) = source {
        let validated_dir = validate_windows_local_path(&wheel_dir.to_string_lossy())?;
        let meta = fs::symlink_metadata(&validated_dir).map_err(|e| {
            format!(
                "Offline wheel directory '{}' does not exist: {}",
                validated_dir.display(),
                e
            )
        })?;
        if is_metadata_reparse_point(&meta) || !meta.is_dir() {
            return Err(format!(
                "Offline wheel directory '{}' cannot be a symlink, junction, or non-directory.",
                validated_dir.display()
            ));
        }
        args.push("--no-index".to_string());
        args.push("--find-links".to_string());
        args.push(validated_dir.to_string_lossy().to_string());
    }

    args.push("--upgrade-strategy".to_string());
    args.push("only-if-needed".to_string());
    args.push(spec.pip_name.to_string());

    validate_pip_command_args(&args)?;
    Ok(args)
}

pub fn build_pip_uninstall_args(spec: &PythonModuleSpec) -> Result<Vec<String>, String> {
    let args = vec![
        "-I".to_string(),
        "-m".to_string(),
        "pip".to_string(),
        "uninstall".to_string(),
        "-y".to_string(),
        "--no-input".to_string(),
        spec.pip_name.to_string(),
    ];
    validate_pip_command_args(&args)?;
    Ok(args)
}

pub fn build_pip_install_args_for_module(module_id: &str) -> Result<Vec<String>, String> {
    let spec = resolve_allowlisted_module(module_id)?;
    build_pip_install_args(spec, &PipSource::DefaultPyPi)
}

fn read_package_state(env_dir: &Path) -> Result<Option<PackageStateRecord>, String> {
    let state_path = env_dir.join(PACKAGE_STATE_FILENAME);
    let meta = match fs::symlink_metadata(&state_path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(format!(
                "Failed inspecting package state '{}': {}",
                state_path.display(),
                e
            ))
        }
    };
    if is_metadata_reparse_point(&meta) || !meta.is_file() {
        return Err("Package state file must be a regular non-reparse file.".to_string());
    }
    if meta.len() > MAX_PACKAGE_STATE_BYTES {
        return Err("Package state file exceeds 256 KB safety limit.".to_string());
    }
    let raw = fs::read_to_string(&state_path)
        .map_err(|e| format!("Failed reading '{}': {}", state_path.display(), e))?;
    let parsed: PackageStateRecord = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Malformed {}: {}", PACKAGE_STATE_FILENAME, e))?;
    if parsed.schema_version != PACKAGE_STATE_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported package state schema_version {} (expected {}).",
            parsed.schema_version, PACKAGE_STATE_SCHEMA_VERSION
        ));
    }
    Ok(Some(parsed))
}

fn write_package_state_atomically(env_dir: &Path, state: &PackageStateRecord) -> Result<(), String> {
    let state_path = env_dir.join(PACKAGE_STATE_FILENAME);
    let tmp_path = env_dir.join(format!(".fpm_packages_state.{}.tmp", std::process::id()));
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| format!("Failed serializing package state: {}", e))?;
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|e| format!("Failed creating temp state '{}': {}", tmp_path.display(), e))?;
        f.write_all(json.as_bytes())
            .map_err(|e| format!("Failed writing temp state '{}': {}", tmp_path.display(), e))?;
        f.sync_all()
            .map_err(|e| format!("Failed syncing temp state '{}': {}", tmp_path.display(), e))?;
    }
    if state_path.exists() {
        let _ = fs::remove_file(&state_path);
    }
    fs::rename(&tmp_path, &state_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed committing '{}': {}", state_path.display(), e)
    })
}

fn verify_env_ready_for_package_mutation(
    canon_root: &Path,
    env_id: &str,
) -> Result<(PathBuf, PathBuf, VenvReceipt, EnvironmentInspectionResult), String> {
    let valid_id = validate_environment_id(env_id)?;
    let insp = inspect_environment_in_root(canon_root, &valid_id)?;
    if insp.status != EnvironmentStatus::Valid {
        return Err(format!(
            "Refusing package operation: managed environment '{}' is {:?} ({}).",
            valid_id,
            insp.status,
            insp.issues.join("; ")
        ));
    }

    let canon_env = ensure_inside_managed_root(canon_root, &canon_root.join(&valid_id))?;
    check_existing_tree_reparse_free(&canon_env)?;

    let receipt = read_and_validate_receipt_file(&canon_env.join(".fpm_venv_receipt.json"))?;
    if receipt.env_id != valid_id
        || !paths_equal_case_insensitive(Path::new(&receipt.environment_path), &canon_env)
    {
        return Err(
            "Refusing package operation: receipt identity or canonical path mismatch."
                .to_string(),
        );
    }

    let env_python = validate_python_candidate_path(
        &canon_env.join("Scripts").join("python.exe").to_string_lossy(),
    )?;
    if !paths_equal_case_insensitive(&env_python, Path::new(&receipt.env_python_path)) {
        return Err(
            "Refusing package operation: environment Python executable path mismatches receipt."
                .to_string(),
        );
    }
    let actual_sha = compute_file_sha256(&env_python)?;
    if !actual_sha.eq_ignore_ascii_case(&receipt.env_python_sha256) {
        return Err(
            "Refusing package operation: environment Python executable SHA-256 mismatch."
                .to_string(),
        );
    }

    Ok((canon_env, env_python, receipt, insp))
}

fn configure_isolated_pip_command(cmd: &mut Command, cwd: &Path) {
    cmd.current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    for var in [
        "PYTHONPATH",
        "PYTHONHOME",
        "PYTHONSTARTUP",
        "PYTHONUSERBASE",
        "VIRTUAL_ENV",
        "PIP_CONFIG_FILE",
        "PIP_INDEX_URL",
        "PIP_EXTRA_INDEX_URL",
        "PIP_FIND_LINKS",
        "PIP_NO_INDEX",
        "PIP_TRUSTED_HOST",
        "PIP_USER",
        "PIP_TARGET",
        "PIP_REQUIRE_VIRTUALENV",
        "PIP_CERT",
        "PIP_PROXY",
    ] {
        cmd.env_remove(var);
    }

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
}

pub(crate) fn run_streaming_python_subprocess(
    env_python: &Path,
    args: &[String],
    working_dir: &Path,
    timeout: Duration,
    cancel_flag: Option<&AtomicBool>,
    log_cb: &mut Option<PackageLogCb<'_>>,
) -> Result<(SubprocessStatus, Vec<String>), String> {
    run_streaming_python_subprocess_with_env(
        env_python,
        args,
        working_dir,
        &[],
        timeout,
        cancel_flag,
        log_cb,
    )
}

pub(crate) fn run_streaming_python_subprocess_with_env(
    env_python: &Path,
    args: &[String],
    working_dir: &Path,
    extra_env: &[(&str, &str)],
    timeout: Duration,
    cancel_flag: Option<&AtomicBool>,
    log_cb: &mut Option<PackageLogCb<'_>>,
) -> Result<(SubprocessStatus, Vec<String>), String> {
    run_streaming_python_subprocess_with_env_policy(
        env_python,
        args,
        working_dir,
        &[],
        extra_env,
        timeout,
        cancel_flag,
        log_cb,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_streaming_python_subprocess_with_env_policy(
    env_python: &Path,
    args: &[String],
    working_dir: &Path,
    remove_env: &[&str],
    extra_env: &[(&str, &str)],
    timeout: Duration,
    cancel_flag: Option<&AtomicBool>,
    log_cb: &mut Option<PackageLogCb<'_>>,
) -> Result<(SubprocessStatus, Vec<String>), String> {
    let valid_cwd = validate_windows_local_path(&working_dir.to_string_lossy())?;
    let mut cmd = Command::new(env_python);
    cmd.args(args);
    configure_isolated_pip_command(&mut cmd, &valid_cwd);
    for key in remove_env {
        cmd.env_remove(key);
    }
    for (k, v) in extra_env {
        cmd.env(k, v);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed spawning '{}': {}", env_python.display(), e))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let (tx, rx) = std::sync::mpsc::channel::<(&'static str, String)>();

    let tx_out = tx.clone();
    let stdout_thread = std::thread::spawn(move || {
        let mut lines = Vec::new();
        if let Some(r) = stdout_pipe {
            let mut reader = BufReader::new(r.take(MAX_PIP_STDOUT_BYTES));
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                let clean = sanitize_pip_log_line(&line);
                if !clean.is_empty() {
                    let _ = tx_out.send(("info", clean.clone()));
                    if lines.len() < 80 {
                        lines.push(clean);
                    }
                }
                line.clear();
            }
        }
        lines
    });

    let tx_err = tx;
    let stderr_thread = std::thread::spawn(move || {
        let mut lines = Vec::new();
        if let Some(r) = stderr_pipe {
            let mut reader = BufReader::new(r.take(MAX_PIP_STDERR_BYTES));
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                let clean = sanitize_pip_log_line(&line);
                if !clean.is_empty() {
                    let _ = tx_err.send(("warn", clean.clone()));
                    if lines.len() < 80 {
                        lines.push(clean);
                    }
                }
                line.clear();
            }
        }
        lines
    });

    let start = Instant::now();
    let status = loop {
        while let Ok((lvl, msg)) = rx.try_recv() {
            emit_log(log_cb, lvl, &msg);
        }

        if cancel_flag.map(|f| f.load(Ordering::Acquire)).unwrap_or(false) {
            let _ = child.kill();
            let _ = child.wait();
            break SubprocessStatus::Cancelled;
        }

        match child.try_wait() {
            Ok(Some(exit)) => break SubprocessStatus::Exited(exit.code().unwrap_or(-1)),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    break SubprocessStatus::TimedOut;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(format!("Failed waiting on subprocess: {}", e));
            }
        }
    };

    let out_lines = stdout_thread.join().unwrap_or_default();
    let err_lines = stderr_thread.join().unwrap_or_default();
    while let Ok((lvl, msg)) = rx.try_recv() {
        emit_log(log_cb, lvl, &msg);
    }

    let mut tail = Vec::new();
    tail.extend(out_lines);
    tail.extend(err_lines);
    Ok((status, tail))
}

pub(crate) fn probe_installed_distributions(env_python: &Path, env_dir: &Path) -> Result<Vec<String>, String> {
    let valid_cwd = validate_windows_local_path(&env_dir.to_string_lossy())?;
    let mut cmd = Command::new(env_python);
    cmd.args(["-I", "-c", INSTALLED_DISTS_PROBE_SCRIPT]);
    configure_isolated_pip_command(&mut cmd, &valid_cwd);

    let out = cmd
        .output()
        .map_err(|e| format!("Failed probing installed distributions: {}", e))?;
    if !out.status.success() {
        return Err(format!(
            "Installed distributions probe exited with status {}",
            out.status.code().unwrap_or(-1)
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let last_line = stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .ok_or_else(|| "Installed distributions probe returned empty output.".to_string())?;
    serde_json::from_str::<Vec<String>>(last_line)
        .map_err(|e| format!("Failed parsing installed distributions JSON: {}", e))
}

pub(crate) fn check_venv_pip_and_ssl(env_python: &Path, env_dir: &Path) -> Result<(bool, bool, usize), String> {
    let valid_cwd = validate_windows_local_path(&env_dir.to_string_lossy())?;
    let script = concat!(
        "import importlib.util, json; ",
        "has_pip = importlib.util.find_spec('pip') is not None; ",
        "has_ssl = importlib.util.find_spec('ssl') is not None; ",
        "ca_cnt = 0; ",
        "\nif has_ssl:\n",
        "    try:\n",
        "        import ssl; ca_cnt = len(ssl.create_default_context().get_ca_certs())\n",
        "    except Exception:\n",
        "        ca_cnt = 0\n",
        "print(json.dumps({'has_pip': has_pip, 'has_ssl': has_ssl, 'ca_cnt': ca_cnt}))"
    );
    let mut cmd = Command::new(env_python);
    cmd.args(["-I", "-c", script]);
    configure_isolated_pip_command(&mut cmd, &valid_cwd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed probing venv pip/ssl readiness: {}", e))?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() >= DEFAULT_DIST_PROBE_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("Timed out checking venv pip/ssl readiness.".to_string());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(format!("Failed waiting on pip/ssl probe: {}", e)),
        }
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("Failed reading pip/ssl probe output: {}", e))?;
    if !out.status.success() {
        return Err("venv pip/ssl probe failed.".to_string());
    }
    #[derive(Deserialize)]
    struct PipSsl {
        has_pip: bool,
        has_ssl: bool,
        ca_cnt: usize,
    }
    let line = String::from_utf8_lossy(&out.stdout);
    let parsed: PipSsl = serde_json::from_str(line.trim())
        .map_err(|e| format!("Invalid pip/ssl probe JSON: {}", e))?;
    Ok((parsed.has_pip, parsed.has_ssl, parsed.ca_cnt))
}

pub(crate) fn ensure_pip_bootstrapped_in_venv(
    env_python: &Path,
    env_dir: &Path,
    timeout: Duration,
    cancel_flag: Option<&AtomicBool>,
    log_cb: &mut Option<PackageLogCb<'_>>,
) -> Result<SubprocessStatus, String> {
    let args = vec![
        "-I".to_string(),
        "-m".to_string(),
        "ensurepip".to_string(),
        "--default-pip".to_string(),
    ];
    let (status, tail) =
        run_streaming_python_subprocess(env_python, &args, env_dir, timeout, cancel_flag, log_cb)?;
    match status {
        SubprocessStatus::Exited(0) => Ok(SubprocessStatus::Exited(0)),
        SubprocessStatus::Exited(code) => Err(format!(
            "Bootstrapping pip via ensurepip failed with exit code {}: {}",
            code,
            tail.last().cloned().unwrap_or_default()
        )),
        other => Ok(other),
    }
}

fn classify_module_probe(
    spec: &PythonModuleSpec,
    probe: Option<&ModuleProbeStatus>,
    env_arch_bits: Option<u8>,
) -> PackageModuleStatus {
    let incompatible = spec.requires_64bit && env_arch_bits != Some(64);
    if incompatible {
        return PackageModuleStatus {
            id: spec.id.to_string(),
            import_name: spec.import_name.to_string(),
            pip_name: spec.pip_name.to_string(),
            display_name: spec.display_name.to_string(),
            requires_64bit: spec.requires_64bit,
            state: ModuleInstallState::Incompatible,
            installed: probe.map(|p| p.installed).unwrap_or(false),
            import_ok: false,
            installed_version: probe.and_then(|p| p.installed_version.clone()),
            error: Some(format!(
                "Requires 64-bit Python runtime (environment reports {}-bit).",
                env_arch_bits.unwrap_or(0)
            )),
            heavy_download_note: spec.heavy_download_note.map(str::to_string),
            conflict_note: spec.conflict_note.map(str::to_string),
        };
    }

    let Some(p) = probe else {
        return PackageModuleStatus {
            id: spec.id.to_string(),
            import_name: spec.import_name.to_string(),
            pip_name: spec.pip_name.to_string(),
            display_name: spec.display_name.to_string(),
            requires_64bit: spec.requires_64bit,
            state: ModuleInstallState::Missing,
            installed: false,
            import_ok: false,
            installed_version: None,
            error: Some("Module status omitted by probe.".to_string()),
            heavy_download_note: spec.heavy_download_note.map(str::to_string),
            conflict_note: spec.conflict_note.map(str::to_string),
        };
    };

    let state = if p.import_ok {
        ModuleInstallState::Installed
    } else if p.installed_version.is_some()
        || p
            .error
            .as_deref()
            .map(|e| !e.starts_with("ModuleNotFoundError:"))
            .unwrap_or(false)
    {
        ModuleInstallState::ImportFailed
    } else {
        ModuleInstallState::Missing
    };

    let sanitized_err = p.error.as_deref().map(sanitize_pip_log_line);

    PackageModuleStatus {
        id: spec.id.to_string(),
        import_name: spec.import_name.to_string(),
        pip_name: spec.pip_name.to_string(),
        display_name: spec.display_name.to_string(),
        requires_64bit: spec.requires_64bit,
        state,
        installed: p.installed || state == ModuleInstallState::ImportFailed,
        import_ok: p.import_ok,
        installed_version: p.installed_version.clone(),
        error: if state == ModuleInstallState::Missing {
            None
        } else {
            sanitized_err
        },
        heavy_download_note: spec.heavy_download_note.map(str::to_string),
        conflict_note: spec.conflict_note.map(str::to_string),
    }
}

fn build_group_statuses(
    module_statuses: &[PackageModuleStatus],
    suppress_readiness_until_verified: bool,
) -> Vec<GroupPackageStatus> {
    list_feature_groups()
        .iter()
        .map(|grp| {
            let mods: Vec<PackageModuleStatus> = grp
                .module_ids
                .iter()
                .filter_map(|mid| module_statuses.iter().find(|m| m.id == *mid).cloned())
                .collect();
            let functional = !suppress_readiness_until_verified
                && !mods.is_empty()
                && mods
                    .iter()
                    .all(|m| m.state == ModuleInstallState::Installed && m.import_ok);
            GroupPackageStatus {
                id: grp.id.to_string(),
                label: grp.label.to_string(),
                description: grp.description.to_string(),
                requires_64bit: grp.requires_64bit,
                package_mappings_verified: grp.package_mappings_verified,
                verification_note: grp.verification_note.to_string(),
                functional,
                modules: mods,
            }
        })
        .collect()
}

fn probe_all_modules_in_env(
    env_python: &Path,
    env_arch_bits: Option<u8>,
) -> Result<Vec<PackageModuleStatus>, String> {
    let raw_probes = probe_interpreter_modules(&env_python.to_string_lossy())?;
    Ok(list_feature_modules()
        .iter()
        .map(|spec| {
            let found = raw_probes.iter().find(|r| r.id == spec.id);
            classify_module_probe(spec, found, env_arch_bits)
        })
        .collect())
}

fn build_overview_from_state(
    env_insp: EnvironmentInspectionResult,
    state_res: Result<Option<PackageStateRecord>, String>,
    modules: Vec<PackageModuleStatus>,
) -> EnvironmentPackagesOverview {
    let mut issues = env_insp.issues.clone();
    let state = match state_res {
        Ok(s) => s,
        Err(err) => {
            issues.push(err);
            None
        }
    };

    let (
        operation_in_progress,
        requires_verification,
        last_operation_status,
        last_verified_unix,
        requested_modules,
        completed_modules,
        failed_modules,
    ) = match &state {
        Some(s) => (
            s.operation_in_progress,
            s.requires_verification || s.operation_in_progress,
            s.last_operation_status.clone(),
            s.last_verified_unix,
            s.requested_modules.clone(),
            s.completed_modules.clone(),
            s.failed_modules.clone(),
        ),
        None => (
            false,
            false,
            "idle".to_string(),
            None,
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ),
    };

    let environment_healthy = env_insp.status == EnvironmentStatus::Valid;
    let package_operation_incomplete = operation_in_progress
        || requires_verification
        || matches!(
            last_operation_status.as_str(),
            "in_progress" | "cancelled" | "timed_out"
        );
    let has_import_failures = modules
        .iter()
        .any(|m| m.state == ModuleInstallState::ImportFailed);

    let package_health = if !environment_healthy {
        PackageHealthStatus::EnvironmentInvalid
    } else if package_operation_incomplete {
        issues.push(
            "A package operation did not finish cleanly or requires a verification pass before reporting package readiness."
                .to_string(),
        );
        PackageHealthStatus::VerificationRequired
    } else if has_import_failures || !failed_modules.is_empty() {
        PackageHealthStatus::PartialFailure
    } else {
        PackageHealthStatus::Healthy
    };

    let environment_ready =
        environment_healthy && !package_operation_incomplete && package_health == PackageHealthStatus::Healthy;
    let groups = build_group_statuses(&modules, package_operation_incomplete);

    EnvironmentPackagesOverview {
        env_id: env_insp.env_id,
        environment_path: env_insp.environment_path,
        environment_status: env_insp.status,
        environment_healthy,
        package_health,
        package_operation_incomplete,
        environment_ready,
        requires_verification,
        operation_in_progress,
        last_operation_status,
        last_verified_unix,
        requested_modules,
        completed_modules,
        failed_modules,
        modules,
        groups,
        issues,
    }
}

pub fn list_environment_packages_in_root(
    managed_root: &Path,
    env_id: &str,
) -> Result<EnvironmentPackagesOverview, String> {
    let valid_id = validate_environment_id(env_id)?;
    let canon_root = validate_managed_root(managed_root, false)?;
    let env_insp = inspect_environment_in_root(&canon_root, &valid_id)?;

    if env_insp.status != EnvironmentStatus::Valid {
        let mods = list_feature_modules()
            .iter()
            .map(|s| classify_module_probe(s, None, env_insp.probed_arch_bits))
            .collect::<Vec<_>>();
        return Ok(build_overview_from_state(env_insp, Ok(None), mods));
    }

    let canon_env = ensure_inside_managed_root(&canon_root, &canon_root.join(&valid_id))?;
    let state_res = read_package_state(&canon_env);
    let modules = probe_all_modules_in_env(
        Path::new(&env_insp.env_python_path),
        env_insp.probed_arch_bits,
    )?;

    Ok(build_overview_from_state(env_insp, state_res, modules))
}

pub fn list_environment_packages(env_id: &str) -> Result<EnvironmentPackagesOverview, String> {
    let root = crate::python_environment::default_managed_envs_root()?;
    list_environment_packages_in_root(&root, env_id)
}

pub fn verify_environment_packages_in_root(
    managed_root: &Path,
    env_id: &str,
) -> Result<EnvironmentPackagesOverview, String> {
    let valid_id = validate_environment_id(env_id)?;
    let canon_root = validate_managed_root(managed_root, false)?;
    let _lock = EnvironmentOperationLock::acquire(&canon_root, &valid_id)?;

    // Step 1: Run environment integrity check independently from module probes.
    let env_insp = inspect_environment_in_root(&canon_root, &valid_id)?;
    if env_insp.status != EnvironmentStatus::Valid {
        let mods = list_feature_modules()
            .iter()
            .map(|s| classify_module_probe(s, None, env_insp.probed_arch_bits))
            .collect::<Vec<_>>();
        record_package_diagnostic(
            &canon_root,
            "verify",
            &valid_id,
            "environment_invalid",
            &format!("Environment integrity check failed ({:?}).", env_insp.status),
        );
        return Ok(build_overview_from_state(env_insp, Ok(None), mods));
    }

    // Step 2: Re-verify receipt & executable hash before running isolated module probes.
    let (canon_env, env_python, _receipt, verified_insp) =
        verify_env_ready_for_package_mutation(&canon_root, &valid_id)?;
    let prev_state = read_package_state(&canon_env).unwrap_or(None);
    let modules = probe_all_modules_in_env(&env_python, verified_insp.probed_arch_bits)?;

    // Only installed modules whose import failed are package failures; Missing optional modules are healthy.
    let import_failures: Vec<PackageFailureRecord> = modules
        .iter()
        .filter(|m| m.state == ModuleInstallState::ImportFailed)
        .map(|m| PackageFailureRecord {
            module_id: m.id.clone(),
            pip_name: m.pip_name.clone(),
            reason: m
                .error
                .clone()
                .unwrap_or_else(|| "Import verification failed.".to_string()),
        })
        .collect();

    let now = unix_now();
    let new_state = PackageStateRecord {
        schema_version: PACKAGE_STATE_SCHEMA_VERSION,
        env_id: valid_id.clone(),
        operation_in_progress: false,
        last_operation: Some("verify".to_string()),
        last_operation_status: if import_failures.is_empty() {
            "verified".to_string()
        } else {
            "verified_with_import_failures".to_string()
        },
        requires_verification: false,
        requested_modules: prev_state
            .as_ref()
            .map(|s| s.requested_modules.clone())
            .unwrap_or_default(),
        completed_modules: modules
            .iter()
            .filter(|m| m.state == ModuleInstallState::Installed)
            .map(|m| m.id.clone())
            .collect(),
        failed_modules: import_failures.clone(),
        updated_at_unix: now,
        last_verified_unix: Some(now),
        last_error: if import_failures.is_empty() {
            None
        } else {
            Some("One or more installed packages failed isolated import verification.".to_string())
        },
    };
    write_package_state_atomically(&canon_env, &new_state)?;

    record_package_diagnostic(
        &canon_root,
        "verify",
        &valid_id,
        &new_state.last_operation_status,
        &format!(
            "Environment integrity valid; verified {} modules ({} installed, {} import failures).",
            modules.len(),
            new_state.completed_modules.len(),
            import_failures.len()
        ),
    );

    Ok(build_overview_from_state(
        verified_insp,
        Ok(Some(new_state)),
        modules,
    ))
}

pub fn verify_environment_packages(env_id: &str) -> Result<EnvironmentPackagesOverview, String> {
    let root = crate::python_environment::default_managed_envs_root()?;
    verify_environment_packages_in_root(&root, env_id)
}

fn install_targets_core(
    managed_root: &Path,
    env_id: &str,
    operation: &str,
    group_meta: Option<&'static PythonFeatureGroupSpec>,
    targets: Vec<&'static PythonModuleSpec>,
    opts: PipExecOptions<'_>,
    cancel_flag: Option<&AtomicBool>,
    mut progress_cb: Option<PackageProgressCb<'_>>,
    mut log_cb: Option<PackageLogCb<'_>>,
) -> Result<PackageOperationResult, String> {
    if targets.is_empty() {
        return Err("No target packages specified.".to_string());
    }

    let valid_id = validate_environment_id(env_id)?;
    let canon_root = validate_managed_root(managed_root, false)?;
    let _lock = EnvironmentOperationLock::acquire(&canon_root, &valid_id)?;

    emit_progress(&mut progress_cb, "Validating managed environment...", 5, None, None, false);
    let (canon_env, env_python, _receipt, env_insp) =
        verify_env_ready_for_package_mutation(&canon_root, &valid_id)?;

    let disk = check_available_disk_space(&canon_root, MIN_REQUIRED_FREE_DISK_BYTES)?;
    if !disk.sufficient {
        return Err(format!(
            "Insufficient free disk space at '{}': {} bytes available, {} bytes required.",
            disk.path, disk.available_bytes, disk.required_bytes
        ));
    }

    // Check 64-bit architecture requirements before touching pip
    for spec in &targets {
        if spec.requires_64bit && env_insp.probed_arch_bits != Some(64) {
            return Err(format!(
                "Package '{}' ({}) requires a 64-bit Python environment (environment is {}-bit).",
                spec.id,
                spec.pip_name,
                env_insp.probed_arch_bits.unwrap_or(0)
            ));
        }
    }

    // Check mutual exclusions against currently installed distributions before mutating
    let installed_dists = probe_installed_distributions(&env_python, &canon_env)?;
    for spec in &targets {
        check_package_mutual_exclusion(&installed_dists, spec)?;
    }

    // Check pip + TLS readiness
    let (has_pip, has_ssl, ssl_ca_cnt) = check_venv_pip_and_ssl(&env_python, &canon_env)?;
    if matches!(opts.source, PipSource::DefaultPyPi)
        && opts.require_ssl_for_online
        && (!has_ssl || ssl_ca_cnt == 0)
    {
        return Err(
            "Environment Python lacks usable TLS/SSL CA certificates; refusing insecure online pip operation."
                .to_string(),
        );
    }

    let requested_modules: Vec<String> = targets.iter().map(|s| s.id.to_string()).collect();
    let mut state_record = PackageStateRecord {
        schema_version: PACKAGE_STATE_SCHEMA_VERSION,
        env_id: valid_id.clone(),
        operation_in_progress: true,
        last_operation: Some(operation.to_string()),
        last_operation_status: "in_progress".to_string(),
        requires_verification: true,
        requested_modules: requested_modules.clone(),
        completed_modules: Vec::new(),
        failed_modules: Vec::new(),
        updated_at_unix: unix_now(),
        last_verified_unix: None,
        last_error: None,
    };
    write_package_state_atomically(&canon_env, &state_record)?;

    if !has_pip {
        emit_progress(
            &mut progress_cb,
            "Bootstrapping pip inside managed environment...",
            12,
            None,
            None,
            false,
        );
        emit_log(&mut log_cb, "info", "Bootstrapping pip via python -I -m ensurepip --default-pip");
        match ensure_pip_bootstrapped_in_venv(
            &env_python,
            &canon_env,
            opts.ensurepip_timeout,
            cancel_flag,
            &mut log_cb,
        ) {
            Ok(SubprocessStatus::Exited(0)) => {}
            Ok(SubprocessStatus::Cancelled) => {
                state_record.operation_in_progress = false;
                state_record.last_operation_status = "cancelled".to_string();
                state_record.last_error = Some("Cancelled while bootstrapping pip.".to_string());
                state_record.updated_at_unix = unix_now();
                let _ = write_package_state_atomically(&canon_env, &state_record);
                emit_progress(&mut progress_cb, "Package operation cancelled", 100, None, None, true);
                let post_status = inspect_environment_in_root(&canon_root, &valid_id)
                    .map(|i| i.status)
                    .unwrap_or(EnvironmentStatus::Untrusted);
                return Ok(PackageOperationResult {
                    env_id: valid_id,
                    environment_path: canon_env.to_string_lossy().to_string(),
                    operation: operation.to_string(),
                    group_id: group_meta.map(|g| g.id.to_string()),
                    package_mappings_verified: group_meta.map(|g| g.package_mappings_verified),
                    verification_note: group_meta.map(|g| g.verification_note.to_string()),
                    outcome: OperationOutcome::Cancelled,
                    all_succeeded: false,
                    environment_healthy: post_status == EnvironmentStatus::Valid,
                    package_operation_incomplete: true,
                    environment_ready: false,
                    requires_verification: true,
                    requested_modules,
                    completed_modules: Vec::new(),
                    failed_modules: Vec::new(),
                    target_results: Vec::new(),
                    environment_status_after: post_status,
                    error: state_record.last_error,
                });
            }
            Ok(SubprocessStatus::TimedOut) => {
                state_record.operation_in_progress = false;
                state_record.last_operation_status = "timed_out".to_string();
                state_record.last_error = Some("Timed out while bootstrapping pip.".to_string());
                state_record.updated_at_unix = unix_now();
                let _ = write_package_state_atomically(&canon_env, &state_record);
                emit_progress(&mut progress_cb, "Package operation timed out", 100, None, None, true);
                let post_status = inspect_environment_in_root(&canon_root, &valid_id)
                    .map(|i| i.status)
                    .unwrap_or(EnvironmentStatus::Untrusted);
                return Ok(PackageOperationResult {
                    env_id: valid_id,
                    environment_path: canon_env.to_string_lossy().to_string(),
                    operation: operation.to_string(),
                    group_id: group_meta.map(|g| g.id.to_string()),
                    package_mappings_verified: group_meta.map(|g| g.package_mappings_verified),
                    verification_note: group_meta.map(|g| g.verification_note.to_string()),
                    outcome: OperationOutcome::TimedOut,
                    all_succeeded: false,
                    environment_healthy: post_status == EnvironmentStatus::Valid,
                    package_operation_incomplete: true,
                    environment_ready: false,
                    requires_verification: true,
                    requested_modules,
                    completed_modules: Vec::new(),
                    failed_modules: Vec::new(),
                    target_results: Vec::new(),
                    environment_status_after: post_status,
                    error: state_record.last_error,
                });
            }
            Ok(SubprocessStatus::Exited(_)) => unreachable!(),
            Err(err) => {
                state_record.operation_in_progress = false;
                state_record.last_operation_status = "failed".to_string();
                state_record.last_error = Some(err.clone());
                state_record.updated_at_unix = unix_now();
                let _ = write_package_state_atomically(&canon_env, &state_record);
                emit_progress(&mut progress_cb, "Failed bootstrapping pip", 100, None, None, true);
                return Err(err);
            }
        }
    }

    let total = targets.len();
    let mut target_results = Vec::with_capacity(total);
    let mut completed_modules = Vec::new();
    let mut failed_modules = Vec::new();
    let mut cancelled = false;
    let mut timed_out = false;
    let mut op_error: Option<String> = None;

    for (idx, spec) in targets.iter().enumerate() {
        let pct_base = 15 + (((idx * 65) / total.max(1)) as u8);
        emit_progress(
            &mut progress_cb,
            &format!("Installing {} ({}/{})...", spec.pip_name, idx + 1, total),
            pct_base,
            Some(idx as u64),
            Some(total as u64),
            false,
        );

        // Re-check mutual exclusion dynamically in case an earlier target in the loop changed site-packages
        if let Ok(current_dists) = probe_installed_distributions(&env_python, &canon_env) {
            if let Err(excl_err) = check_package_mutual_exclusion(&current_dists, spec) {
                failed_modules.push(PackageFailureRecord {
                    module_id: spec.id.to_string(),
                    pip_name: spec.pip_name.to_string(),
                    reason: excl_err.clone(),
                });
                target_results.push(PackageTargetResult {
                    module_id: spec.id.to_string(),
                    import_name: spec.import_name.to_string(),
                    pip_name: spec.pip_name.to_string(),
                    pip_attempted: false,
                    pip_succeeded: false,
                    import_verified: false,
                    state: ModuleInstallState::Missing,
                    installed_version: None,
                    error: Some(excl_err.clone()),
                });
                op_error = Some(excl_err);
                continue;
            }
        }

        let pip_args = build_pip_install_args(spec, &opts.source)?;
        emit_log(
            &mut log_cb,
            "info",
            &format!("Running isolated pip install for '{}'", spec.pip_name),
        );

        let (sub_status, tail) = run_streaming_python_subprocess(
            &env_python,
            &pip_args,
            &canon_env,
            opts.timeout,
            cancel_flag,
            &mut log_cb,
        )?;

        match sub_status {
            SubprocessStatus::Exited(0) => {
                // Do NOT treat pip exit code 0 alone as proof: run isolated import probe!
                let probed = probe_all_modules_in_env(&env_python, env_insp.probed_arch_bits)?;
                let mod_status = probed
                    .into_iter()
                    .find(|m| m.id == spec.id)
                    .unwrap_or_else(|| classify_module_probe(spec, None, env_insp.probed_arch_bits));
                let import_verified =
                    mod_status.state == ModuleInstallState::Installed && mod_status.import_ok;

                if import_verified {
                    completed_modules.push(spec.id.to_string());
                } else {
                    let reason = mod_status.error.clone().unwrap_or_else(|| {
                        format!(
                            "pip succeeded for '{}' but isolated import '{}' failed.",
                            spec.pip_name, spec.import_name
                        )
                    });
                    failed_modules.push(PackageFailureRecord {
                        module_id: spec.id.to_string(),
                        pip_name: spec.pip_name.to_string(),
                        reason: reason.clone(),
                    });
                    if op_error.is_none() {
                        op_error = Some(reason);
                    }
                }

                target_results.push(PackageTargetResult {
                    module_id: spec.id.to_string(),
                    import_name: spec.import_name.to_string(),
                    pip_name: spec.pip_name.to_string(),
                    pip_attempted: true,
                    pip_succeeded: true,
                    import_verified,
                    state: mod_status.state,
                    installed_version: mod_status.installed_version,
                    error: mod_status.error,
                });
            }
            SubprocessStatus::Exited(code) => {
                let err_msg = format!(
                    "pip install '{}' exited with code {}: {}",
                    spec.pip_name,
                    code,
                    tail.last().cloned().unwrap_or_default()
                );
                failed_modules.push(PackageFailureRecord {
                    module_id: spec.id.to_string(),
                    pip_name: spec.pip_name.to_string(),
                    reason: err_msg.clone(),
                });
                target_results.push(PackageTargetResult {
                    module_id: spec.id.to_string(),
                    import_name: spec.import_name.to_string(),
                    pip_name: spec.pip_name.to_string(),
                    pip_attempted: true,
                    pip_succeeded: false,
                    import_verified: false,
                    state: ModuleInstallState::Missing,
                    installed_version: None,
                    error: Some(err_msg.clone()),
                });
                if op_error.is_none() {
                    op_error = Some(err_msg);
                }
            }
            SubprocessStatus::Cancelled => {
                cancelled = true;
                let err_msg = format!("Cancelled while installing '{}'.", spec.pip_name);
                failed_modules.push(PackageFailureRecord {
                    module_id: spec.id.to_string(),
                    pip_name: spec.pip_name.to_string(),
                    reason: err_msg.clone(),
                });
                target_results.push(PackageTargetResult {
                    module_id: spec.id.to_string(),
                    import_name: spec.import_name.to_string(),
                    pip_name: spec.pip_name.to_string(),
                    pip_attempted: true,
                    pip_succeeded: false,
                    import_verified: false,
                    state: ModuleInstallState::Missing,
                    installed_version: None,
                    error: Some(err_msg.clone()),
                });
                op_error = Some(err_msg);
                break;
            }
            SubprocessStatus::TimedOut => {
                timed_out = true;
                let err_msg = format!(
                    "Timed out after {}s while installing '{}'.",
                    opts.timeout.as_secs(),
                    spec.pip_name
                );
                failed_modules.push(PackageFailureRecord {
                    module_id: spec.id.to_string(),
                    pip_name: spec.pip_name.to_string(),
                    reason: err_msg.clone(),
                });
                target_results.push(PackageTargetResult {
                    module_id: spec.id.to_string(),
                    import_name: spec.import_name.to_string(),
                    pip_name: spec.pip_name.to_string(),
                    pip_attempted: true,
                    pip_succeeded: false,
                    import_verified: false,
                    state: ModuleInstallState::Missing,
                    installed_version: None,
                    error: Some(err_msg.clone()),
                });
                op_error = Some(err_msg);
                break;
            }
        }
    }

    // Re-verify environment integrity after package mutation (never repair or delete).
    emit_progress(
        &mut progress_cb,
        "Re-verifying environment integrity...",
        90,
        Some(total as u64),
        Some(total as u64),
        false,
    );
    let post_env_insp = inspect_environment_in_root(&canon_root, &valid_id)?;

    let outcome = if cancelled {
        OperationOutcome::Cancelled
    } else if timed_out {
        OperationOutcome::TimedOut
    } else if failed_modules.is_empty() && post_env_insp.status == EnvironmentStatus::Valid {
        OperationOutcome::Succeeded
    } else if !completed_modules.is_empty() {
        OperationOutcome::PartialFailure
    } else {
        OperationOutcome::Failed
    };

    let all_succeeded = outcome == OperationOutcome::Succeeded;
    let requires_verification = !all_succeeded;
    let status_str = match outcome {
        OperationOutcome::Succeeded => "completed",
        OperationOutcome::PartialFailure => "partial_failure",
        OperationOutcome::Failed => "failed",
        OperationOutcome::Cancelled => "cancelled",
        OperationOutcome::TimedOut => "timed_out",
    };

    let now = unix_now();
    state_record.operation_in_progress = false;
    state_record.last_operation_status = status_str.to_string();
    state_record.requires_verification = requires_verification;
    state_record.completed_modules = completed_modules.clone();
    state_record.failed_modules = failed_modules.clone();
    state_record.updated_at_unix = now;
    state_record.last_verified_unix = if all_succeeded { Some(now) } else { None };
    state_record.last_error = op_error.clone();
    write_package_state_atomically(&canon_env, &state_record)?;

    record_package_diagnostic(
        &canon_root,
        operation,
        &valid_id,
        status_str,
        &format!(
            "requested=[{}], completed=[{}], failed={}",
            requested_modules.join(","),
            completed_modules.join(","),
            failed_modules.len()
        ),
    );

    emit_progress(
        &mut progress_cb,
        if all_succeeded {
            "Package installation verified"
        } else {
            "Package operation finished with incomplete/failed targets"
        },
        100,
        Some(total as u64),
        Some(total as u64),
        true,
    );

    Ok(PackageOperationResult {
        env_id: valid_id,
        environment_path: canon_env.to_string_lossy().to_string(),
        operation: operation.to_string(),
        group_id: group_meta.map(|g| g.id.to_string()),
        package_mappings_verified: group_meta.map(|g| g.package_mappings_verified),
        verification_note: group_meta.map(|g| g.verification_note.to_string()),
        outcome,
        all_succeeded,
        environment_healthy: post_env_insp.status == EnvironmentStatus::Valid,
        package_operation_incomplete: cancelled || timed_out || requires_verification,
        environment_ready: all_succeeded && post_env_insp.status == EnvironmentStatus::Valid,
        requires_verification,
        requested_modules,
        completed_modules,
        failed_modules,
        target_results,
        environment_status_after: post_env_insp.status,
        error: op_error,
    })
}

pub fn install_module_in_root(
    managed_root: &Path,
    env_id: &str,
    module_id: &str,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<PackageProgressCb<'_>>,
    log_cb: Option<PackageLogCb<'_>>,
) -> Result<PackageOperationResult, String> {
    let spec = resolve_allowlisted_module(module_id)?;
    install_targets_core(
        managed_root,
        env_id,
        "install_module",
        None,
        vec![spec],
        PipExecOptions::default(),
        cancel_flag,
        progress_cb,
        log_cb,
    )
}

pub fn install_module(
    env_id: &str,
    module_id: &str,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<PackageProgressCb<'_>>,
    log_cb: Option<PackageLogCb<'_>>,
) -> Result<PackageOperationResult, String> {
    let root = crate::python_environment::default_managed_envs_root()?;
    install_module_in_root(&root, env_id, module_id, cancel_flag, progress_cb, log_cb)
}

pub fn install_group_in_root(
    managed_root: &Path,
    env_id: &str,
    group_id: &str,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<PackageProgressCb<'_>>,
    log_cb: Option<PackageLogCb<'_>>,
) -> Result<PackageOperationResult, String> {
    let group = resolve_allowlisted_group(group_id)?;
    let targets = resolve_group_module_specs(group.id)?;
    install_targets_core(
        managed_root,
        env_id,
        "install_group",
        Some(group),
        targets,
        PipExecOptions::default(),
        cancel_flag,
        progress_cb,
        log_cb,
    )
}

pub fn install_group(
    env_id: &str,
    group_id: &str,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<PackageProgressCb<'_>>,
    log_cb: Option<PackageLogCb<'_>>,
) -> Result<PackageOperationResult, String> {
    let root = crate::python_environment::default_managed_envs_root()?;
    install_group_in_root(&root, env_id, group_id, cancel_flag, progress_cb, log_cb)
}

fn uninstall_module_core(
    managed_root: &Path,
    env_id: &str,
    module_id: &str,
    timeout: Duration,
    cancel_flag: Option<&AtomicBool>,
    mut progress_cb: Option<PackageProgressCb<'_>>,
    mut log_cb: Option<PackageLogCb<'_>>,
) -> Result<PackageOperationResult, String> {
    let spec = resolve_allowlisted_module(module_id)?;
    let valid_id = validate_environment_id(env_id)?;
    let canon_root = validate_managed_root(managed_root, false)?;
    let _lock = EnvironmentOperationLock::acquire(&canon_root, &valid_id)?;

    emit_progress(&mut progress_cb, "Validating managed environment...", 10, None, None, false);
    let (canon_env, env_python, _receipt, env_insp) =
        verify_env_ready_for_package_mutation(&canon_root, &valid_id)?;

    let (has_pip, _, _) = check_venv_pip_and_ssl(&env_python, &canon_env)?;
    if !has_pip {
        return Err(format!(
            "Cannot uninstall '{}' because pip is not installed in environment '{}'.",
            spec.pip_name, valid_id
        ));
    }

    let mut state_record = PackageStateRecord {
        schema_version: PACKAGE_STATE_SCHEMA_VERSION,
        env_id: valid_id.clone(),
        operation_in_progress: true,
        last_operation: Some("uninstall_module".to_string()),
        last_operation_status: "in_progress".to_string(),
        requires_verification: true,
        requested_modules: vec![spec.id.to_string()],
        completed_modules: Vec::new(),
        failed_modules: Vec::new(),
        updated_at_unix: unix_now(),
        last_verified_unix: None,
        last_error: None,
    };
    write_package_state_atomically(&canon_env, &state_record)?;

    let args = build_pip_uninstall_args(spec)?;
    emit_progress(
        &mut progress_cb,
        &format!("Uninstalling {}...", spec.pip_name),
        40,
        None,
        None,
        false,
    );
    emit_log(
        &mut log_cb,
        "info",
        &format!("Running isolated pip uninstall for '{}'", spec.pip_name),
    );

    let (sub_status, tail) = run_streaming_python_subprocess(
        &env_python,
        &args,
        &canon_env,
        timeout,
        cancel_flag,
        &mut log_cb,
    )?;

    let post_env_insp = inspect_environment_in_root(&canon_root, &valid_id)?;
    let probed = probe_all_modules_in_env(&env_python, env_insp.probed_arch_bits)?;
    let mod_status = probed
        .into_iter()
        .find(|m| m.id == spec.id)
        .unwrap_or_else(|| classify_module_probe(spec, None, env_insp.probed_arch_bits));

    let (outcome, err_msg) = match sub_status {
        SubprocessStatus::Exited(0) => {
            if mod_status.state == ModuleInstallState::Missing
                && post_env_insp.status == EnvironmentStatus::Valid
            {
                (OperationOutcome::Succeeded, None)
            } else {
                (
                    OperationOutcome::Failed,
                    Some(format!(
                        "pip uninstall completed but module '{}' still appears as {:?}.",
                        spec.id, mod_status.state
                    )),
                )
            }
        }
        SubprocessStatus::Exited(code) => (
            OperationOutcome::Failed,
            Some(format!(
                "pip uninstall '{}' exited with code {}: {}",
                spec.pip_name,
                code,
                tail.last().cloned().unwrap_or_default()
            )),
        ),
        SubprocessStatus::Cancelled => (
            OperationOutcome::Cancelled,
            Some(format!("Cancelled while uninstalling '{}'.", spec.pip_name)),
        ),
        SubprocessStatus::TimedOut => (
            OperationOutcome::TimedOut,
            Some(format!("Timed out while uninstalling '{}'.", spec.pip_name)),
        ),
    };

    let all_succeeded = outcome == OperationOutcome::Succeeded;
    let now = unix_now();
    state_record.operation_in_progress = false;
    state_record.last_operation_status = if all_succeeded {
        "completed".to_string()
    } else {
        "failed".to_string()
    };
    state_record.requires_verification = !all_succeeded;
    state_record.completed_modules = if all_succeeded {
        vec![spec.id.to_string()]
    } else {
        Vec::new()
    };
    state_record.failed_modules = if let Some(ref e) = err_msg {
        vec![PackageFailureRecord {
            module_id: spec.id.to_string(),
            pip_name: spec.pip_name.to_string(),
            reason: e.clone(),
        }]
    } else {
        Vec::new()
    };
    state_record.updated_at_unix = now;
    state_record.last_verified_unix = if all_succeeded { Some(now) } else { None };
    state_record.last_error = err_msg.clone();
    write_package_state_atomically(&canon_env, &state_record)?;

    record_package_diagnostic(
        &canon_root,
        "uninstall_module",
        &valid_id,
        &state_record.last_operation_status,
        err_msg.as_deref().unwrap_or("Uninstalled and re-verified cleanly."),
    );

    emit_progress(
        &mut progress_cb,
        if all_succeeded {
            "Package uninstalled"
        } else {
            "Package uninstall failed"
        },
        100,
        None,
        None,
        true,
    );

    Ok(PackageOperationResult {
        env_id: valid_id,
        environment_path: canon_env.to_string_lossy().to_string(),
        operation: "uninstall_module".to_string(),
        group_id: None,
        package_mappings_verified: None,
        verification_note: None,
        outcome,
        all_succeeded,
        environment_healthy: post_env_insp.status == EnvironmentStatus::Valid,
        package_operation_incomplete: !all_succeeded,
        environment_ready: all_succeeded && post_env_insp.status == EnvironmentStatus::Valid,
        requires_verification: !all_succeeded,
        requested_modules: vec![spec.id.to_string()],
        completed_modules: state_record.completed_modules,
        failed_modules: state_record.failed_modules.clone(),
        target_results: vec![PackageTargetResult {
            module_id: spec.id.to_string(),
            import_name: spec.import_name.to_string(),
            pip_name: spec.pip_name.to_string(),
            pip_attempted: true,
            pip_succeeded: matches!(sub_status, SubprocessStatus::Exited(0)),
            import_verified: false,
            state: mod_status.state,
            installed_version: mod_status.installed_version,
            error: err_msg.clone(),
        }],
        environment_status_after: post_env_insp.status,
        error: err_msg,
    })
}

pub fn uninstall_module_in_root(
    managed_root: &Path,
    env_id: &str,
    module_id: &str,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<PackageProgressCb<'_>>,
    log_cb: Option<PackageLogCb<'_>>,
) -> Result<PackageOperationResult, String> {
    uninstall_module_core(
        managed_root,
        env_id,
        module_id,
        DEFAULT_PIP_OPERATION_TIMEOUT,
        cancel_flag,
        progress_cb,
        log_cb,
    )
}

pub fn uninstall_module(
    env_id: &str,
    module_id: &str,
    cancel_flag: Option<&AtomicBool>,
    progress_cb: Option<PackageProgressCb<'_>>,
    log_cb: Option<PackageLogCb<'_>>,
) -> Result<PackageOperationResult, String> {
    let root = crate::python_environment::default_managed_envs_root()?;
    uninstall_module_in_root(&root, env_id, module_id, cancel_flag, progress_cb, log_cb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::python_environment::{
        create_environment_from_interpreter_in_root, remove_dir_no_follow,
        VENV_RECEIPT_FILENAME,
    };
    use crate::python_manager::{discover_python_interpreters_detailed, ManagedPythonInterpreter};
    use std::sync::atomic::AtomicU64;
    use std::time::{SystemTime, UNIX_EPOCH};
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

    fn fresh_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("{}_{}_{}_{}", prefix, std::process::id(), nanos, seq));
        fs::create_dir_all(&dir).unwrap();
        crate::storage::strip_verbatim_disk_prefix(&fs::canonicalize(&dir).unwrap()).unwrap()
    }

    fn first_ready_host_python() -> Option<ManagedPythonInterpreter> {
        discover_python_interpreters_detailed()
            .interpreters
            .into_iter()
            .find(|i| {
                i.supported_python
                    && i.has_venv
                    && i.has_ensurepip
                    && !i.is_embedded_pth
                    && !i.is_venv
                    && i.arch_bits == 64
            })
    }

    fn write_synthetic_wheel(
        wheel_dir: &Path,
        dist_name: &str,
        import_pkg: &str,
        version: &str,
        init_py: &str,
    ) -> PathBuf {
        fs::create_dir_all(wheel_dir).unwrap();
        let norm_dist = dist_name.replace('-', "_");
        let whl_name = format!("{}-{}-py3-none-any.whl", norm_dist, version);
        let whl_path = wheel_dir.join(whl_name);
        let file = fs::File::create(&whl_path).unwrap();
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default();

        let init_rel = format!("{}/__init__.py", import_pkg);
        zip.start_file(&init_rel, opts).unwrap();
        zip.write_all(init_py.as_bytes()).unwrap();

        let dist_info = format!("{}-{}.dist-info", norm_dist, version);
        zip.start_file(format!("{}/METADATA", dist_info), opts).unwrap();
        zip.write_all(
            format!("Metadata-Version: 2.1\nName: {}\nVersion: {}\n", dist_name, version)
                .as_bytes(),
        )
        .unwrap();

        zip.start_file(format!("{}/WHEEL", dist_info), opts).unwrap();
        zip.write_all(
            b"Wheel-Version: 1.0\nGenerator: fpm-test\nRoot-Is-Purelib: true\nTag: py3-none-any\n",
        )
        .unwrap();

        zip.start_file(format!("{}/RECORD", dist_info), opts).unwrap();
        zip.write_all(b"").unwrap();
        zip.finish().unwrap();
        whl_path
    }

    #[test]
    fn test_1_and_2_unknown_id_and_package_injection_rejection() {
        for bad in [
            "",
            "   ",
            "pandas",
            "requests",
            "openai-whisper",
            "pillow",
            "opencv-python",
            "numpy==1.26.4",
            "torch>=2.0",
            "numpy;calc.exe",
            "torch && whoami",
            "https://evil.example/pkg.whl",
            "C:\\temp\\evil.whl",
            "../numpy",
            "--trusted-host",
            "-e",
            "--extra-index-url=http://evil",
        ] {
            assert!(
                resolve_allowlisted_module(bad).is_err(),
                "expected module allowlist to reject '{}'",
                bad
            );
        }

        for bad_grp in [
            "",
            "all",
            "captions;calc",
            "../imagen",
            "--trusted-host",
            "captions ",
        ] {
            assert!(
                resolve_allowlisted_group(bad_grp).is_err(),
                "expected group allowlist to reject '{}'",
                bad_grp
            );
        }

        // Known allowlisted modules & groups succeed
        assert_eq!(resolve_allowlisted_module("whisper").unwrap().pip_name, "openai-whisper");
        assert_eq!(resolve_allowlisted_module("PIL").unwrap().pip_name, "pillow");
        assert_eq!(resolve_allowlisted_module("cv2").unwrap().pip_name, "opencv-python");
        assert_eq!(resolve_allowlisted_group("captions").unwrap().id, "captions");
        assert_eq!(resolve_allowlisted_group("bgremove").unwrap().id, "bgremove");
        assert_eq!(resolve_allowlisted_group("imagen").unwrap().id, "imagen");
        assert_eq!(resolve_allowlisted_group("colour").unwrap().id, "colour");
    }

    #[test]
    fn test_3_and_13_argument_array_construction_tls_enforcement_and_insecure_pip_rejection() {
        let args = build_pip_install_args_for_module("pil").unwrap();
        assert_eq!(
            args,
            vec![
                "-I",
                "-m",
                "pip",
                "install",
                "--no-input",
                "--disable-pip-version-check",
                "--upgrade-strategy",
                "only-if-needed",
                "pillow",
            ]
        );
        assert!(!args.iter().any(|a| a.contains("--trusted-host")));
        assert!(!args.iter().any(|a| a.contains("--upgrade") && a != "--upgrade-strategy"));

        let spec = resolve_allowlisted_module("numpy").unwrap();
        let uninst = build_pip_uninstall_args(spec).unwrap();
        assert_eq!(
            uninst,
            vec!["-I", "-m", "pip", "uninstall", "-y", "--no-input", "numpy"]
        );

        // Reject insecure / disallowed pip options
        for bad_args in [
            vec!["-m", "pip", "install", "numpy"],
            vec!["-I", "-m", "pip", "install", "--trusted-host", "pypi.org", "numpy"],
            vec!["-I", "-m", "pip", "install", "--trusted-host=pypi.org", "numpy"],
            vec!["-I", "-m", "pip", "install", "--index-url", "http://insecure.local/simple", "numpy"],
            vec!["-I", "-m", "pip", "install", "--extra-index-url", "https://custom.example/simple", "numpy"],
            vec!["-I", "-m", "pip", "install", "--upgrade", "numpy"],
            vec!["-I", "-m", "pip", "install", "--force-reinstall", "numpy"],
            vec!["-I", "-m", "pip", "install", "--user", "numpy"],
            vec!["-I", "-m", "pip", "install", "-e", "."],
            vec!["-I", "-m", "pip", "install", "requests"],
            vec!["-I", "-m", "pip", "download", "numpy"],
        ] {
            let owned: Vec<String> = bad_args.into_iter().map(str::to_string).collect();
            assert!(
                validate_pip_command_args(&owned).is_err(),
                "expected validate_pip_command_args to reject {:?}",
                owned
            );
        }
    }

    #[test]
    fn test_4_and_5_verified_env_receipt_and_executable_hash_before_mutation() {
        let base = fresh_temp_dir("fpm_pkg_env_check");
        let managed_root = base.join("python_envs");

        if let Some(host_py) = first_ready_host_python() {
            let created = create_environment_from_interpreter_in_root(
                &managed_root,
                &host_py,
                Some("captions"),
            )
            .unwrap();
            let env_dir = PathBuf::from(&created.environment_path);

            // Tamper Scripts\python.exe -> mutation must refuse before running anything
            let env_py = env_dir.join("Scripts").join("python.exe");
            let orig_bytes = fs::read(&env_py).unwrap();
            fs::write(&env_py, b"TAMPERED_EXECUTABLE").unwrap();
            let err_hash = install_module_in_root(
                &managed_root,
                &created.env_id,
                "numpy",
                None,
                None,
                None,
            )
            .unwrap_err();
            assert!(
                err_hash.contains("Untrusted") || err_hash.contains("SHA-256"),
                "unexpected tamper error: {}",
                err_hash
            );

            // Restore binary, tamper receipt -> must refuse
            fs::write(&env_py, orig_bytes).unwrap();
            fs::remove_file(env_dir.join(VENV_RECEIPT_FILENAME)).unwrap();
            assert!(install_module_in_root(
                &managed_root,
                &created.env_id,
                "numpy",
                None,
                None,
                None
            )
            .is_err());
        } else {
            // Non-existent environment fails closed
            assert!(install_module_in_root(
                &managed_root,
                "env-default-1234567890ab",
                "numpy",
                None,
                None,
                None
            )
            .is_err());
        }

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_6_7_8_10_11_12_15_offline_wheels_verification_groups_partial_failure_and_exclusions() {
        // Pure unit test for mutual exclusions
        let installed_ort_gpu = vec!["onnxruntime-gpu".to_string(), "numpy".to_string()];
        assert!(check_package_mutual_exclusion(
            &installed_ort_gpu,
            resolve_allowlisted_module("onnxruntime").unwrap()
        )
        .is_err());
        let installed_cv_headless = vec!["opencv_python_headless".to_string()];
        assert!(check_package_mutual_exclusion(
            &installed_cv_headless,
            resolve_allowlisted_module("cv2").unwrap()
        )
        .is_err());

        let Some(host_py) = first_ready_host_python() else {
            return;
        };

        let base = fresh_temp_dir("fpm_pkg_offline_e2e");
        let managed_root = base.join("python_envs");
        let wheel_dir = base.join("wheels");

        let created = create_environment_from_interpreter_in_root(
            &managed_root,
            &host_py,
            Some("colour"),
        )
        .unwrap();

        // Build synthetic wheels:
        // - numpy (working)
        // - pillow / PIL (working)
        // - moviepy (pip succeeds, import raises RuntimeError -> ImportFailed!)
        write_synthetic_wheel(
            &wheel_dir,
            "numpy",
            "numpy",
            "0.0.1",
            "__version__ = '0.0.1-test'\n",
        );
        write_synthetic_wheel(
            &wheel_dir,
            "pillow",
            "PIL",
            "0.0.1",
            "__version__ = '0.0.1-test'\n",
        );
        write_synthetic_wheel(
            &wheel_dir,
            "moviepy",
            "moviepy",
            "0.0.1",
            "raise RuntimeError('synthetic broken import in moviepy')\n",
        );

        let mut progress_events = Vec::new();
        let mut log_events = Vec::new();
        let mut prog_cb = |stage: &str, pct: u8, _g: Option<u64>, _t: Option<u64>, done: bool| {
            progress_events.push((stage.to_string(), pct, done));
        };
        let mut log_cb = |lvl: &str, msg: &str| {
            log_events.push((lvl.to_string(), msg.to_string()));
        };

        // Test 6: Successful offline wheel installation + import verification
        let offline_opts = PipExecOptions {
            source: PipSource::OfflineWheelDir(&wheel_dir),
            timeout: Duration::from_secs(60),
            ensurepip_timeout: Duration::from_secs(60),
            require_ssl_for_online: false,
        };
        let numpy_res = install_targets_core(
            &managed_root,
            &created.env_id,
            "install_module",
            None,
            vec![resolve_allowlisted_module("numpy").unwrap()],
            offline_opts.clone(),
            None,
            Some(&mut prog_cb),
            Some(&mut log_cb),
        )
        .unwrap();

        assert_eq!(numpy_res.outcome, OperationOutcome::Succeeded);
        assert!(numpy_res.all_succeeded);
        assert!(numpy_res.environment_ready);
        assert!(!numpy_res.requires_verification);
        assert_eq!(numpy_res.target_results[0].state, ModuleInstallState::Installed);
        assert!(progress_events.iter().any(|(_, _, done)| *done));
        assert!(!log_events.is_empty());

        // Test 7: Pip exit 0 with failing import -> ImportFailed, NOT marked Installed/ready
        let moviepy_res = install_targets_core(
            &managed_root,
            &created.env_id,
            "install_module",
            None,
            vec![resolve_allowlisted_module("moviepy").unwrap()],
            offline_opts.clone(),
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(moviepy_res.outcome, OperationOutcome::Failed);
        assert!(!moviepy_res.all_succeeded);
        assert!(!moviepy_res.environment_ready);
        assert!(moviepy_res.requires_verification);
        assert!(moviepy_res.target_results[0].pip_succeeded);
        assert!(!moviepy_res.target_results[0].import_verified);
        assert_eq!(
            moviepy_res.target_results[0].state,
            ModuleInstallState::ImportFailed
        );

        // Uninstall broken moviepy cleanly
        let uninst_res = uninstall_module_in_root(
            &managed_root,
            &created.env_id,
            "moviepy",
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(uninst_res.outcome, OperationOutcome::Succeeded);

        // Test 8 & 10: Group install ("colour" -> cv2, numpy, pil) where cv2 wheel is missing:
        // numpy & pil succeed, cv2 fails -> PartialFailure, numpy/pil preserved, unverified flag preserved
        let colour_specs = resolve_group_module_specs("colour").unwrap();
        let colour_grp = resolve_allowlisted_group("colour").unwrap();
        let grp_res = install_targets_core(
            &managed_root,
            &created.env_id,
            "install_group",
            Some(colour_grp),
            colour_specs,
            offline_opts.clone(),
            None,
            None,
            None,
        )
        .unwrap();

        assert_eq!(grp_res.outcome, OperationOutcome::PartialFailure);
        assert!(!grp_res.all_succeeded);
        assert_eq!(grp_res.package_mappings_verified, Some(false));
        assert!(grp_res.verification_note.is_some());
        assert_eq!(grp_res.target_results.len(), 3);
        assert!(grp_res.completed_modules.contains(&"numpy".to_string()));
        assert!(grp_res.completed_modules.contains(&"pil".to_string()));
        assert!(grp_res
            .failed_modules
            .iter()
            .any(|f| f.module_id == "cv2"));

        // Verify installed numpy & pil were NOT automatically uninstalled after cv2 failed
        let listed = list_environment_packages_in_root(&managed_root, &created.env_id).unwrap();
        assert_eq!(listed.package_health, PackageHealthStatus::VerificationRequired);
        assert!(!listed.environment_ready);
        let pil_status = listed.modules.iter().find(|m| m.id == "pil").unwrap();
        assert_eq!(pil_status.state, ModuleInstallState::Installed);
        let cv2_status = listed.modules.iter().find(|m| m.id == "cv2").unwrap();
        assert_eq!(cv2_status.state, ModuleInstallState::Missing);
        let colour_status = listed.groups.iter().find(|g| g.id == "colour").unwrap();
        assert!(!colour_status.functional);
        assert!(!colour_status.package_mappings_verified);

        // Verification pass establishes healthy state (since numpy & pil import OK and cv2 is missing)
        let verified = verify_environment_packages_in_root(&managed_root, &created.env_id).unwrap();
        assert_eq!(verified.package_health, PackageHealthStatus::Healthy);
        assert!(verified.environment_ready);
        assert!(!verified.requires_verification);

        // Test 11 & 12: Install synthetic onnxruntime-gpu & opencv-python-headless into venv,
        // then verify onnxruntime and cv2 installs are refused!
        let conflict_wheels = base.join("conflict_wheels");
        write_synthetic_wheel(
            &conflict_wheels,
            "onnxruntime-gpu",
            "onnxruntime",
            "0.0.1",
            "__version__ = '0.0.1-gpu'\n",
        );
        write_synthetic_wheel(
            &conflict_wheels,
            "opencv-python-headless",
            "cv2",
            "0.0.1",
            "__version__ = '0.0.1-headless'\n",
        );
        let env_py = PathBuf::from(&created.environment_path)
            .join("Scripts")
            .join("python.exe");
        let seed_args = vec![
            "-I".to_string(),
            "-m".to_string(),
            "pip".to_string(),
            "install".to_string(),
            "--no-input".to_string(),
            "--no-index".to_string(),
            "--find-links".to_string(),
            conflict_wheels.to_string_lossy().to_string(),
            "onnxruntime-gpu".to_string(),
            "opencv-python-headless".to_string(),
        ];
        let (seed_status, _) = run_streaming_python_subprocess(
            &env_py,
            &seed_args,
            Path::new(&created.environment_path),
            Duration::from_secs(60),
            None,
            &mut None,
        )
        .unwrap();
        assert_eq!(seed_status, SubprocessStatus::Exited(0));

        let err_ort = install_module_in_root(
            &managed_root,
            &created.env_id,
            "onnxruntime",
            None,
            None,
            None,
        )
        .unwrap_err();
        assert!(err_ort.contains("Mutual exclusion"));

        let err_cv2 =
            install_module_in_root(&managed_root, &created.env_id, "cv2", None, None, None)
                .unwrap_err();
        assert!(err_cv2.contains("Mutual exclusion"));

        // Test 15: Step 2 environment integrity remains Valid after package operations
        let env_after = inspect_environment_in_root(&managed_root, &created.env_id).unwrap();
        assert_eq!(env_after.status, EnvironmentStatus::Valid);

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_9_cancellation_timeout_and_unexpected_termination_require_verification() {
        let Some(host_py) = first_ready_host_python() else {
            return;
        };

        let base = fresh_temp_dir("fpm_pkg_cancel_timeout");
        let managed_root = base.join("python_envs");
        let wheel_dir = base.join("wheels");
        write_synthetic_wheel(
            &wheel_dir,
            "numpy",
            "numpy",
            "0.0.1",
            "__version__ = '0.0.1'\n",
        );

        let created = create_environment_from_interpreter_in_root(
            &managed_root,
            &host_py,
            Some("captions"),
        )
        .unwrap();

        // 1. Pre-triggered cancellation leaves environment NOT ready and requires_verification=true
        let cancel_flag = AtomicBool::new(true);
        let cancelled_res = install_targets_core(
            &managed_root,
            &created.env_id,
            "install_module",
            None,
            vec![resolve_allowlisted_module("numpy").unwrap()],
            PipExecOptions {
                source: PipSource::OfflineWheelDir(&wheel_dir),
                timeout: Duration::from_secs(60),
                ensurepip_timeout: Duration::from_secs(60),
                require_ssl_for_online: false,
            },
            Some(&cancel_flag),
            None,
            None,
        )
        .unwrap();
        assert_eq!(cancelled_res.outcome, OperationOutcome::Cancelled);
        assert!(!cancelled_res.environment_ready);
        assert!(cancelled_res.requires_verification);

        let overview_after_cancel =
            list_environment_packages_in_root(&managed_root, &created.env_id).unwrap();
        assert_eq!(
            overview_after_cancel.package_health,
            PackageHealthStatus::VerificationRequired
        );
        assert!(!overview_after_cancel.environment_ready);

        // 2. Timeout during subprocess execution kills child and requires verification
        let timed_out_res = install_targets_core(
            &managed_root,
            &created.env_id,
            "install_module",
            None,
            vec![resolve_allowlisted_module("numpy").unwrap()],
            PipExecOptions {
                source: PipSource::OfflineWheelDir(&wheel_dir),
                timeout: Duration::from_millis(1),
                ensurepip_timeout: Duration::from_millis(1),
                require_ssl_for_online: false,
            },
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(timed_out_res.outcome, OperationOutcome::TimedOut);
        assert!(!timed_out_res.environment_ready);
        assert!(timed_out_res.requires_verification);

        // 3. Simulate unexpected pip termination leaving operation_in_progress=true on disk
        let env_dir = PathBuf::from(&created.environment_path);
        let crash_state = PackageStateRecord {
            schema_version: PACKAGE_STATE_SCHEMA_VERSION,
            env_id: created.env_id.clone(),
            operation_in_progress: true,
            last_operation: Some("install_module".to_string()),
            last_operation_status: "in_progress".to_string(),
            requires_verification: true,
            requested_modules: vec!["numpy".to_string()],
            completed_modules: Vec::new(),
            failed_modules: Vec::new(),
            updated_at_unix: unix_now(),
            last_verified_unix: None,
            last_error: None,
        };
        write_package_state_atomically(&env_dir, &crash_state).unwrap();

        let overview_crashed =
            list_environment_packages_in_root(&managed_root, &created.env_id).unwrap();
        assert_eq!(
            overview_crashed.package_health,
            PackageHealthStatus::VerificationRequired
        );
        assert!(overview_crashed.operation_in_progress);
        assert!(!overview_crashed.environment_ready);

        // Running verification pass clears incomplete operation state
        let verified = verify_environment_packages_in_root(&managed_root, &created.env_id).unwrap();
        assert_eq!(verified.package_health, PackageHealthStatus::Healthy);
        assert!(!verified.operation_in_progress);
        assert!(!verified.requires_verification);
        assert!(verified.environment_ready);

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_14_cross_process_lock_helper_entrypoint() {
        if std::env::var("FPM_CROSS_PROC_LOCK_HELPER").as_deref() != Ok("1") {
            return;
        }
        let root_str = std::env::var("FPM_TEST_LOCK_ROOT").unwrap();
        let env_id = std::env::var("FPM_TEST_LOCK_ENV_ID").unwrap();
        let mode = std::env::var("FPM_TEST_LOCK_MODE").unwrap();
        let root = PathBuf::from(root_str);

        match mode.as_str() {
            "hold" => {
                let _lock = EnvironmentOperationLock::acquire(&root, &env_id)
                    .expect("helper hold must acquire lock");
                println!("LOCK_ACQUIRED");
                let _ = std::io::stdout().flush();
                // Wait until stdin closes or parent kills us
                let mut buf = [0u8; 16];
                let _ = std::io::stdin().read(&mut buf);
            }
            "try_once" => {
                match EnvironmentOperationLock::acquire(&root, &env_id) {
                    Ok(_lock) => {
                        println!("LOCK_ACQUIRED");
                        std::process::exit(0);
                    }
                    Err(err) => {
                        eprintln!("LOCK_CONTENDED: {}", err);
                        std::process::exit(42);
                    }
                }
            }
            other => panic!("unknown lock helper mode '{}'", other),
        }
    }

    #[test]
    fn test_14_cross_process_lock_contention_and_termination_release() {
        let base = fresh_temp_dir("fpm_cross_proc_lock");
        let managed_root = base.join("python_envs");
        let canon_root = validate_managed_root(&managed_root, true).unwrap();
        let env_id = "env-default-1234567890ab";
        let exe = std::env::current_exe().unwrap();

        // Spawn Child 1 (separate OS process) to acquire and hold the OS lock
        let mut holder = Command::new(&exe)
            .args([
                "--exact",
                "python_packages::tests::test_14_cross_process_lock_helper_entrypoint",
                "--nocapture",
            ])
            .env("FPM_CROSS_PROC_LOCK_HELPER", "1")
            .env("FPM_TEST_LOCK_ROOT", canon_root.to_string_lossy().as_ref())
            .env("FPM_TEST_LOCK_ENV_ID", env_id)
            .env("FPM_TEST_LOCK_MODE", "hold")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        let holder_stdout = holder.stdout.take().unwrap();
        let mut reader = BufReader::new(holder_stdout);
        let mut acquired = false;
        let mut seen_output = String::new();
        for _ in 0..20 {
            let mut line = String::new();
            let n = reader.read_line(&mut line).unwrap();
            if n == 0 {
                break;
            }
            seen_output.push_str(&line);
            if line.contains("LOCK_ACQUIRED") {
                acquired = true;
                break;
            }
        }
        assert!(
            acquired,
            "holder process did not report LOCK_ACQUIRED: '{}'",
            seen_output
        );

        // Child 2 (another separate OS process) tries to acquire the same lock -> MUST fail closed
        let contender = Command::new(&exe)
            .args([
                "--exact",
                "python_packages::tests::test_14_cross_process_lock_helper_entrypoint",
                "--nocapture",
            ])
            .env("FPM_CROSS_PROC_LOCK_HELPER", "1")
            .env("FPM_TEST_LOCK_ROOT", canon_root.to_string_lossy().as_ref())
            .env("FPM_TEST_LOCK_ENV_ID", env_id)
            .env("FPM_TEST_LOCK_MODE", "try_once")
            .output()
            .unwrap();
        assert_eq!(
            contender.status.code(),
            Some(42),
            "expected Child 2 to fail lock acquisition, got status {:?}, stdout={}, stderr={}",
            contender.status,
            String::from_utf8_lossy(&contender.stdout),
            String::from_utf8_lossy(&contender.stderr)
        );

        // Same-process check also fails closed against Child 1's OS lock
        assert!(EnvironmentOperationLock::acquire(&canon_root, env_id).is_err());

        // Different environment ID in the same managed root succeeds concurrently
        let other_lock =
            EnvironmentOperationLock::acquire(&canon_root, "env-captions-999999999999").unwrap();
        drop(other_lock);

        // Abruptly terminate Child 1 -> OS kernel must immediately release exclusive lock
        holder.kill().unwrap();
        let _ = holder.wait();

        // Child 3 (separate OS process) can now acquire the lock cleanly
        let after_kill = Command::new(&exe)
            .args([
                "--exact",
                "python_packages::tests::test_14_cross_process_lock_helper_entrypoint",
                "--nocapture",
            ])
            .env("FPM_CROSS_PROC_LOCK_HELPER", "1")
            .env("FPM_TEST_LOCK_ROOT", canon_root.to_string_lossy().as_ref())
            .env("FPM_TEST_LOCK_ENV_ID", env_id)
            .env("FPM_TEST_LOCK_MODE", "try_once")
            .output()
            .unwrap();
        assert_eq!(
            after_kill.status.code(),
            Some(0),
            "expected Child 3 to acquire lock after holder termination: stderr={}",
            String::from_utf8_lossy(&after_kill.stderr)
        );

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_health_1_and_2_empty_env_passes_integrity_and_reports_missing_optional_modules() {
        let Some(host_py) = first_ready_host_python() else {
            return;
        };

        let base = fresh_temp_dir("fpm_health_empty");
        let managed_root = base.join("python_envs");
        let created = create_environment_from_interpreter_in_root(
            &managed_root,
            &host_py,
            Some("default"),
        )
        .unwrap();

        // Read-only listing on newly created empty environment
        let listed = list_environment_packages_in_root(&managed_root, &created.env_id).unwrap();
        assert_eq!(listed.environment_status, EnvironmentStatus::Valid);
        assert!(listed.environment_healthy);
        assert_eq!(listed.package_health, PackageHealthStatus::Healthy);
        assert!(!listed.package_operation_incomplete);
        assert!(!listed.requires_verification);
        assert!(listed.environment_ready);
        assert_eq!(listed.modules.len(), 11);
        assert!(listed
            .modules
            .iter()
            .all(|m| m.state == ModuleInstallState::Missing && !m.installed && !m.import_ok));
        assert_eq!(listed.groups.len(), 4);
        assert!(listed.groups.iter().all(|g| !g.functional && !g.package_mappings_verified));

        // Explicit verification pass on empty environment keeps environment healthy with Missing modules
        let verified = verify_environment_packages_in_root(&managed_root, &created.env_id).unwrap();
        assert_eq!(verified.environment_status, EnvironmentStatus::Valid);
        assert!(verified.environment_healthy);
        assert_eq!(verified.package_health, PackageHealthStatus::Healthy);
        assert!(!verified.package_operation_incomplete);
        assert!(!verified.requires_verification);
        assert!(verified.environment_ready);
        assert!(verified.failed_modules.is_empty());
        assert!(verified
            .modules
            .iter()
            .all(|m| m.state == ModuleInstallState::Missing));

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_health_3_4_and_5_independent_group_readiness_and_distinct_module_states() {
        // Test 5 (part A): Incompatible vs Missing distinction on 32-bit runtime
        let torch_32 = classify_module_probe(
            resolve_allowlisted_module("torch").unwrap(),
            None,
            Some(32),
        );
        let pil_32 = classify_module_probe(
            resolve_allowlisted_module("pil").unwrap(),
            Some(&ModuleProbeStatus {
                id: "pil".to_string(),
                import_name: "PIL".to_string(),
                pip_name: "pillow".to_string(),
                display_name: "Pillow (PIL)".to_string(),
                installed: false,
                import_ok: false,
                installed_version: None,
                error: Some("ModuleNotFoundError: No module named 'PIL'".to_string()),
            }),
            Some(32),
        );
        assert_eq!(torch_32.state, ModuleInstallState::Incompatible);
        assert_eq!(pil_32.state, ModuleInstallState::Missing);

        let Some(host_py) = first_ready_host_python() else {
            return;
        };

        let base = fresh_temp_dir("fpm_health_groups");
        let managed_root = base.join("python_envs");
        let wheel_dir = base.join("wheels");

        let created = create_environment_from_interpreter_in_root(
            &managed_root,
            &host_py,
            Some("colour"),
        )
        .unwrap();

        // Build all 3 wheels for 'colour' group (cv2, numpy, pil)
        write_synthetic_wheel(&wheel_dir, "opencv-python", "cv2", "0.0.1", "__version__ = '0.0.1'\n");
        write_synthetic_wheel(&wheel_dir, "numpy", "numpy", "0.0.1", "__version__ = '0.0.1'\n");
        write_synthetic_wheel(&wheel_dir, "pillow", "PIL", "0.0.1", "__version__ = '0.0.1'\n");

        let colour_grp = resolve_allowlisted_group("colour").unwrap();
        let colour_specs = resolve_group_module_specs("colour").unwrap();
        let grp_res = install_targets_core(
            &managed_root,
            &created.env_id,
            "install_group",
            Some(colour_grp),
            colour_specs,
            PipExecOptions {
                source: PipSource::OfflineWheelDir(&wheel_dir),
                timeout: Duration::from_secs(60),
                ensurepip_timeout: Duration::from_secs(60),
                require_ssl_for_online: false,
            },
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(grp_res.outcome, OperationOutcome::Succeeded);
        assert!(grp_res.environment_healthy);
        assert!(grp_res.environment_ready);

        // Only 'colour' becomes functional; unrelated groups remain non-functional,
        // and missing modules in unrelated groups do not invalidate 'colour' or environment health.
        let overview = verify_environment_packages_in_root(&managed_root, &created.env_id).unwrap();
        assert!(overview.environment_healthy);
        assert_eq!(overview.package_health, PackageHealthStatus::Healthy);
        assert!(overview.environment_ready);

        let colour_status = overview.groups.iter().find(|g| g.id == "colour").unwrap();
        assert!(colour_status.functional);
        assert!(!colour_status.package_mappings_verified);
        assert!(!colour_status.verification_note.is_empty());
        for other_id in ["captions", "bgremove", "imagen"] {
            let other = overview.groups.iter().find(|g| g.id == other_id).unwrap();
            assert!(!other.functional, "unrelated group '{}' should not be functional", other_id);
        }
        assert_eq!(
            overview.modules.iter().find(|m| m.id == "whisper").unwrap().state,
            ModuleInstallState::Missing
        );

        // Test 5 (part B): Install broken moviepy wheel -> ImportFailed distinct from Missing
        write_synthetic_wheel(
            &wheel_dir,
            "moviepy",
            "moviepy",
            "0.0.1",
            "raise RuntimeError('broken moviepy import')\n",
        );
        let moviepy_res = install_targets_core(
            &managed_root,
            &created.env_id,
            "install_module",
            None,
            vec![resolve_allowlisted_module("moviepy").unwrap()],
            PipExecOptions {
                source: PipSource::OfflineWheelDir(&wheel_dir),
                timeout: Duration::from_secs(60),
                ensurepip_timeout: Duration::from_secs(60),
                require_ssl_for_online: false,
            },
            None,
            None,
            None,
        )
        .unwrap();
        assert!(!moviepy_res.all_succeeded);
        assert!(moviepy_res.environment_healthy);

        let after_broken = verify_environment_packages_in_root(&managed_root, &created.env_id).unwrap();
        // Environment integrity remains healthy; 'colour' remains functional; moviepy is ImportFailed
        assert!(after_broken.environment_healthy);
        assert_eq!(after_broken.package_health, PackageHealthStatus::PartialFailure);
        assert!(after_broken.groups.iter().find(|g| g.id == "colour").unwrap().functional);
        assert!(!after_broken.groups.iter().find(|g| g.id == "captions").unwrap().functional);
        let moviepy_mod = after_broken.modules.iter().find(|m| m.id == "moviepy").unwrap();
        assert_eq!(moviepy_mod.state, ModuleInstallState::ImportFailed);
        assert!(moviepy_mod.installed);
        assert!(!moviepy_mod.import_ok);

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_health_6_interrupted_install_requires_verification_then_recovers_healthy_env() {
        let Some(host_py) = first_ready_host_python() else {
            return;
        };

        let base = fresh_temp_dir("fpm_health_interrupt");
        let managed_root = base.join("python_envs");
        let wheel_dir = base.join("wheels");
        write_synthetic_wheel(&wheel_dir, "opencv-python", "cv2", "0.0.1", "__version__ = '0.0.1'\n");
        write_synthetic_wheel(&wheel_dir, "numpy", "numpy", "0.0.1", "__version__ = '0.0.1'\n");
        write_synthetic_wheel(&wheel_dir, "pillow", "PIL", "0.0.1", "__version__ = '0.0.1'\n");

        let created = create_environment_from_interpreter_in_root(
            &managed_root,
            &host_py,
            Some("colour"),
        )
        .unwrap();

        // Install 'colour' cleanly first so unrelated installed packages exist
        let colour_grp = resolve_allowlisted_group("colour").unwrap();
        let colour_specs = resolve_group_module_specs("colour").unwrap();
        let ok_res = install_targets_core(
            &managed_root,
            &created.env_id,
            "install_group",
            Some(colour_grp),
            colour_specs,
            PipExecOptions {
                source: PipSource::OfflineWheelDir(&wheel_dir),
                timeout: Duration::from_secs(60),
                ensurepip_timeout: Duration::from_secs(60),
                require_ssl_for_online: false,
            },
            None,
            None,
            None,
        )
        .unwrap();
        assert!(ok_res.all_succeeded);

        // Now cancel an install of 'whisper' (captions)
        let cancel_flag = AtomicBool::new(true);
        let cancel_res = install_targets_core(
            &managed_root,
            &created.env_id,
            "install_module",
            None,
            vec![resolve_allowlisted_module("whisper").unwrap()],
            PipExecOptions {
                source: PipSource::OfflineWheelDir(&wheel_dir),
                timeout: Duration::from_secs(60),
                ensurepip_timeout: Duration::from_secs(60),
                require_ssl_for_online: false,
            },
            Some(&cancel_flag),
            None,
            None,
        )
        .unwrap();
        assert_eq!(cancel_res.outcome, OperationOutcome::Cancelled);
        assert!(cancel_res.requires_verification);
        assert!(cancel_res.package_operation_incomplete);
        assert!(cancel_res.environment_healthy);

        // Before verification: package_operation_incomplete=true, requires_verification=true,
        // feature readiness is suppressed, yet environment integrity is valid and 'numpy'/'pil'/'cv2' are NOT deleted
        let before_verify = list_environment_packages_in_root(&managed_root, &created.env_id).unwrap();
        assert!(before_verify.environment_healthy);
        assert!(before_verify.requires_verification);
        assert!(before_verify.package_operation_incomplete);
        assert_eq!(before_verify.package_health, PackageHealthStatus::VerificationRequired);
        assert!(!before_verify.environment_ready);
        assert!(before_verify.groups.iter().all(|g| !g.functional));
        assert_eq!(
            before_verify.modules.iter().find(|m| m.id == "numpy").unwrap().state,
            ModuleInstallState::Installed
        );

        // Verification pass establishes valid environment health, restores 'colour' readiness,
        // and reports missing optional modules as Missing (not failures).
        let after_verify = verify_environment_packages_in_root(&managed_root, &created.env_id).unwrap();
        assert!(after_verify.environment_healthy);
        assert!(!after_verify.requires_verification);
        assert!(!after_verify.package_operation_incomplete);
        assert_eq!(after_verify.package_health, PackageHealthStatus::Healthy);
        assert!(after_verify.environment_ready);
        assert!(after_verify.groups.iter().find(|g| g.id == "colour").unwrap().functional);
        assert_eq!(
            after_verify.modules.iter().find(|m| m.id == "whisper").unwrap().state,
            ModuleInstallState::Missing
        );

        // Separate environment integrity failure check during verification:
        // remove Scripts\python.exe -> verify reports environment_healthy=false without probing modules
        fs::remove_file(PathBuf::from(&created.environment_path).join("Scripts").join("python.exe")).unwrap();
        let damaged_verify = verify_environment_packages_in_root(&managed_root, &created.env_id).unwrap();
        assert_eq!(damaged_verify.environment_status, EnvironmentStatus::Damaged);
        assert!(!damaged_verify.environment_healthy);
        assert_eq!(damaged_verify.package_health, PackageHealthStatus::EnvironmentInvalid);
        assert!(!damaged_verify.environment_ready);

        let _ = remove_dir_no_follow(&base);
    }
}

use crate::addons;
use crate::cep_deploy::{self, DuplicateCepGroup, QuarantineEntrySummary};
use crate::panels::{self, CepExtensionInfo, CsxsDebugEntry, ScannedRootInfo};
use crate::permissions;
use crate::python_environment::{self, EnvironmentStatus};
use crate::python_manager;
use crate::python_packages::{self, EnvironmentPackagesOverview, ModuleInstallState, PackageHealthStatus};
use crate::storage;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

const MAX_LOG_FILES_INSPECTED: usize = 20;
const MAX_LOG_READ_BYTES: u64 = 64 * 1024;
const MAX_ERROR_LINES_PER_LOG: usize = 8;

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticItem {
    pub id: String,
    pub title: String,
    /// Strictly distinguishes factual defects ("issue") from optional/advisory guidance
    /// ("recommendation") and verified states ("ok").
    pub kind: String,
    pub category: String,
    pub detail: String,
    pub recommended_action: Option<String>,
    pub fixable: bool,
    pub fix_action: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PythonInterpreterInfo {
    pub version: String,
    pub executable: String,
    pub on_path: bool,
    pub has_pip: bool,
    pub has_ssl: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CepLogFileSummary {
    pub filename: String,
    pub size_bytes: u64,
    pub modified_unix: u64,
    pub truncated: bool,
    pub error_lines: Vec<String>,
    pub unreadable_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CepLogsInspection {
    pub logs_dir: Option<String>,
    pub exists: bool,
    pub is_reparse_point: bool,
    pub total_files: usize,
    pub inspected_files: Vec<CepLogFileSummary>,
    pub total_error_lines: usize,
    pub flex_log_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemediationPreviewItem {
    pub step_id: String,
    pub action: String,
    pub title: String,
    pub target: String,
    pub detail: String,
    pub requires_manual_selection: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemediationBatchPlan {
    pub steps: Vec<RemediationPreviewItem>,
    pub auto_fixable_count: usize,
    pub manual_choice_count: usize,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RemediationActionRequest {
    EnableCsxsDebug,
    QuarantineDuplicate {
        bundle_id: String,
        target_path: String,
    },
    RollbackManagedCep {
        product_id: String,
        install_dir_name: String,
        scope: String,
    },
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct RemediationStepResult {
    pub step_id: String,
    pub action: String,
    pub target: String,
    /// "succeeded" | "failed" | "skipped"
    pub status: String,
    pub detail: String,
    pub verified_resolved: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RemediationBatchResult {
    pub confirmed: bool,
    pub steps: Vec<RemediationStepResult>,
    pub pre_issue_count: usize,
    pub post_issue_count: usize,
    pub all_verified: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PythonFeatureReadinessState {
    Ready,
    Missing,
    VersionMismatch,
    EnvironmentUnavailable,
    MappingUnverified,
    InspectionFailed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PythonFeatureModuleReadiness {
    pub id: String,
    pub import_name: String,
    pub pip_name: String,
    pub display_name: String,
    pub requires_64bit: bool,
    pub readiness: PythonFeatureReadinessState,
    pub installed: bool,
    pub import_ok: bool,
    pub installed_version: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PythonFeatureGroupReadiness {
    pub id: String,
    pub label: String,
    pub description: String,
    pub package_mappings_verified: bool,
    pub verification_note: String,
    pub readiness: PythonFeatureReadinessState,
    pub functional: bool,
    pub ready_module_count: usize,
    pub total_module_count: usize,
    pub module_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PythonFeatureReadinessReport {
    pub env_id: Option<String>,
    pub environment_path: Option<String>,
    pub environment_status: Option<String>,
    pub env_readiness: PythonFeatureReadinessState,
    pub package_health: Option<String>,
    pub requires_verification: bool,
    pub any_mappings_verified: bool,
    pub summary: String,
    pub inspection_error: Option<String>,
    pub modules: Vec<PythonFeatureModuleReadiness>,
    pub groups: Vec<PythonFeatureGroupReadiness>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticsSnapshot {
    pub checks: Vec<DiagnosticItem>,
    pub interpreters: Vec<PythonInterpreterInfo>,
    pub csxs_keys: Vec<CsxsDebugEntry>,
    pub cep_logs_dir: Option<String>,
    pub cep_log_count: usize,
    pub adobe_cep_present: bool,
    pub issue_count: usize,
    pub recommendation_count: usize,
    pub scanned_roots: Vec<ScannedRootInfo>,
    pub duplicate_groups: Vec<DuplicateCepGroup>,
    pub quarantined_ceps: Vec<QuarantineEntrySummary>,
    pub cep_logs_inspection: CepLogsInspection,
    pub remediation_plan: RemediationBatchPlan,
    pub python_feature_readiness: PythonFeatureReadinessReport,
}

pub fn is_valid_python_binary_name(file_name: &str) -> bool {
    let lower = file_name.trim().to_ascii_lowercase();
    if lower == "python.exe" || lower == "python3.exe" {
        return true;
    }
    if let Some(rest) = lower.strip_prefix("python3.") {
        if let Some(minor) = rest.strip_suffix(".exe") {
            return !minor.is_empty() && minor.chars().all(|c| c.is_ascii_digit());
        }
    }
    false
}

pub fn validate_python_executable_path(raw_path: &str) -> Result<PathBuf, String> {
    let local = storage::validate_windows_local_path(raw_path)?;
    let meta = fs::symlink_metadata(&local)
        .map_err(|_| format!("Python executable does not exist on disk: {}", local.display()))?;
    if meta.file_type().is_symlink() {
        return Err("Symbolic links are not allowed for Python executable paths.".to_string());
    }
    if !meta.is_file() {
        return Err(format!(
            "Python executable path is not a regular file: {}",
            local.display()
        ));
    }

    let raw_canon = fs::canonicalize(&local)
        .map_err(|e| format!("Failed canonicalizing Python path {}: {}", local.display(), e))?;
    let canon = storage::strip_verbatim_disk_prefix(&raw_canon)?;
    if !canon.is_file() {
        return Err(format!(
            "Canonical Python path is not a regular file: {}",
            canon.display()
        ));
    }

    let norm = canon.to_string_lossy().to_ascii_lowercase();
    if norm.contains("\\windowsapps\\python") {
        return Err("Microsoft Store Python redirector stub is not a usable Python runtime.".to_string());
    }

    let fname = canon
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Python executable path has no filename.".to_string())?;
    if !is_valid_python_binary_name(fname) {
        return Err(format!(
            "Rejected non-Python executable '{}': expected python.exe or python3[.x].exe.",
            fname
        ));
    }

    Ok(canon)
}

fn push_candidate(seen: &mut HashSet<String>, list: &mut Vec<PathBuf>, p: PathBuf) {
    let raw = p.to_string_lossy().to_string();
    let Ok(canon) = validate_python_executable_path(&raw) else {
        return;
    };
    let norm = canon.to_string_lossy().to_lowercase();
    if seen.insert(norm) {
        list.push(canon);
    }
}

fn probe_python_executable(exe: &Path, path_set: &HashSet<String>) -> Option<PythonInterpreterInfo> {
    let exe_str = exe.to_string_lossy().to_string();
    let canon = validate_python_executable_path(&exe_str).ok()?;
    let out = Command::new(&canon)
        .args([
            "-I",
            "-c",
            "import sys, importlib.util; print(sys.version.split()[0]); print(int(importlib.util.find_spec('pip') is not None)); print(int(importlib.util.find_spec('ssl') is not None))",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut lines = stdout.lines().map(str::trim);
    let version = lines.next()?.to_string();
    if version.is_empty() {
        return None;
    }
    let has_pip = lines.next().unwrap_or("0") == "1";
    let has_ssl = lines.next().unwrap_or("0") == "1";
    let canon_str = canon.to_string_lossy().to_string();
    let on_path = path_set.contains(&canon_str.to_lowercase());

    Some(PythonInterpreterInfo {
        version,
        executable: canon_str,
        on_path,
        has_pip,
        has_ssl,
    })
}

fn is_cwd_hijack_risk(candidate: &Path) -> bool {
    let Ok(cwd) = std::env::current_dir() else {
        return false;
    };
    let Some(parent) = candidate.parent() else {
        return false;
    };
    let cwd_norm = storage::strip_verbatim_disk_prefix(&cwd)
        .unwrap_or(cwd)
        .to_string_lossy()
        .to_ascii_lowercase();
    let parent_norm = parent.to_string_lossy().to_ascii_lowercase();
    if parent_norm != cwd_norm {
        return false;
    }
    let path_env = std::env::var_os("PATH").unwrap_or_default();
    !std::env::split_paths(&path_env).any(|p| {
        p.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .eq_ignore_ascii_case(cwd_norm.trim_end_matches(['\\', '/']))
    })
}

pub fn discover_python_interpreters() -> Vec<PythonInterpreterInfo> {
    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    let mut path_set = HashSet::new();

    if let Ok(where_exe) = storage::resolve_system_executable("where") {
        if let Ok(out) = Command::new(where_exe).arg("python").output() {
            if out.status.success() {
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    let p = PathBuf::from(line.trim());
                    if let Ok(canon) = validate_python_executable_path(&p.to_string_lossy()) {
                        if is_cwd_hijack_risk(&canon) {
                            continue;
                        }
                        path_set.insert(canon.to_string_lossy().to_lowercase());
                        push_candidate(&mut seen, &mut candidates, canon);
                    }
                }
            }
        }
    }

    let py_launcher = storage::resolve_system_executable("py").ok().or_else(|| {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|d| d.join("Programs").join("Python").join("Launcher").join("py.exe"))
            .filter(|p| p.is_file())
    });
    if let Some(py_exe) = py_launcher {
        if let Ok(out) = Command::new(py_exe).arg("-0p").output() {
            if out.status.success() {
                for line in String::from_utf8_lossy(&out.stdout).lines() {
                    // Lines look like: "-V:3.12 *        C:\Python312\python.exe"
                    if let Some(idx) = line.to_lowercase().find(":\\") {
                        let start = idx.saturating_sub(1);
                        let p = PathBuf::from(line[start..].trim());
                        push_candidate(&mut seen, &mut candidates, p);
                    }
                }
            }
        }
    }

    if let Some(local_app) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        let base = local_app.join("Programs").join("Python");
        if let Ok(entries) = fs::read_dir(&base) {
            for entry in entries.flatten() {
                let py = entry.path().join("python.exe");
                push_candidate(&mut seen, &mut candidates, py);
            }
        }
    }

    let mut infos = Vec::new();
    for exe in candidates.into_iter().take(8) {
        if let Some(info) = probe_python_executable(&exe, &path_set) {
            infos.push(info);
        }
    }
    infos
}

pub fn analyze_cep_state(
    panels: &[CepExtensionInfo],
    csxs_keys: &[CsxsDebugEntry],
    cep_debug_pref: bool,
) -> Vec<DiagnosticItem> {
    analyze_cep_state_detailed(panels, &[], &[], csxs_keys, cep_debug_pref)
}

pub fn analyze_cep_state_detailed(
    panels: &[CepExtensionInfo],
    scanned_roots: &[ScannedRootInfo],
    quarantined: &[QuarantineEntrySummary],
    csxs_keys: &[CsxsDebugEntry],
    cep_debug_pref: bool,
) -> Vec<DiagnosticItem> {
    let mut checks = Vec::new();

    // 1. CSXS PlayerDebugMode registry state
    let reg_enabled = csxs_keys.iter().any(|k| k.enabled);
    if reg_enabled {
        let enabled_versions: Vec<String> = csxs_keys
            .iter()
            .filter(|k| k.enabled)
            .map(|k| {
                if k.version.starts_with("CSXS.") {
                    k.version.clone()
                } else {
                    format!("CSXS.{}", k.version)
                }
            })
            .collect();
        checks.push(DiagnosticItem {
            id: "cep_debug_registry".to_string(),
            title: "Adobe CSXS PlayerDebugMode Registry".to_string(),
            kind: "ok".to_string(),
            category: "adobe-cep".to_string(),
            detail: format!(
                "PlayerDebugMode=1 is active in HKCU for {}.",
                enabled_versions.join(", ")
            ),
            recommended_action: None,
            fixable: false,
            fix_action: None,
        });
    } else {
        checks.push(DiagnosticItem {
            id: "cep_debug_registry".to_string(),
            title: "Adobe CSXS PlayerDebugMode Registry".to_string(),
            kind: "recommendation".to_string(),
            category: "adobe-cep".to_string(),
            detail: format!(
                "No HKCU\\Software\\Adobe\\CSXS.9..14 PlayerDebugMode=1 value detected (Settings preference is {}). Unsigned local CEP development panels require PlayerDebugMode=1.",
                if cep_debug_pref { "On" } else { "Off" }
            ),
            recommended_action: Some(
                "Enable HKCU CSXS.9–14 PlayerDebugMode with explicit confirmation.".to_string(),
            ),
            fixable: true,
            fix_action: Some("enable_csxs_debug".to_string()),
        });
    }

    // 2. CEP Root directory readability, writability & reparse safety
    if !scanned_roots.is_empty() {
        let mut root_issues = Vec::new();
        let mut readonly_shared = Vec::new();
        for r in scanned_roots {
            if r.is_reparse_point {
                root_issues.push(format!("{} ({} is a Windows reparse point/junction)", r.scope, r.path));
            } else if let Some(err) = &r.error {
                root_issues.push(format!("{} ({})", r.scope, err));
            } else if r.exists && !r.writable && r.scope == "shared" {
                readonly_shared.push(r.path.clone());
            } else if r.exists && !r.writable && r.scope == "user" {
                root_issues.push(format!("User CEP root is not writable ({})", r.path));
            }
        }
        if !root_issues.is_empty() {
            checks.push(DiagnosticItem {
                id: "cep_roots".to_string(),
                title: "CEP Extension Roots".to_string(),
                kind: "issue".to_string(),
                category: "adobe-cep".to_string(),
                detail: format!("CEP root anomaly: {}.", root_issues.join("; ")),
                recommended_action: Some(
                    "Replace any junction/reparse root or fix folder access before mutating extensions."
                        .to_string(),
                ),
                fixable: false,
                fix_action: None,
            });
        } else if !readonly_shared.is_empty() {
            checks.push(DiagnosticItem {
                id: "cep_roots".to_string(),
                title: "CEP Extension Roots".to_string(),
                kind: "recommendation".to_string(),
                category: "adobe-cep".to_string(),
                detail: format!(
                    "Shared CEP root exists read-only ({}). Standard deployments use User CEP; modifying shared extensions requires Permissions UAC elevation.",
                    readonly_shared.join(", ")
                ),
                recommended_action: Some(
                    "Use User CEP scope by default, or grant ACL in Permissions when needed."
                        .to_string(),
                ),
                fixable: false,
                fix_action: None,
            });
        } else {
            checks.push(DiagnosticItem {
                id: "cep_roots".to_string(),
                title: "CEP Extension Roots".to_string(),
                kind: "ok".to_string(),
                category: "adobe-cep".to_string(),
                detail: "Inspected User and Shared CEP roots cleanly without reparse-point anomalies."
                    .to_string(),
                recommended_action: None,
                fixable: false,
                fix_action: None,
            });
        }
    }

    // 3. Reparse-point extension folders
    let reparse_panels: Vec<String> = panels
        .iter()
        .filter(|p| p.is_reparse_point)
        .map(|p| format!("{} [{}] ({})", p.folder_name, p.scope, p.install_path))
        .collect();
    if !reparse_panels.is_empty() {
        checks.push(DiagnosticItem {
            id: "cep_reparse_points".to_string(),
            title: "Reparse-Point CEP Folders".to_string(),
            kind: "issue".to_string(),
            category: "adobe-cep".to_string(),
            detail: format!(
                "Skipped Windows symlink/junction CEP folder(s): {}.",
                reparse_panels.join("; ")
            ),
            recommended_action: Some(
                "Remove or replace directory junctions manually in Explorer/Shell; automated tools refuse reparse targets."
                    .to_string(),
            ),
            fixable: false,
            fix_action: None,
        });
    }

    // 4. Duplicate bundle IDs across active (non-backup, non-reparse) CEP folders
    let dup_groups = cep_deploy::find_duplicate_cep_groups(panels, scanned_roots);
    let active_panels: Vec<&CepExtensionInfo> = panels
        .iter()
        .filter(|p| !p.is_backup && !p.is_reparse_point)
        .collect();
    let fallback_dups: Vec<String> = if scanned_roots.is_empty() {
        let mut by_bundle: HashMap<String, usize> = HashMap::new();
        for p in &active_panels {
            *by_bundle.entry(p.bundle_id.to_lowercase()).or_insert(0) += 1;
        }
        by_bundle
            .into_iter()
            .filter(|(_, c)| *c > 1)
            .map(|(bid, c)| format!("{} ({} copies)", bid, c))
            .collect()
    } else {
        Vec::new()
    };

    if !dup_groups.is_empty() || !fallback_dups.is_empty() {
        let summary = if !dup_groups.is_empty() {
            dup_groups
                .iter()
                .map(|g| {
                    let desc: Vec<String> = g
                        .copies
                        .iter()
                        .map(|c| format!("[{}] v{} ({})", c.scope, c.version, c.folder_name))
                        .collect();
                    format!("{} -> {}", g.bundle_id, desc.join(" vs "))
                })
                .collect::<Vec<String>>()
                .join("; ")
        } else {
            fallback_dups.join(", ")
        };
        checks.push(DiagnosticItem {
            id: "cep_duplicates".to_string(),
            title: "Duplicate CEP Bundle IDs".to_string(),
            kind: "issue".to_string(),
            category: "adobe-cep".to_string(),
            detail: format!(
                "Conflicting non-backup copies share the same ExtensionBundleId: {}.",
                summary
            ),
            recommended_action: Some(
                "Select which copy to move into recoverable quarantine; unmanaged folders are never auto-deleted."
                    .to_string(),
            ),
            fixable: true,
            fix_action: Some("resolve_duplicates".to_string()),
        });
    } else {
        checks.push(DiagnosticItem {
            id: "cep_duplicates".to_string(),
            title: "Duplicate CEP Bundle IDs".to_string(),
            kind: "ok".to_string(),
            category: "adobe-cep".to_string(),
            detail: if active_panels.is_empty() {
                "No duplicate CEP bundle IDs (0 CEP extensions present).".to_string()
            } else {
                "All detected non-backup CEP extension folders have unique ExtensionBundleId values."
                    .to_string()
            },
            recommended_action: None,
            fixable: false,
            fix_action: None,
        });
    }

    // 5. Manifest, MainPath entry, & RequiredRuntime CSXS checks
    let mut malformed = Vec::new();
    let mut missing_entry = Vec::new();
    let mut missing_csxs_runtime = Vec::new();

    for p in &active_panels {
        if let Some(err) = &p.manifest_error {
            malformed.push(format!("{} ({})", p.folder_name, err));
        } else if !p.has_manifest {
            malformed.push(format!("{} (missing CSXS/manifest.xml)", p.folder_name));
        } else {
            if !p.has_client_index {
                let target_desc = p
                    .main_path
                    .as_deref()
                    .unwrap_or("client/index.html");
                missing_entry.push(format!("{} ({})", p.folder_name, target_desc));
            }
            if p.csxs_required_runtime.is_none() {
                missing_csxs_runtime.push(p.folder_name.clone());
            }
        }
    }

    if !malformed.is_empty() || !missing_entry.is_empty() {
        let mut parts = Vec::new();
        if !malformed.is_empty() {
            parts.push(format!("Manifest issues: {}", malformed.join("; ")));
        }
        if !missing_entry.is_empty() {
            parts.push(format!(
                "Missing entry file: {}",
                missing_entry.join(", ")
            ));
        }
        checks.push(DiagnosticItem {
            id: "cep_integrity".to_string(),
            title: "CEP Extension Bundle Integrity".to_string(),
            kind: "issue".to_string(),
            category: "adobe-cep".to_string(),
            detail: parts.join(" · "),
            recommended_action: Some(
                "Verify CSXS/manifest.xml, <MainPath>, and entry HTML files, or roll back/redeploy affected managed panels."
                    .to_string(),
            ),
            fixable: active_panels.iter().any(|p| p.rollback_available && (p.manifest_error.is_some() || !p.has_client_index)),
            fix_action: if active_panels.iter().any(|p| p.rollback_available && (p.manifest_error.is_some() || !p.has_client_index)) {
                Some("rollback_managed_cep".to_string())
            } else {
                None
            },
        });
    } else {
        checks.push(DiagnosticItem {
            id: "cep_integrity".to_string(),
            title: "CEP Extension Bundle Integrity".to_string(),
            kind: "ok".to_string(),
            category: "adobe-cep".to_string(),
            detail: if active_panels.is_empty() {
                "No broken CEP extension manifests detected (no extensions installed).".to_string()
            } else {
                "Detected CEP extensions have valid CSXS/manifest.xml and entry HTML files."
                    .to_string()
            },
            recommended_action: None,
            fixable: false,
            fix_action: None,
        });
    }

    if !missing_csxs_runtime.is_empty() {
        checks.push(DiagnosticItem {
            id: "cep_runtime_metadata".to_string(),
            title: "CSXS RequiredRuntime Metadata".to_string(),
            kind: "recommendation".to_string(),
            category: "adobe-cep".to_string(),
            detail: format!(
                "Extension(s) missing explicit <RequiredRuntime Name=\"CSXS\"> declaration in manifest.xml: {}.",
                missing_csxs_runtime.join(", ")
            ),
            recommended_action: Some(
                "Informational: third-party or minimal manifests may omit RequiredRuntime; confirm target Adobe host version compatibility."
                    .to_string(),
            ),
            fixable: false,
            fix_action: None,
        });
    }

    // 6. Managed .fpm_receipt.json integrity classification (never mark tampered/untrusted/wrong_device/unverified as verified!)
    let mut receipt_issues = Vec::new();
    let mut verified_count = 0usize;
    let mut local_ok_count = 0usize;
    let mut unverified_count = 0usize;
    let mut rollback_ready_for_bad = false;

    for p in &active_panels {
        match p.receipt_status.as_str() {
            "tampered" => {
                receipt_issues.push(format!("{} [tampered: {}]", p.folder_name, p.receipt_note));
                if p.rollback_available {
                    rollback_ready_for_bad = true;
                }
            }
            "wrong_device" => {
                receipt_issues.push(format!("{} [wrong_device: {}]", p.folder_name, p.receipt_note));
            }
            "untrusted_signature" => {
                receipt_issues.push(format!(
                    "{} [untrusted_signature: {}]",
                    p.folder_name, p.receipt_note
                ));
            }
            "verified" => verified_count += 1,
            "local_integrity_ok" => local_ok_count += 1,
            _ => unverified_count += 1,
        }
    }

    if !receipt_issues.is_empty() {
        checks.push(DiagnosticItem {
            id: "cep_receipts".to_string(),
            title: "Managed CEP Installation Receipts".to_string(),
            kind: "issue".to_string(),
            category: "adobe-cep".to_string(),
            detail: format!(
                "Receipt verification failed for: {}. (Note: proprietary secure_core.bin is unverified/not used; clean-room .fpm_receipt.json checked.)",
                receipt_issues.join("; ")
            ),
            recommended_action: Some(if rollback_ready_for_bad {
                "Restore a clean rollback snapshot or redeploy/re-verify the affected extension."
                    .to_string()
            } else {
                "Inspect altered files or redeploy from a trusted package."
                    .to_string()
            }),
            fixable: rollback_ready_for_bad,
            fix_action: if rollback_ready_for_bad {
                Some("rollback_managed_cep".to_string())
            } else {
                None
            },
        });
    } else if active_panels.is_empty() {
        checks.push(DiagnosticItem {
            id: "cep_receipts".to_string(),
            title: "Managed CEP Installation Receipts".to_string(),
            kind: "ok".to_string(),
            category: "adobe-cep".to_string(),
            detail: "No installed CEP extensions to verify (.fpm_receipt.json checks active).".to_string(),
            recommended_action: None,
            fixable: false,
            fix_action: None,
        });
    } else {
        let receipt_kind = if verified_count == 0 && local_ok_count == 0 && unverified_count > 0 {
            "recommendation"
        } else {
            "ok"
        };
        checks.push(DiagnosticItem {
            id: "cep_receipts".to_string(),
            title: "Managed CEP Installation Receipts".to_string(),
            kind: receipt_kind.to_string(),
            category: "adobe-cep".to_string(),
            detail: format!(
                "{} server-signed verified, {} local-integrity-only, {} unmanaged/unverified (preserved untouched; secure_core.bin not used).",
                verified_count, local_ok_count, unverified_count
            ),
            recommended_action: if receipt_kind == "recommendation" {
                Some("Unmanaged Adobe/third-party folders remain untouched without .fpm_receipt.json.".to_string())
            } else {
                None
            },
            fixable: false,
            fix_action: None,
        });
    }

    // 7. Available quarantine backups & rollback snapshots
    let rollback_panels: Vec<String> = active_panels
        .iter()
        .filter(|p| p.rollback_available)
        .map(|p| p.folder_name.clone())
        .collect();
    if !quarantined.is_empty() || !rollback_panels.is_empty() {
        let intact_q = quarantined.iter().filter(|q| q.integrity_ok).count();
        let bad_q = quarantined.len().saturating_sub(intact_q);
        checks.push(DiagnosticItem {
            id: "cep_quarantine_backups".to_string(),
            title: "Quarantine Backups & Rollback Snapshots".to_string(),
            kind: if bad_q > 0 { "issue" } else { "recommendation" }.to_string(),
            category: "adobe-cep".to_string(),
            detail: format!(
                "{} quarantined duplicate folder(s) ({} integrity-verified, {} failed hash check); {} managed rollback snapshot(s) ready.",
                quarantined.len(),
                intact_q,
                bad_q,
                rollback_panels.len()
            ),
            recommended_action: Some(
                "Review quarantined duplicates below to restore cleanly or inspect tampered backups."
                    .to_string(),
            ),
            fixable: false,
            fix_action: Some("review_quarantine".to_string()),
        });
    }

    checks
}

pub fn analyze_python_state(
    interpreters: &[PythonInterpreterInfo],
    active_python_path: Option<&str>,
) -> DiagnosticItem {
    if let Some(selected) = active_python_path.map(str::trim).filter(|s| !s.is_empty()) {
        match validate_python_executable_path(selected) {
        Err(err) => {
            return DiagnosticItem {
                id: "python_runtime".to_string(),
                title: "Python 3 Runtime".to_string(),
                kind: "issue".to_string(),
                category: "python".to_string(),
                detail: format!(
                    "Configured active Python path is invalid or missing ({}): {}",
                    selected, err
                ),
                recommended_action: Some(
                    "Select a detected Python interpreter below or reset to system default."
                        .to_string(),
                ),
                fixable: false,
                fix_action: None,
            };
        }
        Ok(canon) => {
            let canon_str = canon.to_string_lossy();
            if !interpreters
                .iter()
                .any(|i| i.executable.eq_ignore_ascii_case(&canon_str))
            {
                return DiagnosticItem {
                    id: "python_runtime".to_string(),
                    title: "Python 3 Runtime".to_string(),
                    kind: "issue".to_string(),
                    category: "python".to_string(),
                    detail: format!(
                        "Configured active Python path is not among verified local Python 3 interpreters: {}",
                        canon_str
                    ),
                    recommended_action: Some(
                        "Select a detected Python interpreter below or reset to system default."
                            .to_string(),
                    ),
                    fixable: false,
                    fix_action: None,
                };
            }
        }
    }
    }

    if interpreters.is_empty() {
        DiagnosticItem {
            id: "python_runtime".to_string(),
            title: "Python 3 Runtime".to_string(),
            kind: "recommendation".to_string(),
            category: "python".to_string(),
            detail: "No local Python 3 interpreter detected via PATH, py.exe launcher, or %LOCALAPPDATA%\\Programs\\Python.".to_string(),
            recommended_action: Some(
                "Install Python 3 only if you intend to run local Python-based tools.".to_string(),
            ),
            fixable: false,
            fix_action: None,
        }
    } else {
        let active = active_python_path
            .and_then(|sel| validate_python_executable_path(sel).ok())
            .and_then(|canon| {
                let s = canon.to_string_lossy();
                interpreters
                    .iter()
                    .find(|i| i.executable.eq_ignore_ascii_case(&s))
            })
            .unwrap_or(&interpreters[0]);
        let missing_pip = if active.has_pip { "" } else { " (pip module not found)" };
        DiagnosticItem {
            id: "python_runtime".to_string(),
            title: "Python 3 Runtime".to_string(),
            kind: if active.has_pip { "ok" } else { "recommendation" }.to_string(),
            category: "python".to_string(),
            detail: format!(
                "Detected {} interpreter(s). Using Python {} at {}{}.",
                interpreters.len(),
                active.version,
                active.executable,
                missing_pip
            ),
            recommended_action: if active.has_pip {
                None
            } else {
                Some("Select a Python build with pip installed if package tooling is needed.".to_string())
            },
            fixable: false,
            fix_action: None,
        }
    }
}

pub fn default_adobe_cep_logs_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|d| d.join("Adobe").join("CEP").join("logs"))
}

pub fn inspect_cep_logs_dir(dir_override: Option<&Path>) -> CepLogsInspection {
    let flex_log_note = "Inspected standard Adobe CEP logs directory read-only; proprietary flex.log crash signatures and secure_core.bin remain unverified evidence gaps.".to_string();
    let target = match dir_override {
        Some(p) => Some(p.to_path_buf()),
        None => default_adobe_cep_logs_dir(),
    };

    let Some(dir) = target else {
        return CepLogsInspection {
            logs_dir: None,
            exists: false,
            is_reparse_point: false,
            total_files: 0,
            inspected_files: Vec::new(),
            total_error_lines: 0,
            flex_log_note,
        };
    };

    let dir_str = dir.to_string_lossy().to_string();
    let Ok(dir_meta) = fs::symlink_metadata(&dir) else {
        return CepLogsInspection {
            logs_dir: Some(dir_str),
            exists: false,
            is_reparse_point: false,
            total_files: 0,
            inspected_files: Vec::new(),
            total_error_lines: 0,
            flex_log_note,
        };
    };

    if panels::is_metadata_reparse_point(&dir_meta) {
        return CepLogsInspection {
            logs_dir: Some(dir_str),
            exists: true,
            is_reparse_point: true,
            total_files: 0,
            inspected_files: Vec::new(),
            total_error_lines: 0,
            flex_log_note,
        };
    }

    if !dir_meta.is_dir() {
        return CepLogsInspection {
            logs_dir: Some(dir_str),
            exists: false,
            is_reparse_point: false,
            total_files: 0,
            inspected_files: Vec::new(),
            total_error_lines: 0,
            flex_log_note,
        };
    }

    let Ok(entries) = fs::read_dir(&dir) else {
        return CepLogsInspection {
            logs_dir: Some(dir_str),
            exists: true,
            is_reparse_point: false,
            total_files: 0,
            inspected_files: Vec::new(),
            total_error_lines: 0,
            flex_log_note,
        };
    };

    let mut candidates: Vec<(PathBuf, String, u64, u64, bool)> = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        let fname = entry.file_name().to_string_lossy().to_string();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if panels::is_metadata_reparse_point(&meta) {
            candidates.push((p, fname, 0, 0, true));
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let mod_unix = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        candidates.push((p, fname, meta.len(), mod_unix, false));
    }

    let total_files = candidates.len();
    candidates.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.1.cmp(&b.1)));

    let mut inspected_files = Vec::new();
    let mut total_error_lines = 0usize;

    for (p, fname, size_bytes, modified_unix, is_reparse) in
        candidates.into_iter().take(MAX_LOG_FILES_INSPECTED)
    {
        if is_reparse {
            inspected_files.push(CepLogFileSummary {
                filename: fname,
                size_bytes: 0,
                modified_unix,
                truncated: false,
                error_lines: Vec::new(),
                unreadable_reason: Some("Skipped symlink/reparse log entry for safety.".to_string()),
            });
            continue;
        }

        let mut file = match fs::File::open(&p) {
            Ok(f) => f,
            Err(err) => {
                inspected_files.push(CepLogFileSummary {
                    filename: fname,
                    size_bytes,
                    modified_unix,
                    truncated: false,
                    error_lines: Vec::new(),
                    unreadable_reason: Some(format!("Unreadable log file: {}", err)),
                });
                continue;
            }
        };

        let mut truncated = false;
        if size_bytes > MAX_LOG_READ_BYTES {
            let start = size_bytes.saturating_sub(MAX_LOG_READ_BYTES);
            let _ = file.seek(SeekFrom::Start(start));
            truncated = true;
        }

        let mut buf = Vec::new();
        let mut limited = file.take(MAX_LOG_READ_BYTES);
        if let Err(err) = limited.read_to_end(&mut buf) {
            inspected_files.push(CepLogFileSummary {
                filename: fname,
                size_bytes,
                modified_unix,
                truncated,
                error_lines: Vec::new(),
                unreadable_reason: Some(format!("Failed reading bounded log tail: {}", err)),
            });
            continue;
        }

        let text = String::from_utf8_lossy(&buf);
        let mut error_lines = Vec::new();
        for line in text.lines() {
            let clean_line: String = line
                .chars()
                .filter(|c| !c.is_control() || *c == '\t')
                .take(220)
                .collect();
            let upper = clean_line.to_ascii_uppercase();
            if upper.contains("ERROR")
                || upper.contains("FAIL")
                || upper.contains("EXCEPTION")
                || upper.contains("CRITICAL")
            {
                if error_lines.len() < MAX_ERROR_LINES_PER_LOG {
                    error_lines.push(clean_line);
                }
                total_error_lines += 1;
            }
        }

        inspected_files.push(CepLogFileSummary {
            filename: fname,
            size_bytes,
            modified_unix,
            truncated,
            error_lines,
            unreadable_reason: None,
        });
    }

    CepLogsInspection {
        logs_dir: Some(dir_str),
        exists: true,
        is_reparse_point: false,
        total_files,
        inspected_files,
        total_error_lines,
        flex_log_note,
    }
}

pub fn build_cep_remediation_plan(
    panels: &[CepExtensionInfo],
    scanned_roots: &[ScannedRootInfo],
    csxs_keys: &[CsxsDebugEntry],
) -> RemediationBatchPlan {
    let mut steps = Vec::new();

    if !csxs_keys.iter().any(|k| k.enabled) {
        steps.push(RemediationPreviewItem {
            step_id: "step_enable_csxs_debug".to_string(),
            action: "enable_csxs_debug".to_string(),
            title: "Enable HKCU CSXS.9–14 PlayerDebugMode=1".to_string(),
            target: "HKCU\\Software\\Adobe\\CSXS.9..14".to_string(),
            detail: "Writes PlayerDebugMode=\"1\" (REG_SZ) for current user only so unsigned CEP extensions can load.".to_string(),
            requires_manual_selection: false,
        });
    }

    for p in panels.iter().filter(|p| !p.is_backup && !p.is_reparse_point) {
        let needs_rollback = p.rollback_available
            && (p.receipt_status == "tampered"
                || p.manifest_error.is_some()
                || !p.has_client_index);
        if needs_rollback {
            if let Some(prod_id) = &p.receipt_product_id {
                steps.push(RemediationPreviewItem {
                    step_id: format!("step_rollback_{}", prod_id),
                    action: "rollback_managed_cep".to_string(),
                    title: format!("Roll back '{}' to prior snapshot", p.name),
                    target: p.install_path.clone(),
                    detail: format!(
                        "Restores verified prior snapshot for '{}' ({} scope).",
                        prod_id, p.scope
                    ),
                    requires_manual_selection: false,
                });
            }
        }
    }

    let dup_groups = cep_deploy::find_duplicate_cep_groups(panels, scanned_roots);
    for grp in &dup_groups {
        steps.push(RemediationPreviewItem {
            step_id: format!("step_dup_{}", grp.bundle_id),
            action: "resolve_duplicates".to_string(),
            title: format!("Quarantine duplicate copy of '{}'", grp.bundle_id),
            target: grp
                .copies
                .iter()
                .map(|c| format!("[{}] {}", c.scope, c.install_path))
                .collect::<Vec<String>>()
                .join(" | "),
            detail: "Requires explicit user selection of which exact duplicate copy to move to recoverable quarantine.".to_string(),
            requires_manual_selection: true,
        });
    }

    let auto_fixable_count = steps.iter().filter(|s| !s.requires_manual_selection).count();
    let manual_choice_count = steps.iter().filter(|s| s.requires_manual_selection).count();
    let summary = if steps.is_empty() {
        "No automated or guided CEP remediation steps currently required.".to_string()
    } else {
        format!(
            "{} confirmed remediation step(s) available ({} automated on confirm, {} requiring explicit target choice).",
            steps.len(),
            auto_fixable_count,
            manual_choice_count
        )
    };

    RemediationBatchPlan {
        steps,
        auto_fixable_count,
        manual_choice_count,
        summary,
    }
}

pub fn execute_cep_remediation_plan<FDebug, FQuarantine, FRollback, FScan>(
    requests: &[RemediationActionRequest],
    confirmed: bool,
    apply_csxs_debug: FDebug,
    quarantine_copy: FQuarantine,
    rollback_managed: FRollback,
    rescan: FScan,
) -> Result<RemediationBatchResult, String>
where
    FDebug: Fn() -> Result<Vec<CsxsDebugEntry>, String>,
    FQuarantine: Fn(&str) -> Result<cep_deploy::QuarantineActionResult, String>,
    FRollback: Fn(&str, &str, &str) -> Result<cep_deploy::CepDeployResult, String>,
    FScan: Fn() -> (Vec<CepExtensionInfo>, Vec<ScannedRootInfo>, Vec<CsxsDebugEntry>),
{
    if !confirmed {
        return Err("Explicit user confirmation is required before executing any remediation plan.".to_string());
    }

    let (init_panels, init_roots, init_csxs) = rescan();
    let pre_checks = analyze_cep_state_detailed(&init_panels, &init_roots, &[], &init_csxs, true);
    let pre_issue_count = pre_checks.iter().filter(|c| c.kind == "issue").count();

    let mut step_results = Vec::new();
    let mut current_panels = init_panels;
    let mut current_roots = init_roots;
    let mut current_csxs = init_csxs;

    for (idx, req) in requests.iter().enumerate() {
        match req {
            RemediationActionRequest::EnableCsxsDebug => {
                if current_csxs.iter().any(|k| k.enabled) {
                    step_results.push(RemediationStepResult {
                        step_id: format!("step_{}_csxs", idx),
                        action: "enable_csxs_debug".to_string(),
                        target: "HKCU\\Software\\Adobe\\CSXS.9..14".to_string(),
                        status: "skipped".to_string(),
                        detail: "CSXS PlayerDebugMode is already enabled.".to_string(),
                        verified_resolved: true,
                    });
                    continue;
                }
                match apply_csxs_debug() {
                    Ok(_) => {
                        let (p, r, c) = rescan();
                        current_panels = p;
                        current_roots = r;
                        current_csxs = c;
                        let resolved = current_csxs.iter().any(|k| k.enabled);
                        step_results.push(RemediationStepResult {
                            step_id: format!("step_{}_csxs", idx),
                            action: "enable_csxs_debug".to_string(),
                            target: "HKCU\\Software\\Adobe\\CSXS.9..14".to_string(),
                            status: if resolved { "succeeded" } else { "failed" }.to_string(),
                            detail: if resolved {
                                "Applied PlayerDebugMode=1 and verified via post-repair registry re-scan."
                                    .to_string()
                            } else {
                                "Registry call returned Ok but post-repair verification did not observe PlayerDebugMode=1."
                                    .to_string()
                            },
                            verified_resolved: resolved,
                        });
                    }
                    Err(err) => {
                        step_results.push(RemediationStepResult {
                            step_id: format!("step_{}_csxs", idx),
                            action: "enable_csxs_debug".to_string(),
                            target: "HKCU\\Software\\Adobe\\CSXS.9..14".to_string(),
                            status: "failed".to_string(),
                            detail: err,
                            verified_resolved: false,
                        });
                    }
                }
            }
            RemediationActionRequest::QuarantineDuplicate {
                bundle_id,
                target_path,
            } => {
                if target_path.trim().is_empty() {
                    step_results.push(RemediationStepResult {
                        step_id: format!("step_{}_dup", idx),
                        action: "resolve_duplicates".to_string(),
                        target: bundle_id.clone(),
                        status: "skipped".to_string(),
                        detail: "Skipped: exact duplicate folder path must be chosen by the user."
                            .to_string(),
                        verified_resolved: false,
                    });
                    continue;
                }
                match quarantine_copy(target_path) {
                    Ok(qres) => {
                        let (p, r, c) = rescan();
                        current_panels = p;
                        current_roots = r;
                        current_csxs = c;
                        let remaining_dups =
                            cep_deploy::find_duplicate_cep_groups(&current_panels, &current_roots);
                        let still_dup = remaining_dups
                            .iter()
                            .any(|g| g.bundle_id.eq_ignore_ascii_case(bundle_id));
                        let resolved = !still_dup && !Path::new(target_path).exists();
                        step_results.push(RemediationStepResult {
                            step_id: format!("step_{}_dup", idx),
                            action: "resolve_duplicates".to_string(),
                            target: target_path.clone(),
                            status: "succeeded".to_string(),
                            detail: format!(
                                "Quarantined '{}' ({} files backed up); post-scan duplicates resolved={}.",
                                qres.quarantine_id, qres.file_count, resolved
                            ),
                            verified_resolved: resolved,
                        });
                    }
                    Err(err) => {
                        step_results.push(RemediationStepResult {
                            step_id: format!("step_{}_dup", idx),
                            action: "resolve_duplicates".to_string(),
                            target: target_path.clone(),
                            status: "failed".to_string(),
                            detail: err,
                            verified_resolved: false,
                        });
                    }
                }
            }
            RemediationActionRequest::RollbackManagedCep {
                product_id,
                install_dir_name,
                scope,
            } => match rollback_managed(product_id, install_dir_name, scope) {
                Ok(rb) => {
                    let (p, r, c) = rescan();
                    current_panels = p;
                    current_roots = r;
                    current_csxs = c;
                    let panel_ok = current_panels.iter().any(|pan| {
                        pan.receipt_product_id.as_deref() == Some(product_id.as_str())
                            && (pan.receipt_status == "verified"
                                || pan.receipt_status == "local_integrity_ok")
                            && pan.manifest_error.is_none()
                            && pan.has_client_index
                    });
                    step_results.push(RemediationStepResult {
                        step_id: format!("step_{}_rb", idx),
                        action: "rollback_managed_cep".to_string(),
                        target: rb.install_path,
                        status: if panel_ok { "succeeded" } else { "failed" }.to_string(),
                        detail: if panel_ok {
                            format!(
                                "Rolled back '{}' to v{} and verified receipt on re-scan.",
                                rb.product_id, rb.version
                            )
                        } else {
                            "Rollback executed but post-repair receipt/manifest verification still failed."
                                .to_string()
                        },
                        verified_resolved: panel_ok,
                    });
                }
                Err(err) => {
                    step_results.push(RemediationStepResult {
                        step_id: format!("step_{}_rb", idx),
                        action: "rollback_managed_cep".to_string(),
                        target: product_id.clone(),
                        status: "failed".to_string(),
                        detail: err,
                        verified_resolved: false,
                    });
                }
            },
        }
    }

    let post_checks =
        analyze_cep_state_detailed(&current_panels, &current_roots, &[], &current_csxs, true);
    let post_issue_count = post_checks.iter().filter(|c| c.kind == "issue").count();
    let all_verified = step_results.iter().all(|s| s.verified_resolved && s.status != "failed");

    Ok(RemediationBatchResult {
        confirmed: true,
        steps: step_results,
        pre_issue_count,
        post_issue_count,
        all_verified,
    })
}

fn environment_status_slug(st: EnvironmentStatus) -> &'static str {
    match st {
        EnvironmentStatus::Valid => "valid",
        EnvironmentStatus::Incomplete => "incomplete",
        EnvironmentStatus::Damaged => "damaged",
        EnvironmentStatus::Untrusted => "untrusted",
    }
}

fn package_health_slug(st: PackageHealthStatus) -> &'static str {
    match st {
        PackageHealthStatus::Healthy => "healthy",
        PackageHealthStatus::VerificationRequired => "verification_required",
        PackageHealthStatus::PartialFailure => "partial_failure",
        PackageHealthStatus::EnvironmentInvalid => "environment_invalid",
    }
}

pub fn analyze_python_feature_readiness_from_overview(
    env_id: Option<&str>,
    env_path: Option<&str>,
    env_status: Option<&str>,
    overview_res: Result<Option<EnvironmentPackagesOverview>, String>,
) -> PythonFeatureReadinessReport {
    let catalog_modules = python_manager::list_feature_modules();
    let catalog_groups = python_manager::list_feature_groups();
    let any_mappings_verified = catalog_groups.iter().any(|g| g.package_mappings_verified);

    match overview_res {
        Err(err) => {
            let modules = catalog_modules
                .iter()
                .map(|m| PythonFeatureModuleReadiness {
                    id: m.id.to_string(),
                    import_name: m.import_name.to_string(),
                    pip_name: m.pip_name.to_string(),
                    display_name: m.display_name.to_string(),
                    requires_64bit: m.requires_64bit,
                    readiness: PythonFeatureReadinessState::InspectionFailed,
                    installed: false,
                    import_ok: false,
                    installed_version: None,
                    note: Some(err.clone()),
                })
                .collect();
            let groups = catalog_groups
                .iter()
                .map(|g| PythonFeatureGroupReadiness {
                    id: g.id.to_string(),
                    label: g.label.to_string(),
                    description: g.description.to_string(),
                    package_mappings_verified: g.package_mappings_verified,
                    verification_note: g.verification_note.to_string(),
                    readiness: if g.package_mappings_verified {
                        PythonFeatureReadinessState::InspectionFailed
                    } else {
                        PythonFeatureReadinessState::MappingUnverified
                    },
                    functional: false,
                    ready_module_count: 0,
                    total_module_count: g.module_ids.len(),
                    module_ids: g.module_ids.iter().map(|s| (*s).to_string()).collect(),
                })
                .collect();
            PythonFeatureReadinessReport {
                env_id: env_id.map(str::to_string),
                environment_path: env_path.map(str::to_string),
                environment_status: env_status.map(str::to_string),
                env_readiness: PythonFeatureReadinessState::InspectionFailed,
                package_health: None,
                requires_verification: false,
                any_mappings_verified,
                summary: format!("Managed Python environment inspection failed: {}", err),
                inspection_error: Some(err),
                modules,
                groups,
            }
        }
        Ok(None) => {
            let modules = catalog_modules
                .iter()
                .map(|m| PythonFeatureModuleReadiness {
                    id: m.id.to_string(),
                    import_name: m.import_name.to_string(),
                    pip_name: m.pip_name.to_string(),
                    display_name: m.display_name.to_string(),
                    requires_64bit: m.requires_64bit,
                    readiness: PythonFeatureReadinessState::EnvironmentUnavailable,
                    installed: false,
                    import_ok: false,
                    installed_version: None,
                    note: Some("No valid managed Python environment is available to inspect.".to_string()),
                })
                .collect();
            let groups = catalog_groups
                .iter()
                .map(|g| PythonFeatureGroupReadiness {
                    id: g.id.to_string(),
                    label: g.label.to_string(),
                    description: g.description.to_string(),
                    package_mappings_verified: g.package_mappings_verified,
                    verification_note: g.verification_note.to_string(),
                    readiness: if g.package_mappings_verified {
                        PythonFeatureReadinessState::EnvironmentUnavailable
                    } else {
                        PythonFeatureReadinessState::MappingUnverified
                    },
                    functional: false,
                    ready_module_count: 0,
                    total_module_count: g.module_ids.len(),
                    module_ids: g.module_ids.iter().map(|s| (*s).to_string()).collect(),
                })
                .collect();
            let summary = match env_status {
                Some(st) => format!(
                    "Managed Python environment '{}' is unavailable for inspection (status: {}).",
                    env_id.unwrap_or("default"),
                    st
                ),
                None => "No valid managed Python virtual environment exists yet; feature modules are unavailable until created and verified in Add-ons.".to_string(),
            };
            PythonFeatureReadinessReport {
                env_id: env_id.map(str::to_string),
                environment_path: env_path.map(str::to_string),
                environment_status: env_status.map(str::to_string),
                env_readiness: PythonFeatureReadinessState::EnvironmentUnavailable,
                package_health: None,
                requires_verification: false,
                any_mappings_verified,
                summary,
                inspection_error: None,
                modules,
                groups,
            }
        }
        Ok(Some(overview)) => {
            let needs_verify = overview.requires_verification || overview.package_operation_incomplete;
            let env_readiness = if !overview.environment_healthy {
                PythonFeatureReadinessState::EnvironmentUnavailable
            } else if needs_verify || overview.package_health == PackageHealthStatus::PartialFailure {
                PythonFeatureReadinessState::InspectionFailed
            } else {
                PythonFeatureReadinessState::Ready
            };

            let modules: Vec<PythonFeatureModuleReadiness> = catalog_modules
                .iter()
                .map(|spec| {
                    let found = overview.modules.iter().find(|m| m.id == spec.id);
                    match found {
                        None => PythonFeatureModuleReadiness {
                            id: spec.id.to_string(),
                            import_name: spec.import_name.to_string(),
                            pip_name: spec.pip_name.to_string(),
                            display_name: spec.display_name.to_string(),
                            requires_64bit: spec.requires_64bit,
                            readiness: PythonFeatureReadinessState::InspectionFailed,
                            installed: false,
                            import_ok: false,
                            installed_version: None,
                            note: Some("Module probe result missing from environment overview.".to_string()),
                        },
                        Some(m) => {
                            let (readiness, note) = if !overview.environment_healthy {
                                (
                                    PythonFeatureReadinessState::EnvironmentUnavailable,
                                    Some("Managed environment failed integrity verification.".to_string()),
                                )
                            } else {
                                match m.state {
                                    ModuleInstallState::Installed => {
                                        if needs_verify {
                                            (
                                                PythonFeatureReadinessState::InspectionFailed,
                                                Some("Previous package operation did not complete cleanly; verify packages in Add-ons.".to_string()),
                                            )
                                        } else {
                                            (PythonFeatureReadinessState::Ready, m.conflict_note.clone())
                                        }
                                    }
                                    ModuleInstallState::Missing => (
                                        PythonFeatureReadinessState::Missing,
                                        m.heavy_download_note.clone().or_else(|| m.conflict_note.clone()),
                                    ),
                                    ModuleInstallState::Incompatible => (
                                        PythonFeatureReadinessState::VersionMismatch,
                                        m.error.clone().or_else(|| Some("Runtime architecture or version incompatibility.".to_string())),
                                    ),
                                    ModuleInstallState::ImportFailed => (
                                        PythonFeatureReadinessState::InspectionFailed,
                                        m.error.clone().or_else(|| Some("Installed package failed isolated import check.".to_string())),
                                    ),
                                }
                            };
                            PythonFeatureModuleReadiness {
                                id: m.id.clone(),
                                import_name: m.import_name.clone(),
                                pip_name: m.pip_name.clone(),
                                display_name: m.display_name.clone(),
                                requires_64bit: m.requires_64bit,
                                readiness,
                                installed: m.installed,
                                import_ok: m.import_ok,
                                installed_version: m.installed_version.clone(),
                                note,
                            }
                        }
                    }
                })
                .collect();

            let groups: Vec<PythonFeatureGroupReadiness> = catalog_groups
                .iter()
                .map(|g| {
                    let grp_ov = overview.groups.iter().find(|og| og.id == g.id);
                    let verified = grp_ov
                        .map(|og| og.package_mappings_verified)
                        .unwrap_or(g.package_mappings_verified);
                    let verification_note = grp_ov
                        .map(|og| og.verification_note.clone())
                        .unwrap_or_else(|| g.verification_note.to_string());
                    let grp_mods: Vec<&PythonFeatureModuleReadiness> = g
                        .module_ids
                        .iter()
                        .filter_map(|mid| modules.iter().find(|m| m.id == *mid))
                        .collect();
                    let ready_count = grp_mods
                        .iter()
                        .filter(|m| m.readiness == PythonFeatureReadinessState::Ready)
                        .count();
                    let readiness = if !verified {
                        PythonFeatureReadinessState::MappingUnverified
                    } else if !overview.environment_healthy {
                        PythonFeatureReadinessState::EnvironmentUnavailable
                    } else if needs_verify
                        || grp_mods
                            .iter()
                            .any(|m| m.readiness == PythonFeatureReadinessState::InspectionFailed)
                    {
                        PythonFeatureReadinessState::InspectionFailed
                    } else if grp_mods
                        .iter()
                        .any(|m| m.readiness == PythonFeatureReadinessState::VersionMismatch)
                    {
                        PythonFeatureReadinessState::VersionMismatch
                    } else if grp_mods
                        .iter()
                        .any(|m| m.readiness == PythonFeatureReadinessState::Missing)
                    {
                        PythonFeatureReadinessState::Missing
                    } else {
                        PythonFeatureReadinessState::Ready
                    };

                    PythonFeatureGroupReadiness {
                        id: g.id.to_string(),
                        label: g.label.to_string(),
                        description: g.description.to_string(),
                        package_mappings_verified: verified,
                        verification_note,
                        readiness,
                        functional: verified && readiness == PythonFeatureReadinessState::Ready,
                        ready_module_count: ready_count,
                        total_module_count: g.module_ids.len(),
                        module_ids: g.module_ids.iter().map(|s| (*s).to_string()).collect(),
                    }
                })
                .collect();

            let ready_total = modules
                .iter()
                .filter(|m| m.readiness == PythonFeatureReadinessState::Ready)
                .count();
            let verified_groups = groups.iter().filter(|g| g.package_mappings_verified).count();
            let summary = format!(
                "Managed env '{}': {}/{} feature modules imported in isolated probe; {}/{} feature group mappings verified.",
                overview.env_id,
                ready_total,
                modules.len(),
                verified_groups,
                groups.len()
            );

            PythonFeatureReadinessReport {
                env_id: Some(overview.env_id.clone()),
                environment_path: Some(overview.environment_path.clone()),
                environment_status: Some(environment_status_slug(overview.environment_status).to_string()),
                env_readiness,
                package_health: Some(package_health_slug(overview.package_health).to_string()),
                requires_verification: needs_verify,
                any_mappings_verified: groups.iter().any(|g| g.package_mappings_verified),
                summary,
                inspection_error: overview.issues.first().cloned(),
                modules,
                groups,
            }
        }
    }
}

pub fn analyze_python_feature_readiness_in_root(
    envs_root: Option<&Path>,
) -> PythonFeatureReadinessReport {
    let Some(root) = envs_root else {
        return analyze_python_feature_readiness_from_overview(None, None, None, Ok(None));
    };
    let envs = match python_environment::list_environments_in_root(root) {
        Ok(list) => list,
        Err(err) => {
            return analyze_python_feature_readiness_from_overview(None, None, None, Err(err));
        }
    };
    if envs.is_empty() {
        return analyze_python_feature_readiness_from_overview(None, None, None, Ok(None));
    }

    let valid_env = envs
        .iter()
        .find(|e| e.status == EnvironmentStatus::Valid && e.env_id == "default")
        .or_else(|| envs.iter().find(|e| e.status == EnvironmentStatus::Valid));

    let Some(chosen) = valid_env else {
        let first = &envs[0];
        return analyze_python_feature_readiness_from_overview(
            Some(&first.env_id),
            Some(&first.environment_path),
            Some(environment_status_slug(first.status)),
            Ok(None),
        );
    };

    let ov_res = python_packages::list_environment_packages_in_root(root, &chosen.env_id).map(Some);
    analyze_python_feature_readiness_from_overview(
        Some(&chosen.env_id),
        Some(&chosen.environment_path),
        Some(environment_status_slug(chosen.status)),
        ov_res,
    )
}

pub fn run_read_only_diagnostics_with_context(
    cep_debug_pref: bool,
    active_python_path: Option<&str>,
    stt_models_dir: &str,
    local_data_dir: Option<&Path>,
    current_device_hash: Option<&str>,
    custom_public_key_b64: Option<&str>,
) -> DiagnosticsSnapshot {
    let managed_envs_root = python_environment::default_managed_envs_root().ok();
    run_read_only_diagnostics_with_roots(
        cep_debug_pref,
        active_python_path,
        stt_models_dir,
        local_data_dir,
        current_device_hash,
        custom_public_key_b64,
        managed_envs_root.as_deref(),
    )
}

pub fn run_read_only_diagnostics_with_roots(
    cep_debug_pref: bool,
    active_python_path: Option<&str>,
    stt_models_dir: &str,
    local_data_dir: Option<&Path>,
    current_device_hash: Option<&str>,
    custom_public_key_b64: Option<&str>,
    managed_envs_root: Option<&Path>,
) -> DiagnosticsSnapshot {
    let scan = panels::scan_system_panels_with_receipts(
        local_data_dir,
        current_device_hash,
        custom_public_key_b64,
    );
    let adobe_cep_present = scan.scanned_roots.iter().any(|r| r.exists) || !scan.panels.is_empty();
    let quarantined_ceps = local_data_dir
        .map(cep_deploy::list_quarantined_ceps)
        .unwrap_or_default();
    let duplicate_groups = cep_deploy::find_duplicate_cep_groups(&scan.panels, &scan.scanned_roots);

    let mut checks = analyze_cep_state_detailed(
        &scan.panels,
        &scan.scanned_roots,
        &quarantined_ceps,
        &scan.cep_debug_keys,
        cep_debug_pref,
    );

    let interpreters = discover_python_interpreters();
    checks.push(analyze_python_state(&interpreters, active_python_path));

    let python_feature_readiness = analyze_python_feature_readiness_in_root(managed_envs_root);
    let has_failed_mod = python_feature_readiness.modules.iter().any(|m| {
        matches!(
            m.readiness,
            PythonFeatureReadinessState::InspectionFailed
                | PythonFeatureReadinessState::VersionMismatch
        )
    });
    let has_unhealthy_env = python_feature_readiness.env_id.is_some()
        && python_feature_readiness.env_readiness != PythonFeatureReadinessState::Ready;
    checks.push(DiagnosticItem {
        id: "python_feature_modules".to_string(),
        title: "Managed Python Feature-Module Readiness".to_string(),
        kind: if has_failed_mod || has_unhealthy_env {
            "issue"
        } else {
            "recommendation"
        }
        .to_string(),
        category: "python".to_string(),
        detail: python_feature_readiness.summary.clone(),
        recommended_action: Some(if has_failed_mod || has_unhealthy_env {
            "Open Add-ons -> Python & Runtimes to verify or repair your managed environment."
                .to_string()
        } else {
            "Clean-room module probes only; exact reference group PyPI pins remain unverified (MappingUnverified)."
                .to_string()
        }),
        fixable: false,
        fix_action: None,
    });

    let cep_logs_inspection = inspect_cep_logs_dir(None);
    let cep_logs_dir = cep_logs_inspection.logs_dir.clone().filter(|_| cep_logs_inspection.exists);
    let cep_log_count = cep_logs_inspection.total_files;

    checks.push(DiagnosticItem {
        id: "adobe_cep_footprint".to_string(),
        title: "Adobe CEP Environment & Logs".to_string(),
        kind: if cep_logs_inspection.is_reparse_point {
            "issue"
        } else if adobe_cep_present {
            "ok"
        } else {
            "recommendation"
        }
        .to_string(),
        category: "adobe-cep".to_string(),
        detail: if cep_logs_inspection.is_reparse_point {
            format!(
                "Skipped Adobe CEP logs directory because it is a reparse point/junction ({}).",
                cep_logs_inspection.logs_dir.as_deref().unwrap_or("unknown")
            )
        } else {
            match &cep_logs_dir {
                Some(dir) => format!(
                    "CEP directories {}; {} log file(s) ({} error/fail line(s) across last {} inspected) at {}. {}",
                    if adobe_cep_present { "present" } else { "absent" },
                    cep_log_count,
                    cep_logs_inspection.total_error_lines,
                    cep_logs_inspection.inspected_files.len(),
                    dir,
                    cep_logs_inspection.flex_log_note
                ),
                None => format!(
                    "CEP extension roots {}; no Adobe CEP logs folder found under %LOCALAPPDATA%\\Adobe\\CEP\\logs. {}",
                    if adobe_cep_present { "present" } else { "not created on this PC" },
                    cep_logs_inspection.flex_log_note
                ),
            }
        },
        recommended_action: None,
        fixable: false,
        fix_action: None,
    });

    let models_trimmed = stt_models_dir.trim();
    if models_trimmed.is_empty() {
        checks.push(DiagnosticItem {
            id: "models_dir_setting".to_string(),
            title: "Configured AI Models Folder".to_string(),
            kind: "recommendation".to_string(),
            category: "storage".to_string(),
            detail: "No custom STT/AI models folder configured; using app_local_data_dir/models fallback.".to_string(),
            recommended_action: Some(
                "Optional: configure an explicit directory in Settings if you store local AI models.".to_string(),
            ),
            fixable: false,
            fix_action: None,
        });
    } else {
        let p = Path::new(models_trimmed);
        checks.push(DiagnosticItem {
            id: "models_dir_setting".to_string(),
            title: "Configured AI Models Folder".to_string(),
            kind: if p.is_dir() { "ok" } else { "recommendation" }.to_string(),
            category: "storage".to_string(),
            detail: if p.is_dir() {
                format!("Configured folder exists on disk: {}", models_trimmed)
            } else {
                format!(
                    "Configured path is not created on disk yet: {}",
                    models_trimmed
                )
            },
            recommended_action: if p.is_dir() {
                None
            } else {
                Some("Create the directory from Add-ons -> Cache Directories or update path in Settings.".to_string())
            },
            fixable: false,
            fix_action: None,
        });
    }

    let remediation_plan =
        build_cep_remediation_plan(&scan.panels, &scan.scanned_roots, &scan.cep_debug_keys);
    let issue_count = checks.iter().filter(|c| c.kind == "issue").count();
    let recommendation_count = checks.iter().filter(|c| c.kind == "recommendation").count();

    DiagnosticsSnapshot {
        checks,
        interpreters,
        csxs_keys: scan.cep_debug_keys,
        cep_logs_dir,
        cep_log_count,
        adobe_cep_present,
        issue_count,
        recommendation_count,
        scanned_roots: scan.scanned_roots,
        duplicate_groups,
        quarantined_ceps,
        cep_logs_inspection,
        remediation_plan,
        python_feature_readiness,
    }
}

pub fn run_read_only_diagnostics(
    cep_debug_pref: bool,
    active_python_path: Option<&str>,
    stt_models_dir: &str,
) -> DiagnosticsSnapshot {
    run_read_only_diagnostics_with_context(
        cep_debug_pref,
        active_python_path,
        stt_models_dir,
        None,
        None,
        None,
    )
}

#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentInfo {
    pub app_name: String,
    pub app_version: String,
    pub mode: String,
    pub os: String,
    pub arch: String,
    pub windows_product_name: String,
    pub windows_display_version: String,
    pub windows_build: String,
    pub config_dir: String,
    pub packages_dir: String,
    pub cep_panel_count: usize,
    pub installed_package_count: usize,
    pub python_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticReportResult {
    pub path: String,
    pub size_bytes: usize,
    pub content: String,
}

pub fn read_windows_version_strings() -> (String, String, String) {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let sub = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    if let Ok(key) = hklm.open_subkey_with_flags(sub, KEY_READ) {
        let product = key
            .get_value::<String, _>("ProductName")
            .unwrap_or_else(|_| "Windows".to_string());
        let display = key
            .get_value::<String, _>("DisplayVersion")
            .unwrap_or_else(|_| "unknown".to_string());
        let build = key
            .get_value::<String, _>("CurrentBuild")
            .unwrap_or_else(|_| "unknown".to_string());
        (product, display, build)
    } else {
        (
            "Windows".to_string(),
            "unknown".to_string(),
            "unknown".to_string(),
        )
    }
}

pub fn collect_environment_info(
    config_dir: &Path,
    packages_dir: &Path,
    cep_panel_count: usize,
    python_count: usize,
) -> EnvironmentInfo {
    let (windows_product_name, windows_display_version, windows_build) =
        read_windows_version_strings();
    let installed_package_count = addons::list_installed_packages(packages_dir).len();

    EnvironmentInfo {
        app_name: "Flex Product Manager".to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        mode: "phase3b-local".to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        windows_product_name,
        windows_display_version,
        windows_build,
        config_dir: config_dir.to_string_lossy().to_string(),
        packages_dir: packages_dir.to_string_lossy().to_string(),
        cep_panel_count,
        installed_package_count,
        python_count,
    }
}

pub fn build_diagnostic_report_text(
    env_info: &EnvironmentInfo,
    diag: &DiagnosticsSnapshot,
    perm: &permissions::PermissionsSnapshot,
    panels_scan: &panels::PanelsScanResult,
    installed_pkgs: &[addons::InstalledPackageInfo],
    stt_models_dir: &str,
) -> String {
    let mut lines = Vec::new();
    lines.push("============================================================".to_string());
    lines.push("FLEX PRODUCT MANAGER - DIAGNOSTIC REPORT (CLEAN-ROOM LOCAL)".to_string());
    lines.push("============================================================".to_string());
    lines.push(format!(
        "App: {} v{} ({})",
        env_info.app_name, env_info.app_version, env_info.mode
    ));
    lines.push(format!(
        "OS: {} {} ({}, build {}, release {})",
        env_info.os,
        env_info.arch,
        env_info.windows_product_name,
        env_info.windows_build,
        env_info.windows_display_version
    ));
    lines.push(format!("Config Dir: {}", env_info.config_dir));
    lines.push(format!("Packages Dir: {}", env_info.packages_dir));
    lines.push(format!("STT Models Dir: {}", stt_models_dir));
    lines.push(String::new());

    lines.push(format!(
        "DIAGNOSTICS SUMMARY: {} issue(s), {} recommendation(s)",
        diag.issue_count, diag.recommendation_count
    ));
    for c in &diag.checks {
        lines.push(format!(
            "  - [{}] {} ({}): {}",
            c.kind.to_uppercase(),
            c.title,
            c.category,
            c.detail
        ));
    }
    lines.push(String::new());

    lines.push(format!(
        "ADOBE CEP EXTENSIONS ({} detected):",
        panels_scan.panels.len()
    ));
    for p in &panels_scan.panels {
        lines.push(format!(
            "  - {} [{}] v{} ({}) receipt={} reparse={} @ {}",
            p.name, p.scope, p.version, p.bundle_id, p.receipt_status, p.is_reparse_point, p.install_path
        ));
    }
    lines.push(String::new());

    if !diag.duplicate_groups.is_empty() {
        lines.push(format!(
            "DUPLICATE CEP BUNDLE GROUPS ({}):",
            diag.duplicate_groups.len()
        ));
        for grp in &diag.duplicate_groups {
            lines.push(format!("  - Bundle ID: {}", grp.bundle_id));
            for c in &grp.copies {
                lines.push(format!(
                    "      * [{}] v{} receipt={} writable={} @ {}",
                    c.scope, c.version, c.receipt_status, c.writable, c.install_path
                ));
            }
        }
        lines.push(String::new());
    }

    if !diag.quarantined_ceps.is_empty() {
        lines.push(format!(
            "QUARANTINED CEP BACKUPS ({}):",
            diag.quarantined_ceps.len()
        ));
        for q in &diag.quarantined_ceps {
            lines.push(format!(
                "  - {} [{}] v{} files={} integrity_ok={} @ {}",
                q.quarantine_id, q.bundle_id, q.version, q.file_count, q.integrity_ok, q.original_path
            ));
        }
        lines.push(String::new());
    }

    lines.push(format!(
        "ADOBE CEP LOGS INSPECTION (total={}, inspected={}):",
        diag.cep_logs_inspection.total_files,
        diag.cep_logs_inspection.inspected_files.len()
    ));
    lines.push(format!("  Note: {}", diag.cep_logs_inspection.flex_log_note));
    for lf in &diag.cep_logs_inspection.inspected_files {
        lines.push(format!(
            "  - {} ({} bytes, truncated={}, errors={})",
            lf.filename,
            lf.size_bytes,
            lf.truncated,
            lf.error_lines.len()
        ));
    }
    lines.push(String::new());

    lines.push(format!(
        "CSXS REGISTRY KEYS (PlayerDebugMode enabled={}):",
        panels_scan.cep_debug_enabled
    ));
    for k in &panels_scan.cep_debug_keys {
        lines.push(format!(
            "  - {} => {}",
            k.registry_path,
            k.value.as_deref().unwrap_or("(not set)")
        ));
    }
    lines.push(String::new());

    lines.push(format!(
        "LOCAL INSTALLED PACKAGES ({}):",
        installed_pkgs.len()
    ));
    for pkg in installed_pkgs {
        lines.push(format!(
            "  - {} ({}) v{} @ {}",
            pkg.name, pkg.id, pkg.version, pkg.install_path
        ));
    }
    lines.push(String::new());

    lines.push(format!(
        "PYTHON 3 INTERPRETERS ({}):",
        diag.interpreters.len()
    ));
    for py in &diag.interpreters {
        lines.push(format!(
            "  - Python {} (pip={}, ssl={}, PATH={}) @ {}",
            py.version, py.has_pip, py.has_ssl, py.on_path, py.executable
        ));
    }
    lines.push(String::new());

    lines.push(format!(
        "PYTHON FEATURE-MODULE READINESS ({:?}): {}",
        diag.python_feature_readiness.env_readiness, diag.python_feature_readiness.summary
    ));
    for grp in &diag.python_feature_readiness.groups {
        lines.push(format!(
            "  - Group {}: {:?} (verified={}, {}/{} modules ready)",
            grp.id,
            grp.readiness,
            grp.package_mappings_verified,
            grp.ready_module_count,
            grp.total_module_count
        ));
    }
    for m in &diag.python_feature_readiness.modules {
        lines.push(format!(
            "  - Module {} ({}): {:?} version={}",
            m.id,
            m.pip_name,
            m.readiness,
            m.installed_version.as_deref().unwrap_or("none")
        ));
    }
    lines.push(String::new());

    lines.push("DIRECTORY PERMISSION PROBES:".to_string());
    for f in &perm.folders {
        lines.push(format!(
            "  - {} [{}]: exists={}, writable={}, requires_elevation={} @ {}",
            f.label, f.scope, f.exists, f.writable, f.requires_elevation, f.path
        ));
    }

    sanitize_sensitive_report_content(&lines.join("\r\n"), None)
}

pub fn sanitize_sensitive_report_content(
    raw: &str,
    known_machine_guid: Option<&str>,
) -> String {
    let mut out = raw.to_string();

    // Redact known MachineGuid if ever supplied in tests/callers (case-insensitive exact match).
    if let Some(guid) = known_machine_guid.map(str::trim).filter(|g| g.len() >= 8) {
        let lower_out = out.to_ascii_lowercase();
        let lower_guid = guid.to_ascii_lowercase();
        if lower_out.contains(&lower_guid) {
            let mut rebuilt = String::with_capacity(out.len());
            let mut pos = 0usize;
            while let Some(idx) = lower_out[pos..].find(&lower_guid) {
                rebuilt.push_str(&out[pos..pos + idx]);
                rebuilt.push_str("[REDACTED-MACHINE-GUID]");
                pos += idx + lower_guid.len();
            }
            rebuilt.push_str(&out[pos..]);
            out = rebuilt;
        }
    }

    // Redact PEM private key blocks if present.
    while let Some(start) = out.find("-----BEGIN ") {
        if let Some(end_rel) = out[start..].find("-----END ") {
            let end_line_end = out[start + end_rel..]
                .find("-----")
                .and_then(|_| {
                    let after_marker = start + end_rel + 9;
                    out[after_marker..].find("-----").map(|x| after_marker + x + 5)
                })
                .unwrap_or(start + end_rel + 9);
            out.replace_range(start..end_line_end, "[REDACTED-PRIVATE-KEY]");
        } else {
            break;
        }
    }

    // Redact Bearer tokens and unmasked license keys line-by-line cleanly.
    let mut sanitized_lines = Vec::new();
    for line in out.lines() {
        let mut s = line.to_string();
        // Redact "Bearer <token>"
        let lower = s.to_ascii_lowercase();
        if let Some(b_idx) = lower.find("bearer ") {
            let tok_start = b_idx + 7;
            let tok_end = s[tok_start..]
                .find(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == '"')
                .map(|rel| tok_start + rel)
                .unwrap_or(s.len());
            if tok_end > tok_start {
                s.replace_range(tok_start..tok_end, "[REDACTED]");
            }
        }
        // Redact unmasked FLEX-XXXX-... license keys (leave FLEX-****-... intact)
        let mut search_from = 0usize;
        while let Some(rel) = s[search_from..].to_ascii_uppercase().find("FLEX-") {
            let start = search_from + rel;
            let key_end = s[start..]
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '*'))
                .map(|e| start + e)
                .unwrap_or(s.len());
            let token = &s[start..key_end];
            if token.len() >= 14 && !token.contains('*') {
                s.replace_range(start..key_end, "FLEX-[REDACTED-KEY]");
                search_from = start + "FLEX-[REDACTED-KEY]".len();
            } else {
                search_from = key_end;
            }
        }
        sanitized_lines.push(s);
    }

    sanitized_lines.join("\r\n")
}

pub fn write_diagnostic_report(
    config_dir: &Path,
    dest_path: Option<&Path>,
    content: &str,
) -> Result<DiagnosticReportResult, String> {
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let target = match dest_path {
        Some(p) => storage::validate_windows_local_path(&p.to_string_lossy())?,
        None => config_dir
            .join("reports")
            .join(format!("FlexManager_Diagnostic_Report_{}.txt", now)),
    };

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating reports dir {}: {}", parent.display(), e))?;
    }
    let clean = sanitize_sensitive_report_content(content, None);
    fs::write(&target, clean.as_bytes())
        .map_err(|e| format!("Failed writing diagnostic report {}: {}", target.display(), e))?;

    Ok(DiagnosticReportResult {
        path: target.to_string_lossy().to_string(),
        size_bytes: clean.len(),
        content: clean,
    })
}

pub fn resolve_user_desktop_dir() -> Result<PathBuf, String> {
    let profile = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .ok_or_else(|| "Unable to determine current user profile directory (USERPROFILE).".to_string())?;
    let desktop = profile.join("Desktop");
    let valid = storage::validate_windows_local_path(&desktop.to_string_lossy())?;
    Ok(valid)
}

pub fn write_desktop_diagnostic_report(
    desktop_dir_override: Option<&Path>,
    content: &str,
    confirmed: bool,
) -> Result<DiagnosticReportResult, String> {
    if !confirmed {
        return Err(
            "Explicit user confirmation is required before writing a diagnostic report to Desktop."
                .to_string(),
        );
    }

    let raw_dir = match desktop_dir_override {
        Some(p) => p.to_path_buf(),
        None => resolve_user_desktop_dir()?,
    };
    let validated_dir = storage::validate_windows_local_path(&raw_dir.to_string_lossy())?;
    let meta = fs::symlink_metadata(&validated_dir)
        .map_err(|_| format!("Desktop directory does not exist: {}", validated_dir.display()))?;
    if panels::is_metadata_reparse_point(&meta) || !meta.is_dir() {
        return Err("Refusing Desktop report export: Desktop directory is a reparse point or non-directory.".to_string());
    }
    let canon_dir = storage::canonicalize_existing_or_ancestor(&validated_dir)?;

    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let clean = sanitize_sensitive_report_content(content, None);

    let mut attempt = 0u32;
    loop {
        let filename = if attempt == 0 {
            format!("Flex_Support_Report_{}.txt", now)
        } else {
            format!("Flex_Support_Report_{}_{}.txt", now, attempt)
        };
        let candidate = canon_dir.join(&filename);
        if fs::symlink_metadata(&candidate).is_ok() {
            attempt += 1;
            if attempt > 100 {
                return Err("Too many report filename collisions on Desktop.".to_string());
            }
            continue;
        }
        use std::io::Write;
        match OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(mut f) => {
                f.write_all(clean.as_bytes()).map_err(|e| {
                    format!("Failed writing Desktop report {}: {}", candidate.display(), e)
                })?;
                return Ok(DiagnosticReportResult {
                    path: candidate.to_string_lossy().to_string(),
                    size_bytes: clean.len(),
                    content: clean,
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                attempt += 1;
                if attempt > 100 {
                    return Err("Too many report filename collisions on Desktop.".to_string());
                }
            }
            Err(e) => {
                return Err(format!(
                    "Failed creating Desktop report {}: {}",
                    candidate.display(),
                    e
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_issues_from_recommendations_on_cep_checks() {
        let sample_panels = vec![
            CepExtensionInfo {
                target_key: "user:a".to_string(),
                bundle_id: "com.dup.panel".to_string(),
                name: "Dup A".to_string(),
                version: "1.0.0".to_string(),
                hosts: vec!["After Effects".to_string()],
                scope: "user".to_string(),
                folder_name: "dup_a".to_string(),
                install_path: "C:\\cep\\dup_a".to_string(),
                is_flex: false,
                is_backup: false,
                is_reparse_point: false,
                has_manifest: true,
                has_client_index: false,
                csxs_required_runtime: None,
                main_path: None,
                manifest_error: None,
                receipt_status: "unverified".to_string(),
                receipt_note: "Test".to_string(),
                receipt_product_id: None,
                rollback_available: false,
            },
            CepExtensionInfo {
                target_key: "shared:b".to_string(),
                bundle_id: "com.dup.panel".to_string(),
                name: "Dup B".to_string(),
                version: "1.0.0".to_string(),
                hosts: vec!["After Effects".to_string()],
                scope: "shared".to_string(),
                folder_name: "dup_b".to_string(),
                install_path: "C:\\shared\\dup_b".to_string(),
                is_flex: false,
                is_backup: false,
                is_reparse_point: false,
                has_manifest: true,
                has_client_index: true,
                csxs_required_runtime: None,
                main_path: None,
                manifest_error: None,
                receipt_status: "unverified".to_string(),
                receipt_note: "Test".to_string(),
                receipt_product_id: None,
                rollback_available: false,
            },
        ];

        let csxs = vec![CsxsDebugEntry {
            version: "11".to_string(),
            registry_path: "HKCU\\Software\\Adobe\\CSXS.11".to_string(),
            value: None,
            enabled: false,
        }];

        let checks = analyze_cep_state(&sample_panels, &csxs, false);
        let debug = checks.iter().find(|c| c.id == "cep_debug_registry").unwrap();
        let dup = checks.iter().find(|c| c.id == "cep_duplicates").unwrap();
        let integrity = checks.iter().find(|c| c.id == "cep_integrity").unwrap();

        assert_eq!(debug.kind, "recommendation");
        assert_eq!(dup.kind, "issue");
        assert_eq!(integrity.kind, "issue");
    }

    #[test]
    fn broken_active_python_path_is_flagged_as_issue() {
        let item = analyze_python_state(&[], Some("C:\\nonexistent\\python.exe"));
        assert_eq!(item.kind, "issue");
    }

    #[test]
    fn writes_sanitized_diagnostic_report() {
        let base = std::env::temp_dir().join(format!(
            "flex_pm_diag_report_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let pkgs = base.join("packages");
        let env_info = collect_environment_info(&base, &pkgs, 0, 0);
        let panels_scan = panels::PanelsScanResult {
            panels: Vec::new(),
            scanned_roots: Vec::new(),
            cep_debug_enabled: false,
            cep_debug_keys: Vec::new(),
        };
        let diag = DiagnosticsSnapshot {
            checks: Vec::new(),
            interpreters: Vec::new(),
            csxs_keys: Vec::new(),
            cep_logs_dir: None,
            cep_log_count: 0,
            adobe_cep_present: false,
            issue_count: 0,
            recommendation_count: 0,
            scanned_roots: Vec::new(),
            duplicate_groups: Vec::new(),
            quarantined_ceps: Vec::new(),
            cep_logs_inspection: inspect_cep_logs_dir(Some(&base.join("absent_logs"))),
            remediation_plan: RemediationBatchPlan {
                steps: Vec::new(),
                auto_fixable_count: 0,
                manual_choice_count: 0,
                summary: "None".to_string(),
            },
            python_feature_readiness: analyze_python_feature_readiness_from_overview(
                None,
                None,
                None,
                Ok(None),
            ),
        };
        let perm = permissions::PermissionsSnapshot {
            folders: Vec::new(),
            consent_entries: Vec::new(),
            csxs_keys: Vec::new(),
            csxs_debug_enabled: false,
        };
        let text = build_diagnostic_report_text(&env_info, &diag, &perm, &panels_scan, &[], "");
        let written = write_diagnostic_report(&base, None, &text).expect("write report");
        assert!(Path::new(&written.path).is_file());
        assert!(written.size_bytes > 100);
        assert!(written.content.contains("FLEX PRODUCT MANAGER - DIAGNOSTIC REPORT"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_malicious_non_python_and_unc_active_python_paths() {
        let base = std::env::temp_dir().join(format!(
            "fpm_py_sec_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let fake_bat = base.join("evil.bat");
        let fake_exe = base.join("calc.exe");
        let fake_py = base.join("python.exe");
        fs::write(&fake_bat, b"@echo pwned > pwned.txt\r\n").unwrap();
        fs::write(&fake_exe, b"MZfake").unwrap();
        fs::write(&fake_py, b"MZfake").unwrap();

        for bad in [
            "",
            "C:\\Windows\\System32\\cmd.exe",
            "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe",
            "\\\\server\\share\\python.exe",
            "\\\\.\\CON",
            "C:\\Temp\\..\\Windows\\python.exe",
            "C:\\Users\\Admin\\AppData\\Local\\Microsoft\\WindowsApps\\python.exe",
            &fake_bat.to_string_lossy(),
            &fake_exe.to_string_lossy(),
            &base.to_string_lossy(),
        ] {
            assert!(
                validate_python_executable_path(bad).is_err(),
                "expected validate_python_executable_path to reject '{}'",
                bad
            );
        }

        assert!(validate_python_executable_path(&fake_py.to_string_lossy()).is_ok());
        let item = analyze_python_state(&[], Some(&fake_py.to_string_lossy()));
        assert_eq!(item.kind, "issue");
        assert!(item.detail.contains("not among verified local Python 3 interpreters"));

        assert!(write_diagnostic_report(&base, Some(Path::new("\\\\server\\share\\r.txt")), "x").is_err());
        assert!(write_diagnostic_report(&base, Some(Path::new("C:\\Temp\\..\\r.txt")), "x").is_err());

        let _ = fs::remove_dir_all(&base);
    }

    fn make_test_panel(
        folder: &str,
        scope: &str,
        bundle_id: &str,
        receipt_status: &str,
        rollback_available: bool,
        is_reparse: bool,
    ) -> CepExtensionInfo {
        CepExtensionInfo {
            target_key: format!("{}:{}", scope, folder),
            bundle_id: bundle_id.to_string(),
            name: format!("Panel {}", folder),
            version: "1.0.0".to_string(),
            hosts: vec!["After Effects".to_string()],
            scope: scope.to_string(),
            folder_name: folder.to_string(),
            install_path: format!("C:\\cep\\{}\\{}", scope, folder),
            is_flex: true,
            is_backup: false,
            is_reparse_point: is_reparse,
            has_manifest: !is_reparse,
            has_client_index: !is_reparse,
            csxs_required_runtime: Some("9.0".to_string()),
            main_path: Some("./client/index.html".to_string()),
            manifest_error: None,
            receipt_status: receipt_status.to_string(),
            receipt_note: format!("status={}", receipt_status),
            receipt_product_id: if receipt_status == "unverified" {
                None
            } else {
                Some("cep-sample-panel".to_string())
            },
            rollback_available,
        }
    }

    #[test]
    fn receipt_integrity_reparse_and_quarantine_diagnostics_classify_accurately() {
        let csxs_ok = vec![CsxsDebugEntry {
            version: "11".to_string(),
            registry_path: "HKCU\\Software\\Adobe\\CSXS.11".to_string(),
            value: Some("1".to_string()),
            enabled: true,
        }];

        for bad_status in ["tampered", "wrong_device", "untrusted_signature"] {
            let panels = vec![make_test_panel("p1", "user", "com.test.p1", bad_status, bad_status == "tampered", false)];
            let checks = analyze_cep_state_detailed(&panels, &[], &[], &csxs_ok, true);
            let receipt_chk = checks.iter().find(|c| c.id == "cep_receipts").unwrap();
            assert_eq!(receipt_chk.kind, "issue", "expected {} to be issue", bad_status);
            assert!(receipt_chk.detail.contains(bad_status));
            if bad_status == "tampered" {
                assert!(receipt_chk.fixable);
                assert_eq!(receipt_chk.fix_action.as_deref(), Some("rollback_managed_cep"));
            }
        }

        // Unverified unmanaged folder must never be classified as verified or broken
        let unverified = vec![make_test_panel("adobe.ext", "shared", "com.adobe.ext", "unverified", false, false)];
        let unv_checks = analyze_cep_state_detailed(&unverified, &[], &[], &csxs_ok, true);
        let unv_chk = unv_checks.iter().find(|c| c.id == "cep_receipts").unwrap();
        assert_eq!(unv_chk.kind, "recommendation");
        assert!(unv_chk.detail.contains("1 unmanaged/unverified"));

        // Reparse point panel triggers cep_reparse_points issue
        let junc = vec![make_test_panel("junc.ext", "user", "com.junc.ext", "unverified", false, true)];
        let j_checks = analyze_cep_state_detailed(&junc, &[], &[], &csxs_ok, true);
        assert_eq!(
            j_checks.iter().find(|c| c.id == "cep_reparse_points").unwrap().kind,
            "issue"
        );

        // Live Windows CSXS registry entries already carry "CSXS." prefix and must not double-prefix
        let csxs_prefixed = vec![
            CsxsDebugEntry {
                version: "CSXS.9".to_string(),
                registry_path: "HKCU\\Software\\Adobe\\CSXS.9".to_string(),
                value: Some("1".to_string()),
                enabled: true,
            },
            CsxsDebugEntry {
                version: "CSXS.14".to_string(),
                registry_path: "HKCU\\Software\\Adobe\\CSXS.14".to_string(),
                value: Some("1".to_string()),
                enabled: true,
            },
        ];
        let prefixed_checks = analyze_cep_state_detailed(&[], &[], &[], &csxs_prefixed, true);
        let debug_chk = prefixed_checks
            .iter()
            .find(|c| c.id == "cep_debug_registry")
            .unwrap();
        assert_eq!(debug_chk.kind, "ok");
        assert!(debug_chk.detail.contains("CSXS.9, CSXS.14"));
        assert!(!debug_chk.detail.contains("CSXS.CSXS."));
    }

    #[test]
    fn cep_log_inspector_handles_missing_oversized_malformed_and_symlinks() {
        let base = std::env::temp_dir().join(format!("fpm_ceplog_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);

        // 1. Missing directory
        let missing = inspect_cep_logs_dir(Some(&base.join("does_not_exist")));
        assert!(!missing.exists);
        assert_eq!(missing.total_files, 0);
        assert!(missing.flex_log_note.contains("unverified"));

        // 2. Populated logs with oversized file, invalid UTF-8 bytes, and junction
        let logs_dir = base.join("logs");
        let junc_target = base.join("junc_target");
        fs::create_dir_all(&logs_dir).unwrap();
        fs::create_dir_all(&junc_target).unwrap();

        let mut big_content = vec![b'A'; 80_000];
        big_content.extend_from_slice(b"\n[ERROR] Tail load failure observed\n");
        fs::write(logs_dir.join("big_cep.log"), &big_content).unwrap();

        let mut bad_utf8 = vec![0xffu8, 0xfe, b'\n'];
        bad_utf8.extend_from_slice(b"FAIL: invalid UTF-8 neighbor line\n");
        fs::write(logs_dir.join("malformed.log"), &bad_utf8).unwrap();

        let junc_entry = logs_dir.join("linked_log_dir");
        let cmd_exe = storage::resolve_system_executable("cmd").unwrap();
        let st = Command::new(cmd_exe)
            .args(["/C", "mklink", "/J", &junc_entry.to_string_lossy(), &junc_target.to_string_lossy()])
            .status()
            .unwrap();
        assert!(st.success());

        let insp = inspect_cep_logs_dir(Some(&logs_dir));
        assert!(insp.exists);
        assert!(!insp.is_reparse_point);
        assert_eq!(insp.total_files, 3);

        let big_sum = insp.inspected_files.iter().find(|f| f.filename == "big_cep.log").unwrap();
        assert!(big_sum.truncated);
        assert!(big_sum.error_lines.iter().any(|l| l.contains("Tail load failure")));

        let mal_sum = insp.inspected_files.iter().find(|f| f.filename == "malformed.log").unwrap();
        assert!(!mal_sum.error_lines.is_empty());

        let junc_sum = insp.inspected_files.iter().find(|f| f.filename == "linked_log_dir").unwrap();
        assert!(junc_sum.unreadable_reason.is_some());

        let _ = fs::remove_dir(&junc_entry);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn desktop_report_export_enforces_confirmation_redacts_secrets_and_avoids_overwrite() {
        let base = std::env::temp_dir().join(format!("fpm_desk_rep_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let desktop = base.join("Desktop");
        fs::create_dir_all(&desktop).unwrap();

        let raw_with_secrets = concat!(
            "Header\r\n",
            "Authorization: Bearer abcdef1234567890supersecret\r\n",
            "Key: FLEX-ABCD-1234-5678-EFGH\r\n",
            "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqh\n-----END PRIVATE KEY-----\r\n",
        );

        let redacted = sanitize_sensitive_report_content(
            raw_with_secrets,
            Some("11112222-3333-4444-5555-666677778888"),
        );
        assert!(!redacted.contains("abcdef1234567890supersecret"));
        assert!(!redacted.contains("FLEX-ABCD-1234-5678-EFGH"));
        assert!(!redacted.contains("MIIEvQIBADANBgkqh"));

        // Unconfirmed fails closed
        assert!(write_desktop_diagnostic_report(Some(&desktop), raw_with_secrets, false).is_err());

        // Unsafe / UNC / traversal desktop overrides rejected
        assert!(write_desktop_diagnostic_report(Some(Path::new("\\\\server\\share")), "x", true).is_err());
        assert!(write_desktop_diagnostic_report(Some(Path::new("C:\\Temp\\..\\Desktop")), "x", true).is_err());

        // Two consecutive confirmed exports produce distinct non-overwriting files
        let r1 = write_desktop_diagnostic_report(Some(&desktop), raw_with_secrets, true).unwrap();
        let r2 = write_desktop_diagnostic_report(Some(&desktop), raw_with_secrets, true).unwrap();
        assert_ne!(r1.path, r2.path);
        assert!(Path::new(&r1.path).is_file());
        assert!(Path::new(&r2.path).is_file());
        assert!(!r1.content.contains("abcdef1234567890supersecret"));
        assert!(!r1.content.contains("FLEX-ABCD-1234-5678-EFGH"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn batch_remediation_enforces_confirmation_tracks_statuses_and_verifies_post_scan() {
        use std::cell::Cell;

        let base = std::env::temp_dir().join(format!("fpm_batch_rem_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let dup_path = base.join("user_cep").join("com.dup.panel");
        fs::create_dir_all(&dup_path).unwrap();

        let debug_fixed = Cell::new(false);
        let dup_removed = Cell::new(false);

        let requests = vec![
            RemediationActionRequest::EnableCsxsDebug,
            RemediationActionRequest::QuarantineDuplicate {
                bundle_id: "com.dup.panel".to_string(),
                target_path: "".to_string(), // Missing user choice -> skipped!
            },
            RemediationActionRequest::QuarantineDuplicate {
                bundle_id: "com.dup.panel".to_string(),
                target_path: dup_path.to_string_lossy().to_string(),
            },
            RemediationActionRequest::RollbackManagedCep {
                product_id: "missing-product".to_string(),
                install_dir_name: "com.missing".to_string(),
                scope: "user".to_string(),
            },
        ];

        let scan_fn = || {
            let csxs = vec![CsxsDebugEntry {
                version: "11".to_string(),
                registry_path: "HKCU\\Software\\Adobe\\CSXS.11".to_string(),
                value: Some(if debug_fixed.get() { "1" } else { "0" }.to_string()),
                enabled: debug_fixed.get(),
            }];
            let mut panels = vec![make_test_panel("shared_dup", "shared", "com.dup.panel", "unverified", false, false)];
            if !dup_removed.get() {
                let mut u = make_test_panel("user_dup", "user", "com.dup.panel", "unverified", false, false);
                u.install_path = dup_path.to_string_lossy().to_string();
                panels.push(u);
            }
            (panels, Vec::new(), csxs)
        };

        // Unconfirmed batch fails closed without running callbacks
        assert!(execute_cep_remediation_plan(
            &requests,
            false,
            || panic!("unconfirmed should not touch debug"),
            |_| panic!("unconfirmed should not touch files"),
            |_, _, _| panic!("unconfirmed should not rollback"),
            scan_fn,
        )
        .is_err());

        let batch = execute_cep_remediation_plan(
            &requests,
            true,
            || {
                debug_fixed.set(true);
                Ok(Vec::new())
            },
            |p| {
                fs::remove_dir_all(p).unwrap();
                dup_removed.set(true);
                Ok(cep_deploy::QuarantineActionResult {
                    quarantine_id: "q_1".to_string(),
                    bundle_id: "com.dup.panel".to_string(),
                    original_path: p.to_string(),
                    original_scope: "user".to_string(),
                    file_count: 1,
                    quarantine_dir: "C:\\q\\q_1".to_string(),
                    message: "ok".to_string(),
                })
            },
            |_, _, _| Err("No rollback snapshot available".to_string()),
            scan_fn,
        )
        .expect("confirmed batch runs");

        assert_eq!(batch.steps.len(), 4);
        assert_eq!(batch.steps[0].status, "succeeded");
        assert!(batch.steps[0].verified_resolved);
        assert_eq!(batch.steps[1].status, "skipped");
        assert!(!batch.steps[1].verified_resolved);
        assert_eq!(batch.steps[2].status, "succeeded");
        assert!(batch.steps[2].verified_resolved);
        assert_eq!(batch.steps[3].status, "failed");
        assert!(!batch.steps[3].verified_resolved);
        assert!(!batch.all_verified);
        assert!(batch.pre_issue_count > batch.post_issue_count);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn python_feature_readiness_classifies_all_states_and_never_trusts_unverified_mappings() {
        // 1. EnvironmentUnavailable when no managed environment exists
        let unavail = analyze_python_feature_readiness_from_overview(None, None, None, Ok(None));
        assert_eq!(
            unavail.env_readiness,
            PythonFeatureReadinessState::EnvironmentUnavailable
        );
        assert_eq!(unavail.modules.len(), 11);
        assert!(unavail
            .modules
            .iter()
            .all(|m| m.readiness == PythonFeatureReadinessState::EnvironmentUnavailable && !m.installed));
        assert_eq!(unavail.groups.len(), 4);
        assert!(unavail
            .groups
            .iter()
            .all(|g| g.readiness == PythonFeatureReadinessState::MappingUnverified && !g.functional));

        // 2. InspectionFailed when probing fails
        let failed = analyze_python_feature_readiness_from_overview(
            Some("default"),
            Some("C:\\envs\\default"),
            Some("valid"),
            Err("Isolated Python probe timed out.".to_string()),
        );
        assert_eq!(
            failed.env_readiness,
            PythonFeatureReadinessState::InspectionFailed
        );
        assert!(failed
            .modules
            .iter()
            .all(|m| m.readiness == PythonFeatureReadinessState::InspectionFailed));

        // 3. Ready / Missing / VersionMismatch / InspectionFailed / MappingUnverified from overview
        let mods: Vec<python_packages::PackageModuleStatus> = python_manager::list_feature_modules()
            .iter()
            .map(|spec| {
                let (state, installed, import_ok, installed_version, error) = match spec.id {
                    "whisper" => (
                        ModuleInstallState::Installed,
                        true,
                        true,
                        Some("20240930".to_string()),
                        None,
                    ),
                    "torch" => (
                        ModuleInstallState::Incompatible,
                        true,
                        false,
                        Some("2.5.0".to_string()),
                        Some("Requires 64-bit Python runtime".to_string()),
                    ),
                    "cv2" => (
                        ModuleInstallState::ImportFailed,
                        true,
                        false,
                        Some("4.10.0".to_string()),
                        Some("ImportError: DLL load failed".to_string()),
                    ),
                    _ => (ModuleInstallState::Missing, false, false, None, None),
                };
                python_packages::PackageModuleStatus {
                    id: spec.id.to_string(),
                    import_name: spec.import_name.to_string(),
                    pip_name: spec.pip_name.to_string(),
                    display_name: spec.display_name.to_string(),
                    requires_64bit: spec.requires_64bit,
                    state,
                    installed,
                    import_ok,
                    installed_version,
                    error,
                    heavy_download_note: spec.heavy_download_note.map(str::to_string),
                    conflict_note: spec.conflict_note.map(str::to_string),
                }
            })
            .collect();
        let groups: Vec<python_packages::GroupPackageStatus> = python_manager::list_feature_groups()
            .iter()
            .map(|g| python_packages::GroupPackageStatus {
                id: g.id.to_string(),
                label: g.label.to_string(),
                description: g.description.to_string(),
                requires_64bit: g.requires_64bit,
                package_mappings_verified: g.package_mappings_verified,
                verification_note: g.verification_note.to_string(),
                functional: false,
                modules: Vec::new(),
            })
            .collect();
        let overview = EnvironmentPackagesOverview {
            env_id: "default".to_string(),
            environment_path: "C:\\envs\\default".to_string(),
            environment_status: EnvironmentStatus::Valid,
            environment_healthy: true,
            package_health: PackageHealthStatus::PartialFailure,
            package_operation_incomplete: false,
            environment_ready: false,
            requires_verification: false,
            operation_in_progress: false,
            last_operation_status: "verified_with_import_failures".to_string(),
            last_verified_unix: Some(1_700_000_000),
            requested_modules: Vec::new(),
            completed_modules: vec!["whisper".to_string()],
            failed_modules: Vec::new(),
            modules: mods,
            groups,
            issues: Vec::new(),
        };

        let rep = analyze_python_feature_readiness_from_overview(
            Some("default"),
            Some("C:\\envs\\default"),
            Some("valid"),
            Ok(Some(overview)),
        );
        assert_eq!(rep.env_readiness, PythonFeatureReadinessState::InspectionFailed);
        assert!(!rep.any_mappings_verified);
        assert_eq!(
            rep.modules.iter().find(|m| m.id == "whisper").unwrap().readiness,
            PythonFeatureReadinessState::Ready
        );
        assert_eq!(
            rep.modules.iter().find(|m| m.id == "torch").unwrap().readiness,
            PythonFeatureReadinessState::VersionMismatch
        );
        assert_eq!(
            rep.modules.iter().find(|m| m.id == "cv2").unwrap().readiness,
            PythonFeatureReadinessState::InspectionFailed
        );
        assert_eq!(
            rep.modules.iter().find(|m| m.id == "rembg").unwrap().readiness,
            PythonFeatureReadinessState::Missing
        );
        assert!(rep
            .groups
            .iter()
            .all(|g| g.readiness == PythonFeatureReadinessState::MappingUnverified && !g.functional));

        // 4. Absent managed root directory reports EnvironmentUnavailable cleanly without auto-creating/installing
        let base = std::env::temp_dir().join(format!("fpm_py_readiness_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let absent_root = base.join("missing_envs");
        let root_rep = analyze_python_feature_readiness_in_root(Some(&absent_root));
        assert_eq!(
            root_rep.env_readiness,
            PythonFeatureReadinessState::EnvironmentUnavailable
        );
        assert!(!absent_root.exists());
    }
}

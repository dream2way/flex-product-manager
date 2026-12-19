use crate::addons::validate_package_id;
use crate::catalog::{CatalogProduct, LocalCatalogService, ProductRegistryBackend};
use crate::models::AppSettings;
use crate::python_manager::{
    discover_python_interpreters_detailed, validate_python_candidate_path,
};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::UNIX_EPOCH;

const SETTINGS_FILENAME: &str = "settings.json";
const BACKUPS_DIRNAME: &str = "backups";
pub const BACKUP_SCHEMA_VERSION: u32 = 1;
const MAX_BACKUP_FILE_BYTES: u64 = 10 * 1024 * 1024;
const VALID_PAGES: [&str; 7] = [
    "home",
    "panels",
    "addons",
    "fix",
    "permissions",
    "settings",
    "help",
];

#[derive(Debug, Clone, Serialize)]
pub struct DirectoryValidation {
    pub path: String,
    pub valid: bool,
    pub exists: bool,
    pub writable: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsBackupBundle {
    pub schema_version: u32,
    pub exported_at_unix: u64,
    pub app_version: String,
    pub settings: AppSettings,
    #[serde(default)]
    pub catalog: Vec<CatalogProduct>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupEntry {
    pub filename: String,
    pub path: String,
    pub size_bytes: u64,
    pub modified_unix: u64,
}

pub fn settings_file_path(config_dir: &Path) -> PathBuf {
    config_dir.join(SETTINGS_FILENAME)
}

pub fn backups_dir_path(config_dir: &Path) -> PathBuf {
    config_dir.join(BACKUPS_DIRNAME)
}

pub fn load_or_default(config_dir: &Path) -> Result<(AppSettings, bool, PathBuf), String> {
    let path = settings_file_path(config_dir);
    if !path.exists() {
        return Ok((AppSettings::default(), false, path));
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("Failed to read settings file {}: {}", path.display(), e))?;
    let clean = raw.trim_start_matches('\u{feff}');
    let mut parsed: AppSettings = serde_json::from_str(clean)
        .map_err(|e| format!("Failed to parse settings JSON {}: {}", path.display(), e))?;
    if parsed.stt_models_dir.contains("(mock default)") || parsed.stt_models_dir.starts_with("%LOCALAPPDATA%") {
        parsed.stt_models_dir = crate::models::default_stt_models_dir();
    }
    Ok((parsed, true, path))
}

pub fn write_settings(config_dir: &Path, settings: &AppSettings) -> Result<PathBuf, String> {
    fs::create_dir_all(config_dir)
        .map_err(|e| format!("Failed to create config dir {}: {}", config_dir.display(), e))?;
    let path = settings_file_path(config_dir);
    let tmp_path = config_dir.join("settings.json.tmp");
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Failed to serialize settings: {}", e))?;
    fs::write(&tmp_path, json)
        .map_err(|e| format!("Failed to write temp settings {}: {}", tmp_path.display(), e))?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp_path, &path)
        .map_err(|e| format!("Failed to commit settings file {}: {}", path.display(), e))?;
    Ok(path)
}

fn dir_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".__fpm_dir_probe_{}.tmp", std::process::id()));
    match OpenOptions::new().create_new(true).write(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name
        .trim()
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

pub fn strip_verbatim_disk_prefix(path: &Path) -> Result<PathBuf, String> {
    let mut comps = path.components();
    if let Some(Component::Prefix(prefix_comp)) = comps.next() {
        match prefix_comp.kind() {
            Prefix::VerbatimDisk(drive) => {
                let mut rebuilt = PathBuf::from(format!("{}:\\", drive as char));
                for c in comps {
                    match c {
                        Component::RootDir => {}
                        Component::Normal(seg) => rebuilt.push(seg),
                        _ => {}
                    }
                }
                return Ok(rebuilt);
            }
            Prefix::VerbatimUNC(_, _) | Prefix::UNC(_, _) | Prefix::DeviceNS(_) | Prefix::Verbatim(_) => {
                return Err("UNC network paths and Windows device paths are not allowed.".to_string());
            }
            Prefix::Disk(_) => {}
        }
    }
    Ok(path.to_path_buf())
}

pub fn validate_windows_local_path(raw_path: &str) -> Result<PathBuf, String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("Path cannot be empty.".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || matches!(c, '*' | '?' | '"' | '<' | '>' | '|' | '\0')) {
        return Err("Path contains invalid or control characters.".to_string());
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return Err("UNC network paths and Windows device paths are not allowed.".to_string());
    }

    let p = Path::new(trimmed);
    if !p.is_absolute() {
        return Err("Path must be an absolute local Windows path.".to_string());
    }

    let mut comps = p.components();
    match comps.next() {
        Some(Component::Prefix(prefix_comp)) => match prefix_comp.kind() {
            Prefix::Disk(_) => {}
            _ => {
                return Err("Only local drive-letter paths (e.g. C:\\...) are allowed.".to_string());
            }
        },
        _ => return Err("Path must start with a local Windows drive letter.".to_string()),
    }

    if !matches!(comps.next(), Some(Component::RootDir)) {
        return Err("Path must include a root directory separator (e.g. C:\\...).".to_string());
    }

    // Rust Path::components() normalizes away internal '.' segments (e.g. C:\Temp\.\sub),
    // so reject literal '.' and '..' path segments before relying on component iteration.
    let remainder = trimmed.get(3..).unwrap_or("");
    if remainder
        .split(['\\', '/'])
        .any(|seg| seg == "." || seg == "..")
    {
        return Err("Path traversal segments ('.' or '..') are not allowed.".to_string());
    }

    for comp in comps {
        match comp {
            Component::ParentDir | Component::CurDir => {
                return Err("Path traversal segments ('.' or '..') are not allowed.".to_string());
            }
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.contains(':') {
                    return Err("Invalid ':' character in path segment.".to_string());
                }
                if is_windows_reserved_name(&s) {
                    return Err(format!("Windows reserved device name '{}' is not allowed in paths.", s));
                }
            }
            _ => return Err("Unsupported path component.".to_string()),
        }
    }

    Ok(p.to_path_buf())
}

pub fn canonicalize_existing_or_ancestor(path: &Path) -> Result<PathBuf, String> {
    if path.exists() {
        let canon = fs::canonicalize(path)
            .map_err(|e| format!("Failed canonicalizing path {}: {}", path.display(), e))?;
        return strip_verbatim_disk_prefix(&canon);
    }

    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = Some(path);
    while let Some(candidate) = cur {
        if candidate.exists() {
            let canon = fs::canonicalize(candidate).map_err(|e| {
                format!("Failed canonicalizing ancestor {}: {}", candidate.display(), e)
            })?;
            let mut base = strip_verbatim_disk_prefix(&canon)?;
            for seg in tail.iter().rev() {
                base.push(seg);
            }
            return Ok(base);
        }
        if let Some(name) = candidate.file_name() {
            tail.push(name.to_os_string());
        }
        cur = candidate.parent();
    }

    Err("Drive or root directory does not exist.".to_string())
}

pub fn resolve_system_executable(kind: &str) -> Result<PathBuf, String> {
    let sys_root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let validated_root = validate_windows_local_path(&sys_root.to_string_lossy())?;
    let rel = match kind {
        "powershell" => Path::new("System32\\WindowsPowerShell\\v1.0\\powershell.exe"),
        "cmd" => Path::new("System32\\cmd.exe"),
        "icacls" => Path::new("System32\\icacls.exe"),
        "where" => Path::new("System32\\where.exe"),
        "explorer" => Path::new("explorer.exe"),
        "py" => Path::new("py.exe"),
        other => return Err(format!("Unsupported system executable '{}'.", other)),
    };
    let full = validated_root.join(rel);
    if !full.is_file() {
        return Err(format!("System executable not found at {}", full.display()));
    }
    Ok(full)
}

pub fn validate_app_settings(
    settings: &AppSettings,
    previous_active_python: Option<&str>,
) -> Result<AppSettings, String> {
    if !VALID_PAGES.contains(&settings.last_page.as_str()) {
        return Err(format!("Invalid last_page '{}'.", settings.last_page));
    }

    let dir_check = validate_directory_path(&settings.stt_models_dir);
    if !dir_check.valid {
        return Err(format!(
            "Invalid stt_models_dir: {}",
            dir_check.error.unwrap_or_else(|| "invalid directory".to_string())
        ));
    }

    let mut normalized = settings.clone();
    normalized.stt_models_dir = dir_check.path;

    if let Some(raw_py) = settings.active_python_path.as_deref() {
        let trimmed = raw_py.trim();
        if trimmed.is_empty() {
            normalized.active_python_path = None;
        } else {
            let canon = validate_python_candidate_path(trimmed)?;
            let canon_str = canon.to_string_lossy().to_string();
            let unchanged = previous_active_python
                .map(|prev| prev.eq_ignore_ascii_case(&canon_str) || prev.eq_ignore_ascii_case(trimmed))
                .unwrap_or(false);
            if !unchanged {
                let discovered = discover_python_interpreters_detailed();
                if !discovered
                    .interpreters
                    .iter()
                    .any(|i| i.executable.eq_ignore_ascii_case(&canon_str))
                {
                    return Err(
                        "Selected Python path is not among verified local Python 3 interpreters."
                            .to_string(),
                    );
                }
            }
            normalized.active_python_path = Some(canon_str);
        }
    }

    if let Some(raw_url) = settings.catalog_server_url.as_deref() {
        let trimmed = raw_url.trim();
        if trimmed.is_empty() {
            normalized.catalog_server_url = None;
        } else {
            let endpoint = crate::api_client::validate_api_base_url(trimmed)?;
            normalized.catalog_server_url = Some(endpoint.normalized_base_url);
        }
    }

    Ok(normalized)
}

pub fn validate_directory_path(raw_path: &str) -> DirectoryValidation {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return DirectoryValidation {
            path: String::new(),
            valid: false,
            exists: false,
            writable: false,
            error: Some("Directory path cannot be empty.".to_string()),
        };
    }

    let validated = match validate_windows_local_path(trimmed) {
        Ok(p) => p,
        Err(err) => {
            return DirectoryValidation {
                path: trimmed.to_string(),
                valid: false,
                exists: false,
                writable: false,
                error: Some(err),
            };
        }
    };

    if let Ok(meta) = fs::symlink_metadata(&validated) {
        if meta.file_type().is_symlink() {
            return DirectoryValidation {
                path: trimmed.to_string(),
                valid: false,
                exists: true,
                writable: false,
                error: Some("Symbolic links/junctions are not allowed for directory settings.".to_string()),
            };
        }
    }

    if validated.is_file() {
        return DirectoryValidation {
            path: trimmed.to_string(),
            valid: false,
            exists: true,
            writable: false,
            error: Some("Selected path points to a file, not a directory.".to_string()),
        };
    }

    let canonical = match canonicalize_existing_or_ancestor(&validated) {
        Ok(c) => c,
        Err(err) => {
            return DirectoryValidation {
                path: trimmed.to_string(),
                valid: false,
                exists: false,
                writable: false,
                error: Some(err),
            };
        }
    };

    if canonical.is_dir() {
        let writable = dir_writable(&canonical);
        return DirectoryValidation {
            path: canonical.to_string_lossy().to_string(),
            valid: writable,
            exists: true,
            writable,
            error: if writable {
                None
            } else {
                Some("Directory exists but is not writable by current user.".to_string())
            },
        };
    }

    // Check nearest existing ancestor for accessibility/writability
    let mut ancestor = canonical.parent();
    while let Some(cur) = ancestor {
        if cur.exists() {
            let writable = cur.is_dir() && dir_writable(cur);
            return DirectoryValidation {
                path: canonical.to_string_lossy().to_string(),
                valid: writable,
                exists: false,
                writable,
                error: if writable {
                    None
                } else {
                    Some(format!(
                        "Nearest existing parent {} is not a writable directory.",
                        cur.display()
                    ))
                },
            };
        }
        ancestor = cur.parent();
    }

    DirectoryValidation {
        path: canonical.to_string_lossy().to_string(),
        valid: false,
        exists: false,
        writable: false,
        error: Some("Drive or root directory does not exist.".to_string()),
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn validate_backup_export_dest(config_dir: &Path, dest: &Path) -> Result<PathBuf, String> {
    let raw = dest.to_string_lossy();
    let local_dest = validate_windows_local_path(&raw)?;
    if local_dest
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| !e.eq_ignore_ascii_case("json"))
        .unwrap_or(true)
    {
        return Err("Backup destination file must have a .json extension.".to_string());
    }
    if local_dest.is_dir() {
        return Err("Backup destination path points to a directory, not a file.".to_string());
    }
    if let Ok(meta) = fs::symlink_metadata(&local_dest) {
        if meta.file_type().is_symlink() {
            return Err("Refusing to write backup to a symbolic link.".to_string());
        }
    }

    let backups_root = backups_dir_path(config_dir);
    fs::create_dir_all(&backups_root).map_err(|e| {
        format!(
            "Failed creating backups directory {}: {}",
            backups_root.display(),
            e
        )
    })?;
    let canon_root = fs::canonicalize(&backups_root)
        .and_then(|p| Ok(strip_verbatim_disk_prefix(&p)))
        .map_err(|e| format!("Failed canonicalizing backups dir: {}", e))??;

    let parent = local_dest
        .parent()
        .ok_or_else(|| "Backup destination has no parent directory.".to_string())?;
    let canon_parent = canonicalize_existing_or_ancestor(parent)?;
    if !canon_parent.starts_with(&canon_root) {
        return Err(format!(
            "Backup exports are restricted to the application backups directory ({}).",
            canon_root.display()
        ));
    }

    let file_name = local_dest
        .file_name()
        .ok_or_else(|| "Backup destination has no filename.".to_string())?;
    Ok(canon_parent.join(file_name))
}

pub fn export_config_backup(
    config_dir: &Path,
    dest_path: Option<&Path>,
    prefix: &str,
) -> Result<BackupEntry, String> {
    export_config_backup_checked(config_dir, dest_path, prefix, false)
}

pub fn export_config_backup_checked(
    config_dir: &Path,
    dest_path: Option<&Path>,
    prefix: &str,
    overwrite_confirmed: bool,
) -> Result<BackupEntry, String> {
    let (settings, _, _) = load_or_default(config_dir)?;
    let catalog_svc = LocalCatalogService::new(config_dir.to_path_buf());
    let catalog = catalog_svc.load_catalog().unwrap_or_default();

    let now = unix_now();
    let backups_dir = backups_dir_path(config_dir);
    fs::create_dir_all(&backups_dir).map_err(|e| {
        format!(
            "Failed creating backup folder {}: {}",
            backups_dir.display(),
            e
        )
    })?;

    let target = match dest_path {
        Some(p) => {
            let safe_target = validate_backup_export_dest(config_dir, p)?;
            if safe_target.exists() && !overwrite_confirmed {
                return Err(format!(
                    "Backup file '{}' already exists; explicit overwrite confirmation is required.",
                    safe_target.display()
                ));
            }
            safe_target
        }
        None => {
            let clean_prefix: String = prefix
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect();
            let base_prefix = if clean_prefix.is_empty() {
                "backup"
            } else {
                &clean_prefix
            };
            let mut candidate = backups_dir.join(format!("{}-{}.json", base_prefix, now));
            let mut seq = 1u32;
            while candidate.exists() {
                candidate = backups_dir.join(format!("{}-{}-{}.json", base_prefix, now, seq));
                seq += 1;
            }
            candidate
        }
    };

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating backup folder {}: {}", parent.display(), e))?;
    }

    let bundle = SettingsBackupBundle {
        schema_version: BACKUP_SCHEMA_VERSION,
        exported_at_unix: now,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        settings,
        catalog,
    };

    let json = serde_json::to_string_pretty(&bundle)
        .map_err(|e| format!("Failed serializing backup bundle: {}", e))?;
    let tmp_name = format!(
        ".{}.{}.tmp",
        target
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "backup".to_string()),
        std::process::id()
    );
    let tmp = target.with_file_name(tmp_name);
    {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| format!("Failed creating temp backup {}: {}", tmp.display(), e))?;
        use std::io::Write;
        f.write_all(json.as_bytes())
            .map_err(|e| format!("Failed writing temp backup {}: {}", tmp.display(), e))?;
    }

    if target.exists() {
        if !overwrite_confirmed {
            let _ = fs::remove_file(&tmp);
            return Err("Refusing to overwrite existing backup without confirmation.".to_string());
        }
        fs::remove_file(&target)
            .map_err(|e| format!("Failed replacing existing backup {}: {}", target.display(), e))?;
    }
    fs::rename(&tmp, &target)
        .map_err(|e| format!("Failed committing backup {}: {}", target.display(), e))?;

    let meta = fs::metadata(&target)
        .map_err(|e| format!("Failed stating backup {}: {}", target.display(), e))?;

    Ok(BackupEntry {
        filename: target
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "backup.json".to_string()),
        path: target.to_string_lossy().to_string(),
        size_bytes: meta.len(),
        modified_unix: now,
    })
}

pub fn list_config_backups(config_dir: &Path) -> Vec<BackupEntry> {
    let dir = backups_dir_path(config_dir);
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut entries = Vec::new();
    if let Ok(rd) = fs::read_dir(&dir) {
        for item in rd.flatten() {
            let p = item.path();
            if !p.is_file() {
                continue;
            }
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(meta) = item.metadata() else {
                continue;
            };
            let modified_unix = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            entries.push(BackupEntry {
                filename: item.file_name().to_string_lossy().to_string(),
                path: p.to_string_lossy().to_string(),
                size_bytes: meta.len(),
                modified_unix,
            });
        }
    }
    entries.sort_by(|a, b| b.modified_unix.cmp(&a.modified_unix));
    entries
}

pub fn restore_config_backup(
    config_dir: &Path,
    backup_path: &Path,
    confirmed: bool,
) -> Result<(AppSettings, PathBuf, BackupEntry), String> {
    if !confirmed {
        return Err(
            "Explicit confirmation is required before restoring configuration backups.".to_string(),
        );
    }

    let raw_path = backup_path.to_string_lossy();
    let validated_path = validate_windows_local_path(&raw_path)?;
    if validated_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| !e.eq_ignore_ascii_case("json"))
        .unwrap_or(true)
    {
        return Err("Backup restore file must have a .json extension.".to_string());
    }
    let meta = fs::symlink_metadata(&validated_path)
        .map_err(|e| format!("Backup file does not exist ({}): {}", validated_path.display(), e))?;
    if meta.file_type().is_symlink() {
        return Err("Refusing to restore configuration from a symbolic link.".to_string());
    }
    if !meta.is_file() {
        return Err(format!(
            "Backup path is not a regular file: {}",
            validated_path.display()
        ));
    }
    if meta.len() > MAX_BACKUP_FILE_BYTES {
        return Err("Backup file exceeds 10 MB safety limit.".to_string());
    }

    let canonical_backup = canonicalize_existing_or_ancestor(&validated_path)?;
    let raw = fs::read_to_string(&canonical_backup)
        .map_err(|e| format!("Failed reading backup {}: {}", canonical_backup.display(), e))?;
    let bundle: SettingsBackupBundle = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Invalid configuration backup schema: {}", e))?;

    if bundle.schema_version != BACKUP_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported backup schema version {} (expected {}).",
            bundle.schema_version, BACKUP_SCHEMA_VERSION
        ));
    }

    let (current_settings, _, _) = load_or_default(config_dir)?;
    let validated_settings = validate_app_settings(
        &bundle.settings,
        current_settings.active_python_path.as_deref(),
    )?;

    for item in &bundle.catalog {
        validate_package_id(&item.id)?;
        if item.name.trim().is_empty() {
            return Err("Backup catalog entry has empty product name.".to_string());
        }
    }

    // Create a safety pre-restore snapshot before overwriting current state.
    let pre_restore = export_config_backup_checked(config_dir, None, "pre-restore", false)?;

    let settings_path = write_settings(config_dir, &validated_settings)?;
    if !bundle.catalog.is_empty() {
        let catalog_svc = LocalCatalogService::new(config_dir.to_path_buf());
        catalog_svc.save_catalog(&bundle.catalog)?;
    }

    Ok((validated_settings, settings_path, pre_restore))
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PeInspectionResult {
    pub pe_valid: bool,
    pub machine: Option<String>,
    pub is_64bit: Option<bool>,
    pub is_dll: Option<bool>,
    pub file_version: Option<String>,
    pub error: Option<String>,
}

fn pe_machine_label(machine: u16) -> &'static str {
    match machine {
        0x8664 => "x64",
        0x014c => "x86",
        0xAA64 => "arm64",
        _ => "unknown",
    }
}

struct PeSection {
    virtual_address: u32,
    virtual_size: u32,
    raw_size: u32,
    raw_ptr: u32,
}

fn rva_to_file_offset(rva: u32, sections: &[PeSection]) -> Option<u64> {
    for sec in sections {
        let span = sec.virtual_size.max(sec.raw_size);
        let end = sec.virtual_address.checked_add(span)?;
        if rva >= sec.virtual_address && rva < end {
            let delta = rva - sec.virtual_address;
            if delta < sec.raw_size {
                return Some(u64::from(sec.raw_ptr) + u64::from(delta));
            }
        }
    }
    None
}

fn read_exact_at<R: std::io::Read + std::io::Seek>(
    file: &mut R,
    offset: u64,
    buf: &mut [u8],
) -> Result<(), String> {
    file.seek(std::io::SeekFrom::Start(offset))
        .map_err(|e| format!("Failed seeking to offset {}: {}", offset, e))?;
    file.read_exact(buf)
        .map_err(|e| format!("Failed reading {} bytes at offset {}: {}", buf.len(), offset, e))
}

fn parse_rt_version_from_pe<R: std::io::Read + std::io::Seek>(
    file: &mut R,
    file_len: u64,
    rsrc_rva: u32,
    rsrc_size: u32,
    sections: &[PeSection],
) -> Option<String> {
    if rsrc_rva == 0 || rsrc_size < 16 {
        return None;
    }
    let rsrc_base = rva_to_file_offset(rsrc_rva, sections)?;

    fn read_dir_entries<R: std::io::Read + std::io::Seek>(
        file: &mut R,
        file_len: u64,
        dir_offset: u64,
    ) -> Option<Vec<(u32, u32)>> {
        if dir_offset.checked_add(16)? > file_len {
            return None;
        }
        let mut hdr = [0u8; 16];
        read_exact_at(file, dir_offset, &mut hdr).ok()?;
        let num_named = u16::from_le_bytes([hdr[12], hdr[13]]) as usize;
        let num_id = u16::from_le_bytes([hdr[14], hdr[15]]) as usize;
        let count = num_named.saturating_add(num_id).min(64);
        let mut entries = Vec::with_capacity(count);
        for idx in 0..count {
            let entry_off = dir_offset.checked_add(16 + (idx as u64) * 8)?;
            if entry_off.checked_add(8)? > file_len {
                break;
            }
            let mut raw = [0u8; 8];
            read_exact_at(file, entry_off, &mut raw).ok()?;
            let name_or_id = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
            let data_or_subdir = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
            entries.push((name_or_id, data_or_subdir));
        }
        Some(entries)
    }

    // Level 1: RT_VERSION (type id == 16)
    let level1 = read_dir_entries(file, file_len, rsrc_base)?;
    let (_, type_entry) = level1
        .into_iter()
        .find(|(id, data)| *id == 16 && (*data & 0x8000_0000) != 0)?;

    // Level 2: resource ID -> first entry (subdir)
    let lvl2_off = rsrc_base.checked_add(u64::from(type_entry & 0x7FFF_FFFF))?;
    let level2 = read_dir_entries(file, file_len, lvl2_off)?;
    let (_, name_entry) = level2
        .into_iter()
        .find(|(_, data)| (*data & 0x8000_0000) != 0)?;

    // Level 3: language ID -> leaf IMAGE_RESOURCE_DATA_ENTRY
    let lvl3_off = rsrc_base.checked_add(u64::from(name_entry & 0x7FFF_FFFF))?;
    let level3 = read_dir_entries(file, file_len, lvl3_off)?;
    let (_, leaf_rel) = level3
        .into_iter()
        .find(|(_, data)| (*data & 0x8000_0000) == 0)?;

    let leaf_off = rsrc_base.checked_add(u64::from(leaf_rel))?;
    if leaf_off.checked_add(16)? > file_len {
        return None;
    }
    let mut leaf = [0u8; 16];
    read_exact_at(file, leaf_off, &mut leaf).ok()?;
    let data_rva = u32::from_le_bytes([leaf[0], leaf[1], leaf[2], leaf[3]]);
    let data_size = u32::from_le_bytes([leaf[4], leaf[5], leaf[6], leaf[7]]);
    if data_size < 52 || data_size > 32 * 1024 {
        return None;
    }
    let data_off = rva_to_file_offset(data_rva, sections)?;
    if data_off.checked_add(u64::from(data_size))? > file_len {
        return None;
    }
    let mut ver_bytes = vec![0u8; data_size as usize];
    read_exact_at(file, data_off, &mut ver_bytes).ok()?;

    // VS_VERSIONINFO header: wLength(2), wValueLength(2), wType(2), szKey UTF-16 "VS_VERSION_INFO\0" (32 bytes)
    if ver_bytes.len() < 40 {
        return None;
    }
    let val_len = u16::from_le_bytes([ver_bytes[2], ver_bytes[3]]) as usize;
    if val_len < 52 {
        return None;
    }
    // Find aligned VS_FIXEDFILEINFO signature 0xFEEF04BD within expected header window.
    let search_end = ver_bytes.len().min(96);
    for off in (36..=search_end.saturating_sub(52)).step_by(4) {
        let sig = u32::from_le_bytes([
            ver_bytes[off],
            ver_bytes[off + 1],
            ver_bytes[off + 2],
            ver_bytes[off + 3],
        ]);
        if sig == 0xFEEF_04BD {
            let ms = u32::from_le_bytes([
                ver_bytes[off + 8],
                ver_bytes[off + 9],
                ver_bytes[off + 10],
                ver_bytes[off + 11],
            ]);
            let ls = u32::from_le_bytes([
                ver_bytes[off + 12],
                ver_bytes[off + 13],
                ver_bytes[off + 14],
                ver_bytes[off + 15],
            ]);
            let major = (ms >> 16) & 0xFFFF;
            let minor = ms & 0xFFFF;
            let build = (ls >> 16) & 0xFFFF;
            let rev = ls & 0xFFFF;
            return Some(format!("{}.{}.{}.{}", major, minor, build, rev));
        }
    }
    None
}

/// Read-only bounded PE32/PE32+ header & optional VS_FIXEDFILEINFO version inspection.
/// Never executes the inspected binary and rejects symlinks/reparse points.
pub(crate) fn inspect_pe_file_readonly(path: &Path) -> PeInspectionResult {
    let fail = |msg: String| PeInspectionResult {
        pe_valid: false,
        machine: None,
        is_64bit: None,
        is_dll: None,
        file_version: None,
        error: Some(msg),
    };

    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) => return fail(format!("Failed inspecting PE metadata '{}': {}", path.display(), e)),
    };
    if crate::panels::is_metadata_reparse_point(&meta) || !meta.is_file() {
        return fail(format!(
            "Target '{}' is not a regular non-reparse file.",
            path.display()
        ));
    }
    let file_len = meta.len();
    if file_len < 64 {
        return fail("File is too small to be a valid Windows PE binary.".to_string());
    }

    let mut file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) => return fail(format!("Failed opening '{}' for PE check: {}", path.display(), e)),
    };

    let mut dos = [0u8; 64];
    if let Err(e) = read_exact_at(&mut file, 0, &mut dos) {
        return fail(e);
    }
    if &dos[0..2] != b"MZ" {
        return fail("Missing DOS 'MZ' signature.".to_string());
    }
    let e_lfanew = u32::from_le_bytes([dos[60], dos[61], dos[62], dos[63]]);
    if e_lfanew < 64 || u64::from(e_lfanew) > 1024 * 1024 {
        return fail("Invalid PE header offset (e_lfanew).".to_string());
    }
    let pe_off = u64::from(e_lfanew);
    if pe_off.saturating_add(24) > file_len {
        return fail("Truncated PE COFF header.".to_string());
    }

    let mut coff = [0u8; 24];
    if let Err(e) = read_exact_at(&mut file, pe_off, &mut coff) {
        return fail(e);
    }
    if &coff[0..4] != b"PE\0\0" {
        return fail("Missing 'PE\\0\\0' NT signature.".to_string());
    }

    let machine_raw = u16::from_le_bytes([coff[4], coff[5]]);
    let num_sections = u16::from_le_bytes([coff[6], coff[7]]);
    let opt_size = u16::from_le_bytes([coff[20], coff[21]]);
    let characteristics = u16::from_le_bytes([coff[22], coff[23]]);
    let is_dll = (characteristics & 0x2000) != 0;

    if opt_size < 96 || usize::from(opt_size) > 4096 || num_sections > 96 {
        return fail("Unsupported or malformed PE optional header / section count.".to_string());
    }
    let opt_off = pe_off + 24;
    if opt_off.saturating_add(u64::from(opt_size)) > file_len {
        return fail("Truncated PE optional header.".to_string());
    }
    let mut opt = vec![0u8; usize::from(opt_size)];
    if let Err(e) = read_exact_at(&mut file, opt_off, &mut opt) {
        return fail(e);
    }
    let magic = u16::from_le_bytes([opt[0], opt[1]]);
    let (is_64bit, data_dir_off) = match magic {
        0x010B => (false, 96usize),
        0x020B => (true, 112usize),
        _ => return fail(format!("Unknown PE optional header magic 0x{:04X}.", magic)),
    };

    let (rsrc_rva, rsrc_size) = if opt.len() >= data_dir_off + 24 {
        let base = data_dir_off + 16; // DataDirectory[2] = IMAGE_DIRECTORY_ENTRY_RESOURCE
        (
            u32::from_le_bytes([opt[base], opt[base + 1], opt[base + 2], opt[base + 3]]),
            u32::from_le_bytes([opt[base + 4], opt[base + 5], opt[base + 6], opt[base + 7]]),
        )
    } else {
        (0, 0)
    };

    let sec_off = opt_off + u64::from(opt_size);
    let sec_table_bytes = u64::from(num_sections) * 40;
    let mut sections = Vec::new();
    if sec_off.saturating_add(sec_table_bytes) <= file_len {
        let mut sec_buf = vec![0u8; sec_table_bytes as usize];
        if read_exact_at(&mut file, sec_off, &mut sec_buf).is_ok() {
            for chunk in sec_buf.chunks_exact(40) {
                sections.push(PeSection {
                    virtual_size: u32::from_le_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]),
                    virtual_address: u32::from_le_bytes([chunk[12], chunk[13], chunk[14], chunk[15]]),
                    raw_size: u32::from_le_bytes([chunk[16], chunk[17], chunk[18], chunk[19]]),
                    raw_ptr: u32::from_le_bytes([chunk[20], chunk[21], chunk[22], chunk[23]]),
                });
            }
        }
    }

    let file_version = parse_rt_version_from_pe(&mut file, file_len, rsrc_rva, rsrc_size, &sections);

    PeInspectionResult {
        pe_valid: true,
        machine: Some(pe_machine_label(machine_raw).to_string()),
        is_64bit: Some(is_64bit),
        is_dll: Some(is_dll),
        file_version,
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_settings_json() {
        let base = std::env::temp_dir().join(format!(
            "fpm_storage_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let mut s = AppSettings::default();
        s.cep_debug_mode = false;
        s.last_page = "addons".to_string();
        s.confirmed_permissions.insert("flexai".to_string(), true);

        let saved = write_settings(&base, &s).expect("write settings");
        assert!(saved.exists());

        let (loaded, persisted, _) = load_or_default(&base).expect("load settings");
        assert!(persisted);
        assert!(!loaded.cep_debug_mode);
        assert_eq!(loaded.last_page, "addons");
        assert_eq!(loaded.confirmed_permissions.get("flexai"), Some(&true));

        let raw_with_bom = format!("\u{feff}{}", fs::read_to_string(&saved).unwrap());
        fs::write(&saved, raw_with_bom).unwrap();
        let (loaded_bom, _, _) = load_or_default(&base).expect("load BOM settings");
        assert_eq!(loaded_bom.last_page, "addons");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn validates_directory_paths_strictly() {
        assert!(!validate_directory_path("").valid);
        assert!(!validate_directory_path("relative\\models").valid);
        assert!(!validate_directory_path("C:\\bad*path\\models").valid);

        let base = std::env::temp_dir().join(format!(
            "fpm_dir_val_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let existing = validate_directory_path(&base.to_string_lossy());
        assert!(existing.valid);
        assert!(existing.exists);
        assert!(existing.writable);

        let nested = validate_directory_path(&base.join("new_sub").to_string_lossy());
        assert!(nested.valid);
        assert!(!nested.exists);
        assert!(nested.writable);

        let file_path = base.join("afile.txt");
        fs::write(&file_path, b"hi").unwrap();
        let file_res = validate_directory_path(&file_path.to_string_lossy());
        assert!(!file_res.valid);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn exports_and_restores_backup_with_pre_restore_snapshot() {
        let base = std::env::temp_dir().join(format!(
            "fpm_backup_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let mut s = AppSettings::default();
        s.cep_debug_mode = true;
        s.stt_models_dir = base.join("models_v1").to_string_lossy().to_string();
        write_settings(&base, &s).unwrap();

        let exported = export_config_backup(&base, None, "manual").expect("export backup");
        assert!(Path::new(&exported.path).is_file());

        // Mutate current settings, then restore backup
        s.cep_debug_mode = false;
        write_settings(&base, &s).unwrap();

        let (restored, _, pre_restore) =
            restore_config_backup(&base, Path::new(&exported.path), true).expect("restore backup");
        assert!(restored.cep_debug_mode);
        assert!(Path::new(&pre_restore.path).is_file());

        let backups = list_config_backups(&base);
        assert!(backups.len() >= 2);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_unc_device_traversal_and_reserved_paths() {
        for bad in [
            "",
            "relative\\dir",
            "\\\\server\\share\\models",
            "//server/share/models",
            "\\\\.\\PhysicalDrive0",
            "\\\\?\\C:\\Temp",
            "C:\\Temp\\..\\Windows",
            "C:\\Temp\\.\\sub",
            "C:/Temp/./sub",
            "C:\\Temp\\.",
            "C:\\Temp\\..",
            "C:\\Temp\\file:stream",
            "C:\\Temp\\CON",
            "C:\\Temp\\NUL\\sub",
            "C:\\Temp\\PRN",
            "C:\\Temp\\AUX",
            "C:\\Temp\\COM1",
            "C:\\Temp\\LPT9",
            "C:\\Temp\\bad\npath",
        ] {
            assert!(
                !validate_directory_path(bad).valid,
                "expected validate_directory_path to reject '{}'",
                bad
            );
            assert!(
                validate_windows_local_path(bad).is_err(),
                "expected validate_windows_local_path to reject '{}'",
                bad
            );
        }
    }

    #[test]
    fn backup_export_blocks_arbitrary_paths_and_unconfirmed_overwrites() {
        let base = std::env::temp_dir().join(format!(
            "fpm_backup_sec_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let cfg = base.join("cfg");
        let outside = base.join("outside.json");
        fs::create_dir_all(&cfg).unwrap();
        fs::write(&outside, b"ORIGINAL_OUTSIDE_CONTENT").unwrap();

        let mut s = AppSettings::default();
        s.stt_models_dir = base.join("models").to_string_lossy().to_string();
        write_settings(&cfg, &s).unwrap();

        // Arbitrary destination outside cfg/backups must fail without touching the file.
        assert!(export_config_backup(&cfg, Some(&outside), "manual").is_err());
        assert_eq!(fs::read_to_string(&outside).unwrap(), "ORIGINAL_OUTSIDE_CONTENT");

        // Traversal, directory, and non-.json destinations must fail.
        let backups_dir = backups_dir_path(&cfg);
        fs::create_dir_all(&backups_dir).unwrap();
        assert!(export_config_backup(&cfg, Some(&backups_dir), "manual").is_err());
        assert!(export_config_backup(&cfg, Some(&backups_dir.join("bad.txt")), "manual").is_err());
        assert!(export_config_backup(&cfg, Some(&backups_dir.join("..\\escape.json")), "manual").is_err());
        assert!(export_config_backup(&cfg, Some(Path::new("\\\\server\\share\\b.json")), "manual").is_err());

        // Creating a new backup inside backups_dir succeeds.
        let target = backups_dir.join("named-backup.json");
        let first = export_config_backup_checked(&cfg, Some(&target), "manual", false)
            .expect("new file inside backups_dir succeeds");
        assert!(Path::new(&first.path).is_file());

        // Existing file cannot be overwritten when overwrite_confirmed == false.
        fs::write(&target, b"SENTINEL_KEEP").unwrap();
        assert!(export_config_backup_checked(&cfg, Some(&target), "manual", false).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "SENTINEL_KEEP");

        // Explicit overwrite_confirmed == true replaces safely.
        assert!(export_config_backup_checked(&cfg, Some(&target), "manual", true).is_ok());
        assert_ne!(fs::read_to_string(&target).unwrap(), "SENTINEL_KEEP");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn restore_enforces_confirmation_and_validates_settings_and_catalog() {
        let base = std::env::temp_dir().join(format!(
            "fpm_restore_sec_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        let cfg = base.join("cfg");
        fs::create_dir_all(&cfg).unwrap();

        let mut s = AppSettings::default();
        s.stt_models_dir = base.join("models").to_string_lossy().to_string();
        write_settings(&cfg, &s).unwrap();
        let exported = export_config_backup(&cfg, None, "manual").unwrap();

        // Fails closed when confirmed == false
        assert!(restore_config_backup(&cfg, Path::new(&exported.path), false).is_err());

        // Rejects non-.json restore path
        let txt_path = base.join("not_json.txt");
        fs::write(&txt_path, b"{}").unwrap();
        assert!(restore_config_backup(&cfg, &txt_path, true).is_err());

        // Rejects backup containing malicious active_python_path
        let evil_py_backup = backups_dir_path(&cfg).join("evil_py.json");
        let mut bad_bundle: SettingsBackupBundle =
            serde_json::from_str(&fs::read_to_string(&exported.path).unwrap()).unwrap();
        bad_bundle.settings.active_python_path = Some("C:\\Windows\\System32\\cmd.exe".to_string());
        fs::write(&evil_py_backup, serde_json::to_string_pretty(&bad_bundle).unwrap()).unwrap();
        assert!(restore_config_backup(&cfg, &evil_py_backup, true).is_err());

        // Rejects backup containing traversal CatalogProduct.id
        let evil_cat_backup = backups_dir_path(&cfg).join("evil_cat.json");
        let mut bad_cat_bundle: SettingsBackupBundle =
            serde_json::from_str(&fs::read_to_string(&exported.path).unwrap()).unwrap();
        bad_cat_bundle.catalog.push(CatalogProduct {
            id: "../escape".to_string(),
            initials: "EV".to_string(),
            name: "Evil".to_string(),
            description: "Evil".to_string(),
            category: "local-package".to_string(),
            bundle_id: "com.evil".to_string(),
            install_dir_name: "evil".to_string(),
            host: "Test".to_string(),
            latest_version: "1.0.0".to_string(),
            available: true,
            requires_license: false,
            compatibility: None,
            versions: Vec::new(),
        });
        fs::write(&evil_cat_backup, serde_json::to_string_pretty(&bad_cat_bundle).unwrap()).unwrap();
        assert!(restore_config_backup(&cfg, &evil_cat_backup, true).is_err());

        // Rejects invalid AppSettings fields in validate_app_settings
        let mut bad_page = s.clone();
        bad_page.last_page = "../evil".to_string();
        assert!(validate_app_settings(&bad_page, None).is_err());

        let mut bad_unc_dir = s.clone();
        bad_unc_dir.stt_models_dir = "\\\\server\\share\\models".to_string();
        assert!(validate_app_settings(&bad_unc_dir, None).is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn inspects_pe_header_and_vs_fixedfileinfo_version_readonly() {
        let base = std::env::temp_dir().join(format!(
            "fpm_pe_inspect_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        // Construct a minimal PE32+ image with a .rsrc section at RVA 0x2000 / FileOffset 0x200
        // holding a 3-level RT_VERSION resource containing VS_FIXEDFILEINFO 2.3.4.5.
        let mut pe = vec![0u8; 0x600];
        pe[0..2].copy_from_slice(b"MZ");
        pe[60..64].copy_from_slice(&0x80u32.to_le_bytes());

        let p = 0x80usize;
        pe[p..p + 4].copy_from_slice(b"PE\0\0");
        pe[p + 4..p + 6].copy_from_slice(&0x8664u16.to_le_bytes()); // x64
        pe[p + 6..p + 8].copy_from_slice(&1u16.to_le_bytes()); // 1 section
        pe[p + 20..p + 22].copy_from_slice(&240u16.to_le_bytes()); // OptionalHeader size
        pe[p + 22..p + 24].copy_from_slice(&0x0022u16.to_le_bytes());
        let opt = p + 24;
        pe[opt..opt + 2].copy_from_slice(&0x020Bu16.to_le_bytes()); // PE32+
        // DataDirectory[2] = Resource (opt + 112 + 16)
        let dd_rsrc = opt + 112 + 16;
        pe[dd_rsrc..dd_rsrc + 4].copy_from_slice(&0x2000u32.to_le_bytes());
        pe[dd_rsrc + 4..dd_rsrc + 8].copy_from_slice(&0x200u32.to_le_bytes());

        // Section header right after OptionalHeader: .rsrc
        let sec = opt + 240;
        pe[sec..sec + 5].copy_from_slice(b".rsrc");
        pe[sec + 8..sec + 12].copy_from_slice(&0x400u32.to_le_bytes()); // VirtualSize
        pe[sec + 12..sec + 16].copy_from_slice(&0x2000u32.to_le_bytes()); // VirtualAddress
        pe[sec + 16..sec + 20].copy_from_slice(&0x400u32.to_le_bytes()); // SizeOfRawData
        pe[sec + 20..sec + 24].copy_from_slice(&0x200u32.to_le_bytes()); // PointerToRawData

        // Level 1 dir at 0x200: 1 ID entry (Type=16 RT_VERSION -> subdir 0x18)
        let rsrc = 0x200usize;
        pe[rsrc + 14..rsrc + 16].copy_from_slice(&1u16.to_le_bytes());
        pe[rsrc + 16..rsrc + 20].copy_from_slice(&16u32.to_le_bytes());
        pe[rsrc + 20..rsrc + 24].copy_from_slice(&(0x8000_0000u32 | 0x18).to_le_bytes());
        // Level 2 dir at 0x218: 1 ID entry (Name=1 -> subdir 0x30)
        pe[rsrc + 0x18 + 14..rsrc + 0x18 + 16].copy_from_slice(&1u16.to_le_bytes());
        pe[rsrc + 0x18 + 16..rsrc + 0x18 + 20].copy_from_slice(&1u32.to_le_bytes());
        pe[rsrc + 0x18 + 20..rsrc + 0x18 + 24].copy_from_slice(&(0x8000_0000u32 | 0x30).to_le_bytes());
        // Level 3 dir at 0x230: 1 ID entry (Lang=1033 -> leaf 0x48)
        pe[rsrc + 0x30 + 14..rsrc + 0x30 + 16].copy_from_slice(&1u16.to_le_bytes());
        pe[rsrc + 0x30 + 16..rsrc + 0x30 + 20].copy_from_slice(&1033u32.to_le_bytes());
        pe[rsrc + 0x30 + 20..rsrc + 0x30 + 24].copy_from_slice(&0x48u32.to_le_bytes());
        // Leaf DATA_ENTRY at 0x248: RVA 0x2080 (offset 0x280), size 92
        pe[rsrc + 0x48..rsrc + 0x48 + 4].copy_from_slice(&0x2080u32.to_le_bytes());
        pe[rsrc + 0x48 + 4..rsrc + 0x48 + 8].copy_from_slice(&92u32.to_le_bytes());
        // VS_VERSIONINFO + VS_FIXEDFILEINFO at 0x280
        let v = 0x280usize;
        pe[v..v + 2].copy_from_slice(&92u16.to_le_bytes());
        pe[v + 2..v + 4].copy_from_slice(&52u16.to_le_bytes());
        let ffi = v + 40;
        pe[ffi..ffi + 4].copy_from_slice(&0xFEEF_04BDu32.to_le_bytes());
        pe[ffi + 8..ffi + 12].copy_from_slice(&((2u32 << 16) | 3u32).to_le_bytes());
        pe[ffi + 12..ffi + 16].copy_from_slice(&((4u32 << 16) | 5u32).to_le_bytes());

        let valid_pe = base.join("sample.aex");
        fs::write(&valid_pe, &pe).unwrap();
        let res = inspect_pe_file_readonly(&valid_pe);
        assert!(res.pe_valid);
        assert_eq!(res.machine.as_deref(), Some("x64"));
        assert_eq!(res.is_64bit, Some(true));
        assert_eq!(res.file_version.as_deref(), Some("2.3.4.5"));

        let bad_pe = base.join("corrupt.aex");
        fs::write(&bad_pe, b"corrupt_bytes").unwrap();
        assert!(!inspect_pe_file_readonly(&bad_pe).pe_valid);

        let _ = fs::remove_dir_all(&base);
    }
}

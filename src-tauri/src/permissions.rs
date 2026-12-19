use crate::panels::{self, CsxsDebugEntry};
use crate::storage;
use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::Command;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

#[derive(Debug, Clone, Serialize)]
pub struct FolderPermissionStatus {
    pub id: String,
    pub label: String,
    pub scope: String,
    pub path: String,
    pub exists: bool,
    pub writable: bool,
    pub requires_elevation: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct WindowsConsentEntry {
    pub capability: String,
    pub label: String,
    pub registry_path: String,
    pub state: String,
    pub desktop_apps_allowed: Option<String>,
    pub privacy_uri: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PermissionsSnapshot {
    pub folders: Vec<FolderPermissionStatus>,
    pub consent_entries: Vec<WindowsConsentEntry>,
    pub csxs_keys: Vec<CsxsDebugEntry>,
    pub csxs_debug_enabled: bool,
}

fn test_dir_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".__fpm_probe_{}.tmp", std::process::id()));
    match OpenOptions::new().create_new(true).write(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn inspect_folder_access(
    id: &str,
    label: &str,
    scope: &str,
    path: PathBuf,
) -> FolderPermissionStatus {
    let exists = path.is_dir();
    if exists {
        let writable = test_dir_writable(&path);
        let requires_elevation = scope == "shared" && !writable;
        let note = if writable {
            "Directory exists and is writable by the current user.".to_string()
        } else if requires_elevation {
            "Read-only to standard user; modifying ACLs requires explicit confirmation & Administrator UAC approval.".to_string()
        } else {
            "Directory exists but write probe was denied.".to_string()
        };
        FolderPermissionStatus {
            id: id.to_string(),
            label: label.to_string(),
            scope: scope.to_string(),
            path: path.to_string_lossy().to_string(),
            exists: true,
            writable,
            requires_elevation,
            note,
        }
    } else {
        let parent_writable = path.parent().map(test_dir_writable).unwrap_or(false);
        let requires_elevation = scope == "shared" && !parent_writable;
        FolderPermissionStatus {
            id: id.to_string(),
            label: label.to_string(),
            scope: scope.to_string(),
            path: path.to_string_lossy().to_string(),
            exists: false,
            writable: parent_writable,
            requires_elevation,
            note: if parent_writable {
                "Folder does not exist yet; parent directory is writable.".to_string()
            } else {
                "Folder does not exist on disk (typical if Adobe CEP/MediaCore is not installed or is read-only).".to_string()
            },
        }
    }
}

pub fn shared_folder_targets() -> Vec<(&'static str, &'static str, PathBuf)> {
    let mut out = Vec::new();
    if let Some(pf86) = std::env::var_os("ProgramFiles(x86)").map(PathBuf::from) {
        out.push((
            "shared_cep",
            "Shared Adobe CEP Extensions",
            pf86.join("Common Files").join("Adobe").join("CEP").join("extensions"),
        ));
    }
    if let Some(pf) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
        out.push((
            "mediacore",
            "Adobe Common MediaCore Plug-ins",
            pf.join("Adobe").join("Common").join("Plug-ins").join("7.0").join("MediaCore"),
        ));
    }
    out
}

pub fn read_windows_consent_store() -> Vec<WindowsConsentEntry> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let specs = [
        (
            "microphone",
            "Windows Microphone Privacy",
            "ms-settings:privacy-microphone",
        ),
        (
            "webcam",
            "Windows Camera Privacy",
            "ms-settings:privacy-webcam",
        ),
    ];

    specs
        .into_iter()
        .map(|(cap, label, uri)| {
            let sub_path = format!(
                "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\{}",
                cap
            );
            let mut state = "Unset".to_string();
            let mut desktop_allowed = None;
            if let Ok(key) = hkcu.open_subkey_with_flags(&sub_path, KEY_READ) {
                if let Ok(val) = key.get_value::<String, _>("Value") {
                    state = val;
                }
                let non_packaged_path = format!("{}\\NonPackaged", sub_path);
                if let Ok(np_key) = hkcu.open_subkey_with_flags(&non_packaged_path, KEY_READ) {
                    if let Ok(val) = np_key.get_value::<String, _>("Value") {
                        desktop_allowed = Some(val);
                    }
                }
            }
            WindowsConsentEntry {
                capability: cap.to_string(),
                label: label.to_string(),
                registry_path: format!("HKCU\\{}", sub_path),
                state,
                desktop_apps_allowed: desktop_allowed,
                privacy_uri: uri.to_string(),
            }
        })
        .collect()
}

pub fn inspect_permissions_snapshot(config_dir: &Path, packages_dir: &Path) -> PermissionsSnapshot {
    let mut folders = Vec::new();
    folders.push(inspect_folder_access(
        "app_config",
        "App Configuration & Catalog Directory",
        "user",
        config_dir.to_path_buf(),
    ));
    folders.push(inspect_folder_access(
        "app_packages",
        "Managed Local Packages Directory",
        "user",
        packages_dir.to_path_buf(),
    ));

    if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
        folders.push(inspect_folder_access(
            "user_cep",
            "User Adobe CEP Extensions",
            "user",
            appdata.join("Adobe").join("CEP").join("extensions"),
        ));
    }

    for (id, label, path) in shared_folder_targets() {
        folders.push(inspect_folder_access(id, label, "shared", path));
    }

    let consent_entries = read_windows_consent_store();
    let (csxs_debug_enabled, csxs_keys) = panels::read_csxs_debug_registry();

    PermissionsSnapshot {
        folders,
        consent_entries,
        csxs_keys,
        csxs_debug_enabled,
    }
}

pub fn validate_csxs_version(ver: &str) -> Result<&'static str, String> {
    match ver.trim() {
        "9" => Ok("9"),
        "10" => Ok("10"),
        "11" => Ok("11"),
        "12" => Ok("12"),
        "13" => Ok("13"),
        "14" => Ok("14"),
        other => Err(format!(
            "Invalid Adobe CSXS version identifier '{}'; allowed versions are 9 through 14.",
            other
        )),
    }
}

pub fn validate_csxs_debug_value(val: &str) -> Result<&'static str, String> {
    match val.trim() {
        "1" => Ok("1"),
        "0" => Ok("0"),
        other => Err(format!(
            "Invalid PlayerDebugMode registry value '{}'; only '0' or '1' is allowed.",
            other
        )),
    }
}

pub fn build_csxs_registry_subkey(ver: &str) -> Result<String, String> {
    let valid_ver = validate_csxs_version(ver)?;
    Ok(format!("Software\\Adobe\\CSXS.{}", valid_ver))
}

pub fn apply_csxs_debug_registry(enable: bool, confirmed: bool) -> Result<Vec<CsxsDebugEntry>, String> {
    if !confirmed {
        return Err(
            "Explicit user confirmation is required before modifying HKCU Adobe CSXS registry keys."
                .to_string(),
        );
    }

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let target_val = validate_csxs_debug_value(if enable { "1" } else { "0" })?;
    for ver in ["9", "10", "11", "12", "13", "14"] {
        let sub = build_csxs_registry_subkey(ver)?;
        let (key, _) = hkcu
            .create_subkey_with_flags(&sub, KEY_READ | KEY_SET_VALUE)
            .map_err(|e| format!("Failed opening/creating HKCU\\{}: {}", sub, e))?;
        key.set_value("PlayerDebugMode", &target_val)
            .map_err(|e| format!("Failed writing PlayerDebugMode in HKCU\\{}: {}", sub, e))?;
    }

    let (_, updated) = panels::read_csxs_debug_registry();
    Ok(updated)
}

pub fn allowed_privacy_uri(capability: &str) -> Result<&'static str, String> {
    match capability.trim().to_lowercase().as_str() {
        "microphone" => Ok("ms-settings:privacy-microphone"),
        "webcam" => Ok("ms-settings:privacy-webcam"),
        "privacy" => Ok("ms-settings:privacy"),
        other => Err(format!("Unsupported Windows privacy capability '{}'.", other)),
    }
}

pub fn open_windows_privacy_settings(capability: &str, confirmed: bool) -> Result<&'static str, String> {
    if !confirmed {
        return Err(
            "Explicit confirmation is required before launching Windows Privacy Settings."
                .to_string(),
        );
    }
    let uri = allowed_privacy_uri(capability)?;
    let cmd_exe = storage::resolve_system_executable("cmd")?;
    Command::new(cmd_exe)
        .args(["/C", "start", "", uri])
        .spawn()
        .map_err(|e| format!("Failed launching {}: {}", uri, e))?;
    Ok(uri)
}

pub const OFFICIAL_PYTHON_DOWNLOAD_URL: &str = "https://www.python.org/downloads/windows/";

pub fn open_official_python_download(confirmed: bool) -> Result<&'static str, String> {
    if !confirmed {
        return Err(
            "Explicit confirmation is required before opening the official Python download page."
                .to_string(),
        );
    }
    let url = OFFICIAL_PYTHON_DOWNLOAD_URL;
    if !url.starts_with("https://www.python.org/") {
        return Err("Refusing unapproved Python download URL.".to_string());
    }
    let cmd_exe = storage::resolve_system_executable("cmd")?;
    Command::new(cmd_exe)
        .args(["/C", "start", "", url])
        .spawn()
        .map_err(|e| format!("Failed opening {}: {}", url, e))?;
    Ok(url)
}

pub fn validate_acl_target_path(target_id: &str) -> Result<PathBuf, String> {
    let (_, _, path) = shared_folder_targets()
        .into_iter()
        .find(|(id, _, _)| *id == target_id)
        .ok_or_else(|| format!("Unknown shared folder target '{}'.", target_id))?;

    let validated = storage::validate_windows_local_path(&path.to_string_lossy())?;
    let meta = fs::symlink_metadata(&validated).map_err(|_| {
        format!(
            "Target shared folder does not exist on disk ({}). Skipping UAC change.",
            validated.display()
        )
    })?;
    if meta.file_type().is_symlink() {
        return Err(format!(
            "Refusing UAC ACL modification on symbolic link/junction ({}).",
            validated.display()
        ));
    }
    if !meta.is_dir() {
        return Err(format!(
            "Target shared path is not a directory ({}). Skipping UAC change.",
            validated.display()
        ));
    }
    storage::canonicalize_existing_or_ancestor(&validated)
}

pub fn request_shared_folder_acl_elevation(
    target_id: &str,
    confirmed: bool,
) -> Result<String, String> {
    if !confirmed {
        return Err(
            "Explicit confirmation is required before requesting Administrator UAC permission changes."
                .to_string(),
        );
    }

    let canonical_target = validate_acl_target_path(target_id)?;
    let path_str = canonical_target.to_string_lossy().to_string();
    let ps_exe = storage::resolve_system_executable("powershell")?;
    let icacls_exe = storage::resolve_system_executable("icacls")?;
    let icacls_str = icacls_exe.to_string_lossy().to_string();

    // Pass target & binary via environment variables (no PowerShell string interpolation).
    let ps_script = concat!(
        "$t = $env:FPM_ACL_TARGET; ",
        "$exe = $env:FPM_ICACLS_EXE; ",
        "$arg = '\"' + $t + '\"'; ",
        "Start-Process -FilePath $exe -ArgumentList @($arg,'/grant','*S-1-5-32-545:(OI)(CI)M','/T','/C') -Verb RunAs -Wait"
    );

    let out = Command::new(ps_exe)
        .env("FPM_ACL_TARGET", &path_str)
        .env("FPM_ICACLS_EXE", &icacls_str)
        .args(["-NoProfile", "-Command", ps_script])
        .output()
        .map_err(|e| format!("Failed launching UAC prompt: {}", e))?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            "Elevation request was cancelled or did not complete.".to_string()
        } else {
            format!("Elevation failed or cancelled: {}", stderr)
        });
    }

    Ok(path_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspects_writable_temp_and_missing_dir() {
        let base = std::env::temp_dir().join(format!(
            "flex_pm_perm_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let present = inspect_folder_access("t1", "Temp", "user", base.clone());
        assert!(present.exists);
        assert!(present.writable);
        assert!(!present.requires_elevation);

        let missing = inspect_folder_access("t2", "Missing", "user", base.join("nested_missing"));
        assert!(!missing.exists);
        assert!(missing.writable);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn fails_closed_when_not_explicitly_confirmed() {
        let reg = apply_csxs_debug_registry(true, false);
        assert!(reg.is_err());

        let priv_res = open_windows_privacy_settings("microphone", false);
        assert!(priv_res.is_err());

        let acl = request_shared_folder_acl_elevation("shared_cep", false);
        assert!(acl.is_err());

        let py_dl = open_official_python_download(false);
        assert!(py_dl.is_err());
        assert_eq!(
            OFFICIAL_PYTHON_DOWNLOAD_URL,
            "https://www.python.org/downloads/windows/"
        );
    }

    #[test]
    fn validates_privacy_uri_allowlist() {
        assert_eq!(
            allowed_privacy_uri("microphone").unwrap(),
            "ms-settings:privacy-microphone"
        );
        assert_eq!(
            allowed_privacy_uri("WEBCAM").unwrap(),
            "ms-settings:privacy-webcam"
        );
        assert_eq!(
            allowed_privacy_uri(" privacy ").unwrap(),
            "ms-settings:privacy"
        );
        assert!(allowed_privacy_uri("arbitrary:evil").is_err());
        assert!(allowed_privacy_uri("ms-settings:privacy-microphone").is_err());
        assert!(allowed_privacy_uri("microphone & calc.exe").is_err());
        assert!(allowed_privacy_uri("").is_err());
    }

    #[test]
    fn validates_csxs_versions_and_values_strictly() {
        for v in ["9", "10", "11", "12", "13", "14"] {
            assert_eq!(validate_csxs_version(v).unwrap(), v);
            assert_eq!(
                build_csxs_registry_subkey(v).unwrap(),
                format!("Software\\Adobe\\CSXS.{}", v)
            );
        }
        for bad_ver in ["8", "15", "", "CSXS.11", "9\\..\\Run", "11\0evil"] {
            assert!(validate_csxs_version(bad_ver).is_err(), "expected err for {}", bad_ver);
            assert!(build_csxs_registry_subkey(bad_ver).is_err());
        }

        assert_eq!(validate_csxs_debug_value("0").unwrap(), "0");
        assert_eq!(validate_csxs_debug_value("1").unwrap(), "1");
        for bad_val in ["", "2", "true", "false", "1\0", "0;calc"] {
            assert!(validate_csxs_debug_value(bad_val).is_err(), "expected err for {}", bad_val);
        }
    }

    #[test]
    fn rejects_invalid_acl_targets_even_when_confirmed() {
        for bad in ["", "unknown", "..\\..\\Windows", "C:\\Windows\\System32"] {
            assert!(validate_acl_target_path(bad).is_err());
            assert!(request_shared_folder_acl_elevation(bad, true).is_err());
        }
    }
}

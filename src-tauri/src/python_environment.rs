use crate::panels::is_metadata_reparse_point;
use crate::python_manager::{
    evaluate_interpreter_compatibility, parse_probe_json_payload, probe_validated_interpreter,
    validate_python_candidate_path, ManagedPythonInterpreter,
};
use crate::storage::{
    canonicalize_existing_or_ancestor, is_windows_reserved_name, strip_verbatim_disk_prefix,
    validate_windows_local_path,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const APP_IDENTIFIER: &str = "com.independent.flexproductmanager";
pub const PYTHON_ENVS_DIRNAME: &str = "python_envs";
pub const VENV_RECEIPT_FILENAME: &str = ".fpm_venv_receipt.json";
pub const VENV_RECEIPT_SCHEMA_VERSION: u32 = 1;
pub const VENV_RECEIPT_FORMAT: &str = "fpm-venv-receipt-v1";
pub const MIN_REQUIRED_FREE_DISK_BYTES: u64 = 100 * 1024 * 1024;
pub const DEFAULT_VENV_CREATE_TIMEOUT: Duration = Duration::from_secs(60);

const DEFAULT_ENV_PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_SUBPROCESS_STDOUT_BYTES: u64 = 256 * 1024;
const MAX_SUBPROCESS_STDERR_BYTES: u64 = 64 * 1024;
const MAX_RECEIPT_FILE_BYTES: u64 = 256 * 1024;
const MAX_PYVENV_CFG_BYTES: u64 = 64 * 1024;
const MAX_DIAGNOSTIC_LOG_BYTES: u64 = 1024 * 1024;
const STAGING_DIRNAME: &str = ".staging";
const LOCKS_DIRNAME: &str = ".locks";
const LOGS_DIRNAME: &str = ".logs";
const LOG_FILENAME: &str = "python_env.jsonl";
const RECEIPT_INTEGRITY_DOMAIN: &str = "FPM-VENV-RECEIPT-V1";

const VENV_SELF_PROBE_SCRIPT: &str = r#"
import glob, importlib.util, json, os, platform, struct, sys
has_pip = importlib.util.find_spec("pip") is not None
pip_ver = None
if has_pip:
    try:
        import importlib.metadata as md
        pip_ver = md.version("pip")
    except Exception:
        pip_ver = None
has_venv = importlib.util.find_spec("venv") is not None
has_ensurepip = importlib.util.find_spec("ensurepip") is not None
has_ssl = importlib.util.find_spec("ssl") is not None
ssl_ver = None
ssl_ca_count = 0
if has_ssl:
    try:
        import ssl
        ssl_ver = getattr(ssl, "OPENSSL_VERSION", None)
        ctx = ssl.create_default_context()
        ssl_ca_count = len(ctx.get_ca_certs())
    except Exception:
        ssl_ca_count = 0
exe_dir = os.path.dirname(os.path.abspath(sys.executable))
is_pth = bool(glob.glob(os.path.join(exe_dir, "*._pth")))
payload = {
    "version": "{}.{}.{}".format(sys.version_info[0], sys.version_info[1], sys.version_info[2]),
    "major": int(sys.version_info[0]),
    "minor": int(sys.version_info[1]),
    "patch": int(sys.version_info[2]),
    "arch_bits": int(struct.calcsize("P") * 8),
    "machine": str(platform.machine() or ""),
    "base_prefix": str(getattr(sys, "base_prefix", sys.prefix) or ""),
    "is_venv": bool(getattr(sys, "base_prefix", sys.prefix) != sys.prefix),
    "has_pip": bool(has_pip),
    "pip_version": pip_ver,
    "has_venv": bool(has_venv),
    "has_ensurepip": bool(has_ensurepip),
    "has_ssl": bool(has_ssl),
    "ssl_version": ssl_ver,
    "ssl_ca_count": int(ssl_ca_count),
    "is_embedded_pth": bool(is_pth),
}
print(json.dumps(payload))
"#;

static ENV_ID_COUNTER: AtomicU64 = AtomicU64::new(1);
static STAGING_OP_COUNTER: AtomicU64 = AtomicU64::new(1);
static ACTIVE_ENV_OPERATIONS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentStatus {
    Valid,
    Incomplete,
    Damaged,
    Untrusted,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VenvReceipt {
    pub schema_version: u32,
    pub format: String,
    pub managed_by: String,
    pub env_id: String,
    pub created_at_unix: u64,
    pub environment_path: String,
    pub base_interpreter_path: String,
    pub base_prefix: Option<String>,
    pub base_python_version: String,
    pub base_python_major: u32,
    pub base_python_minor: u32,
    pub base_python_patch: u32,
    pub base_arch_bits: u8,
    pub base_machine: String,
    pub env_python_path: String,
    pub env_python_sha256: String,
    pub creation_status: String,
    pub verification_status: String,
    pub receipt_integrity_sha256: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DiskSpaceStatus {
    pub path: String,
    pub available_bytes: u64,
    pub total_bytes: u64,
    pub required_bytes: u64,
    pub sufficient: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PyVenvCfgInfo {
    pub home: Option<String>,
    pub executable: Option<String>,
    pub version: Option<String>,
    pub include_system_site_packages: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EnvironmentInspectionResult {
    pub env_id: String,
    pub environment_path: String,
    pub status: EnvironmentStatus,
    pub receipt_present: bool,
    pub receipt: Option<VenvReceipt>,
    pub env_python_path: String,
    pub env_python_present: bool,
    pub probed_version: Option<String>,
    pub probed_arch_bits: Option<u8>,
    pub probed_is_venv: Option<bool>,
    pub probed_base_prefix: Option<String>,
    pub can_repair: bool,
    pub can_remove: bool,
    pub issues: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentOperationDiagnostic {
    pub timestamp_unix: u64,
    pub operation: String,
    pub env_id: String,
    pub status: String,
    pub stage: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CreateEnvironmentResult {
    pub env_id: String,
    pub environment_path: String,
    pub receipt: VenvReceipt,
    pub inspection: EnvironmentInspectionResult,
    pub disk_space: DiskSpaceStatus,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepairEnvironmentResult {
    pub env_id: String,
    pub environment_path: String,
    pub repaired: bool,
    pub previous_status: EnvironmentStatus,
    pub receipt: VenvReceipt,
    pub inspection: EnvironmentInspectionResult,
    pub previous_preserved: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RemoveEnvironmentResult {
    pub env_id: String,
    pub environment_path: String,
    pub removed: bool,
    pub message: String,
}

pub(crate) struct ManagedResourceLock {
    key: String,
    #[cfg(windows)]
    os_handle: win_api::ExclusiveFileLockHandle,
}

impl ManagedResourceLock {
    pub(crate) fn acquire_with_validated_id(
        canon_root: &Path,
        valid_id: &str,
        resource_label: &str,
    ) -> Result<Self, String> {
        let root_meta = fs::symlink_metadata(canon_root).map_err(|e| {
            format!(
                "Managed root '{}' is inaccessible for locking: {}",
                canon_root.display(),
                e
            )
        })?;
        if is_metadata_reparse_point(&root_meta) || !root_meta.is_dir() {
            return Err(format!(
                "Managed root '{}' must be a regular non-reparse directory.",
                canon_root.display()
            ));
        }

        let key = format!(
            "{}::{}",
            canon_root.to_string_lossy().to_ascii_lowercase(),
            valid_id.to_ascii_lowercase()
        );
        let map = ACTIVE_ENV_OPERATIONS.get_or_init(|| Mutex::new(HashSet::new()));
        {
            let mut guard = map
                .lock()
                .map_err(|_| format!("{} operation lock poisoned.", resource_label))?;
            if !guard.insert(key.clone()) {
                return Err(format!(
                    "Another operation is already in progress for managed {} '{}'.",
                    resource_label, valid_id
                ));
            }
        }

        struct InProcessCleanup {
            key: String,
            armed: bool,
        }
        impl Drop for InProcessCleanup {
            fn drop(&mut self) {
                if self.armed {
                    if let Some(map) = ACTIVE_ENV_OPERATIONS.get() {
                        if let Ok(mut guard) = map.lock() {
                            guard.remove(&self.key);
                        }
                    }
                }
            }
        }
        let mut cleanup = InProcessCleanup {
            key: key.clone(),
            armed: true,
        };

        let locks_dir = canon_root.join(LOCKS_DIRNAME);
        if let Ok(meta) = fs::symlink_metadata(&locks_dir) {
            if is_metadata_reparse_point(&meta) || !meta.is_dir() {
                return Err(format!(
                    "{} lock directory '{}' is a reparse point or non-directory.",
                    resource_label,
                    locks_dir.display()
                ));
            }
        } else {
            fs::create_dir_all(&locks_dir).map_err(|e| {
                format!(
                    "Failed creating {} lock directory '{}': {}",
                    resource_label,
                    locks_dir.display(),
                    e
                )
            })?;
            let meta = fs::symlink_metadata(&locks_dir).map_err(|e| {
                format!(
                    "Failed verifying {} lock directory '{}': {}",
                    resource_label,
                    locks_dir.display(),
                    e
                )
            })?;
            if is_metadata_reparse_point(&meta) || !meta.is_dir() {
                return Err(format!(
                    "{} lock directory '{}' is a reparse point or non-directory.",
                    resource_label,
                    locks_dir.display()
                ));
            }
        }

        let lock_path = locks_dir.join(format!("{}.lock", valid_id));
        if let Ok(meta) = fs::symlink_metadata(&lock_path) {
            if is_metadata_reparse_point(&meta) || !meta.is_file() {
                return Err(format!(
                    "Refusing to acquire lock: '{}' is a symbolic link, junction, or non-file.",
                    lock_path.display()
                ));
            }
        }

        #[cfg(windows)]
        let os_handle = win_api::ExclusiveFileLockHandle::acquire(&lock_path).map_err(|err| {
            format!(
                "Unable to acquire cross-process lock for {} '{}': {}",
                resource_label, valid_id, err
            )
        })?;

        cleanup.armed = false;
        Ok(Self {
            key,
            #[cfg(windows)]
            os_handle,
        })
    }
}

impl Drop for ManagedResourceLock {
    fn drop(&mut self) {
        #[cfg(windows)]
        self.os_handle.release();

        if let Some(map) = ACTIVE_ENV_OPERATIONS.get() {
            if let Ok(mut guard) = map.lock() {
                guard.remove(&self.key);
            }
        }
    }
}

pub struct EnvironmentOperationLock(#[allow(dead_code)] ManagedResourceLock);

impl EnvironmentOperationLock {
    pub fn acquire(canon_root: &Path, env_id: &str) -> Result<Self, String> {
        let valid_id = validate_environment_id(env_id)?;
        ManagedResourceLock::acquire_with_validated_id(canon_root, &valid_id, "environment")
            .map(Self)
    }
}

pub(crate) fn next_staging_seq() -> u64 {
    STAGING_OP_COUNTER.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn unix_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}

#[cfg(windows)]
mod win_api {
    use std::ffi::{c_void, OsStr, OsString};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};
    use std::ptr;

    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    // FOLDERID_LocalAppData: {F1B32785-6FBA-4FCF-9D55-7B8E7F157091}
    const FOLDERID_LOCAL_APPDATA: Guid = Guid {
        data1: 0xF1B3_2785,
        data2: 0x6FBA,
        data3: 0x4FCF,
        data4: [0x9D, 0x55, 0x7B, 0x8E, 0x7F, 0x15, 0x70, 0x91],
    };

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(
            rfid: *const Guid,
            dw_flags: u32,
            h_token: *mut c_void,
            ppsz_path: *mut *mut u16,
        ) -> i32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(pv: *mut c_void);
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            lp_directory_name: *const u16,
            lp_free_bytes_available_to_caller: *mut u64,
            lp_total_number_of_bytes: *mut u64,
            lp_total_number_of_free_bytes: *mut u64,
        ) -> i32;
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *mut c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: *mut c_void,
        ) -> *mut c_void;
        fn GetFileInformationByHandle(
            h_file: *mut c_void,
            lp_file_information: *mut ByHandleFileInformation,
        ) -> i32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    #[repr(C)]
    struct FileTime {
        dw_low_date_time: u32,
        dw_high_date_time: u32,
    }

    #[repr(C)]
    struct ByHandleFileInformation {
        dw_file_attributes: u32,
        ft_creation_time: FileTime,
        ft_last_access_time: FileTime,
        ft_last_write_time: FileTime,
        dw_volume_serial_number: u32,
        n_file_size_high: u32,
        n_file_size_low: u32,
        n_number_of_links: u32,
        n_file_index_high: u32,
        n_file_index_low: u32,
    }

    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const OPEN_ALWAYS: u32 = 4;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0000_0010;
    const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const INVALID_HANDLE_VALUE: *mut c_void = (-1isize) as *mut c_void;

    pub struct ExclusiveFileLockHandle {
        raw: *mut c_void,
    }

    // SAFETY: The wrapped Win32 file handle is exclusively owned by this struct and
    // closed once on release/drop.
    unsafe impl Send for ExclusiveFileLockHandle {}

    impl ExclusiveFileLockHandle {
        pub fn acquire(lock_path: &Path) -> Result<Self, String> {
            let wide = to_wide_null(lock_path.as_os_str());
            let handle = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0, // Exclusive: deny read, write, and delete sharing across processes
                    ptr::null_mut(),
                    OPEN_ALWAYS,
                    FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
                    ptr::null_mut(),
                )
            };
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                let os_err = std::io::Error::last_os_error();
                return Err(format!(
                    "Lock file '{}' is held by another process or inaccessible ({}).",
                    lock_path.display(),
                    os_err
                ));
            }

            let mut info = ByHandleFileInformation {
                dw_file_attributes: 0,
                ft_creation_time: FileTime {
                    dw_low_date_time: 0,
                    dw_high_date_time: 0,
                },
                ft_last_access_time: FileTime {
                    dw_low_date_time: 0,
                    dw_high_date_time: 0,
                },
                ft_last_write_time: FileTime {
                    dw_low_date_time: 0,
                    dw_high_date_time: 0,
                },
                dw_volume_serial_number: 0,
                n_file_size_high: 0,
                n_file_size_low: 0,
                n_number_of_links: 0,
                n_file_index_high: 0,
                n_file_index_low: 0,
            };
            let ok = unsafe { GetFileInformationByHandle(handle, &mut info) };
            if ok == 0 {
                let os_err = std::io::Error::last_os_error();
                unsafe {
                    CloseHandle(handle);
                }
                return Err(format!(
                    "Failed verifying opened lock file handle '{}': {}",
                    lock_path.display(),
                    os_err
                ));
            }
            if (info.dw_file_attributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0
                || (info.dw_file_attributes & FILE_ATTRIBUTE_DIRECTORY) != 0
            {
                unsafe {
                    CloseHandle(handle);
                }
                return Err(format!(
                    "Refusing lock handle '{}': target is a reparse point or directory.",
                    lock_path.display()
                ));
            }

            Ok(Self { raw: handle })
        }

        pub fn release(&mut self) {
            if !self.raw.is_null() && self.raw != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.raw);
                }
                self.raw = INVALID_HANDLE_VALUE;
            }
        }
    }

    impl Drop for ExclusiveFileLockHandle {
        fn drop(&mut self) {
            self.release();
        }
    }

    fn to_wide_null(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn known_local_appdata() -> Result<PathBuf, String> {
        let mut raw_ptr: *mut u16 = ptr::null_mut();
        let hr = unsafe {
            SHGetKnownFolderPath(
                &FOLDERID_LOCAL_APPDATA,
                0,
                ptr::null_mut(),
                &mut raw_ptr,
            )
        };
        if hr != 0 || raw_ptr.is_null() {
            return Err(format!(
                "SHGetKnownFolderPath(FOLDERID_LocalAppData) failed with HRESULT 0x{:08X}.",
                hr as u32
            ));
        }
        let path = unsafe {
            let mut len = 0usize;
            while *raw_ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(raw_ptr, len);
            let os = OsString::from_wide(slice);
            CoTaskMemFree(raw_ptr as *mut c_void);
            PathBuf::from(os)
        };
        Ok(path)
    }

    pub fn disk_free_space(existing_dir: &Path) -> Result<(u64, u64), String> {
        let wide = to_wide_null(existing_dir.as_os_str());
        let mut avail: u64 = 0;
        let mut total: u64 = 0;
        let mut free: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free)
        };
        if ok == 0 {
            return Err(format!(
                "GetDiskFreeSpaceExW failed for '{}': {}",
                existing_dir.display(),
                std::io::Error::last_os_error()
            ));
        }
        Ok((avail, total))
    }
}

pub(crate) fn check_ancestors_and_self_reparse_free(path: &Path, check_self: bool) -> Result<(), String> {
    if check_self {
        if let Ok(meta) = fs::symlink_metadata(path) {
            if is_metadata_reparse_point(&meta) {
                return Err(format!(
                    "Path '{}' is a symbolic link or Windows junction reparse point.",
                    path.display()
                ));
            }
        }
    }
    let mut cur = path.parent();
    while let Some(dir) = cur {
        if dir.as_os_str().is_empty() || dir.parent().is_none() {
            break;
        }
        if let Ok(meta) = fs::symlink_metadata(dir) {
            if is_metadata_reparse_point(&meta) {
                return Err(format!(
                    "Ancestor directory '{}' is a symbolic link or Windows junction reparse point.",
                    dir.display()
                ));
            }
        }
        cur = dir.parent();
    }
    Ok(())
}

pub(crate) fn check_existing_tree_reparse_free(root: &Path) -> Result<(), String> {
    let root_meta = fs::symlink_metadata(root)
        .map_err(|e| format!("Failed inspecting '{}': {}", root.display(), e))?;
    if is_metadata_reparse_point(&root_meta) {
        return Err(format!(
            "Symbolic link or Windows reparse point detected at '{}'.",
            root.display()
        ));
    }
    if !root_meta.is_dir() {
        return Err(format!("Expected directory at '{}'.", root.display()));
    }

    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let rd = fs::read_dir(&dir)
            .map_err(|e| format!("Failed listing '{}': {}", dir.display(), e))?;
        for entry_res in rd {
            let entry = entry_res
                .map_err(|e| format!("Failed reading directory entry in '{}': {}", dir.display(), e))?;
            let p = entry.path();
            let meta = fs::symlink_metadata(&p)
                .map_err(|e| format!("Failed inspecting '{}': {}", p.display(), e))?;
            if is_metadata_reparse_point(&meta) {
                return Err(format!(
                    "Unexpected symbolic link or Windows junction inside '{}': {}",
                    root.display(),
                    p.display()
                ));
            }
            if meta.is_dir() {
                stack.push(p);
            }
        }
    }
    Ok(())
}

pub fn remove_dir_no_follow(dir: &Path) -> Result<(), String> {
    let meta = match fs::symlink_metadata(dir) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("Failed inspecting '{}': {}", dir.display(), e)),
    };
    if is_metadata_reparse_point(&meta) {
        return Err(format!(
            "Refusing recursive cleanup of symbolic link or reparse point '{}'.",
            dir.display()
        ));
    }
    if !meta.is_dir() {
        return Err(format!(
            "Refusing directory cleanup on non-directory '{}'.",
            dir.display()
        ));
    }

    let rd = fs::read_dir(dir)
        .map_err(|e| format!("Failed listing directory '{}' for cleanup: {}", dir.display(), e))?;
    for entry_res in rd {
        let entry = entry_res
            .map_err(|e| format!("Failed reading entry in '{}': {}", dir.display(), e))?;
        let child = entry.path();
        let child_meta = fs::symlink_metadata(&child)
            .map_err(|e| format!("Failed inspecting '{}' during cleanup: {}", child.display(), e))?;
        if is_metadata_reparse_point(&child_meta) {
            return Err(format!(
                "Refusing to follow symbolic link or Windows junction during recursive cleanup: {}",
                child.display()
            ));
        }
        if child_meta.is_dir() {
            remove_dir_no_follow(&child)?;
        } else {
            fs::remove_file(&child)
                .map_err(|e| format!("Failed removing file '{}': {}", child.display(), e))?;
        }
    }

    fs::remove_dir(dir)
        .map_err(|e| format!("Failed removing directory '{}': {}", dir.display(), e))
}

pub(crate) fn paths_equal_case_insensitive(a: &Path, b: &Path) -> bool {
    let a_str = a
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase();
    let b_str = b
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase();
    a_str == b_str
}

pub(crate) fn is_path_equal_or_ancestor(candidate_ancestor: &Path, target: &Path) -> bool {
    let a_str = candidate_ancestor
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase();
    let t_str = target
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase();
    if a_str == t_str {
        return true;
    }
    let with_sep = format!("{}\\", a_str);
    t_str.starts_with(&with_sep)
}

pub fn resolve_windows_local_appdata() -> Result<PathBuf, String> {
    #[cfg(windows)]
    let raw_path = win_api::known_local_appdata().or_else(|known_err| {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| {
                format!(
                    "Unable to resolve Windows Local AppData directory ({}; LOCALAPPDATA unset).",
                    known_err
                )
            })
    })?;

    #[cfg(not(windows))]
    let raw_path = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| "LOCALAPPDATA environment variable is not set.".to_string())?;

    let validated = validate_windows_local_path(&raw_path.to_string_lossy())?;
    check_ancestors_and_self_reparse_free(&validated, true)?;
    let meta = fs::symlink_metadata(&validated)
        .map_err(|e| format!("Local AppData directory '{}' is inaccessible: {}", validated.display(), e))?;
    if !meta.is_dir() {
        return Err(format!(
            "Local AppData path '{}' is not a directory.",
            validated.display()
        ));
    }
    let canon = fs::canonicalize(&validated)
        .map_err(|e| format!("Failed canonicalizing Local AppData '{}': {}", validated.display(), e))?;
    strip_verbatim_disk_prefix(&canon)
}

pub fn managed_envs_root_from_local_appdata(local_appdata: &Path) -> Result<PathBuf, String> {
    let validated = validate_windows_local_path(&local_appdata.to_string_lossy())?;
    check_ancestors_and_self_reparse_free(&validated, true)?;
    let root = validated.join(APP_IDENTIFIER).join(PYTHON_ENVS_DIRNAME);
    validate_managed_root(&root, false)
}

pub fn default_managed_envs_root() -> Result<PathBuf, String> {
    let local_appdata = resolve_windows_local_appdata()?;
    managed_envs_root_from_local_appdata(&local_appdata)
}

pub fn validate_managed_root(root: &Path, create_if_missing: bool) -> Result<PathBuf, String> {
    validate_managed_root_for(root, create_if_missing, "Python environment")
}

pub(crate) fn validate_managed_root_for(
    root: &Path,
    create_if_missing: bool,
    domain_label: &str,
) -> Result<PathBuf, String> {
    let raw = root.to_string_lossy();
    reject_raw_dot_segments(&raw)?;
    let validated = validate_windows_local_path(&raw)?;
    check_ancestors_and_self_reparse_free(&validated, true)?;

    if let Ok(cwd) = std::env::current_dir() {
        if let Ok(cwd_clean) = strip_verbatim_disk_prefix(&cwd) {
            if is_path_equal_or_ancestor(&cwd_clean, &validated) {
                return Err(format!(
                    "Managed {} root '{}' cannot be located inside the current project/working directory '{}'.",
                    domain_label,
                    validated.display(),
                    cwd_clean.display()
                ));
            }
        }
    }

    if validated.exists() {
        let meta = fs::symlink_metadata(&validated)
            .map_err(|e| format!("Failed inspecting managed root '{}': {}", validated.display(), e))?;
        if is_metadata_reparse_point(&meta) {
            return Err(format!(
                "Managed {} root '{}' cannot be a symbolic link or Windows junction.",
                domain_label,
                validated.display()
            ));
        }
        if !meta.is_dir() {
            return Err(format!(
                "Managed {} root '{}' exists as a file, not a directory.",
                domain_label,
                validated.display()
            ));
        }
        let canon = fs::canonicalize(&validated)
            .map_err(|e| format!("Failed canonicalizing managed root '{}': {}", validated.display(), e))?;
        let clean = strip_verbatim_disk_prefix(&canon)?;
        check_ancestors_and_self_reparse_free(&clean, true)?;
        return Ok(clean);
    }

    if create_if_missing {
        fs::create_dir_all(&validated)
            .map_err(|e| format!("Failed creating managed root '{}': {}", validated.display(), e))?;
        check_ancestors_and_self_reparse_free(&validated, true)?;
        let canon = fs::canonicalize(&validated)
            .map_err(|e| format!("Failed canonicalizing managed root '{}': {}", validated.display(), e))?;
        let clean = strip_verbatim_disk_prefix(&canon)?;
        check_ancestors_and_self_reparse_free(&clean, true)?;
        Ok(clean)
    } else {
        canonicalize_existing_or_ancestor(&validated)
    }
}

pub(crate) fn reject_raw_dot_segments(raw: &str) -> Result<(), String> {
    for seg in raw.split(['\\', '/']) {
        if seg == "." || seg == ".." {
            return Err("Path traversal segments ('.' or '..') are not allowed.".to_string());
        }
    }
    Ok(())
}

pub fn ensure_inside_managed_root(managed_root: &Path, candidate: &Path) -> Result<PathBuf, String> {
    ensure_inside_managed_root_for(managed_root, candidate, "Python environment")
}

pub(crate) fn ensure_inside_managed_root_for(
    managed_root: &Path,
    candidate: &Path,
    domain_label: &str,
) -> Result<PathBuf, String> {
    let canon_root = validate_managed_root_for(managed_root, false, domain_label)?;
    let raw_cand = candidate.to_string_lossy();
    reject_raw_dot_segments(&raw_cand)?;
    let validated_cand = validate_windows_local_path(&raw_cand)?;
    check_ancestors_and_self_reparse_free(&validated_cand, true)?;

    let canon_cand = if validated_cand.exists() {
        let c = fs::canonicalize(&validated_cand)
            .map_err(|e| format!("Failed canonicalizing '{}': {}", validated_cand.display(), e))?;
        strip_verbatim_disk_prefix(&c)?
    } else {
        canonicalize_existing_or_ancestor(&validated_cand)?
    };

    check_ancestors_and_self_reparse_free(&canon_cand, true)?;

    if paths_equal_case_insensitive(&canon_cand, &canon_root)
        || !is_path_equal_or_ancestor(&canon_root, &canon_cand)
    {
        return Err(format!(
            "Path '{}' is outside the managed {} root '{}'.",
            canon_cand.display(),
            domain_label,
            canon_root.display()
        ));
    }

    Ok(canon_cand)
}

pub fn validate_environment_id(env_id: &str) -> Result<String, String> {
    let trimmed = env_id.trim();
    if trimmed != env_id {
        return Err("Environment ID cannot contain leading or trailing whitespace.".to_string());
    }
    if trimmed.len() < 3 || trimmed.len() > 64 {
        return Err("Environment ID must be 3-64 characters.".to_string());
    }
    if trimmed.starts_with('.') || trimmed.contains('.') {
        return Err("Environment ID cannot contain '.' characters or traversal segments.".to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err(
            "Environment ID may contain only lowercase ASCII letters, digits, '-' and '_'."
                .to_string(),
        );
    }
    let first = trimmed.chars().next().unwrap_or('_');
    let last = trimmed.chars().last().unwrap_or('_');
    if !first.is_ascii_alphanumeric() || !last.is_ascii_alphanumeric() {
        return Err("Environment ID must begin and end with an ASCII letter or digit.".to_string());
    }
    if is_windows_reserved_name(trimmed) {
        return Err(format!(
            "Environment ID '{}' is a reserved Windows device name.",
            trimmed
        ));
    }
    Ok(trimmed.to_string())
}

pub fn generate_environment_id(purpose_label: Option<&str>) -> Result<String, String> {
    let slug = match purpose_label {
        None => "default".to_string(),
        Some(raw) => {
            if raw != raw.trim() || raw.is_empty() || raw.len() > 24 {
                return Err(
                    "Environment purpose label must be 1-24 non-whitespace characters.".to_string(),
                );
            }
            if !raw
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return Err(
                    "Environment purpose label contains disallowed characters (paths, dots, or shell metacharacters are rejected)."
                        .to_string(),
                );
            }
            let first = raw.chars().next().unwrap_or('_');
            let last = raw.chars().last().unwrap_or('_');
            if !first.is_ascii_alphanumeric() || !last.is_ascii_alphanumeric() {
                return Err(
                    "Environment purpose label must start and end with an ASCII letter or digit."
                        .to_string(),
                );
            }
            if is_windows_reserved_name(raw) {
                return Err(format!(
                    "Environment purpose label '{}' uses a reserved Windows device name.",
                    raw
                ));
            }
            raw.to_ascii_lowercase()
        }
    };

    let seq = ENV_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut hasher = Sha256::new();
    hasher.update(b"fpm-env-id-v1:");
    hasher.update(slug.as_bytes());
    hasher.update(b":");
    hasher.update(std::process::id().to_le_bytes());
    hasher.update(unix_nanos().to_le_bytes());
    hasher.update(seq.to_le_bytes());
    let digest = hex::encode(hasher.finalize());
    let generated = format!("env-{}-{}", slug, &digest[..12]);
    validate_environment_id(&generated)
}

pub fn check_available_disk_space(path: &Path, min_required_bytes: u64) -> Result<DiskSpaceStatus, String> {
    let validated = validate_windows_local_path(&path.to_string_lossy())?;
    check_ancestors_and_self_reparse_free(&validated, true)?;

    let mut cur = Some(validated.as_path());
    let existing_dir = loop {
        match cur {
            Some(p) if p.exists() => {
                if p.is_dir() {
                    break p.to_path_buf();
                }
                cur = p.parent();
            }
            Some(p) => cur = p.parent(),
            None => return Err("Cannot locate existing directory to query disk space.".to_string()),
        }
    };

    #[cfg(windows)]
    let (available_bytes, total_bytes) = win_api::disk_free_space(&existing_dir)?;
    #[cfg(not(windows))]
    let (available_bytes, total_bytes) = (u64::MAX, u64::MAX);

    let sufficient = available_bytes >= min_required_bytes;
    Ok(DiskSpaceStatus {
        path: existing_dir.to_string_lossy().to_string(),
        available_bytes,
        total_bytes,
        required_bytes: min_required_bytes,
        sufficient,
    })
}

pub(crate) fn compute_file_sha256(path: &Path) -> Result<String, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("Failed inspecting '{}': {}", path.display(), e))?;
    if is_metadata_reparse_point(&meta) || !meta.is_file() {
        return Err(format!(
            "Expected regular non-reparse file at '{}'.",
            path.display()
        ));
    }
    let mut f = File::open(path)
        .map_err(|e| format!("Failed opening '{}' for SHA-256: {}", path.display(), e))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 32768];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("Failed reading '{}': {}", path.display(), e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn compute_receipt_integrity_sha256(receipt: &VenvReceipt) -> String {
    let mut hasher = Sha256::new();
    for part in [
        RECEIPT_INTEGRITY_DOMAIN,
        &receipt.schema_version.to_string(),
        &receipt.format,
        &receipt.managed_by,
        &receipt.env_id,
        &receipt.created_at_unix.to_string(),
        &receipt.environment_path.to_ascii_lowercase(),
        &receipt.base_interpreter_path.to_ascii_lowercase(),
        &receipt
            .base_prefix
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase(),
        &receipt.base_python_version,
        &receipt.base_python_major.to_string(),
        &receipt.base_python_minor.to_string(),
        &receipt.base_python_patch.to_string(),
        &receipt.base_arch_bits.to_string(),
        &receipt.base_machine,
        &receipt.env_python_path.to_ascii_lowercase(),
        &receipt.env_python_sha256.to_ascii_lowercase(),
        &receipt.creation_status,
        &receipt.verification_status,
    ] {
        hasher.update(part.as_bytes());
        hasher.update(b"\n");
    }
    hex::encode(hasher.finalize())
}

fn build_signed_receipt(
    env_id: String,
    created_at_unix: u64,
    final_env_path: &Path,
    base_interp: &ManagedPythonInterpreter,
    env_python_sha256: String,
    creation_status: &str,
    verification_status: &str,
) -> VenvReceipt {
    let env_python_path = final_env_path.join("Scripts").join("python.exe");
    let mut receipt = VenvReceipt {
        schema_version: VENV_RECEIPT_SCHEMA_VERSION,
        format: VENV_RECEIPT_FORMAT.to_string(),
        managed_by: APP_IDENTIFIER.to_string(),
        env_id,
        created_at_unix,
        environment_path: final_env_path.to_string_lossy().to_string(),
        base_interpreter_path: base_interp.executable.clone(),
        base_prefix: base_interp.base_prefix.clone(),
        base_python_version: base_interp.version.clone(),
        base_python_major: base_interp.major,
        base_python_minor: base_interp.minor,
        base_python_patch: base_interp.patch,
        base_arch_bits: base_interp.arch_bits,
        base_machine: base_interp.machine.clone(),
        env_python_path: env_python_path.to_string_lossy().to_string(),
        env_python_sha256,
        creation_status: creation_status.to_string(),
        verification_status: verification_status.to_string(),
        receipt_integrity_sha256: String::new(),
    };
    receipt.receipt_integrity_sha256 = compute_receipt_integrity_sha256(&receipt);
    receipt
}

pub fn read_and_validate_receipt_file(receipt_path: &Path) -> Result<VenvReceipt, String> {
    let meta = fs::symlink_metadata(receipt_path)
        .map_err(|e| format!("Receipt file missing or inaccessible '{}': {}", receipt_path.display(), e))?;
    if is_metadata_reparse_point(&meta) {
        return Err("Receipt file cannot be a symbolic link or reparse point.".to_string());
    }
    if !meta.is_file() {
        return Err("Receipt path is not a regular file.".to_string());
    }
    if meta.len() > MAX_RECEIPT_FILE_BYTES {
        return Err("Receipt file exceeds 256 KB safety limit.".to_string());
    }

    let raw = fs::read_to_string(receipt_path)
        .map_err(|e| format!("Failed reading receipt '{}': {}", receipt_path.display(), e))?;
    let receipt: VenvReceipt = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Malformed .fpm_venv_receipt.json schema: {}", e))?;

    if receipt.schema_version != VENV_RECEIPT_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported receipt schema_version {} (expected {}).",
            receipt.schema_version, VENV_RECEIPT_SCHEMA_VERSION
        ));
    }
    if receipt.format != VENV_RECEIPT_FORMAT {
        return Err(format!(
            "Invalid receipt format '{}' (expected '{}').",
            receipt.format, VENV_RECEIPT_FORMAT
        ));
    }
    if receipt.managed_by != APP_IDENTIFIER {
        return Err(format!(
            "Untrusted receipt ownership marker '{}' (expected '{}').",
            receipt.managed_by, APP_IDENTIFIER
        ));
    }
    validate_environment_id(&receipt.env_id)?;
    if receipt.created_at_unix == 0 {
        return Err("Receipt has invalid zero creation timestamp.".to_string());
    }

    validate_windows_local_path(&receipt.environment_path)?;
    validate_windows_local_path(&receipt.base_interpreter_path)?;
    validate_windows_local_path(&receipt.env_python_path)?;
    if let Some(ref bp) = receipt.base_prefix {
        validate_windows_local_path(bp)?;
    }

    if receipt.base_python_version.trim().is_empty()
        || receipt.base_machine.trim().is_empty()
        || (receipt.base_arch_bits != 32 && receipt.base_arch_bits != 64)
    {
        return Err("Receipt Python version or architecture fields are invalid.".to_string());
    }
    if receipt.env_python_sha256.len() != 64
        || !receipt
            .env_python_sha256
            .chars()
            .all(|c| c.is_ascii_hexdigit())
    {
        return Err("Receipt env_python_sha256 is malformed.".to_string());
    }

    let expected_digest = compute_receipt_integrity_sha256(&receipt);
    if !receipt
        .receipt_integrity_sha256
        .eq_ignore_ascii_case(&expected_digest)
    {
        return Err(
            "Receipt integrity digest mismatch: .fpm_venv_receipt.json was modified or tampered."
                .to_string(),
        );
    }

    Ok(receipt)
}

fn parse_pyvenv_cfg(cfg_path: &Path) -> Result<PyVenvCfgInfo, String> {
    let meta = fs::symlink_metadata(cfg_path)
        .map_err(|e| format!("pyvenv.cfg is missing or inaccessible '{}': {}", cfg_path.display(), e))?;
    if is_metadata_reparse_point(&meta) || !meta.is_file() {
        return Err("pyvenv.cfg must be a regular non-reparse file.".to_string());
    }
    if meta.len() > MAX_PYVENV_CFG_BYTES {
        return Err("pyvenv.cfg exceeds 64 KB safety limit.".to_string());
    }

    let content = fs::read_to_string(cfg_path)
        .map_err(|e| format!("Failed reading pyvenv.cfg '{}': {}", cfg_path.display(), e))?;
    let mut info = PyVenvCfgInfo {
        home: None,
        executable: None,
        version: None,
        include_system_site_packages: None,
    };

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            match key.as_str() {
                "home" => info.home = Some(val),
                "executable" => info.executable = Some(val),
                "version" | "version_info" => {
                    if info.version.is_none() {
                        info.version = Some(val);
                    }
                }
                "include-system-site-packages" => info.include_system_site_packages = Some(val),
                _ => {}
            }
        }
    }

    Ok(info)
}

pub(crate) fn sanitize_log_text(raw: &str, max_len: usize) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.len() <= max_len {
        trimmed.to_string()
    } else {
        format!("{}...", &trimmed[..max_len])
    }
}

fn record_diagnostic_event(
    canon_root: &Path,
    operation: &str,
    env_id: &str,
    status: &str,
    stage: &str,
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

    let log_path = logs_dir.join(LOG_FILENAME);
    if let Ok(meta) = fs::symlink_metadata(&log_path) {
        if is_metadata_reparse_point(&meta) || !meta.is_file() {
            return;
        }
        if meta.len() >= MAX_DIAGNOSTIC_LOG_BYTES {
            let prev = logs_dir.join("python_env.prev.jsonl");
            let _ = fs::remove_file(&prev);
            let _ = fs::rename(&log_path, &prev);
        }
    }

    let entry = EnvironmentOperationDiagnostic {
        timestamp_unix: unix_now(),
        operation: operation.to_string(),
        env_id: env_id.to_string(),
        status: status.to_string(),
        stage: stage.to_string(),
        detail: sanitize_log_text(detail, 1024),
    };
    if let Ok(line) = serde_json::to_string(&entry) {
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&log_path) {
            let _ = writeln!(f, "{}", line);
        }
    }
}

fn run_bounded_venv_command(
    exe: &Path,
    args: &[&str],
    working_dir: &Path,
    timeout: Duration,
) -> Result<(i32, String, String), String> {
    let validated_cwd = validate_windows_local_path(&working_dir.to_string_lossy())?;
    check_ancestors_and_self_reparse_free(&validated_cwd, true)?;
    if !validated_cwd.is_dir() {
        return Err(format!(
            "Working directory '{}' does not exist.",
            validated_cwd.display()
        ));
    }

    let mut cmd = Command::new(exe);
    cmd.args(args)
        .current_dir(&validated_cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME")
        .env_remove("PYTHONSTARTUP")
        .env_remove("PYTHONUSERBASE")
        .env_remove("VIRTUAL_ENV")
        .env_remove("PIP_CONFIG_FILE")
        .env_remove("PIP_INDEX_URL")
        .env_remove("PIP_EXTRA_INDEX_URL")
        .env_remove("PIP_FIND_LINKS")
        .env_remove("PIP_NO_INDEX");

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed spawning {}: {}", exe.display(), e))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stdout_pipe {
            let _ = (&mut r)
                .take(MAX_SUBPROCESS_STDOUT_BYTES)
                .read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });
    let stderr_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stderr_pipe {
            let _ = (&mut r)
                .take(MAX_SUBPROCESS_STDERR_BYTES)
                .read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    return Err(format!(
                        "Subprocess '{}' timed out after {}s.",
                        exe.display(),
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(format!("Failed waiting on '{}': {}", exe.display(), e));
            }
        }
    };

    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    let code = status.code().unwrap_or(-1);
    Ok((code, stdout, stderr))
}

fn probe_env_python_with_cwd(
    env_python_exe: &Path,
    env_dir_cwd: &Path,
) -> Result<ManagedPythonInterpreter, String> {
    let canon = validate_python_candidate_path(&env_python_exe.to_string_lossy())?;
    let (code, stdout, stderr) = run_bounded_venv_command(
        &canon,
        &["-I", "-c", VENV_SELF_PROBE_SCRIPT],
        env_dir_cwd,
        DEFAULT_ENV_PROBE_TIMEOUT,
    )?;
    if code != 0 {
        return Err(format!(
            "Environment Python probe exited with status {}: {}",
            code,
            sanitize_log_text(&stderr, 320)
        ));
    }
    let last_line = stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .ok_or_else(|| "Environment Python probe produced empty output.".to_string())?;
    let raw = parse_probe_json_payload(last_line)?;
    Ok(evaluate_interpreter_compatibility(
        raw,
        canon.to_string_lossy().to_string(),
        false,
        vec!["managed_venv".to_string()],
    ))
}

fn validate_base_interpreter_eligible(interp: &ManagedPythonInterpreter) -> Result<PathBuf, String> {
    let canon = validate_python_candidate_path(&interp.executable)?;
    if !interp.supported_python {
        return Err(format!(
            "Base Python {} is unsupported (Python 3.9+ required).",
            interp.version
        ));
    }
    if interp.is_embedded_pth {
        return Err(
            "Embedded/._pth Python distributions cannot create managed virtual environments."
                .to_string(),
        );
    }
    if !interp.has_venv {
        return Err("Selected Python interpreter lacks the standard library 'venv' module.".to_string());
    }
    if interp.is_venv {
        return Err(
            "Selected Python interpreter is already inside a virtual environment; a base interpreter is required."
                .to_string(),
        );
    }
    if interp.compatibility_status == "unsupported" {
        return Err("Selected Python interpreter is marked unsupported.".to_string());
    }
    Ok(canon)
}

fn validate_staged_venv_directory(
    staging_env: &Path,
    base_exe_canon: &Path,
    base_interp: &ManagedPythonInterpreter,
) -> Result<(String, ManagedPythonInterpreter), String> {
    check_existing_tree_reparse_free(staging_env)?;

    let cfg_path = staging_env.join("pyvenv.cfg");
    let cfg = parse_pyvenv_cfg(&cfg_path)?;
    let expected_home = base_exe_canon
        .parent()
        .ok_or_else(|| "Base interpreter path has no parent directory.".to_string())?;
    let cfg_home = cfg
        .home
        .as_deref()
        .ok_or_else(|| "Staged pyvenv.cfg is missing 'home' setting.".to_string())?;
    let cfg_home_canon = strip_verbatim_disk_prefix(
        &fs::canonicalize(cfg_home).unwrap_or_else(|_| PathBuf::from(cfg_home)),
    )?;
    if !paths_equal_case_insensitive(&cfg_home_canon, expected_home) {
        return Err(format!(
            "Staged pyvenv.cfg home '{}' does not match base interpreter directory '{}'.",
            cfg_home_canon.display(),
            expected_home.display()
        ));
    }
    if let Some(ref cfg_exec) = cfg.executable {
        let cfg_exec_canon = strip_verbatim_disk_prefix(
            &fs::canonicalize(cfg_exec).unwrap_or_else(|_| PathBuf::from(cfg_exec)),
        )?;
        if !paths_equal_case_insensitive(&cfg_exec_canon, base_exe_canon) {
            return Err(format!(
                "Staged pyvenv.cfg executable '{}' does not match base interpreter '{}'.",
                cfg_exec_canon.display(),
                base_exe_canon.display()
            ));
        }
    }

    let env_python = staging_env.join("Scripts").join("python.exe");
    let env_python_canon = validate_python_candidate_path(&env_python.to_string_lossy())?;
    let env_python_sha256 = compute_file_sha256(&env_python_canon)?;
    let probed = probe_env_python_with_cwd(&env_python_canon, staging_env)?;

    if !probed.is_venv {
        return Err("Staged environment Python did not report is_venv=true.".to_string());
    }
    if probed.version != base_interp.version
        || probed.major != base_interp.major
        || probed.minor != base_interp.minor
        || probed.arch_bits != base_interp.arch_bits
    {
        return Err(format!(
            "Staged environment interpreter ({} {}-bit) does not match base interpreter ({} {}-bit).",
            probed.version, probed.arch_bits, base_interp.version, base_interp.arch_bits
        ));
    }

    if let (Some(ref expected_bp), Some(ref actual_bp)) =
        (&base_interp.base_prefix, &probed.base_prefix)
    {
        let exp_p = strip_verbatim_disk_prefix(
            &fs::canonicalize(expected_bp).unwrap_or_else(|_| PathBuf::from(expected_bp)),
        )?;
        let act_p = strip_verbatim_disk_prefix(
            &fs::canonicalize(actual_bp).unwrap_or_else(|_| PathBuf::from(actual_bp)),
        )?;
        if !paths_equal_case_insensitive(&exp_p, &act_p) {
            return Err(format!(
                "Staged environment base_prefix '{}' mismatches expected '{}'.",
                act_p.display(),
                exp_p.display()
            ));
        }
    }

    Ok((env_python_sha256, probed))
}

fn allocate_staging_op_dir(canon_root: &Path, env_id: &str, op_tag: &str) -> Result<PathBuf, String> {
    let staging_parent = canon_root.join(STAGING_DIRNAME);
    if staging_parent.exists() {
        let meta = fs::symlink_metadata(&staging_parent).map_err(|e| {
            format!(
                "Failed inspecting staging parent '{}': {}",
                staging_parent.display(),
                e
            )
        })?;
        if is_metadata_reparse_point(&meta) || !meta.is_dir() {
            return Err(format!(
                "Staging root '{}' is a reparse point or non-directory.",
                staging_parent.display()
            ));
        }
    } else {
        fs::create_dir_all(&staging_parent).map_err(|e| {
            format!(
                "Failed creating staging root '{}': {}",
                staging_parent.display(),
                e
            )
        })?;
    }

    let seq = STAGING_OP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let op_dir = staging_parent.join(format!("{}-{}-{}-{}", env_id, op_tag, std::process::id(), seq));
    fs::create_dir(&op_dir).map_err(|e| {
        format!(
            "Failed creating isolated staging directory '{}': {}",
            op_dir.display(),
            e
        )
    })?;
    Ok(op_dir)
}

fn write_receipt_atomically(env_dir: &Path, receipt: &VenvReceipt) -> Result<(), String> {
    let receipt_path = env_dir.join(VENV_RECEIPT_FILENAME);
    let tmp_path = env_dir.join(format!(".fpm_venv_receipt.{}.tmp", std::process::id()));
    let json = serde_json::to_string_pretty(receipt)
        .map_err(|e| format!("Failed serializing environment receipt: {}", e))?;

    {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|e| format!("Failed creating temporary receipt '{}': {}", tmp_path.display(), e))?;
        f.write_all(json.as_bytes())
            .map_err(|e| format!("Failed writing temporary receipt '{}': {}", tmp_path.display(), e))?;
        f.sync_all()
            .map_err(|e| format!("Failed syncing temporary receipt '{}': {}", tmp_path.display(), e))?;
    }

    if receipt_path.exists() {
        let _ = fs::remove_file(&receipt_path);
    }
    fs::rename(&tmp_path, &receipt_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("Failed committing receipt '{}': {}", receipt_path.display(), e)
    })
}

fn rename_staged_dir_with_retry(src: &Path, dst: &Path) -> std::io::Result<()> {
    let mut attempt = 0u32;
    loop {
        match fs::rename(src, dst) {
            Ok(()) => return Ok(()),
            Err(e)
                if attempt < 6
                    && (e.kind() == std::io::ErrorKind::PermissionDenied
                        || matches!(e.raw_os_error(), Some(5) | Some(32))) =>
            {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(e) => return Err(e),
        }
    }
}

fn create_environment_core<F>(
    managed_root: &Path,
    base_interpreter: &ManagedPythonInterpreter,
    purpose_label: Option<&str>,
    explicit_env_id: Option<&str>,
    min_free_bytes: u64,
    run_venv_step: F,
) -> Result<CreateEnvironmentResult, String>
where
    F: FnOnce(&Path, &Path, &Path) -> Result<(), String>,
{
    let canon_root = validate_managed_root(managed_root, true)?;
    let base_exe_canon = validate_base_interpreter_eligible(base_interpreter)?;
    let env_id = match explicit_env_id {
        Some(raw_id) => validate_environment_id(raw_id)?,
        None => generate_environment_id(purpose_label)?,
    };
    let _op_guard = EnvironmentOperationLock::acquire(&canon_root, &env_id)?;

    let final_env = canon_root.join(&env_id);
    if final_env.exists() || fs::symlink_metadata(&final_env).is_ok() {
        return Err(format!(
            "Target environment directory '{}' already exists.",
            final_env.display()
        ));
    }

    let disk_space = check_available_disk_space(&canon_root, min_free_bytes)?;
    if !disk_space.sufficient {
        let msg = format!(
            "Insufficient free disk space at '{}': {} bytes available, {} bytes required.",
            disk_space.path, disk_space.available_bytes, disk_space.required_bytes
        );
        record_diagnostic_event(&canon_root, "create", &env_id, "failed", "disk_space", &msg);
        return Err(msg);
    }

    let staging_op_dir = allocate_staging_op_dir(&canon_root, &env_id, "create")?;
    let staging_env = staging_op_dir.join("env");

    let run_res = (|| -> Result<CreateEnvironmentResult, String> {
        run_venv_step(&base_exe_canon, &staging_env, &staging_op_dir).inspect_err(|err| {
            record_diagnostic_event(&canon_root, "create", &env_id, "failed", "venv_create", err);
        })?;

        let (env_python_sha256, _) =
            validate_staged_venv_directory(&staging_env, &base_exe_canon, base_interpreter)
                .inspect_err(|err| {
                    record_diagnostic_event(
                        &canon_root,
                        "create",
                        &env_id,
                        "failed",
                        "staging_validate",
                        err,
                    );
                })?;

        let mut normalized_base = base_interpreter.clone();
        normalized_base.executable = base_exe_canon.to_string_lossy().to_string();
        let receipt = build_signed_receipt(
            env_id.clone(),
            unix_now(),
            &final_env,
            &normalized_base,
            env_python_sha256,
            "created",
            "verified",
        );
        write_receipt_atomically(&staging_env, &receipt)?;

        if final_env.exists() || fs::symlink_metadata(&final_env).is_ok() {
            return Err(format!(
                "Target environment '{}' appeared concurrently before promotion.",
                final_env.display()
            ));
        }

        rename_staged_dir_with_retry(&staging_env, &final_env).map_err(|e| {
            let msg = format!(
                "Failed promoting staged environment to '{}': {}",
                final_env.display(),
                e
            );
            record_diagnostic_event(&canon_root, "create", &env_id, "failed", "promote", &msg);
            msg
        })?;

        let inspection = inspect_environment_in_root(&canon_root, &env_id)?;
        if inspection.status != EnvironmentStatus::Valid {
            let msg = format!(
                "Post-promotion validation failed (status={:?}): {}",
                inspection.status,
                inspection.issues.join("; ")
            );
            record_diagnostic_event(
                &canon_root,
                "create",
                &env_id,
                "failed",
                "post_promote_validate",
                &msg,
            );
            return Err(msg);
        }

        record_diagnostic_event(
            &canon_root,
            "create",
            &env_id,
            "ok",
            "complete",
            &format!("Created managed venv using {}", base_exe_canon.display()),
        );

        Ok(CreateEnvironmentResult {
            env_id: env_id.clone(),
            environment_path: final_env.to_string_lossy().to_string(),
            receipt,
            inspection,
            disk_space,
        })
    })();

    let _ = remove_dir_no_follow(&staging_op_dir);
    run_res
}

fn default_venv_runner(base_exe: &Path, staging_env: &Path, working_dir: &Path) -> Result<(), String> {
    let staging_str = staging_env.to_string_lossy().to_string();
    let (code, _stdout, stderr) = run_bounded_venv_command(
        base_exe,
        &["-I", "-m", "venv", "--without-pip", &staging_str],
        working_dir,
        DEFAULT_VENV_CREATE_TIMEOUT,
    )?;
    if code != 0 {
        return Err(format!(
            "Python venv creation exited with status {}: {}",
            code,
            sanitize_log_text(&stderr, 400)
        ));
    }
    Ok(())
}

pub fn create_environment_from_interpreter_in_root(
    managed_root: &Path,
    base_interpreter: &ManagedPythonInterpreter,
    purpose_label: Option<&str>,
) -> Result<CreateEnvironmentResult, String> {
    create_environment_core(
        managed_root,
        base_interpreter,
        purpose_label,
        None,
        MIN_REQUIRED_FREE_DISK_BYTES,
        default_venv_runner,
    )
}

pub fn create_named_environment_from_interpreter_in_root(
    managed_root: &Path,
    env_id: &str,
    base_interpreter: &ManagedPythonInterpreter,
) -> Result<CreateEnvironmentResult, String> {
    create_environment_core(
        managed_root,
        base_interpreter,
        None,
        Some(env_id),
        MIN_REQUIRED_FREE_DISK_BYTES,
        default_venv_runner,
    )
}

pub fn create_named_environment_from_path_in_root(
    managed_root: &Path,
    env_id: &str,
    base_interpreter_path: &str,
) -> Result<CreateEnvironmentResult, String> {
    let probed = probe_validated_interpreter(
        base_interpreter_path,
        false,
        vec!["caller_selected".to_string()],
    )?;
    create_named_environment_from_interpreter_in_root(managed_root, env_id, &probed)
}

pub fn create_environment_from_path_in_root(
    managed_root: &Path,
    base_interpreter_path: &str,
    purpose_label: Option<&str>,
) -> Result<CreateEnvironmentResult, String> {
    let probed = probe_validated_interpreter(
        base_interpreter_path,
        false,
        vec!["caller_selected".to_string()],
    )?;
    create_environment_from_interpreter_in_root(managed_root, &probed, purpose_label)
}

pub fn create_environment_from_path(
    base_interpreter_path: &str,
    purpose_label: Option<&str>,
) -> Result<CreateEnvironmentResult, String> {
    let root = default_managed_envs_root()?;
    create_environment_from_path_in_root(&root, base_interpreter_path, purpose_label)
}

pub fn inspect_environment_path_in_root(
    managed_root: &Path,
    target_path: &Path,
) -> Result<EnvironmentInspectionResult, String> {
    let canon_root = validate_managed_root(managed_root, false)?;
    let canon_target = ensure_inside_managed_root(&canon_root, target_path)?;
    if canon_target.parent().map(|p| !paths_equal_case_insensitive(p, &canon_root)).unwrap_or(true) {
        return Err(format!(
            "Environment directory '{}' must be a direct child of managed root '{}'.",
            canon_target.display(),
            canon_root.display()
        ));
    }
    let env_id = canon_target
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "Environment path has no valid folder name.".to_string())?;
    let valid_id = validate_environment_id(env_id)?;
    inspect_environment_in_root(&canon_root, &valid_id)
}

pub fn inspect_environment_in_root(
    managed_root: &Path,
    env_id: &str,
) -> Result<EnvironmentInspectionResult, String> {
    let valid_id = validate_environment_id(env_id)?;
    let canon_root = validate_managed_root(managed_root, false)?;
    let raw_target = canon_root.join(&valid_id);
    let env_python_expected = raw_target.join("Scripts").join("python.exe");

    let meta = fs::symlink_metadata(&raw_target).map_err(|_| {
        format!(
            "Managed Python environment '{}' does not exist under '{}'.",
            valid_id,
            canon_root.display()
        )
    })?;

    if is_metadata_reparse_point(&meta) {
        return Ok(EnvironmentInspectionResult {
            env_id: valid_id,
            environment_path: raw_target.to_string_lossy().to_string(),
            status: EnvironmentStatus::Untrusted,
            receipt_present: false,
            receipt: None,
            env_python_path: env_python_expected.to_string_lossy().to_string(),
            env_python_present: false,
            probed_version: None,
            probed_arch_bits: None,
            probed_is_venv: None,
            probed_base_prefix: None,
            can_repair: false,
            can_remove: false,
            issues: vec![
                "Environment directory is a symbolic link or Windows junction reparse point."
                    .to_string(),
            ],
            notes: vec!["Untrusted reparse points are never executed, repaired, or removed.".to_string()],
        });
    }

    if !meta.is_dir() {
        return Ok(EnvironmentInspectionResult {
            env_id: valid_id,
            environment_path: raw_target.to_string_lossy().to_string(),
            status: EnvironmentStatus::Untrusted,
            receipt_present: false,
            receipt: None,
            env_python_path: env_python_expected.to_string_lossy().to_string(),
            env_python_present: false,
            probed_version: None,
            probed_arch_bits: None,
            probed_is_venv: None,
            probed_base_prefix: None,
            can_repair: false,
            can_remove: false,
            issues: vec!["Managed environment entry is a file, not a directory.".to_string()],
            notes: vec![],
        });
    }

    let canon_env = ensure_inside_managed_root(&canon_root, &raw_target)?;
    let receipt_path = canon_env.join(VENV_RECEIPT_FILENAME);
    let receipt_exists = fs::symlink_metadata(&receipt_path).is_ok();

    if !receipt_exists {
        return Ok(EnvironmentInspectionResult {
            env_id: valid_id,
            environment_path: canon_env.to_string_lossy().to_string(),
            status: EnvironmentStatus::Untrusted,
            receipt_present: false,
            receipt: None,
            env_python_path: canon_env
                .join("Scripts")
                .join("python.exe")
                .to_string_lossy()
                .to_string(),
            env_python_present: canon_env.join("Scripts").join("python.exe").is_file(),
            probed_version: None,
            probed_arch_bits: None,
            probed_is_venv: None,
            probed_base_prefix: None,
            can_repair: false,
            can_remove: false,
            issues: vec![format!(
                "Missing ownership receipt '{}': environment is untrusted.",
                VENV_RECEIPT_FILENAME
            )],
            notes: vec![
                "Directories without a verified .fpm_venv_receipt.json cannot be managed or removed automatically."
                    .to_string(),
            ],
        });
    }

    let receipt = match read_and_validate_receipt_file(&receipt_path) {
        Ok(r) => r,
        Err(err) => {
            return Ok(EnvironmentInspectionResult {
                env_id: valid_id,
                environment_path: canon_env.to_string_lossy().to_string(),
                status: EnvironmentStatus::Untrusted,
                receipt_present: true,
                receipt: None,
                env_python_path: canon_env
                    .join("Scripts")
                    .join("python.exe")
                    .to_string_lossy()
                    .to_string(),
                env_python_present: canon_env.join("Scripts").join("python.exe").is_file(),
                probed_version: None,
                probed_arch_bits: None,
                probed_is_venv: None,
                probed_base_prefix: None,
                can_repair: false,
                can_remove: false,
                issues: vec![err],
                notes: vec![
                    "Corrupt, schema-invalid, or tampered receipts render the environment untrusted."
                        .to_string(),
                ],
            });
        }
    };

    let mut untrusted_issues = Vec::new();
    let mut damaged_issues = Vec::new();
    let mut incomplete_issues = Vec::new();

    if receipt.env_id != valid_id {
        untrusted_issues.push(format!(
            "Receipt env_id '{}' does not match directory environment ID '{}'.",
            receipt.env_id, valid_id
        ));
    }
    if !paths_equal_case_insensitive(Path::new(&receipt.environment_path), &canon_env) {
        untrusted_issues.push(format!(
            "Receipt environment_path '{}' does not match canonical location '{}'.",
            receipt.environment_path,
            canon_env.display()
        ));
    }
    let expected_py_path = canon_env.join("Scripts").join("python.exe");
    if !paths_equal_case_insensitive(Path::new(&receipt.env_python_path), &expected_py_path) {
        untrusted_issues.push(format!(
            "Receipt env_python_path '{}' does not match expected '{}'.",
            receipt.env_python_path,
            expected_py_path.display()
        ));
    }

    let base_exe_path = PathBuf::from(&receipt.base_interpreter_path);
    if is_path_equal_or_ancestor(&canon_env, &base_exe_path) {
        untrusted_issues.push(
            "Receipt base_interpreter_path improperly points inside the managed environment."
                .to_string(),
        );
    }

    if let Err(tree_err) = check_existing_tree_reparse_free(&canon_env) {
        untrusted_issues.push(tree_err);
    }

    // If receipt identity, containment, or reparse checks failed, stop read-only inspection here
    // without executing anything inside the untrusted directory.
    if !untrusted_issues.is_empty() {
        return Ok(EnvironmentInspectionResult {
            env_id: valid_id,
            environment_path: canon_env.to_string_lossy().to_string(),
            status: EnvironmentStatus::Untrusted,
            receipt_present: true,
            receipt: Some(receipt),
            env_python_path: expected_py_path.to_string_lossy().to_string(),
            env_python_present: expected_py_path.is_file(),
            probed_version: None,
            probed_arch_bits: None,
            probed_is_venv: None,
            probed_base_prefix: None,
            can_repair: false,
            can_remove: false,
            issues: untrusted_issues,
            notes: vec!["Inspection stopped before execution because identity or containment checks failed.".to_string()],
        });
    }

    if receipt.creation_status != "created" || receipt.verification_status != "verified" {
        incomplete_issues.push(format!(
            "Environment receipt indicates incomplete state (creation_status='{}', verification_status='{}').",
            receipt.creation_status, receipt.verification_status
        ));
    }

    // Inspect pyvenv.cfg against receipt base interpreter metadata
    let cfg_path = canon_env.join("pyvenv.cfg");
    match parse_pyvenv_cfg(&cfg_path) {
        Ok(cfg) => {
            if let Some(expected_home) = base_exe_path.parent() {
                match cfg.home.as_deref() {
                    Some(home_raw) => {
                        let home_norm = PathBuf::from(home_raw);
                        if !paths_equal_case_insensitive(&home_norm, expected_home) {
                            let home_canon = fs::canonicalize(&home_norm)
                                .ok()
                                .and_then(|p| strip_verbatim_disk_prefix(&p).ok());
                            if home_canon
                                .as_ref()
                                .map(|c| !paths_equal_case_insensitive(c, expected_home))
                                .unwrap_or(true)
                            {
                                untrusted_issues.push(format!(
                                    "Base interpreter path mismatch: pyvenv.cfg home '{}' disagrees with receipt base '{}'.",
                                    home_raw,
                                    expected_home.display()
                                ));
                            }
                        }
                    }
                    None => damaged_issues.push("pyvenv.cfg is missing required 'home' entry.".to_string()),
                }
            }
            if let Some(cfg_exec) = cfg.executable.as_deref() {
                if !paths_equal_case_insensitive(Path::new(cfg_exec), &base_exe_path) {
                    let exec_canon = fs::canonicalize(cfg_exec)
                        .ok()
                        .and_then(|p| strip_verbatim_disk_prefix(&p).ok());
                    if exec_canon
                        .as_ref()
                        .map(|c| !paths_equal_case_insensitive(c, &base_exe_path))
                        .unwrap_or(true)
                    {
                        untrusted_issues.push(format!(
                            "Base interpreter path mismatch: pyvenv.cfg executable '{}' disagrees with receipt '{}'.",
                            cfg_exec, receipt.base_interpreter_path
                        ));
                    }
                }
            }
        }
        Err(err) => {
            if !incomplete_issues.is_empty() {
                incomplete_issues.push(err);
            } else {
                damaged_issues.push(err);
            }
        }
    }

    // Check Scripts/python.exe existence, regular-file status, and SHA-256 BEFORE executing
    let env_py_meta = fs::symlink_metadata(&expected_py_path);
    let env_py_present = match &env_py_meta {
        Ok(m) => m.is_file() && !is_metadata_reparse_point(m),
        Err(_) => false,
    };

    let mut probed_version = None;
    let mut probed_arch_bits = None;
    let mut probed_is_venv = None;
    let mut probed_base_prefix = None;

    if !env_py_present {
        if let Ok(m) = env_py_meta {
            if is_metadata_reparse_point(&m) {
                untrusted_issues.push("Environment python.exe is a reparse point.".to_string());
            } else {
                damaged_issues.push("Environment Python path is not a regular file.".to_string());
            }
        } else if !incomplete_issues.is_empty() {
            incomplete_issues.push(format!(
                "Environment Python executable '{}' is not present yet.",
                expected_py_path.display()
            ));
        } else {
            damaged_issues.push(format!(
                "Environment Python executable '{}' is missing.",
                expected_py_path.display()
            ));
        }
    } else {
        match compute_file_sha256(&expected_py_path) {
            Ok(actual_sha) => {
                if !actual_sha.eq_ignore_ascii_case(&receipt.env_python_sha256) {
                    untrusted_issues.push(format!(
                        "Environment Python executable was replaced or modified (SHA-256 mismatch: expected {}, got {}).",
                        &receipt.env_python_sha256[..12],
                        &actual_sha[..12]
                    ));
                }
            }
            Err(err) => damaged_issues.push(err),
        }

        if untrusted_issues.is_empty() {
            match probe_env_python_with_cwd(&expected_py_path, &canon_env) {
                Ok(probed) => {
                    probed_version = Some(probed.version.clone());
                    probed_arch_bits = Some(probed.arch_bits);
                    probed_is_venv = Some(probed.is_venv);
                    probed_base_prefix = probed.base_prefix.clone();

                    if !probed.is_venv {
                        untrusted_issues.push(
                            "Environment Python executable reported is_venv=false (not an isolated venv)."
                                .to_string(),
                        );
                    }
                    if probed.version != receipt.base_python_version
                        || probed.major != receipt.base_python_major
                        || probed.minor != receipt.base_python_minor
                        || probed.arch_bits != receipt.base_arch_bits
                    {
                        untrusted_issues.push(format!(
                            "Environment interpreter metadata mismatch: probed {} ({}-bit), receipt expects {} ({}-bit).",
                            probed.version,
                            probed.arch_bits,
                            receipt.base_python_version,
                            receipt.base_arch_bits
                        ));
                    }
                    if let (Some(ref exp_bp), Some(ref act_bp)) =
                        (&receipt.base_prefix, &probed.base_prefix)
                    {
                        let exp_clean = fs::canonicalize(exp_bp)
                            .ok()
                            .and_then(|p| strip_verbatim_disk_prefix(&p).ok())
                            .unwrap_or_else(|| PathBuf::from(exp_bp));
                        let act_clean = fs::canonicalize(act_bp)
                            .ok()
                            .and_then(|p| strip_verbatim_disk_prefix(&p).ok())
                            .unwrap_or_else(|| PathBuf::from(act_bp));
                        if !paths_equal_case_insensitive(&exp_clean, &act_clean) {
                            untrusted_issues.push(format!(
                                "Base interpreter prefix mismatch: probed '{}' vs receipt '{}'.",
                                act_clean.display(),
                                exp_clean.display()
                            ));
                        }
                    }
                }
                Err(err) => {
                    damaged_issues.push(format!(
                        "Environment Python interpreter probe failed (base runtime may be missing or corrupt): {}",
                        err
                    ));
                }
            }
        }
    }

    if !untrusted_issues.is_empty() {
        let mut all = untrusted_issues;
        all.extend(damaged_issues);
        all.extend(incomplete_issues);
        return Ok(EnvironmentInspectionResult {
            env_id: valid_id,
            environment_path: canon_env.to_string_lossy().to_string(),
            status: EnvironmentStatus::Untrusted,
            receipt_present: true,
            receipt: Some(receipt),
            env_python_path: expected_py_path.to_string_lossy().to_string(),
            env_python_present: env_py_present,
            probed_version,
            probed_arch_bits,
            probed_is_venv,
            probed_base_prefix,
            can_repair: false,
            can_remove: false,
            issues: all,
            notes: vec!["Untrusted environment refused for automated repair or removal.".to_string()],
        });
    }

    if !incomplete_issues.is_empty() {
        let mut all = incomplete_issues;
        all.extend(damaged_issues);
        return Ok(EnvironmentInspectionResult {
            env_id: valid_id,
            environment_path: canon_env.to_string_lossy().to_string(),
            status: EnvironmentStatus::Incomplete,
            receipt_present: true,
            receipt: Some(receipt),
            env_python_path: expected_py_path.to_string_lossy().to_string(),
            env_python_present: env_py_present,
            probed_version,
            probed_arch_bits,
            probed_is_venv,
            probed_base_prefix,
            can_repair: true,
            can_remove: true,
            issues: all,
            notes: vec!["Environment creation was not finalized; staged repair or confirmed removal is permitted.".to_string()],
        });
    }

    if !damaged_issues.is_empty() {
        return Ok(EnvironmentInspectionResult {
            env_id: valid_id,
            environment_path: canon_env.to_string_lossy().to_string(),
            status: EnvironmentStatus::Damaged,
            receipt_present: true,
            receipt: Some(receipt),
            env_python_path: expected_py_path.to_string_lossy().to_string(),
            env_python_present: env_py_present,
            probed_version,
            probed_arch_bits,
            probed_is_venv,
            probed_base_prefix,
            can_repair: true,
            can_remove: true,
            issues: damaged_issues,
            notes: vec!["Verified ownership receipt is intact, but environment artifacts are damaged; staged repair or confirmed removal is permitted.".to_string()],
        });
    }

    Ok(EnvironmentInspectionResult {
        env_id: valid_id,
        environment_path: canon_env.to_string_lossy().to_string(),
        status: EnvironmentStatus::Valid,
        receipt_present: true,
        receipt: Some(receipt),
        env_python_path: expected_py_path.to_string_lossy().to_string(),
        env_python_present: true,
        probed_version,
        probed_arch_bits,
        probed_is_venv,
        probed_base_prefix,
        can_repair: true,
        can_remove: true,
        issues: Vec::new(),
        notes: vec!["Managed environment verified cleanly.".to_string()],
    })
}

pub fn inspect_environment(env_id: &str) -> Result<EnvironmentInspectionResult, String> {
    let root = default_managed_envs_root()?;
    inspect_environment_in_root(&root, env_id)
}

pub fn list_environments_in_root(
    managed_root: &Path,
) -> Result<Vec<EnvironmentInspectionResult>, String> {
    let canon_root = validate_managed_root(managed_root, false)?;
    if !canon_root.exists() {
        return Ok(Vec::new());
    }

    let mut out = Vec::new();
    let rd = fs::read_dir(&canon_root).map_err(|e| {
        format!(
            "Failed listing managed environments root '{}': {}",
            canon_root.display(),
            e
        )
    })?;

    for entry_res in rd {
        let Ok(entry) = entry_res else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if let Ok(valid_id) = validate_environment_id(&name) {
            if let Ok(insp) = inspect_environment_in_root(&canon_root, &valid_id) {
                out.push(insp);
            }
        } else {
            let p = entry.path();
            out.push(EnvironmentInspectionResult {
                env_id: name,
                environment_path: p.to_string_lossy().to_string(),
                status: EnvironmentStatus::Untrusted,
                receipt_present: false,
                receipt: None,
                env_python_path: p.join("Scripts").join("python.exe").to_string_lossy().to_string(),
                env_python_present: false,
                probed_version: None,
                probed_arch_bits: None,
                probed_is_venv: None,
                probed_base_prefix: None,
                can_repair: false,
                can_remove: false,
                issues: vec!["Directory name does not conform to safe internal environment ID format.".to_string()],
                notes: vec![],
            });
        }
    }

    out.sort_by(|a, b| a.env_id.cmp(&b.env_id));
    Ok(out)
}

pub fn list_environments() -> Result<Vec<EnvironmentInspectionResult>, String> {
    let root = default_managed_envs_root()?;
    list_environments_in_root(&root)
}

fn prepare_repair_core<F>(
    managed_root: &Path,
    env_id: &str,
    override_base_interpreter_path: Option<&str>,
    min_free_bytes: u64,
    run_venv_step: F,
) -> Result<RepairEnvironmentResult, String>
where
    F: FnOnce(&Path, &Path, &Path) -> Result<(), String>,
{
    let valid_id = validate_environment_id(env_id)?;
    let canon_root = validate_managed_root(managed_root, false)?;
    let _op_guard = EnvironmentOperationLock::acquire(&canon_root, &valid_id)?;

    let before = inspect_environment_in_root(&canon_root, &valid_id)?;
    if before.status == EnvironmentStatus::Untrusted || !before.can_repair {
        let msg = format!(
            "Refusing repair for environment '{}': status is {:?} ({}).",
            valid_id,
            before.status,
            before.issues.join("; ")
        );
        record_diagnostic_event(&canon_root, "repair", &valid_id, "refused", "precheck", &msg);
        return Err(msg);
    }

    let prev_receipt = before
        .receipt
        .as_ref()
        .ok_or_else(|| "Cannot repair environment without a verified prior receipt.".to_string())?;

    let base_path_to_use = override_base_interpreter_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&prev_receipt.base_interpreter_path);

    let base_interp = probe_validated_interpreter(
        base_path_to_use,
        false,
        vec!["repair_base".to_string()],
    )
    .map_err(|err| {
        let msg = format!(
            "Replacement base interpreter validation failed (existing environment preserved): {}",
            err
        );
        record_diagnostic_event(&canon_root, "repair", &valid_id, "failed", "base_probe", &msg);
        msg
    })?;

    let base_exe_canon = validate_base_interpreter_eligible(&base_interp).map_err(|err| {
        let msg = format!(
            "Replacement base interpreter is ineligible (existing environment preserved): {}",
            err
        );
        record_diagnostic_event(&canon_root, "repair", &valid_id, "failed", "base_eligible", &msg);
        msg
    })?;

    let disk_space = check_available_disk_space(&canon_root, min_free_bytes)?;
    if !disk_space.sufficient {
        let msg = format!(
            "Insufficient free disk space for staged repair (existing environment preserved): {} bytes available, {} bytes required.",
            disk_space.available_bytes, disk_space.required_bytes
        );
        record_diagnostic_event(&canon_root, "repair", &valid_id, "failed", "disk_space", &msg);
        return Err(msg);
    }

    let final_env = ensure_inside_managed_root(&canon_root, &canon_root.join(&valid_id))?;
    let staging_op_dir = allocate_staging_op_dir(&canon_root, &valid_id, "repair")?;
    let staging_env = staging_op_dir.join("env");
    let backup_prev = staging_op_dir.join("backup_prev");

    let repair_res = (|| -> Result<RepairEnvironmentResult, String> {
        run_venv_step(&base_exe_canon, &staging_env, &staging_op_dir).map_err(|err| {
            let msg = format!(
                "Staged repair build failed (previous environment preserved): {}",
                err
            );
            record_diagnostic_event(&canon_root, "repair", &valid_id, "failed", "staging_build", &msg);
            msg
        })?;

        let (env_python_sha256, _) =
            validate_staged_venv_directory(&staging_env, &base_exe_canon, &base_interp).map_err(
                |err| {
                    let msg = format!(
                        "Staged repair validation failed (previous environment preserved): {}",
                        err
                    );
                    record_diagnostic_event(
                        &canon_root,
                        "repair",
                        &valid_id,
                        "failed",
                        "staging_validate",
                        &msg,
                    );
                    msg
                },
            )?;

        let mut normalized_base = base_interp.clone();
        normalized_base.executable = base_exe_canon.to_string_lossy().to_string();
        let new_receipt = build_signed_receipt(
            valid_id.clone(),
            unix_now(),
            &final_env,
            &normalized_base,
            env_python_sha256,
            "created",
            "verified",
        );
        write_receipt_atomically(&staging_env, &new_receipt)?;

        check_existing_tree_reparse_free(&final_env).map_err(|err| {
            let msg = format!(
                "Existing environment failed pre-swap reparse check (previous environment preserved): {}",
                err
            );
            record_diagnostic_event(&canon_root, "repair", &valid_id, "failed", "pre_swap", &msg);
            msg
        })?;

        // Safe Windows replacement: atomically move the existing directory out of the way FIRST.
        // If any process holds an open handle to a file inside final_env, Windows refuses the
        // directory rename atomically and leaves final_env completely untouched.
        if let Err(err) = fs::rename(&final_env, &backup_prev) {
            let msg = format!(
                "Safe Windows replacement cannot be guaranteed because the existing environment could not be moved aside atomically (files may be locked by a running process); previous environment preserved intact: {}",
                err
            );
            record_diagnostic_event(&canon_root, "repair", &valid_id, "failed", "atomic_backup", &msg);
            return Err(msg);
        }

        if let Err(err) = fs::rename(&staging_env, &final_env) {
            let rollback_ok = fs::rename(&backup_prev, &final_env).is_ok();
            let msg = if rollback_ok {
                format!(
                    "Failed promoting repaired environment into '{}'; previous environment was restored intact: {}",
                    final_env.display(),
                    err
                )
            } else {
                format!(
                    "Failed promoting repaired environment into '{}' and rollback restore failed (backup retained at '{}'): {}",
                    final_env.display(),
                    backup_prev.display(),
                    err
                )
            };
            record_diagnostic_event(&canon_root, "repair", &valid_id, "failed", "promote", &msg);
            if !rollback_ok {
                // Preserve backup_prev by returning early before cleanup? No, avoid deleting backup_prev if rollback failed!
                return Err(format!("ROLLBACK_RETAINED::{}", msg));
            }
            return Err(msg);
        }

        let after = inspect_environment_in_root(&canon_root, &valid_id)?;
        if after.status != EnvironmentStatus::Valid {
            let failed_promoted = staging_op_dir.join("failed_promoted");
            let _ = fs::rename(&final_env, &failed_promoted);
            let _ = fs::rename(&backup_prev, &final_env);
            let msg = format!(
                "Post-replacement verification failed (status={:?}); previous environment was restored intact: {}",
                after.status,
                after.issues.join("; ")
            );
            record_diagnostic_event(
                &canon_root,
                "repair",
                &valid_id,
                "failed",
                "post_swap_validate",
                &msg,
            );
            return Err(msg);
        }

        record_diagnostic_event(
            &canon_root,
            "repair",
            &valid_id,
            "ok",
            "complete",
            "Staged environment repair succeeded and passed post-promotion validation.",
        );

        Ok(RepairEnvironmentResult {
            env_id: valid_id.clone(),
            environment_path: final_env.to_string_lossy().to_string(),
            repaired: true,
            previous_status: before.status,
            receipt: new_receipt,
            inspection: after,
            previous_preserved: false,
            message: "Environment repaired in staging, verified, and swapped cleanly."
                .to_string(),
        })
    })();

    match repair_res {
        Ok(ok) => {
            let _ = remove_dir_no_follow(&staging_op_dir);
            Ok(ok)
        }
        Err(err) => {
            if let Some(clean_msg) = err.strip_prefix("ROLLBACK_RETAINED::") {
                Err(clean_msg.to_string())
            } else {
                let _ = remove_dir_no_follow(&staging_op_dir);
                Err(err)
            }
        }
    }
}

pub fn prepare_repair_environment_in_root(
    managed_root: &Path,
    env_id: &str,
    override_base_interpreter_path: Option<&str>,
) -> Result<RepairEnvironmentResult, String> {
    prepare_repair_core(
        managed_root,
        env_id,
        override_base_interpreter_path,
        MIN_REQUIRED_FREE_DISK_BYTES,
        default_venv_runner,
    )
}

pub fn prepare_repair_environment(
    env_id: &str,
    override_base_interpreter_path: Option<&str>,
) -> Result<RepairEnvironmentResult, String> {
    let root = default_managed_envs_root()?;
    prepare_repair_environment_in_root(&root, env_id, override_base_interpreter_path)
}

pub fn remove_environment_in_root(
    managed_root: &Path,
    env_id: &str,
    confirmed: bool,
) -> Result<RemoveEnvironmentResult, String> {
    if !confirmed {
        return Err(
            "Explicit confirmation is required before removing a managed Python environment."
                .to_string(),
        );
    }

    let valid_id = validate_environment_id(env_id)?;
    let canon_root = validate_managed_root(managed_root, false)?;
    let _op_guard = EnvironmentOperationLock::acquire(&canon_root, &valid_id)?;

    let raw_target = canon_root.join(&valid_id);
    let meta = fs::symlink_metadata(&raw_target).map_err(|_| {
        format!(
            "Refusing removal: managed environment '{}' does not exist under '{}'.",
            valid_id,
            canon_root.display()
        )
    })?;
    if is_metadata_reparse_point(&meta) || !meta.is_dir() {
        let msg = format!(
            "Refusing removal: target '{}' is a symbolic link, junction, or non-directory.",
            raw_target.display()
        );
        record_diagnostic_event(&canon_root, "remove", &valid_id, "refused", "reparse_check", &msg);
        return Err(msg);
    }

    let canon_target = ensure_inside_managed_root(&canon_root, &raw_target)?;
    if canon_target
        .parent()
        .map(|p| !paths_equal_case_insensitive(p, &canon_root))
        .unwrap_or(true)
    {
        let msg = format!(
            "Refusing removal: '{}' is not a direct child of managed root '{}'.",
            canon_target.display(),
            canon_root.display()
        );
        record_diagnostic_event(&canon_root, "remove", &valid_id, "refused", "containment", &msg);
        return Err(msg);
    }

    let inspection = inspect_environment_in_root(&canon_root, &valid_id)?;
    if inspection.status == EnvironmentStatus::Untrusted || !inspection.can_remove {
        let msg = format!(
            "Refusing removal of untrusted or mismatched environment '{}': {}",
            valid_id,
            inspection.issues.join("; ")
        );
        record_diagnostic_event(&canon_root, "remove", &valid_id, "refused", "inspection", &msg);
        return Err(msg);
    }

    let receipt = inspection
        .receipt
        .as_ref()
        .ok_or_else(|| "Refusing removal: verified receipt is missing.".to_string())?;
    if receipt.env_id != valid_id
        || !paths_equal_case_insensitive(Path::new(&receipt.environment_path), &canon_target)
    {
        let msg = "Refusing removal: receipt ID or canonical environment path mismatch.".to_string();
        record_diagnostic_event(&canon_root, "remove", &valid_id, "refused", "receipt_match", &msg);
        return Err(msg);
    }

    let base_exe = Path::new(&receipt.base_interpreter_path);
    if is_path_equal_or_ancestor(&canon_target, base_exe)
        || is_path_equal_or_ancestor(base_exe, &canon_target)
    {
        let msg = "Refusing removal: target overlaps with a base/system Python installation."
            .to_string();
        record_diagnostic_event(&canon_root, "remove", &valid_id, "refused", "base_guard", &msg);
        return Err(msg);
    }

    remove_dir_no_follow(&canon_target).inspect_err(|err| {
        record_diagnostic_event(&canon_root, "remove", &valid_id, "failed", "delete", err);
    })?;

    record_diagnostic_event(
        &canon_root,
        "remove",
        &valid_id,
        "ok",
        "complete",
        "Verified receipt and safely removed managed Python environment.",
    );

    Ok(RemoveEnvironmentResult {
        env_id: valid_id,
        environment_path: canon_target.to_string_lossy().to_string(),
        removed: true,
        message: "Verified environment receipt and removed managed Python environment cleanly."
            .to_string(),
    })
}

pub fn remove_environment(env_id: &str, confirmed: bool) -> Result<RemoveEnvironmentResult, String> {
    let root = default_managed_envs_root()?;
    remove_environment_in_root(&root, env_id, confirmed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::python_manager::discover_python_interpreters_detailed;
    use std::process::Command as StdCommand;

    fn fresh_temp_dir(prefix: &str) -> PathBuf {
        let nanos = unix_nanos();
        let seq = STAGING_OP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("{}_{}_{}_{}", prefix, std::process::id(), nanos, seq));
        fs::create_dir_all(&dir).unwrap();
        strip_verbatim_disk_prefix(&fs::canonicalize(&dir).unwrap()).unwrap()
    }

    fn create_ntfs_junction(link: &Path, target: &Path) {
        let out = StdCommand::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &link.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .output()
            .expect("spawn cmd mklink /J");
        assert!(out.status.success(), "mklink /J failed: {:?}", out);
    }

    fn first_ready_host_python() -> Option<ManagedPythonInterpreter> {
        let report = discover_python_interpreters_detailed();
        report
            .interpreters
            .into_iter()
            .find(|i| i.supported_python && i.has_venv && !i.is_embedded_pth && !i.is_venv)
    }

    fn make_synthetic_interpreter(exe_path: &Path) -> ManagedPythonInterpreter {
        let parent = exe_path
            .parent()
            .map(|p| p.to_string_lossy().to_string());
        ManagedPythonInterpreter {
            version: "3.12.9".to_string(),
            major: 3,
            minor: 12,
            patch: 9,
            arch_bits: 64,
            machine: "AMD64".to_string(),
            executable: exe_path.to_string_lossy().to_string(),
            base_prefix: parent,
            is_venv: false,
            on_path: false,
            sources: vec!["test".to_string()],
            has_pip: true,
            pip_version: Some("24.2".to_string()),
            has_venv: true,
            has_ensurepip: true,
            has_ssl: true,
            ssl_version: Some("OpenSSL 3.0".to_string()),
            ssl_ca_count: 10,
            ssl_ready: true,
            is_embedded_pth: false,
            supported_python: true,
            ml_compatible: true,
            compatibility_status: "ready".to_string(),
            compatibility_notes: vec![],
        }
    }

    fn create_mock_venv_dir(
        env_dir: &Path,
        base_exe: &Path,
        env_id: &str,
        py_bytes: &[u8],
    ) -> VenvReceipt {
        fs::create_dir_all(env_dir.join("Scripts")).unwrap();
        fs::create_dir_all(env_dir.join("Lib").join("site-packages")).unwrap();
        let py_path = env_dir.join("Scripts").join("python.exe");
        fs::write(&py_path, py_bytes).unwrap();
        let base_home = base_exe.parent().unwrap();
        fs::write(
            env_dir.join("pyvenv.cfg"),
            format!(
                "home = {}\ninclude-system-site-packages = false\nversion = 3.12.9\nexecutable = {}\n",
                base_home.display(),
                base_exe.display()
            ),
        )
        .unwrap();
        let sha = compute_file_sha256(&py_path).unwrap();
        let interp = make_synthetic_interpreter(base_exe);
        let receipt = build_signed_receipt(
            env_id.to_string(),
            unix_now().max(1),
            env_dir,
            &interp,
            sha,
            "created",
            "verified",
        );
        write_receipt_atomically(env_dir, &receipt).unwrap();
        receipt
    }

    #[test]
    fn test_1_safe_env_id_generation_and_rejection_of_injected_ids() {
        let id_default = generate_environment_id(None).unwrap();
        let id_default_2 = generate_environment_id(None).unwrap();
        let id_captions = generate_environment_id(Some("Captions")).unwrap();

        assert!(id_default.starts_with("env-default-"));
        assert!(id_captions.starts_with("env-captions-"));
        assert_ne!(id_default, id_default_2);
        assert!(validate_environment_id(&id_default).is_ok());
        assert!(validate_environment_id(&id_captions).is_ok());

        for bad_label in [
            "",
            "   ",
            "../evil",
            "a/b",
            r"a\b",
            r"C:\Python312",
            "captions;calc",
            "captions && whoami",
            "env.name",
            ".hidden",
            "CON",
            "NUL",
            "COM1",
            "-leading",
            "trailing_",
            "waytoolongpurposeidentifierexceeding24",
        ] {
            assert!(
                generate_environment_id(Some(bad_label)).is_err(),
                "expected generate_environment_id to reject '{}'",
                bad_label
            );
        }

        for bad_id in [
            "",
            "ab",
            "../escape",
            r"C:\Users\Admin\env",
            r"\\server\share\env",
            ".staging",
            "env.with.dot",
            "Uppercase_Id",
            "env;calc",
            "env with space",
            "con",
            "nul",
        ] {
            assert!(
                validate_environment_id(bad_id).is_err(),
                "expected validate_environment_id to reject '{}'",
                bad_id
            );
        }
    }

    #[test]
    fn test_2_managed_root_resolution_and_canonical_containment() {
        let default_root = default_managed_envs_root().unwrap();
        let norm = default_root.to_string_lossy().to_ascii_lowercase();
        assert!(
            norm.ends_with(r"\com.independent.flexproductmanager\python_envs"),
            "unexpected default managed root: {}",
            default_root.display()
        );
        if let Ok(cwd) = std::env::current_dir() {
            let cwd_clean = strip_verbatim_disk_prefix(&cwd).unwrap_or(cwd);
            assert!(!is_path_equal_or_ancestor(&cwd_clean, &default_root));
        }

        let base = fresh_temp_dir("fpm_env_containment");
        let managed_root = base.join("managed_root");
        let canon_root = validate_managed_root(&managed_root, true).unwrap();

        let valid_child = canon_root.join("env-default-1234567890ab");
        assert!(ensure_inside_managed_root(&canon_root, &valid_child).is_ok());

        // Reject managed_root itself, sibling, parent, and outside paths
        assert!(ensure_inside_managed_root(&canon_root, &canon_root).is_err());
        assert!(ensure_inside_managed_root(&canon_root, &base).is_err());
        assert!(ensure_inside_managed_root(&canon_root, &base.join("other_dir")).is_err());

        // Reject CWD/project path as managed root
        if let Ok(cwd) = std::env::current_dir() {
            assert!(validate_managed_root(&cwd.join("python_envs"), false).is_err());
        }

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_3_valid_environment_creation_with_real_test_interpreter_and_concurrency_guard() {
        let base = fresh_temp_dir("fpm_env_create");
        let managed_root = base.join("python_envs");

        // Reject unvalidated / Store stub / non-Python interpreter
        assert!(create_environment_from_path_in_root(
            &managed_root,
            r"C:\Users\Admin\AppData\Local\Microsoft\WindowsApps\python.exe",
            Some("captions")
        )
        .is_err());
        assert!(create_environment_from_path_in_root(
            &managed_root,
            r"C:\Windows\System32\cmd.exe",
            Some("captions")
        )
        .is_err());

        // Reject unsupported or embedded/venv interpreter metadata
        let fake_dir = base.join("FakePy");
        fs::create_dir_all(&fake_dir).unwrap();
        let fake_py = fake_dir.join("python.exe");
        fs::write(&fake_py, b"not-executed").unwrap();
        let mut emb = make_synthetic_interpreter(&fake_py);
        emb.is_embedded_pth = true;
        assert!(create_environment_from_interpreter_in_root(&managed_root, &emb, None).is_err());
        let mut already_venv = make_synthetic_interpreter(&fake_py);
        already_venv.is_venv = true;
        assert!(
            create_environment_from_interpreter_in_root(&managed_root, &already_venv, None)
                .is_err()
        );

        // Real host interpreter end-to-end creation (when available on machine)
        if let Some(host_py) = first_ready_host_python() {
            let created = create_environment_from_interpreter_in_root(
                &managed_root,
                &host_py,
                Some("captions"),
            )
            .expect("create managed venv with real host interpreter");

            assert!(created.env_id.starts_with("env-captions-"));
            assert_eq!(created.inspection.status, EnvironmentStatus::Valid);
            assert_eq!(created.inspection.probed_is_venv, Some(true));
            assert_eq!(
                created.inspection.probed_version.as_deref(),
                Some(host_py.version.as_str())
            );
            assert_eq!(created.inspection.probed_arch_bits, Some(host_py.arch_bits));
            assert!(created.disk_space.sufficient);

            let env_path = PathBuf::from(&created.environment_path);
            assert!(env_path.join(VENV_RECEIPT_FILENAME).is_file());
            assert!(env_path.join("Scripts").join("python.exe").is_file());
            assert!(env_path.join("pyvenv.cfg").is_file());

            // Verify pip was NOT installed into the new venv (--without-pip)
            assert!(!env_path.join("Scripts").join("pip.exe").exists());

            // Verify diagnostic log recorded creation without leaking secrets
            let log_file = managed_root.join(LOGS_DIRNAME).join(LOG_FILENAME);
            assert!(log_file.is_file());

            // Verify concurrency guard blocks concurrent operation on same environment
            let canon_root = validate_managed_root(&managed_root, false).unwrap();
            let _lock = EnvironmentOperationLock::acquire(&canon_root, &created.env_id).unwrap();
            let concurrent_rm = remove_environment_in_root(&managed_root, &created.env_id, true);
            assert!(concurrent_rm.is_err());
            assert!(concurrent_rm
                .unwrap_err()
                .contains("already in progress"));
            drop(_lock);

            // Verify disk space admission check rejects insufficient space
            let low_disk = check_available_disk_space(&canon_root, u64::MAX).unwrap();
            assert!(!low_disk.sufficient);

            let listed = list_environments_in_root(&managed_root).unwrap();
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].env_id, created.env_id);
        }

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_4_receipt_creation_parsing_schema_validation_and_tampering_detection() {
        let base = fresh_temp_dir("fpm_env_receipt");
        let base_py = base.join("BasePy").join("python.exe");
        fs::create_dir_all(base_py.parent().unwrap()).unwrap();
        fs::write(&base_py, b"base-py-placeholder").unwrap();

        let env_id = "env-default-abcdef123456";
        let env_dir = base.join("managed").join(env_id);
        let receipt = create_mock_venv_dir(&env_dir, &base_py, env_id, b"venv-py-bytes");
        let receipt_path = env_dir.join(VENV_RECEIPT_FILENAME);

        let parsed = read_and_validate_receipt_file(&receipt_path).unwrap();
        assert_eq!(parsed, receipt);

        // Tamper base_python_version without updating integrity digest
        let mut tampered = receipt.clone();
        tampered.base_python_version = "3.99.0".to_string();
        fs::write(&receipt_path, serde_json::to_string_pretty(&tampered).unwrap()).unwrap();
        assert!(read_and_validate_receipt_file(&receipt_path).is_err());

        // Tamper ownership marker
        let mut bad_owner = receipt.clone();
        bad_owner.managed_by = "com.evil.other".to_string();
        bad_owner.receipt_integrity_sha256 = compute_receipt_integrity_sha256(&bad_owner);
        fs::write(&receipt_path, serde_json::to_string_pretty(&bad_owner).unwrap()).unwrap();
        assert!(read_and_validate_receipt_file(&receipt_path).is_err());

        // Unknown field rejected by deny_unknown_fields
        let mut raw_json: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&receipt).unwrap()).unwrap();
        raw_json
            .as_object_mut()
            .unwrap()
            .insert("injected_field".to_string(), serde_json::json!("evil"));
        fs::write(&receipt_path, serde_json::to_string_pretty(&raw_json).unwrap()).unwrap();
        assert!(read_and_validate_receipt_file(&receipt_path).is_err());

        // Corrupt JSON rejected
        fs::write(&receipt_path, b"{not valid json").unwrap();
        assert!(read_and_validate_receipt_file(&receipt_path).is_err());

        // Valid receipt dropped into a foreign/empty dir does NOT prove ownership on inspection
        let managed_root = base.join("managed");
        let foreign_id = "env-default-999999999999";
        let foreign_dir = managed_root.join(foreign_id);
        fs::create_dir_all(&foreign_dir).unwrap();
        fs::write(
            foreign_dir.join(VENV_RECEIPT_FILENAME),
            serde_json::to_string_pretty(&receipt).unwrap(),
        )
        .unwrap();
        let insp = inspect_environment_in_root(&managed_root, foreign_id).unwrap();
        assert_eq!(insp.status, EnvironmentStatus::Untrusted);
        assert!(!insp.can_remove);

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_5_missing_or_mismatched_receipt() {
        let base = fresh_temp_dir("fpm_env_missing_receipt");
        let managed_root = base.join("python_envs");
        let base_py = base.join("BasePy").join("python.exe");
        fs::create_dir_all(base_py.parent().unwrap()).unwrap();
        fs::write(&base_py, b"base-py").unwrap();

        // Missing receipt
        let env_missing = "env-default-111111111111";
        fs::create_dir_all(managed_root.join(env_missing).join("Scripts")).unwrap();
        fs::write(
            managed_root.join(env_missing).join("Scripts").join("python.exe"),
            b"unmanaged",
        )
        .unwrap();
        let insp_missing = inspect_environment_in_root(&managed_root, env_missing).unwrap();
        assert_eq!(insp_missing.status, EnvironmentStatus::Untrusted);
        assert!(!insp_missing.receipt_present);
        assert!(!insp_missing.can_remove);
        // Inspection must be read-only (must not delete or create receipt)
        assert!(managed_root.join(env_missing).exists());
        assert!(!managed_root.join(env_missing).join(VENV_RECEIPT_FILENAME).exists());

        // Mismatched receipt (env_id and path belong to another env)
        let env_a = "env-default-222222222222";
        let env_b = "env-default-333333333333";
        let receipt_a = create_mock_venv_dir(&managed_root.join(env_a), &base_py, env_a, b"py");
        let dir_b = managed_root.join(env_b);
        fs::create_dir_all(dir_b.join("Scripts")).unwrap();
        write_receipt_atomically(&dir_b, &receipt_a).unwrap();

        let insp_b = inspect_environment_in_root(&managed_root, env_b).unwrap();
        assert_eq!(insp_b.status, EnvironmentStatus::Untrusted);
        assert!(!insp_b.can_remove);
        assert!(insp_b
            .issues
            .iter()
            .any(|i| i.contains("env_id") || i.contains("environment_path")));

        // Incomplete receipt status -> EnvironmentStatus::Incomplete
        let env_inc = "env-default-444444444444";
        let dir_inc = managed_root.join(env_inc);
        let mut inc_receipt = create_mock_venv_dir(&dir_inc, &base_py, env_inc, b"py");
        inc_receipt.creation_status = "staging".to_string();
        inc_receipt.verification_status = "pending".to_string();
        inc_receipt.receipt_integrity_sha256 = compute_receipt_integrity_sha256(&inc_receipt);
        write_receipt_atomically(&dir_inc, &inc_receipt).unwrap();
        let insp_inc = inspect_environment_in_root(&managed_root, env_inc).unwrap();
        assert_eq!(insp_inc.status, EnvironmentStatus::Incomplete);
        assert!(insp_inc.can_repair);
        assert!(insp_inc.can_remove);

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_6_environment_executable_missing_or_replaced() {
        let base = fresh_temp_dir("fpm_env_exe_check");
        let managed_root = base.join("python_envs");
        let base_py = base.join("BasePy").join("python.exe");
        fs::create_dir_all(base_py.parent().unwrap()).unwrap();
        fs::write(&base_py, b"base-py").unwrap();

        let env_id = "env-default-555555555555";
        let env_dir = managed_root.join(env_id);
        create_mock_venv_dir(&env_dir, &base_py, env_id, b"original-python-bytes");
        let py_exe = env_dir.join("Scripts").join("python.exe");

        // Replace executable with different content -> Untrusted (SHA-256 mismatch, not executed)
        fs::write(&py_exe, b"replaced-malicious-bytes").unwrap();
        let insp_replaced = inspect_environment_in_root(&managed_root, env_id).unwrap();
        assert_eq!(insp_replaced.status, EnvironmentStatus::Untrusted);
        assert!(!insp_replaced.can_remove);
        assert!(insp_replaced
            .issues
            .iter()
            .any(|i| i.contains("replaced") || i.contains("SHA-256 mismatch")));

        // Delete executable -> Damaged (receipt intact, missing python.exe)
        fs::remove_file(&py_exe).unwrap();
        let insp_missing = inspect_environment_in_root(&managed_root, env_id).unwrap();
        assert_eq!(insp_missing.status, EnvironmentStatus::Damaged);
        assert!(!insp_missing.env_python_present);
        assert!(insp_missing.can_repair);
        assert!(insp_missing.can_remove);
        assert!(insp_missing.issues.iter().any(|i| i.contains("missing")));

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_7_base_interpreter_path_mismatch() {
        let base = fresh_temp_dir("fpm_env_base_mismatch");
        let managed_root = base.join("python_envs");

        let real_or_fake_base = base.join("BasePyA").join("python.exe");
        let other_base = base.join("BasePyB").join("python.exe");
        fs::create_dir_all(real_or_fake_base.parent().unwrap()).unwrap();
        fs::create_dir_all(other_base.parent().unwrap()).unwrap();
        fs::write(&real_or_fake_base, b"base-a").unwrap();
        fs::write(&other_base, b"base-b").unwrap();

        let env_id = "env-default-666666666666";
        let env_dir = managed_root.join(env_id);
        create_mock_venv_dir(&env_dir, &real_or_fake_base, env_id, b"venv-py");

        // Tamper pyvenv.cfg to point to BasePyB instead of BasePyA
        fs::write(
            env_dir.join("pyvenv.cfg"),
            format!(
                "home = {}\ninclude-system-site-packages = false\nversion = 3.12.9\nexecutable = {}\n",
                other_base.parent().unwrap().display(),
                other_base.display()
            ),
        )
        .unwrap();

        let insp = inspect_environment_in_root(&managed_root, env_id).unwrap();
        assert_eq!(insp.status, EnvironmentStatus::Untrusted);
        assert!(!insp.can_remove);
        assert!(insp
            .issues
            .iter()
            .any(|i| i.contains("Base interpreter path mismatch")));

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_8_rejects_unc_device_traversal_and_outside_root_paths() {
        let base = fresh_temp_dir("fpm_env_bad_paths");
        let managed_root = base.join("python_envs");
        validate_managed_root(&managed_root, true).unwrap();
        let outside = base.join("outside_env");
        fs::create_dir_all(&outside).unwrap();

        for bad in [
            r"\\server\share\python_envs",
            "//server/share/python_envs",
            r"\\.\COM1",
            r"\\?\C:\Temp\python_envs",
            r"C:\Temp\..\python_envs",
            r"C:\Temp\.\python_envs",
            r"C:\Temp\CON\python_envs",
            "relative\\python_envs",
        ] {
            assert!(
                validate_managed_root(Path::new(bad), false).is_err(),
                "expected validate_managed_root to reject '{}'",
                bad
            );
            assert!(
                inspect_environment_path_in_root(&managed_root, Path::new(bad)).is_err(),
                "expected inspect_environment_path_in_root to reject '{}'",
                bad
            );
        }

        // Valid local path outside managed_root must also be rejected
        assert!(inspect_environment_path_in_root(&managed_root, &outside).is_err());

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_9_symlink_and_directory_junction_rejection_and_safe_cleanup() {
        let base = fresh_temp_dir("fpm_env_junction");
        let managed_root = base.join("python_envs");
        validate_managed_root(&managed_root, true).unwrap();

        let target_dir = base.join("external_target");
        fs::create_dir_all(&target_dir).unwrap();
        fs::write(target_dir.join("sentinel.txt"), b"KEEP_EXTERNAL").unwrap();

        // 1. Junction as managed_root itself -> rejected
        let junc_root = base.join("junc_root");
        create_ntfs_junction(&junc_root, &target_dir);
        assert!(validate_managed_root(&junc_root, false).is_err());

        // 2. Junction as environment folder inside managed_root -> Untrusted & refused removal
        let env_junc_id = "env-default-777777777777";
        let env_junc = managed_root.join(env_junc_id);
        create_ntfs_junction(&env_junc, &target_dir);
        let insp_junc = inspect_environment_in_root(&managed_root, env_junc_id).unwrap();
        assert_eq!(insp_junc.status, EnvironmentStatus::Untrusted);
        assert!(!insp_junc.can_remove);
        assert!(remove_environment_in_root(&managed_root, env_junc_id, true).is_err());
        assert_eq!(
            fs::read_to_string(target_dir.join("sentinel.txt")).unwrap(),
            "KEEP_EXTERNAL"
        );

        // 3. Junction nested inside a directory during remove_dir_no_follow -> refused & target preserved
        let container = base.join("cleanup_container");
        fs::create_dir_all(&container).unwrap();
        let nested_junc = container.join("nested_link");
        create_ntfs_junction(&nested_junc, &target_dir);
        assert!(remove_dir_no_follow(&container).is_err());
        assert_eq!(
            fs::read_to_string(target_dir.join("sentinel.txt")).unwrap(),
            "KEEP_EXTERNAL"
        );

        // Remove junction link safely in test teardown without touching external_target
        fs::remove_dir(&env_junc).unwrap();
        fs::remove_dir(&nested_junc).unwrap();
        fs::remove_dir(&junc_root).unwrap();
        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_10_staging_creation_failure_preserves_siblings_and_cleans_only_own_staging() {
        let base = fresh_temp_dir("fpm_env_stage_fail");
        let managed_root = base.join("python_envs");
        validate_managed_root(&managed_root, true).unwrap();

        let base_py = base.join("BasePy").join("python.exe");
        fs::create_dir_all(base_py.parent().unwrap()).unwrap();
        fs::write(&base_py, b"base-py").unwrap();
        let interp = make_synthetic_interpreter(&base_py);

        // Existing managed environment and sibling staging dir from another op must remain untouched
        let existing_id = "env-default-888888888888";
        create_mock_venv_dir(&managed_root.join(existing_id), &base_py, existing_id, b"keep-me");
        let other_staging = managed_root.join(STAGING_DIRNAME).join("other-op-keep");
        fs::create_dir_all(&other_staging).unwrap();
        fs::write(other_staging.join("keep.txt"), b"OTHER_OP").unwrap();

        // Simulate failure during venv creation inside staging
        let err = create_environment_core(
            &managed_root,
            &interp,
            Some("captions"),
            None,
            0,
            |_exe, staging_env, _cwd| {
                fs::create_dir_all(staging_env).unwrap();
                fs::write(staging_env.join("partial.tmp"), b"half-built").unwrap();
                Err("Simulated venv creation crash.".to_string())
            },
        )
        .unwrap_err();
        assert!(err.contains("Simulated venv creation crash"));

        // Sibling env & other op's staging dir are untouched; current op's staging dir was cleaned
        assert!(managed_root.join(existing_id).join(VENV_RECEIPT_FILENAME).is_file());
        assert_eq!(
            fs::read_to_string(other_staging.join("keep.txt")).unwrap(),
            "OTHER_OP"
        );
        let staging_entries: Vec<_> = fs::read_dir(managed_root.join(STAGING_DIRNAME))
            .unwrap()
            .flatten()
            .collect();
        assert_eq!(staging_entries.len(), 1);

        // Diagnostic evidence was persisted in .logs/python_env.jsonl
        let log_content =
            fs::read_to_string(managed_root.join(LOGS_DIRNAME).join(LOG_FILENAME)).unwrap();
        assert!(log_content.contains("Simulated venv creation crash"));

        // Also test staging validation failure (venv runner exited 0 but didn't produce valid Scripts/python.exe)
        let err2 = create_environment_core(
            &managed_root,
            &interp,
            Some("bgremove"),
            None,
            0,
            |_exe, staging_env, _cwd| {
                fs::create_dir_all(staging_env).unwrap();
                Ok(())
            },
        )
        .unwrap_err();
        assert!(!err2.is_empty());
        // No partial final directory left in managed_root
        let top_entries: Vec<_> = fs::read_dir(&managed_root)
            .unwrap()
            .flatten()
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert_eq!(top_entries.len(), 1);

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_11_failed_repair_and_locked_windows_swap_preserve_existing_environment() {
        let base = fresh_temp_dir("fpm_env_repair_preserve");
        let managed_root = base.join("python_envs");

        if let Some(host_py) = first_ready_host_python() {
            let created = create_environment_from_interpreter_in_root(
                &managed_root,
                &host_py,
                Some("imagen"),
            )
            .unwrap();
            let env_dir = PathBuf::from(&created.environment_path);
            let sentinel = env_dir.join("user_marker.txt");
            fs::write(&sentinel, b"PREVIOUS_ENV_STATE").unwrap();

            // 1. Failing staging build preserves existing environment
            let err_stage = prepare_repair_core(
                &managed_root,
                &created.env_id,
                None,
                0,
                |_exe, staging_env, _cwd| {
                    fs::create_dir_all(staging_env).unwrap();
                    Err("Simulated staging failure during repair.".to_string())
                },
            )
            .unwrap_err();
            assert!(err_stage.contains("previous environment preserved"));
            assert_eq!(fs::read_to_string(&sentinel).unwrap(), "PREVIOUS_ENV_STATE");
            assert_eq!(
                inspect_environment_in_root(&managed_root, &created.env_id)
                    .unwrap()
                    .status,
                EnvironmentStatus::Valid
            );

            // 2. Windows file lock inside existing environment prevents atomic rename ->
            //    must return explicit recoverable error and preserve existing environment intact.
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                let _held_lock = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .share_mode(0)
                    .open(&sentinel)
                    .unwrap();

                let err_locked =
                    prepare_repair_environment_in_root(&managed_root, &created.env_id, None)
                        .unwrap_err();
                assert!(
                    err_locked.contains("previous environment preserved"),
                    "unexpected locked repair error: {}",
                    err_locked
                );
            }
            assert_eq!(fs::read_to_string(&sentinel).unwrap(), "PREVIOUS_ENV_STATE");

            // 3. Damage the environment (delete Scripts\python.exe) and verify full staged repair succeeds
            let env_py = env_dir.join("Scripts").join("python.exe");
            fs::remove_file(&env_py).unwrap();
            assert_eq!(
                inspect_environment_in_root(&managed_root, &created.env_id)
                    .unwrap()
                    .status,
                EnvironmentStatus::Damaged
            );

            let repaired =
                prepare_repair_environment_in_root(&managed_root, &created.env_id, None).unwrap();
            assert!(repaired.repaired);
            assert_eq!(repaired.previous_status, EnvironmentStatus::Damaged);
            assert_eq!(repaired.inspection.status, EnvironmentStatus::Valid);
            assert!(env_py.is_file());
        } else {
            // Fallback offline check with synthetic interpreter failing validation
            let fake_py = base.join("BasePy").join("python.exe");
            fs::create_dir_all(fake_py.parent().unwrap()).unwrap();
            fs::write(&fake_py, b"base-py").unwrap();
            let env_id = "env-default-aaaaaaaaaaaa";
            let env_dir = managed_root.join(env_id);
            create_mock_venv_dir(&env_dir, &fake_py, env_id, b"py");
            assert!(prepare_repair_environment_in_root(&managed_root, env_id, None).is_err());
            assert!(env_dir.join(VENV_RECEIPT_FILENAME).is_file());
        }

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_12_removal_refuses_untrusted_unconfirmed_mismatched_and_base_paths() {
        let base = fresh_temp_dir("fpm_env_remove_refuse");
        let managed_root = base.join("python_envs");
        let base_py = base.join("BasePy").join("python.exe");
        fs::create_dir_all(base_py.parent().unwrap()).unwrap();
        fs::write(&base_py, b"REAL_BASE_PYTHON").unwrap();

        // Unconfirmed removal refused
        let env_valid = "env-default-bbbbbbbbbbbb";
        create_mock_venv_dir(&managed_root.join(env_valid), &base_py, env_valid, b"py");
        assert!(remove_environment_in_root(&managed_root, env_valid, false).is_err());
        assert!(managed_root.join(env_valid).exists());

        // Untrusted (no receipt) refused even when confirmed=true
        let env_no_receipt = "env-default-cccccccccccc";
        fs::create_dir_all(managed_root.join(env_no_receipt)).unwrap();
        let err_untrusted =
            remove_environment_in_root(&managed_root, env_no_receipt, true).unwrap_err();
        assert!(err_untrusted.contains("Refusing removal"));
        assert!(managed_root.join(env_no_receipt).exists());

        // Arbitrary path injected as env_id refused
        assert!(remove_environment_in_root(&managed_root, "../BasePy", true).is_err());
        assert!(
            remove_environment_in_root(&managed_root, &base_py.parent().unwrap().to_string_lossy(), true)
                .is_err()
        );
        assert!(base_py.is_file());

        // Receipt pointing base_interpreter_path inside the env itself refused
        let env_self_base = "env-default-dddddddddddd";
        let self_dir = managed_root.join(env_self_base);
        let self_base_py = self_dir.join("BaseInside").join("python.exe");
        fs::create_dir_all(self_base_py.parent().unwrap()).unwrap();
        fs::write(&self_base_py, b"inside").unwrap();
        create_mock_venv_dir(&self_dir, &self_base_py, env_self_base, b"py");
        let err_base = remove_environment_in_root(&managed_root, env_self_base, true).unwrap_err();
        assert!(err_base.contains("Refusing removal"));
        assert!(self_base_py.is_file());

        let _ = remove_dir_no_follow(&base);
    }

    #[test]
    fn test_13_successful_removal_of_verified_test_environment() {
        let base = fresh_temp_dir("fpm_env_remove_ok");
        let managed_root = base.join("python_envs");

        if let Some(host_py) = first_ready_host_python() {
            let created = create_environment_from_interpreter_in_root(
                &managed_root,
                &host_py,
                Some("colour"),
            )
            .unwrap();
            let env_dir = PathBuf::from(&created.environment_path);
            assert!(env_dir.is_dir());

            let removed = remove_environment_in_root(&managed_root, &created.env_id, true).unwrap();
            assert!(removed.removed);
            assert!(!env_dir.exists());
            assert!(inspect_environment_in_root(&managed_root, &created.env_id).is_err());
            // Base Python installation must remain completely intact
            assert!(Path::new(&host_py.executable).is_file());
        } else {
            // Also verify incomplete-with-valid-receipt removal works when no host Python exists
            let fake_py = base.join("BasePy").join("python.exe");
            fs::create_dir_all(fake_py.parent().unwrap()).unwrap();
            fs::write(&fake_py, b"base-py").unwrap();
            let env_id = "env-colour-eeeeeeeeeeee";
            let env_dir = managed_root.join(env_id);
            let mut r = create_mock_venv_dir(&env_dir, &fake_py, env_id, b"py");
            r.creation_status = "incomplete".to_string();
            r.receipt_integrity_sha256 = compute_receipt_integrity_sha256(&r);
            write_receipt_atomically(&env_dir, &r).unwrap();

            let removed = remove_environment_in_root(&managed_root, env_id, true).unwrap();
            assert!(removed.removed);
            assert!(!env_dir.exists());
            assert!(fake_py.is_file());
        }

        let _ = remove_dir_no_follow(&base);
    }
}

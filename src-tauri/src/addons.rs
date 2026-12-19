use crate::storage;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::ZipArchive;

pub(crate) const MAX_ZIP_ENTRIES: usize = 2000;
pub(crate) const MAX_ZIP_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
pub(crate) const MAX_ZIP_UNCOMPRESSED_BYTES: u64 = 256 * 1024 * 1024;
pub(crate) const MAX_MANIFEST_BYTES: u64 = 256 * 1024;
const MAX_CACHE_WALK_ENTRIES: usize = 5000;
const MAX_CACHE_WALK_DEPTH: usize = 5;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackageManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub kind: String,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub entry_point: Option<String>,
    #[serde(default)]
    pub bundle_id: Option<String>,
    #[serde(default)]
    pub install_dir_name: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallMetadata {
    pub id: String,
    pub sha256: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub source_zip: String,
    pub installed_at_unix: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstalledPackageInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub kind: String,
    pub host: Option<String>,
    pub install_path: String,
    pub sha256: Option<String>,
    pub file_count: usize,
    pub total_bytes: u64,
    pub source_zip: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PackageValidationResult {
    pub valid: bool,
    pub zip_path: String,
    pub sha256: String,
    pub manifest: Option<PackageManifest>,
    pub entry_count: usize,
    pub total_uncompressed_bytes: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CacheDirStatus {
    pub id: String,
    pub label: String,
    pub path: String,
    pub exists: bool,
    pub file_count: usize,
    pub total_bytes: u64,
    pub truncated: bool,
    pub sample_files: Vec<String>,
    pub creatable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AddonsInventory {
    pub packages_dir: String,
    pub packages: Vec<InstalledPackageInfo>,
    pub caches: Vec<CacheDirStatus>,
}

pub fn validate_package_id(id: &str) -> Result<(), String> {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err("Package id must be 1-64 characters.".to_string());
    }
    if trimmed.starts_with('.') {
        return Err("Package id cannot start with '.'.".to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(
            "Package id may contain only ASCII letters, digits, '-' and '_'.".to_string(),
        );
    }
    if storage::is_windows_reserved_name(trimmed) {
        return Err(format!(
            "Package id '{}' is a reserved Windows device name.",
            trimmed
        ));
    }
    Ok(())
}

pub type ProgressCb<'a> = &'a mut dyn FnMut(&str, u8, Option<u64>, Option<u64>);

pub(crate) fn notify_progress(
    cb: &mut Option<ProgressCb<'_>>,
    stage: &str,
    pct: u8,
    got: Option<u64>,
    total: Option<u64>,
) {
    if let Some(f) = cb.as_deref_mut() {
        f(stage, pct, got, total);
    }
}

fn compute_reader_sha256<R: Read>(
    reader: &mut R,
    total_hint: Option<u64>,
    progress_cb: &mut Option<ProgressCb<'_>>,
) -> Result<String, String> {
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut got: u64 = 0;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("Failed reading bytes for SHA-256: {}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        got = got.saturating_add(n as u64);
        let pct = match total_hint {
            Some(total) if total > 0 => {
                let scaled = ((got.min(total) as f64 / total as f64) * 40.0).round() as u8;
                scaled.clamp(5, 45)
            }
            _ => 25,
        };
        notify_progress(progress_cb, "Verifying package SHA-256...", pct, Some(got), total_hint);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn compute_file_sha256(path: &Path) -> Result<String, String> {
    let mut file =
        File::open(path).map_err(|e| format!("Failed to open {}: {}", path.display(), e))?;
    let mut none_cb: Option<ProgressCb<'_>> = None;
    compute_reader_sha256(&mut file, None, &mut none_cb)
        .map_err(|e| format!("Failed to hash {}: {}", path.display(), e))
}

pub(crate) fn validate_entry_safety<R: Read>(entry: &zip::read::ZipFile<'_, R>) -> Result<PathBuf, String> {
    let raw_name = entry
        .name()
        .map_err(|e| format!("Invalid archive entry name: {}", e))?;
    if raw_name.contains("..") || raw_name.contains('\0') {
        return Err(format!(
            "Unsafe path traversal entry rejected: '{}'",
            raw_name
        ));
    }
    let rel = entry.enclosed_name().ok_or_else(|| {
        format!(
            "Unsafe path traversal entry rejected: '{}'",
            raw_name
        )
    })?;
    let mut normalized = PathBuf::new();
    for comp in rel.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.contains(':') || storage::is_windows_reserved_name(&s) {
                    return Err(format!(
                        "Unsafe Windows filename/device segment in archive entry: '{}'",
                        raw_name
                    ));
                }
                normalized.push(seg);
            }
            _ => {
                return Err(format!(
                    "Unsafe path component in archive entry: '{}'",
                    raw_name
                ));
            }
        }
    }
    if normalized.as_os_str().is_empty() && !entry.is_dir() {
        return Err(format!("Empty normalized path in archive entry: '{}'", raw_name));
    }
    if let Some(mode) = entry.unix_mode() {
        if (mode & 0o170000) == 0o120000 {
            return Err(format!("Symlink entry rejected: '{}'", raw_name));
        }
    }
    Ok(normalized)
}

pub(crate) fn copy_bounded_stream<R: Read, W: Write>(
    reader: &mut R,
    writer: &mut W,
    max_entry_bytes: u64,
    remaining_total: u64,
    entry_name: &str,
) -> Result<u64, String> {
    let effective_limit = max_entry_bytes.min(remaining_total);
    let mut limited = reader.take(effective_limit.saturating_add(1));
    let mut buf = [0u8; 32768];
    let mut written: u64 = 0;
    loop {
        let n = limited
            .read(&mut buf)
            .map_err(|e| format!("Failed decompressing '{}': {}", entry_name, e))?;
        if n == 0 {
            break;
        }
        written = written.saturating_add(n as u64);
        if written > max_entry_bytes {
            return Err(format!(
                "Archive entry '{}' exceeds {} MB per-file safety limit.",
                entry_name,
                MAX_ZIP_ENTRY_BYTES / (1024 * 1024)
            ));
        }
        if written > remaining_total {
            return Err("Uncompressed size exceeds 256 MB safety limit.".to_string());
        }
        writer
            .write_all(&buf[..n])
            .map_err(|e| format!("Failed writing extracted '{}': {}", entry_name, e))?;
    }
    Ok(written)
}

pub(crate) fn validate_open_zip_file(
    file: &mut File,
    path_str: &str,
    expected_sha256: Option<&str>,
    file_size_hint: Option<u64>,
    progress_cb: &mut Option<ProgressCb<'_>>,
) -> PackageValidationResult {
    if let Err(err) = file.seek(SeekFrom::Start(0)) {
        return PackageValidationResult {
            valid: false,
            zip_path: path_str.to_string(),
            sha256: String::new(),
            manifest: None,
            entry_count: 0,
            total_uncompressed_bytes: 0,
            error: Some(format!("Unable to seek archive: {}", err)),
        };
    }

    notify_progress(
        progress_cb,
        "Computing archive SHA-256...",
        5,
        Some(0),
        file_size_hint,
    );

    let sha256 = match compute_reader_sha256(file, file_size_hint, progress_cb) {
        Ok(digest) => digest,
        Err(err) => {
            return PackageValidationResult {
                valid: false,
                zip_path: path_str.to_string(),
                sha256: String::new(),
                manifest: None,
                entry_count: 0,
                total_uncompressed_bytes: 0,
                error: Some(err),
            };
        }
    };

    if let Some(expected) = expected_sha256.map(str::trim).filter(|s| !s.is_empty()) {
        if !sha256.eq_ignore_ascii_case(expected) {
            return PackageValidationResult {
                valid: false,
                zip_path: path_str.to_string(),
                sha256,
                manifest: None,
                entry_count: 0,
                total_uncompressed_bytes: 0,
                error: Some(format!("SHA-256 mismatch (expected {}).", expected)),
            };
        }
    }

    if let Err(err) = file.seek(SeekFrom::Start(0)) {
        return PackageValidationResult {
            valid: false,
            zip_path: path_str.to_string(),
            sha256,
            manifest: None,
            entry_count: 0,
            total_uncompressed_bytes: 0,
            error: Some(format!("Unable to rewind archive: {}", err)),
        };
    }

    let mut archive = match ZipArchive::new(&mut *file) {
        Ok(a) => a,
        Err(err) => {
            return PackageValidationResult {
                valid: false,
                zip_path: path_str.to_string(),
                sha256,
                manifest: None,
                entry_count: 0,
                total_uncompressed_bytes: 0,
                error: Some(format!("Invalid zip archive: {}", err)),
            };
        }
    };

    let entry_count = archive.len();
    if entry_count == 0 {
        return PackageValidationResult {
            valid: false,
            zip_path: path_str.to_string(),
            sha256,
            manifest: None,
            entry_count: 0,
            total_uncompressed_bytes: 0,
            error: Some("Archive is empty.".to_string()),
        };
    }
    if entry_count > MAX_ZIP_ENTRIES {
        return PackageValidationResult {
            valid: false,
            zip_path: path_str.to_string(),
            sha256,
            manifest: None,
            entry_count,
            total_uncompressed_bytes: 0,
            error: Some(format!(
                "Archive has {} entries (limit {}).",
                entry_count, MAX_ZIP_ENTRIES
            )),
        };
    }

    notify_progress(
        progress_cb,
        "Inspecting archive entries & manifest.json...",
        50,
        file_size_hint,
        file_size_hint,
    );

    let mut total_uncompressed: u64 = 0;
    let mut manifest_json: Option<String> = None;

    for idx in 0..entry_count {
        let pct = 50 + (((idx + 1) * 20) / entry_count.max(1)).min(20) as u8;
        notify_progress(
            progress_cb,
            &format!("Validating archive entry {}/{}...", idx + 1, entry_count),
            pct,
            Some(total_uncompressed),
            None,
        );
        let mut entry = match archive.by_index(idx) {
            Ok(e) => e,
            Err(err) => {
                return PackageValidationResult {
                    valid: false,
                    zip_path: path_str.to_string(),
                    sha256,
                    manifest: None,
                    entry_count,
                    total_uncompressed_bytes: total_uncompressed,
                    error: Some(format!("Failed reading archive entry #{}: {}", idx, err)),
                };
            }
        };

        let raw_name = match entry.name() {
            Ok(name) => name.to_string(),
            Err(err) => {
                return PackageValidationResult {
                    valid: false,
                    zip_path: path_str.to_string(),
                    sha256,
                    manifest: None,
                    entry_count,
                    total_uncompressed_bytes: total_uncompressed,
                    error: Some(format!("Invalid archive entry name #{}: {}", idx, err)),
                };
            }
        };
        let rel = match validate_entry_safety(&entry) {
            Ok(r) => r,
            Err(err) => {
                return PackageValidationResult {
                    valid: false,
                    zip_path: path_str.to_string(),
                    sha256,
                    manifest: None,
                    entry_count,
                    total_uncompressed_bytes: total_uncompressed,
                    error: Some(err),
                };
            }
        };

        let remaining = MAX_ZIP_UNCOMPRESSED_BYTES.saturating_sub(total_uncompressed);
        if rel == Path::new("manifest.json") && !entry.is_dir() {
            if manifest_json.is_some() {
                return PackageValidationResult {
                    valid: false,
                    zip_path: path_str.to_string(),
                    sha256,
                    manifest: None,
                    entry_count,
                    total_uncompressed_bytes: total_uncompressed,
                    error: Some("Archive contains duplicate manifest.json entries.".to_string()),
                };
            }
            let mut buf = Vec::new();
            let read_res = copy_bounded_stream(
                &mut entry,
                &mut buf,
                MAX_MANIFEST_BYTES,
                remaining,
                &raw_name,
            );
            let actual_bytes = match read_res {
                Ok(n) => n,
                Err(err) => {
                    return PackageValidationResult {
                        valid: false,
                        zip_path: path_str.to_string(),
                        sha256,
                        manifest: None,
                        entry_count,
                        total_uncompressed_bytes: total_uncompressed,
                        error: Some(if err.contains("per-file") {
                            "manifest.json exceeds 256 KB limit.".to_string()
                        } else {
                            err
                        }),
                    };
                }
            };
            total_uncompressed = total_uncompressed.saturating_add(actual_bytes);
            match String::from_utf8(buf) {
                Ok(s) => manifest_json = Some(s),
                Err(err) => {
                    return PackageValidationResult {
                        valid: false,
                        zip_path: path_str.to_string(),
                        sha256,
                        manifest: None,
                        entry_count,
                        total_uncompressed_bytes: total_uncompressed,
                        error: Some(format!("manifest.json is not valid UTF-8: {}", err)),
                    };
                }
            }
        } else if !entry.is_dir() {
            let mut sink = std::io::sink();
            match copy_bounded_stream(
                &mut entry,
                &mut sink,
                MAX_ZIP_ENTRY_BYTES,
                remaining,
                &raw_name,
            ) {
                Ok(actual_bytes) => {
                    total_uncompressed = total_uncompressed.saturating_add(actual_bytes);
                }
                Err(err) => {
                    return PackageValidationResult {
                        valid: false,
                        zip_path: path_str.to_string(),
                        sha256,
                        manifest: None,
                        entry_count,
                        total_uncompressed_bytes: total_uncompressed,
                        error: Some(err),
                    };
                }
            }
        }
    }

    let manifest = match manifest_json {
        Some(raw) => {
            match serde_json::from_str::<PackageManifest>(raw.trim_start_matches('\u{feff}')) {
                Ok(m) => m,
                Err(err) => {
                    return PackageValidationResult {
                        valid: false,
                        zip_path: path_str.to_string(),
                        sha256,
                        manifest: None,
                        entry_count,
                        total_uncompressed_bytes: total_uncompressed,
                        error: Some(format!("Invalid manifest.json schema: {}", err)),
                    };
                }
            }
        }
        None => {
            return PackageValidationResult {
                valid: false,
                zip_path: path_str.to_string(),
                sha256,
                manifest: None,
                entry_count,
                total_uncompressed_bytes: total_uncompressed,
                error: Some("Archive is missing required root manifest.json.".to_string()),
            };
        }
    };

    if let Err(err) = validate_package_id(&manifest.id) {
        return PackageValidationResult {
            valid: false,
            zip_path: path_str.to_string(),
            sha256,
            manifest: Some(manifest),
            entry_count,
            total_uncompressed_bytes: total_uncompressed,
            error: Some(err),
        };
    }

    if manifest.name.trim().is_empty() || manifest.version.trim().is_empty() {
        return PackageValidationResult {
            valid: false,
            zip_path: path_str.to_string(),
            sha256,
            manifest: Some(manifest),
            entry_count,
            total_uncompressed_bytes: total_uncompressed,
            error: Some("manifest.json requires non-empty name and version.".to_string()),
        };
    }

    PackageValidationResult {
        valid: true,
        zip_path: path_str.to_string(),
        sha256,
        manifest: Some(manifest),
        entry_count,
        total_uncompressed_bytes: total_uncompressed,
        error: None,
    }
}

pub fn validate_local_zip_package(
    zip_path: &Path,
    expected_sha256: Option<&str>,
) -> PackageValidationResult {
    validate_local_zip_package_with_progress(zip_path, expected_sha256, None)
}

pub fn validate_local_zip_package_with_progress(
    zip_path: &Path,
    expected_sha256: Option<&str>,
    mut progress_cb: Option<ProgressCb<'_>>,
) -> PackageValidationResult {
    let path_str = zip_path.to_string_lossy().to_string();
    let validated = match storage::validate_windows_local_path(&path_str) {
        Ok(p) => p,
        Err(err) => {
            return PackageValidationResult {
                valid: false,
                zip_path: path_str,
                sha256: String::new(),
                manifest: None,
                entry_count: 0,
                total_uncompressed_bytes: 0,
                error: Some(err),
            };
        }
    };
    let meta = match fs::symlink_metadata(&validated) {
        Ok(m) => m,
        Err(_) => {
            return PackageValidationResult {
                valid: false,
                zip_path: path_str,
                sha256: String::new(),
                manifest: None,
                entry_count: 0,
                total_uncompressed_bytes: 0,
                error: Some(format!("Package file does not exist: {}", validated.display())),
            };
        }
    };
    if meta.file_type().is_symlink() || !meta.is_file() {
        return PackageValidationResult {
            valid: false,
            zip_path: path_str,
            sha256: String::new(),
            manifest: None,
            entry_count: 0,
            total_uncompressed_bytes: 0,
            error: Some("Package path must be a regular non-symlink file.".to_string()),
        };
    }

    let mut file = match File::open(&validated) {
        Ok(f) => f,
        Err(err) => {
            return PackageValidationResult {
                valid: false,
                zip_path: path_str,
                sha256: String::new(),
                manifest: None,
                entry_count: 0,
                total_uncompressed_bytes: 0,
                error: Some(format!("Unable to open archive: {}", err)),
            };
        }
    };

    validate_open_zip_file(
        &mut file,
        &path_str,
        expected_sha256,
        Some(meta.len()),
        &mut progress_cb,
    )
}

pub fn install_local_zip_package(
    packages_dir: &Path,
    zip_path: &Path,
    expected_sha256: Option<&str>,
) -> Result<InstalledPackageInfo, String> {
    install_local_zip_package_with_progress(packages_dir, zip_path, expected_sha256, None)
}

pub fn install_local_zip_package_with_progress(
    packages_dir: &Path,
    zip_path: &Path,
    expected_sha256: Option<&str>,
    mut progress_cb: Option<ProgressCb<'_>>,
) -> Result<InstalledPackageInfo, String> {
    let path_str = zip_path.to_string_lossy().to_string();
    let validated = storage::validate_windows_local_path(&path_str)?;
    let meta = fs::symlink_metadata(&validated)
        .map_err(|_| format!("Package file does not exist: {}", validated.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("Package path must be a regular non-symlink file.".to_string());
    }

    // Open once and keep the same file descriptor across validation and extraction (no TOCTOU).
    let mut file = File::open(&validated)
        .map_err(|e| format!("Failed opening {}: {}", validated.display(), e))?;
    let validation = validate_open_zip_file(
        &mut file,
        &path_str,
        expected_sha256,
        Some(meta.len()),
        &mut progress_cb,
    );
    if !validation.valid {
        return Err(validation
            .error
            .unwrap_or_else(|| "Package validation failed.".to_string()));
    }

    let manifest = validation
        .manifest
        .ok_or_else(|| "Validated archive returned no manifest.".to_string())?;
    validate_package_id(&manifest.id)?;

    fs::create_dir_all(packages_dir).map_err(|e| {
        format!(
            "Failed creating packages dir {}: {}",
            packages_dir.display(),
            e
        )
    })?;

    let staging = packages_dir.join(format!(".staging-{}", manifest.id));
    if staging.exists() {
        let _ = fs::remove_dir_all(&staging);
    }
    fs::create_dir_all(&staging)
        .map_err(|e| format!("Failed creating staging dir {}: {}", staging.display(), e))?;

    let total_expected = validation.total_uncompressed_bytes;
    let extract_res: Result<(usize, u64), String> = (|| {
        file.seek(SeekFrom::Start(0))
            .map_err(|e| format!("Failed rewinding zip archive: {}", e))?;
        let mut archive = ZipArchive::new(&mut file)
            .map_err(|e| format!("Failed opening zip archive: {}", e))?;
        if archive.len() == 0 || archive.len() > MAX_ZIP_ENTRIES {
            return Err("Archive entry count violates extraction limits.".to_string());
        }

        let mut extracted_files = 0usize;
        let mut extracted_bytes = 0u64;

        for idx in 0..archive.len() {
            let mut entry = archive
                .by_index(idx)
                .map_err(|e| format!("Archive read failure at #{}: {}", idx, e))?;
            let raw_name = entry
                .name()
                .map_err(|e| format!("Invalid archive entry name #{}: {}", idx, e))?
                .to_string();
            let rel = validate_entry_safety(&entry)?;
            let out_path = staging.join(&rel);

            if entry.is_dir() {
                fs::create_dir_all(&out_path)
                    .map_err(|e| format!("Failed creating {}: {}", out_path.display(), e))?;
            } else {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("Failed creating parent {}: {}", parent.display(), e))?;
                }
                let mut out = File::create(&out_path)
                    .map_err(|e| format!("Failed creating {}: {}", out_path.display(), e))?;
                let remaining = MAX_ZIP_UNCOMPRESSED_BYTES.saturating_sub(extracted_bytes);
                let limit = if rel == Path::new("manifest.json") {
                    MAX_MANIFEST_BYTES
                } else {
                    MAX_ZIP_ENTRY_BYTES
                };
                let copied = copy_bounded_stream(&mut entry, &mut out, limit, remaining, &raw_name)?;
                extracted_files += 1;
                extracted_bytes = extracted_bytes.saturating_add(copied);
                let pct = if total_expected > 0 {
                    70 + (((extracted_bytes.min(total_expected) as f64 / total_expected as f64)
                        * 25.0)
                        .round() as u8)
                } else {
                    90
                };
                notify_progress(
                    &mut progress_cb,
                    &format!("Extracting {}...", rel.to_string_lossy()),
                    pct.min(96),
                    Some(extracted_bytes),
                    Some(total_expected),
                );
            }
        }

        Ok((extracted_files, extracted_bytes))
    })();

    let (extracted_files, extracted_bytes) = match extract_res {
        Ok(counts) => counts,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(err);
        }
    };

    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let meta = InstallMetadata {
        id: manifest.id.clone(),
        sha256: validation.sha256.clone(),
        file_count: extracted_files,
        total_bytes: extracted_bytes,
        source_zip: path_str.clone(),
        installed_at_unix: now_unix,
    };
    let meta_json = match serde_json::to_string_pretty(&meta) {
        Ok(j) => j,
        Err(e) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("Failed serializing install_meta.json: {}", e));
        }
    };
    if let Err(e) = fs::write(staging.join("install_meta.json"), meta_json) {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("Failed writing install_meta.json: {}", e));
    }

    let final_dir = packages_dir.join(&manifest.id);
    if final_dir.exists() {
        if let Err(e) = fs::remove_dir_all(&final_dir) {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!(
                "Failed replacing existing package {}: {}",
                final_dir.display(),
                e
            ));
        }
    }
    if let Err(e) = fs::rename(&staging, &final_dir) {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!(
            "Failed finalizing package install {}: {}",
            final_dir.display(),
            e
        ));
    }

    Ok(InstalledPackageInfo {
        id: manifest.id,
        name: manifest.name,
        version: manifest.version,
        description: manifest.description,
        kind: manifest.kind,
        host: manifest.host,
        install_path: final_dir.to_string_lossy().to_string(),
        sha256: Some(validation.sha256),
        file_count: extracted_files,
        total_bytes: extracted_bytes,
        source_zip: Some(path_str),
    })
}

pub fn list_installed_packages(packages_dir: &Path) -> Vec<InstalledPackageInfo> {
    let mut result = Vec::new();
    if !packages_dir.is_dir() {
        return result;
    }

    let entries = match fs::read_dir(packages_dir) {
        Ok(e) => e,
        Err(_) => return result,
    };

    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().to_string();
        if dir_name.starts_with('.') {
            continue;
        }

        let manifest_path = dir.join("manifest.json");
        if !manifest_path.is_file() {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_str::<PackageManifest>(raw.trim_start_matches('\u{feff}'))
        else {
            continue;
        };

        let meta_path = dir.join("install_meta.json");
        let meta = fs::read_to_string(&meta_path)
            .ok()
            .and_then(|s| serde_json::from_str::<InstallMetadata>(s.trim_start_matches('\u{feff}')).ok());

        let (file_count, total_bytes, _, _) = inspect_dir_stats(&dir);

        result.push(InstalledPackageInfo {
            id: manifest.id,
            name: manifest.name,
            version: manifest.version,
            description: manifest.description,
            kind: manifest.kind,
            host: manifest.host,
            install_path: dir.to_string_lossy().to_string(),
            sha256: meta.as_ref().map(|m| m.sha256.clone()),
            file_count: meta.as_ref().map(|m| m.file_count).unwrap_or(file_count),
            total_bytes: meta.as_ref().map(|m| m.total_bytes).unwrap_or(total_bytes),
            source_zip: meta.map(|m| m.source_zip),
        });
    }

    result.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    result
}

pub fn remove_local_package(packages_dir: &Path, package_id: &str) -> Result<(), String> {
    validate_package_id(package_id)?;
    let target = packages_dir.join(package_id);
    if !target.is_dir() {
        return Err(format!("Local package '{}' is not installed.", package_id));
    }
    if !target.join("manifest.json").is_file() {
        return Err(format!(
            "Refusing removal: '{}' does not contain a managed manifest.json.",
            target.display()
        ));
    }
    fs::remove_dir_all(&target).map_err(|e| {
        format!(
            "Failed removing local package dir {}: {}",
            target.display(),
            e
        )
    })
}

pub fn create_sample_package_zip(dest_dir: &Path) -> Result<PackageValidationResult, String> {
    fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed creating {}: {}", dest_dir.display(), e))?;
    let zip_path = dest_dir.join("local-workflow-pack-1.0.0.zip");
    let file = File::create(&zip_path)
        .map_err(|e| format!("Failed creating {}: {}", zip_path.display(), e))?;
    let mut writer = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    let manifest = PackageManifest {
        id: "local-workflow-pack".to_string(),
        name: "Local Workflow Pack".to_string(),
        version: "1.0.0".to_string(),
        description: "Sample independently built local package verified with SHA-256 and safe archive extraction.".to_string(),
        kind: "local-package".to_string(),
        host: Some("Desktop Local Package".to_string()),
        entry_point: Some("README.txt".to_string()),
        bundle_id: None,
        install_dir_name: None,
        format: None,
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| format!("Failed serializing sample manifest: {}", e))?;

    writer
        .start_file("manifest.json", options)
        .map_err(|e| format!("Zip write error: {}", e))?;
    writer
        .write_all(&manifest_bytes)
        .map_err(|e| format!("Zip write error: {}", e))?;

    writer
        .start_file("README.txt", options)
        .map_err(|e| format!("Zip write error: {}", e))?;
    writer
        .write_all(b"Flex Product Manager clean-room local package sample.\r\n")
        .map_err(|e| format!("Zip write error: {}", e))?;

    writer
        .finish()
        .map_err(|e| format!("Failed finishing zip archive: {}", e))?;

    Ok(validate_local_zip_package(&zip_path, None))
}

fn inspect_dir_stats(root: &Path) -> (usize, u64, bool, Vec<String>) {
    if !root.is_dir() {
        return (0, 0, false, Vec::new());
    }

    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    let mut file_count = 0usize;
    let mut total_bytes = 0u64;
    let mut visited = 0usize;
    let mut truncated = false;
    let mut samples = Vec::new();

    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_CACHE_WALK_ENTRIES {
                truncated = true;
                return (file_count, total_bytes, truncated, samples);
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let path = entry.path();
            if meta.is_dir() {
                if depth + 1 <= MAX_CACHE_WALK_DEPTH {
                    stack.push((path, depth + 1));
                } else {
                    truncated = true;
                }
            } else if meta.is_file() {
                file_count += 1;
                total_bytes = total_bytes.saturating_add(meta.len());
                if samples.len() < 5 {
                    if let Ok(rel) = path.strip_prefix(root) {
                        samples.push(rel.to_string_lossy().to_string());
                    }
                }
            }
        }
    }

    (file_count, total_bytes, truncated, samples)
}

pub fn build_cache_status(
    id: &str,
    label: &str,
    path: PathBuf,
    creatable: bool,
) -> CacheDirStatus {
    let exists = path.is_dir();
    let (file_count, total_bytes, truncated, sample_files) = inspect_dir_stats(&path);
    CacheDirStatus {
        id: id.to_string(),
        label: label.to_string(),
        path: path.to_string_lossy().to_string(),
        exists,
        file_count,
        total_bytes,
        truncated,
        sample_files,
        creatable,
    }
}

pub fn inspect_cache_dirs(stt_models_dir: &str, packages_dir: &Path) -> Vec<CacheDirStatus> {
    let mut caches = Vec::new();
    caches.push(build_cache_status(
        "packages",
        "Managed Local Packages Store",
        packages_dir.to_path_buf(),
        true,
    ));

    let models_base = if stt_models_dir.trim().is_empty() {
        packages_dir
            .parent()
            .unwrap_or(packages_dir)
            .join("models")
    } else {
        PathBuf::from(stt_models_dir.trim())
    };
    caches.push(build_cache_status(
        "stt_models",
        "Configured Local AI Models Directory",
        models_base.clone(),
        true,
    ));
    caches.push(build_cache_status(
        "whisper",
        "Whisper Subdirectory (<models>/whisper)",
        models_base.join("whisper"),
        true,
    ));

    if let Some(user_profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        caches.push(build_cache_status(
            "rembg",
            "U2Net / Background Removal Cache (%USERPROFILE%\\.u2net)",
            user_profile.join(".u2net"),
            false,
        ));
        caches.push(build_cache_status(
            "huggingface",
            "HuggingFace Hub Cache (%USERPROFILE%\\.cache\\huggingface\\hub)",
            user_profile.join(".cache").join("huggingface").join("hub"),
            false,
        ));
    }

    caches
}

pub fn scan_addons_inventory(stt_models_dir: &str, packages_dir: &Path) -> AddonsInventory {
    AddonsInventory {
        packages_dir: packages_dir.to_string_lossy().to_string(),
        packages: list_installed_packages(packages_dir),
        caches: inspect_cache_dirs(stt_models_dir, packages_dir),
    }
}

pub fn ensure_cache_dir(path: &Path) -> Result<(), String> {
    let validated = storage::validate_windows_local_path(&path.to_string_lossy())?;
    let canon = storage::canonicalize_existing_or_ancestor(&validated)?;
    fs::create_dir_all(&canon)
        .map_err(|e| format!("Failed creating cache directory {}: {}", canon.display(), e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "flex_pm_addons_test_{}_{}",
            name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn validates_installs_and_removes_local_package_zip() {
        let root = temp_dir("valid_pkg");
        let pkgs_dir = root.join("packages");
        let zip_gen = create_sample_package_zip(&root).expect("sample zip");
        assert!(zip_gen.valid);
        assert_eq!(zip_gen.sha256.len(), 64);

        let installed = install_local_zip_package(
            &pkgs_dir,
            Path::new(&zip_gen.zip_path),
            Some(&zip_gen.sha256),
        )
        .expect("install succeeds");
        assert_eq!(installed.id, "local-workflow-pack");

        let listed = list_installed_packages(&pkgs_dir);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].version, "1.0.0");

        remove_local_package(&pkgs_dir, "local-workflow-pack").expect("remove succeeds");
        assert!(list_installed_packages(&pkgs_dir).is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_zip_slip_traversal_attempt() {
        let root = temp_dir("zip_slip");
        let bad_zip = root.join("evil.zip");
        {
            let file = File::create(&bad_zip).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            writer
                .start_file("../escape.txt", SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"evil").unwrap();
            writer.finish().unwrap();
        }

        let res = validate_local_zip_package(&bad_zip, None);
        assert!(!res.valid);
        assert!(res
            .error
            .unwrap_or_default()
            .to_lowercase()
            .contains("traversal"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_sha256_mismatch() {
        let root = temp_dir("sha_mismatch");
        let zip_gen = create_sample_package_zip(&root).expect("sample zip");
        let res = validate_local_zip_package(
            Path::new(&zip_gen.zip_path),
            Some("0000000000000000000000000000000000000000000000000000000000000000"),
        );
        assert!(!res.valid);
        assert!(res.error.unwrap_or_default().contains("SHA-256 mismatch"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn inspects_and_creates_cache_directory() {
        let root = temp_dir("cache_dir");
        let target = root.join("models_cache");
        assert!(!target.exists());
        ensure_cache_dir(&target).expect("ensure_cache_dir creates folder");
        fs::write(target.join("model.bin"), b"123456").unwrap();

        let status = build_cache_status("test", "Test Cache", target.clone(), true);
        assert!(status.exists);
        assert_eq!(status.file_count, 1);
        assert_eq!(status.total_bytes, 6);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_reserved_package_ids_symlinks_duplicate_manifest_and_oversized_manifest() {
        let root = temp_dir("sec_zip");
        let pkgs_dir = root.join("packages");

        for reserved in ["CON", "NUL", "PRN", "AUX", "COM1", "COM9", "LPT1", "LPT9", "..", ".dot"] {
            assert!(
                validate_package_id(reserved).is_err(),
                "expected reserved/invalid package id '{}' to fail",
                reserved
            );
        }

        // 1. Reject Unix symlink entry inside zip
        let symlink_zip = root.join("symlink.zip");
        {
            let file = File::create(&symlink_zip).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            writer
                .add_symlink("link_to_etc", "/etc/passwd", SimpleFileOptions::default())
                .unwrap();
            writer.finish().unwrap();
        }
        let sym_res = validate_local_zip_package(&symlink_zip, None);
        assert!(!sym_res.valid);
        assert!(
            sym_res
                .error
                .clone()
                .unwrap_or_default()
                .to_lowercase()
                .contains("symlink"),
            "unexpected error: {:?}",
            sym_res.error
        );

        // 1b. Enforce per-file streamed decompression limit (64 MB) even with highly compressible deflate stream
        let bomb_zip = root.join("entry_limit.zip");
        {
            let file = File::create(&bomb_zip).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let m = br#"{"id":"bomb-pkg","name":"Bomb","version":"1.0.0","description":"d","kind":"local-package"}"#;
            writer.start_file("manifest.json", SimpleFileOptions::default()).unwrap();
            writer.write_all(m).unwrap();
            writer.start_file("huge.bin", SimpleFileOptions::default()).unwrap();
            let chunk = vec![0u8; 1024 * 1024];
            for _ in 0..65 {
                writer.write_all(&chunk).unwrap();
            }
            writer.finish().unwrap();
        }
        let bomb_res = validate_local_zip_package(&bomb_zip, None);
        assert!(!bomb_res.valid);
        assert!(
            bomb_res.error.clone().unwrap_or_default().contains("per-file safety limit"),
            "unexpected error: {:?}",
            bomb_res.error
        );
        assert!(install_local_zip_package(&pkgs_dir, &bomb_zip, None).is_err());
        assert!(!pkgs_dir.join(".staging-bomb-pkg").exists());

        // 2. Reject oversized manifest.json (> 256 KB) using actual streamed limit
        let big_manifest_zip = root.join("big_manifest.zip");
        {
            let file = File::create(&big_manifest_zip).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            writer
                .start_file("manifest.json", SimpleFileOptions::default())
                .unwrap();
            let padding = "a".repeat(300 * 1024);
            writer.write_all(padding.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let big_res = validate_local_zip_package(&big_manifest_zip, None);
        assert!(!big_res.valid);
        assert!(big_res.error.unwrap_or_default().contains("256 KB"));
        assert!(install_local_zip_package(&pkgs_dir, &big_manifest_zip, None).is_err());

        // 3. Reject duplicate manifest.json
        let dup_zip = root.join("dup_manifest.zip");
        {
            let file = File::create(&dup_zip).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let m = br#"{"id":"dup-pkg","name":"Dup","version":"1.0.0","description":"d","kind":"local-package"}"#;
            writer.start_file("manifest.json", SimpleFileOptions::default()).unwrap();
            writer.write_all(m).unwrap();
            writer.start_file("./manifest.json", SimpleFileOptions::default()).unwrap();
            writer.write_all(m).unwrap();
            writer.finish().unwrap();
        }
        let dup_res = validate_local_zip_package(&dup_zip, None);
        assert!(!dup_res.valid);
        assert!(dup_res.error.unwrap_or_default().contains("duplicate manifest.json"));

        // 4. Reject reserved package id inside manifest and verify no staging directory leaks
        let reserved_zip = root.join("reserved_id.zip");
        {
            let file = File::create(&reserved_zip).unwrap();
            let mut writer = zip::ZipWriter::new(file);
            let m = br#"{"id":"CON","name":"Bad","version":"1.0.0","description":"d","kind":"local-package"}"#;
            writer.start_file("manifest.json", SimpleFileOptions::default()).unwrap();
            writer.write_all(m).unwrap();
            writer.finish().unwrap();
        }
        assert!(install_local_zip_package(&pkgs_dir, &reserved_zip, None).is_err());
        assert!(!pkgs_dir.join(".staging-CON").exists());

        // 5. Reject UNC / traversal in ensure_cache_dir
        assert!(ensure_cache_dir(Path::new("\\\\server\\share\\cache")).is_err());
        assert!(ensure_cache_dir(Path::new("C:\\Temp\\..\\cache")).is_err());
        assert!(ensure_cache_dir(Path::new("C:\\Temp\\NUL")).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn emits_byte_and_stage_progress_during_validation_and_install() {
        let root = temp_dir("progress_events");
        let pkgs_dir = root.join("packages");
        let zip_gen = create_sample_package_zip(&root).expect("sample zip");

        let mut val_events: Vec<(String, u8, Option<u64>, Option<u64>)> = Vec::new();
        let mut val_cb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>| {
            val_events.push((stage.to_string(), pct, got, total));
        };
        let res = validate_local_zip_package_with_progress(
            Path::new(&zip_gen.zip_path),
            Some(&zip_gen.sha256),
            Some(&mut val_cb),
        );
        assert!(res.valid);
        assert!(val_events.len() >= 3);
        assert!(val_events.iter().any(|(_, _, got, total)| got.is_some() && total.is_some()));

        let mut inst_events: Vec<(String, u8, Option<u64>, Option<u64>)> = Vec::new();
        let mut inst_cb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>| {
            inst_events.push((stage.to_string(), pct, got, total));
        };
        let installed = install_local_zip_package_with_progress(
            &pkgs_dir,
            Path::new(&zip_gen.zip_path),
            Some(&zip_gen.sha256),
            Some(&mut inst_cb),
        )
        .expect("install with progress succeeds");
        assert_eq!(installed.id, "local-workflow-pack");
        assert!(inst_events.iter().any(|(s, _, _, _)| s.starts_with("Extracting ")));

        let _ = fs::remove_dir_all(&root);
    }
}

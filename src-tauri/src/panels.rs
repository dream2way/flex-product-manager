use quick_xml::events::Event;
use quick_xml::Reader;
use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::path::{Component, Path, PathBuf};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

#[cfg(windows)]
use std::os::windows::fs::MetadataExt;

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

#[derive(Debug, Clone, Serialize)]
pub struct CsxsDebugEntry {
    pub version: String,
    pub registry_path: String,
    pub value: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScannedRootInfo {
    pub scope: String,
    pub path: String,
    pub exists: bool,
    pub writable: bool,
    pub is_reparse_point: bool,
    pub entry_count: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CepExtensionInfo {
    pub target_key: String,
    pub bundle_id: String,
    pub name: String,
    pub version: String,
    pub hosts: Vec<String>,
    pub scope: String,
    pub folder_name: String,
    pub install_path: String,
    pub is_flex: bool,
    pub is_backup: bool,
    pub is_reparse_point: bool,
    pub has_manifest: bool,
    pub has_client_index: bool,
    pub csxs_required_runtime: Option<String>,
    pub main_path: Option<String>,
    pub manifest_error: Option<String>,
    pub receipt_status: String,
    pub receipt_note: String,
    pub receipt_product_id: Option<String>,
    pub rollback_available: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PanelsScanResult {
    pub panels: Vec<CepExtensionInfo>,
    pub scanned_roots: Vec<ScannedRootInfo>,
    pub cep_debug_enabled: bool,
    pub cep_debug_keys: Vec<CsxsDebugEntry>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ParsedManifest {
    pub bundle_id: Option<String>,
    pub bundle_name: Option<String>,
    pub version: Option<String>,
    pub hosts: Vec<String>,
    pub csxs_required_runtime: Option<String>,
    pub main_path: Option<String>,
}

pub fn is_metadata_reparse_point(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

pub fn check_path_reparse_free(path: &Path) -> Result<bool, String> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("Failed inspecting metadata for {}: {}", path.display(), e))?;
    Ok(!is_metadata_reparse_point(&meta))
}

fn root_dir_writable(dir: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return false;
    };
    if is_metadata_reparse_point(&meta) || !meta.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".__fpm_cep_root_probe_{}.tmp", std::process::id()));
    match OpenOptions::new().create_new(true).write(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn resolve_safe_manifest_entry(ext_dir: &Path, raw_rel: &str) -> Result<PathBuf, String> {
    let trimmed = raw_rel.trim().trim_start_matches("./").trim_start_matches(".\\");
    if trimmed.is_empty() {
        return Err("Manifest <MainPath> is empty.".to_string());
    }
    if trimmed.contains("..") || trimmed.contains('\0') || trimmed.contains(':') {
        return Err(format!("Unsafe traversal or drive prefix in manifest <MainPath>: '{}'", raw_rel));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(format!("Manifest <MainPath> cannot be rooted: '{}'", raw_rel));
    }
    let rel = Path::new(trimmed);
    let mut safe_rel = PathBuf::new();
    for comp in rel.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(seg) => safe_rel.push(seg),
            _ => {
                return Err(format!(
                    "Unsupported path component in manifest <MainPath>: '{}'",
                    raw_rel
                ))
            }
        }
    }
    Ok(ext_dir.join(safe_rel))
}

pub fn is_flex_extension(bundle_id: &str, name: &str, folder_name: &str) -> bool {
    let bid = bundle_id.trim().to_ascii_lowercase();
    let nm = name.trim().to_ascii_lowercase();
    let fld = folder_name.trim().to_ascii_lowercase();

    bid.starts_with("com.captureflex.")
        || bid.starts_with("com.flex.")
        || bid.contains("captureflex")
        || fld.starts_with("com.captureflex.")
        || fld.starts_with("com.flex.")
        || fld.starts_with("flex-")
        || fld.starts_with("flex_")
        || nm == "flex"
        || nm.starts_with("flex ")
        || nm.starts_with("flex-")
        || nm.starts_with("captureflex")
}

pub fn map_adobe_host_code(code: &str) -> String {
    match code.trim().to_uppercase().as_str() {
        "AEFT" => "After Effects".to_string(),
        "PPRO" => "Premiere Pro".to_string(),
        "PHXS" | "PHSP" => "Photoshop".to_string(),
        "ILST" => "Illustrator".to_string(),
        "AUDT" => "Audition".to_string(),
        "IDSN" => "InDesign".to_string(),
        "DRWV" => "Dreamweaver".to_string(),
        "PRLD" => "Prelude".to_string(),
        "AICY" => "InCopy".to_string(),
        other if !other.is_empty() => other.to_string(),
        _ => "Unknown Host".to_string(),
    }
}

pub fn parse_csxs_manifest(xml: &str) -> Result<ParsedManifest, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut out = ParsedManifest::default();
    let mut buf = Vec::new();
    let mut inside_host_list = false;
    let mut inside_required_runtime_list = false;
    let mut inside_main_path = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag_name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                match tag_name.as_str() {
                    "ExtensionManifest" => {
                        for attr in e.attributes().flatten() {
                            let key = String::from_utf8_lossy(attr.key.as_ref());
                            let val = attr.unescape_value().unwrap_or_default().to_string();
                            match key.as_ref() {
                                "ExtensionBundleId" => out.bundle_id = Some(val),
                                "ExtensionBundleName" => out.bundle_name = Some(val),
                                "ExtensionBundleVersion" => out.version = Some(val),
                                _ => {}
                            }
                        }
                    }
                    "HostList" => inside_host_list = true,
                    "Host" if inside_host_list => {
                        for attr in e.attributes().flatten() {
                            let key = String::from_utf8_lossy(attr.key.as_ref());
                            if key == "Name" {
                                let code = attr.unescape_value().unwrap_or_default().to_string();
                                let mapped = map_adobe_host_code(&code);
                                if !out.hosts.contains(&mapped) {
                                    out.hosts.push(mapped);
                                }
                            }
                        }
                    }
                    "RequiredRuntimeList" => inside_required_runtime_list = true,
                    "RequiredRuntime" if inside_required_runtime_list => {
                        let mut name = String::new();
                        let mut ver = String::new();
                        for attr in e.attributes().flatten() {
                            let key = String::from_utf8_lossy(attr.key.as_ref());
                            let val = attr.unescape_value().unwrap_or_default().to_string();
                            if key == "Name" {
                                name = val;
                            } else if key == "Version" {
                                ver = val;
                            }
                        }
                        if name.eq_ignore_ascii_case("CSXS") && !ver.is_empty() && out.csxs_required_runtime.is_none() {
                            out.csxs_required_runtime = Some(ver);
                        }
                    }
                    "MainPath" => inside_main_path = true,
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let tag_name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                match tag_name.as_str() {
                    "ExtensionManifest" => {
                        for attr in e.attributes().flatten() {
                            let key = String::from_utf8_lossy(attr.key.as_ref());
                            let val = attr.unescape_value().unwrap_or_default().to_string();
                            match key.as_ref() {
                                "ExtensionBundleId" => out.bundle_id = Some(val),
                                "ExtensionBundleName" => out.bundle_name = Some(val),
                                "ExtensionBundleVersion" => out.version = Some(val),
                                _ => {}
                            }
                        }
                    }
                    "Host" if inside_host_list => {
                        for attr in e.attributes().flatten() {
                            let key = String::from_utf8_lossy(attr.key.as_ref());
                            if key == "Name" {
                                let code = attr.unescape_value().unwrap_or_default().to_string();
                                let mapped = map_adobe_host_code(&code);
                                if !out.hosts.contains(&mapped) {
                                    out.hosts.push(mapped);
                                }
                            }
                        }
                    }
                    "RequiredRuntime" if inside_required_runtime_list => {
                        let mut name = String::new();
                        let mut ver = String::new();
                        for attr in e.attributes().flatten() {
                            let key = String::from_utf8_lossy(attr.key.as_ref());
                            let val = attr.unescape_value().unwrap_or_default().to_string();
                            if key == "Name" {
                                name = val;
                            } else if key == "Version" {
                                ver = val;
                            }
                        }
                        if name.eq_ignore_ascii_case("CSXS") && !ver.is_empty() && out.csxs_required_runtime.is_none() {
                            out.csxs_required_runtime = Some(ver);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(t)) if inside_main_path => {
                if let Ok(txt) = std::str::from_utf8(t.as_ref()) {
                    let clean = txt.trim();
                    if !clean.is_empty() && out.main_path.is_none() {
                        out.main_path = Some(clean.to_string());
                    }
                }
            }
            Ok(Event::End(e)) => match e.name().as_ref() {
                b"HostList" => inside_host_list = false,
                b"RequiredRuntimeList" => inside_required_runtime_list = false,
                b"MainPath" => inside_main_path = false,
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(err) => return Err(format!("XML parse error: {}", err)),
            _ => {}
        }
        buf.clear();
    }

    Ok(out)
}

pub fn default_cep_roots() -> Vec<(String, PathBuf)> {
    let mut roots = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.trim().is_empty() {
            roots.push((
                "user".to_string(),
                PathBuf::from(appdata)
                    .join("Adobe")
                    .join("CEP")
                    .join("extensions"),
            ));
        }
    }
    let pf86 = std::env::var("ProgramFiles(x86)")
        .unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());
    roots.push((
        "shared".to_string(),
        PathBuf::from(pf86)
            .join("Common Files")
            .join("Adobe")
            .join("CEP")
            .join("extensions"),
    ));
    roots
}

pub fn read_csxs_debug_registry() -> (bool, Vec<CsxsDebugEntry>) {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let mut entries = Vec::new();
    let mut any_enabled = false;

    for ver in 9..=14 {
        let subkey = format!("Software\\Adobe\\CSXS.{}", ver);
        let full_path = format!("HKCU\\{}", subkey);
        let val: Option<String> = hkcu
            .open_subkey(&subkey)
            .ok()
            .and_then(|k| k.get_value::<String, _>("PlayerDebugMode").ok());
        let enabled = val.as_deref().map(|v| v.trim() == "1").unwrap_or(false);
        if enabled {
            any_enabled = true;
        }
        entries.push(CsxsDebugEntry {
            version: format!("CSXS.{}", ver),
            registry_path: full_path,
            value: val,
            enabled,
        });
    }

    (any_enabled, entries)
}

pub fn scan_cep_roots_with_receipts(
    roots: &[(String, PathBuf)],
    local_data_dir: Option<&Path>,
    current_device_hash: Option<&str>,
    custom_public_key_b64: Option<&str>,
) -> (Vec<CepExtensionInfo>, Vec<ScannedRootInfo>) {
    let mut panels = Vec::new();
    let mut root_infos = Vec::new();

    for (scope, root) in roots {
        let Ok(root_meta) = fs::symlink_metadata(root) else {
            root_infos.push(ScannedRootInfo {
                scope: scope.clone(),
                path: root.to_string_lossy().to_string(),
                exists: false,
                writable: false,
                is_reparse_point: false,
                entry_count: 0,
                error: None,
            });
            continue;
        };

        let root_is_reparse = is_metadata_reparse_point(&root_meta);
        if root_is_reparse || !root_meta.is_dir() {
            root_infos.push(ScannedRootInfo {
                scope: scope.clone(),
                path: root.to_string_lossy().to_string(),
                exists: true,
                writable: false,
                is_reparse_point: root_is_reparse,
                entry_count: 0,
                error: Some(if root_is_reparse {
                    "CEP root directory is a Windows reparse point/junction; skipped for safety.".to_string()
                } else {
                    "CEP root path is not a directory.".to_string()
                }),
            });
            continue;
        }

        let writable = root_dir_writable(root);
        let mut count = 0usize;
        let mut root_error: Option<String> = None;

        match fs::read_dir(root) {
            Err(err) => {
                root_error = Some(format!("Unable to list CEP root directory: {}", err));
            }
            Ok(entries) => {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let Ok(entry_meta) = fs::symlink_metadata(&path) else {
                        continue;
                    };
                    let entry_is_reparse = is_metadata_reparse_point(&entry_meta);
                    if !entry_is_reparse && !entry_meta.is_dir() {
                        continue;
                    }
                    count += 1;
                    let folder_name = entry.file_name().to_string_lossy().to_string();
                    let lower = folder_name.to_lowercase();
                    let is_backup = lower.ends_with(".bak")
                        || lower.ends_with(".backup")
                        || lower.contains(".old");

                    if entry_is_reparse {
                        let is_flex = is_flex_extension(&folder_name, &folder_name, &folder_name);
                        panels.push(CepExtensionInfo {
                            target_key: format!("{}:{}", scope, folder_name),
                            bundle_id: folder_name.clone(),
                            name: folder_name.clone(),
                            version: "unknown".to_string(),
                            hosts: Vec::new(),
                            scope: scope.clone(),
                            folder_name,
                            install_path: path.to_string_lossy().to_string(),
                            is_flex,
                            is_backup,
                            is_reparse_point: true,
                            has_manifest: false,
                            has_client_index: false,
                            csxs_required_runtime: None,
                            main_path: None,
                            manifest_error: Some(
                                "Extension folder is a Windows reparse point/junction; skipped without traversing target."
                                    .to_string(),
                            ),
                            receipt_status: "unverified".to_string(),
                            receipt_note: "Skipped reparse-point/junction folder.".to_string(),
                            receipt_product_id: None,
                            rollback_available: false,
                        });
                        continue;
                    }

                    let manifest_path = path.join("CSXS").join("manifest.xml");
                    let has_manifest = manifest_path.is_file()
                        && check_path_reparse_free(&manifest_path).unwrap_or(false);

                    let (
                        bundle_id,
                        name,
                        version,
                        hosts,
                        csxs_required_runtime,
                        main_path,
                        has_client_index,
                        manifest_error,
                    ) = if has_manifest {
                        match fs::read_to_string(&manifest_path) {
                            Ok(xml) => match parse_csxs_manifest(&xml) {
                                Ok(parsed) => {
                                    let bid = parsed.bundle_id.unwrap_or_else(|| folder_name.clone());
                                    let bname = parsed.bundle_name.unwrap_or_else(|| folder_name.clone());
                                    let bver = parsed.version.unwrap_or_else(|| "0.0.0".to_string());
                                    let mut entry_err: Option<String> = None;
                                    let entry_exists = if let Some(ref mp) = parsed.main_path {
                                        match resolve_safe_manifest_entry(&path, mp) {
                                            Ok(target_file) => {
                                                target_file.is_file()
                                                    && check_path_reparse_free(&target_file)
                                                        .unwrap_or(false)
                                            }
                                            Err(err) => {
                                                entry_err = Some(err);
                                                false
                                            }
                                        }
                                    } else {
                                        let fallback = path.join("client").join("index.html");
                                        fallback.is_file()
                                            && check_path_reparse_free(&fallback).unwrap_or(false)
                                    };
                                    (
                                        bid,
                                        bname,
                                        bver,
                                        parsed.hosts,
                                        parsed.csxs_required_runtime,
                                        parsed.main_path,
                                        entry_exists,
                                        entry_err,
                                    )
                                }
                                Err(err) => (
                                    folder_name.clone(),
                                    folder_name.clone(),
                                    "unknown".to_string(),
                                    Vec::new(),
                                    None,
                                    None,
                                    false,
                                    Some(err),
                                ),
                            },
                            Err(err) => (
                                folder_name.clone(),
                                folder_name.clone(),
                                "unknown".to_string(),
                                Vec::new(),
                                None,
                                None,
                                false,
                                Some(format!("Unreadable manifest.xml: {}", err)),
                            ),
                        }
                    } else {
                        (
                            folder_name.clone(),
                            folder_name.clone(),
                            "unknown".to_string(),
                            Vec::new(),
                            None,
                            None,
                            false,
                            Some("Missing CSXS/manifest.xml".to_string()),
                        )
                    };

                    let receipt_ver = crate::cep_deploy::verify_cep_receipt(
                        &path,
                        local_data_dir,
                        current_device_hash,
                        custom_public_key_b64,
                    );
                    let is_flex = is_flex_extension(&bundle_id, &name, &folder_name)
                        || receipt_ver.product_id.is_some();

                    panels.push(CepExtensionInfo {
                        target_key: format!("{}:{}", scope, folder_name),
                        bundle_id,
                        name,
                        version,
                        hosts,
                        scope: scope.clone(),
                        folder_name,
                        install_path: path.to_string_lossy().to_string(),
                        is_flex,
                        is_backup,
                        is_reparse_point: false,
                        has_manifest,
                        has_client_index,
                        csxs_required_runtime,
                        main_path,
                        manifest_error,
                        receipt_status: receipt_ver.status,
                        receipt_note: receipt_ver.note,
                        receipt_product_id: receipt_ver.product_id,
                        rollback_available: receipt_ver.rollback_available,
                    });
                }
            }
        }

        root_infos.push(ScannedRootInfo {
            scope: scope.clone(),
            path: root.to_string_lossy().to_string(),
            exists: true,
            writable,
            is_reparse_point: false,
            entry_count: count,
            error: root_error,
        });
    }

    panels.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    (panels, root_infos)
}

pub fn scan_cep_roots(roots: &[(String, PathBuf)]) -> (Vec<CepExtensionInfo>, Vec<ScannedRootInfo>) {
    scan_cep_roots_with_receipts(roots, None, None, None)
}

pub fn scan_system_panels_with_receipts(
    local_data_dir: Option<&Path>,
    current_device_hash: Option<&str>,
    custom_public_key_b64: Option<&str>,
) -> PanelsScanResult {
    let roots = default_cep_roots();
    let (panels, scanned_roots) = scan_cep_roots_with_receipts(
        &roots,
        local_data_dir,
        current_device_hash,
        custom_public_key_b64,
    );
    let (cep_debug_enabled, cep_debug_keys) = read_csxs_debug_registry();
    PanelsScanResult {
        panels,
        scanned_roots,
        cep_debug_enabled,
        cep_debug_keys,
    }
}

pub fn scan_system_panels() -> PanelsScanResult {
    scan_system_panels_with_receipts(None, None, None)
}

pub fn scan_single_dir(dir: &Path) -> (Vec<CepExtensionInfo>, Vec<ScannedRootInfo>) {
    scan_cep_roots(&[("user".to_string(), dir.to_path_buf())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_csxs_manifest_including_runtime_and_main_path() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<ExtensionManifest Version="7.0" ExtensionBundleId="com.example.panel" ExtensionBundleVersion="1.2.3" ExtensionBundleName="Example Panel">
  <ExecutionEnvironment>
    <HostList>
      <Host Name="AEFT" Version="[17.0,99.9]" />
      <Host Name="PPRO" Version="[14.0,99.9]" />
    </HostList>
    <RequiredRuntimeList>
      <RequiredRuntime Name="CSXS" Version="9.0" />
    </RequiredRuntimeList>
  </ExecutionEnvironment>
  <DispatchInfoList>
    <Extension Id="com.example.panel.main">
      <DispatchInfo>
        <Resources>
          <MainPath>./dist/custom.html</MainPath>
        </Resources>
      </DispatchInfo>
    </Extension>
  </DispatchInfoList>
</ExtensionManifest>"#;
        let parsed = parse_csxs_manifest(xml).expect("valid manifest");
        assert_eq!(parsed.bundle_id.as_deref(), Some("com.example.panel"));
        assert_eq!(parsed.bundle_name.as_deref(), Some("Example Panel"));
        assert_eq!(parsed.version.as_deref(), Some("1.2.3"));
        assert_eq!(parsed.csxs_required_runtime.as_deref(), Some("9.0"));
        assert_eq!(parsed.main_path.as_deref(), Some("./dist/custom.html"));
        assert_eq!(
            parsed.hosts,
            vec!["After Effects".to_string(), "Premiere Pro".to_string()]
        );
    }

    #[test]
    fn scans_cep_directory_main_path_and_rejects_traversal_entry() {
        let root = std::env::temp_dir().join(format!("fpm_panels_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);

        let ext_missing = root.join("com.test.ext");
        fs::create_dir_all(ext_missing.join("CSXS")).unwrap();
        fs::write(
            ext_missing.join("CSXS").join("manifest.xml"),
            r#"<ExtensionManifest ExtensionBundleId="com.test.ext" ExtensionBundleVersion="2.0.1" ExtensionBundleName="Test Ext"><ExecutionEnvironment><HostList><Host Name="AEFT" Version="1.0"/></HostList></ExecutionEnvironment></ExtensionManifest>"#,
        )
        .unwrap();

        let ext_custom = root.join("com.test.custom");
        fs::create_dir_all(ext_custom.join("CSXS")).unwrap();
        fs::create_dir_all(ext_custom.join("dist")).unwrap();
        fs::write(ext_custom.join("dist").join("entry.html"), "<html>ok</html>").unwrap();
        fs::write(
            ext_custom.join("CSXS").join("manifest.xml"),
            r#"<ExtensionManifest ExtensionBundleId="com.test.custom" ExtensionBundleVersion="1.0.0" ExtensionBundleName="Custom Entry"><ExecutionEnvironment><HostList><Host Name="PPRO" Version="1.0"/></HostList><RequiredRuntimeList><RequiredRuntime Name="CSXS" Version="11.0"/></RequiredRuntimeList></ExecutionEnvironment><DispatchInfoList><Extension Id="m"><DispatchInfo><Resources><MainPath>./dist/entry.html</MainPath></Resources></DispatchInfo></Extension></DispatchInfoList></ExtensionManifest>"#,
        )
        .unwrap();

        let ext_evil = root.join("com.test.traversal");
        fs::create_dir_all(ext_evil.join("CSXS")).unwrap();
        fs::write(
            ext_evil.join("CSXS").join("manifest.xml"),
            r#"<ExtensionManifest ExtensionBundleId="com.test.traversal" ExtensionBundleVersion="1.0.0" ExtensionBundleName="Bad Entry"><DispatchInfoList><Extension Id="m"><DispatchInfo><Resources><MainPath>../../escape.html</MainPath></Resources></DispatchInfo></Extension></DispatchInfoList></ExtensionManifest>"#,
        )
        .unwrap();

        let (panels, roots) = scan_single_dir(&root);
        assert_eq!(roots.len(), 1);
        assert!(roots[0].exists);
        assert!(roots[0].writable);
        assert!(!roots[0].is_reparse_point);
        assert_eq!(roots[0].entry_count, 3);
        assert_eq!(panels.len(), 3);

        let p_missing = panels.iter().find(|p| p.bundle_id == "com.test.ext").unwrap();
        assert!(!p_missing.has_client_index);

        let p_custom = panels.iter().find(|p| p.bundle_id == "com.test.custom").unwrap();
        assert!(p_custom.has_client_index);
        assert_eq!(p_custom.csxs_required_runtime.as_deref(), Some("11.0"));
        assert_eq!(p_custom.main_path.as_deref(), Some("./dist/entry.html"));

        let p_evil = panels.iter().find(|p| p.bundle_id == "com.test.traversal").unwrap();
        assert!(!p_evil.has_client_index);
        assert!(p_evil.manifest_error.as_deref().unwrap_or("").contains("Unsafe traversal"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_and_flags_windows_junction_reparse_point() {
        let base = std::env::temp_dir().join(format!("fpm_reparse_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("cep_root");
        let target = base.join("external_target");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(target.join("CSXS")).unwrap();
        fs::write(
            target.join("CSXS").join("manifest.xml"),
            r#"<ExtensionManifest ExtensionBundleId="com.junc.panel" ExtensionBundleVersion="1.0.0" ExtensionBundleName="Junction"/>"#,
        )
        .unwrap();

        let junction = root.join("com.junc.panel");
        let cmd_exe = crate::storage::resolve_system_executable("cmd").unwrap();
        let status = std::process::Command::new(cmd_exe)
            .args([
                "/C",
                "mklink",
                "/J",
                &junction.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .status()
            .expect("invoke mklink /J");
        assert!(status.success(), "mklink /J failed");

        assert!(!check_path_reparse_free(&junction).unwrap());
        let (panels, _) = scan_single_dir(&root);
        assert_eq!(panels.len(), 1);
        assert!(panels[0].is_reparse_point);
        assert!(!panels[0].has_manifest);
        assert!(panels[0]
            .manifest_error
            .as_deref()
            .unwrap_or("")
            .contains("reparse point"));

        // Also detect a reparse-point root itself without entering it
        let root_junction = base.join("root_junction");
        let cmd_exe2 = crate::storage::resolve_system_executable("cmd").unwrap();
        let st2 = std::process::Command::new(cmd_exe2)
            .args([
                "/C",
                "mklink",
                "/J",
                &root_junction.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(st2.success());
        let (j_panels, j_roots) = scan_single_dir(&root_junction);
        assert!(j_panels.is_empty());
        assert!(j_roots[0].is_reparse_point);
        assert!(!j_roots[0].writable);
        assert!(j_roots[0].error.is_some());

        let _ = fs::remove_dir(&junction);
        let _ = fs::remove_dir(&root_junction);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn classifies_flex_vs_other_maker_extensions() {
        assert!(is_flex_extension("com.captureflex.gui", "Flex GUI Pro", "com.captureflex.gui"));
        assert!(is_flex_extension("com.flex.ultimate", "Flex ULTIMATE", "flex_ultimate"));
        assert!(!is_flex_extension("com.adobe.ccx.start", "Start Workspace", "com.adobe.ccx.start-2.16.0"));
        assert!(!is_flex_extension("com.thirdparty.panel", "Sample Panel", "com.thirdparty.panel"));
    }
}

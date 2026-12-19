use crate::api_client;
use crate::panels::{self, CepExtensionInfo};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const CATALOG_FILENAME: &str = "catalog.json";
const REMOTE_CATALOG_CACHE_FILENAME: &str = "remote_catalog_cache.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProductCompatibility {
    #[serde(default)]
    pub os_targets: Vec<String>,
    #[serde(default)]
    pub min_app_version: Option<String>,
    #[serde(default)]
    pub adobe_hosts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProductVersionEntry {
    pub version: String,
    pub released_at: String,
    pub sha256: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub changelog: String,
    pub package_url: String,
    #[serde(default)]
    pub package_signature_b64: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogProduct {
    pub id: String,
    pub initials: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub bundle_id: String,
    pub install_dir_name: String,
    pub host: String,
    pub latest_version: String,
    #[serde(default = "default_true")]
    pub available: bool,
    #[serde(default)]
    pub requires_license: bool,
    #[serde(default)]
    pub compatibility: Option<ProductCompatibility>,
    #[serde(default)]
    pub versions: Vec<ProductVersionEntry>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteCatalogResponse {
    pub schema_version: u32,
    pub catalog_version: String,
    pub synced_at_unix: u64,
    pub products: Vec<CatalogProduct>,
    #[serde(default)]
    pub catalog_signature_b64: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteCatalogCache {
    pub server_url: String,
    pub catalog_version: String,
    pub synced_at_unix: u64,
    pub products: Vec<CatalogProduct>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProductVersionComparison {
    pub product_id: String,
    pub latest_version: String,
    pub installed_version: Option<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompareVersionsResponse {
    pub comparisons: Vec<ProductVersionComparison>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProductStatusView {
    pub id: String,
    pub initials: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub bundle_id: String,
    pub install_dir_name: String,
    pub host: String,
    pub latest_version: String,
    pub available: bool,
    pub requires_license: bool,
    pub compatibility: Option<ProductCompatibility>,
    pub versions: Vec<ProductVersionEntry>,
    pub remote_synced: bool,
    pub installed: bool,
    pub installed_version: Option<String>,
    pub install_path: Option<String>,
    pub install_source: Option<String>,
    pub update_available: bool,
    pub status_note: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogSnapshot {
    pub catalog_path: String,
    pub source: String,
    pub remote_backend_status: String,
    pub remote_synced_at_unix: Option<u64>,
    pub products: Vec<ProductStatusView>,
}

pub trait ProductRegistryBackend {
    fn source_label(&self) -> &'static str;
    fn load_catalog(&self) -> Result<Vec<CatalogProduct>, String>;
}

pub struct LocalCatalogService {
    config_dir: PathBuf,
}

impl LocalCatalogService {
    pub fn new(config_dir: PathBuf) -> Self {
        Self { config_dir }
    }

    pub fn catalog_file_path(&self) -> PathBuf {
        self.config_dir.join(CATALOG_FILENAME)
    }

    pub fn default_catalog() -> Vec<CatalogProduct> {
        vec![
            CatalogProduct {
                id: "cep-sample-panel".to_string(),
                initials: "SP".to_string(),
                name: "Sample Studio Panel".to_string(),
                description: "Independent local CEP panel template detected via CSXS/manifest.xml or local package manifest.".to_string(),
                category: "cep-panel".to_string(),
                bundle_id: "com.independent.samplepanel".to_string(),
                install_dir_name: "com.independent.samplepanel".to_string(),
                host: "After Effects & Premiere Pro".to_string(),
                latest_version: "1.0.0".to_string(),
                available: true,
                requires_license: false,
                compatibility: Some(ProductCompatibility {
                    os_targets: vec!["windows".to_string()],
                    min_app_version: Some("0.1.0".to_string()),
                    adobe_hosts: vec!["After Effects".to_string(), "Premiere Pro".to_string()],
                }),
                versions: Vec::new(),
            },
            CatalogProduct {
                id: "local-workflow-pack".to_string(),
                initials: "WP".to_string(),
                name: "Local Workflow Pack".to_string(),
                description: "Managed local package slot installed into app_local_data_dir/packages.".to_string(),
                category: "local-package".to_string(),
                bundle_id: "com.independent.workflowpack".to_string(),
                install_dir_name: "local-workflow-pack".to_string(),
                host: "Desktop Local Package".to_string(),
                latest_version: "1.0.0".to_string(),
                available: true,
                requires_license: false,
                compatibility: Some(ProductCompatibility {
                    os_targets: vec!["windows".to_string()],
                    min_app_version: Some("0.1.0".to_string()),
                    adobe_hosts: Vec::new(),
                }),
                versions: Vec::new(),
            },
        ]
    }

    pub fn save_catalog(&self, products: &[CatalogProduct]) -> Result<PathBuf, String> {
        fs::create_dir_all(&self.config_dir).map_err(|e| {
            format!(
                "Failed to create catalog dir {}: {}",
                self.config_dir.display(),
                e
            )
        })?;
        let path = self.catalog_file_path();
        let tmp = self.config_dir.join("catalog.json.tmp");
        let json = serde_json::to_string_pretty(products)
            .map_err(|e| format!("Failed to serialize catalog: {}", e))?;
        fs::write(&tmp, json)
            .map_err(|e| format!("Failed to write temp catalog {}: {}", tmp.display(), e))?;
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        fs::rename(&tmp, &path)
            .map_err(|e| format!("Failed to commit catalog {}: {}", path.display(), e))?;
        Ok(path)
    }

    pub fn upsert_product(&self, item: CatalogProduct) -> Result<Vec<CatalogProduct>, String> {
        crate::addons::validate_package_id(&item.id)?;
        if item.name.trim().is_empty() {
            return Err("Product id and name are required.".to_string());
        }
        let mut items = self.load_catalog()?;
        if let Some(existing) = items.iter_mut().find(|p| p.id == item.id) {
            *existing = item;
        } else {
            items.push(item);
        }
        self.save_catalog(&items)?;
        Ok(items)
    }

    pub fn remove_product(&self, product_id: &str) -> Result<Vec<CatalogProduct>, String> {
        let mut items = self.load_catalog()?;
        let before = items.len();
        items.retain(|p| p.id != product_id);
        if items.len() == before {
            return Err(format!("Product '{}' not found in local catalog.", product_id));
        }
        self.save_catalog(&items)?;
        Ok(items)
    }
}

impl ProductRegistryBackend for LocalCatalogService {
    fn source_label(&self) -> &'static str {
        "local-json"
    }

    fn load_catalog(&self) -> Result<Vec<CatalogProduct>, String> {
        let path = self.catalog_file_path();
        if !path.exists() {
            let defaults = Self::default_catalog();
            self.save_catalog(&defaults)?;
            return Ok(defaults);
        }
        let raw = fs::read_to_string(&path)
            .map_err(|e| format!("Failed to read catalog {}: {}", path.display(), e))?;
        let clean = raw.trim_start_matches('\u{feff}');
        serde_json::from_str::<Vec<CatalogProduct>>(clean)
            .map_err(|e| format!("Failed to parse catalog JSON {}: {}", path.display(), e))
    }
}

/// Abstraction for independent catalog API integration.
/// Never invents endpoints or returns fabricated success responses.
pub struct RemoteCatalogAdapter {
    pub base_url: Option<String>,
}

impl RemoteCatalogAdapter {
    pub fn new(base_url: Option<String>) -> Self {
        Self { base_url }
    }

    pub fn status_label(&self) -> String {
        match &self.base_url {
            Some(url) if !url.trim().is_empty() => format!("configured ({})", url.trim()),
            _ => "not-configured (local catalog active)".to_string(),
        }
    }

    fn require_endpoint(&self) -> Result<api_client::ValidatedApiEndpoint, String> {
        let raw = self
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                "No catalog server URL is configured. Configure http://127.0.0.1:8787 (dev) or HTTPS API URL in Settings."
                    .to_string()
            })?;
        api_client::validate_api_base_url(raw)
    }

    pub fn fetch_remote_catalog(
        &self,
        session_token: Option<&str>,
    ) -> Result<RemoteCatalogResponse, String> {
        let endpoint = self.require_endpoint()?;
        let resp: RemoteCatalogResponse =
            api_client::http_get_json_value(&endpoint, "/v1/catalog", session_token)?;
        for item in &resp.products {
            crate::addons::validate_package_id(&item.id)?;
            if item.name.trim().is_empty() {
                return Err(format!("Remote product '{}' has empty display name.", item.id));
            }
        }
        Ok(resp)
    }

    pub fn fetch_product_detail(
        &self,
        product_id: &str,
        session_token: Option<&str>,
    ) -> Result<CatalogProduct, String> {
        crate::addons::validate_package_id(product_id)?;
        let endpoint = self.require_endpoint()?;
        let rel = format!("/v1/catalog/{}", product_id);
        let item: CatalogProduct =
            api_client::http_get_json_value(&endpoint, &rel, session_token)?;
        crate::addons::validate_package_id(&item.id)?;
        Ok(item)
    }

    pub fn compare_installed_with_server(
        &self,
        installed: &[(String, String)],
        session_token: Option<&str>,
    ) -> Result<CompareVersionsResponse, String> {
        let endpoint = self.require_endpoint()?;
        let entries: Vec<serde_json::Value> = installed
            .iter()
            .map(|(id, ver)| {
                serde_json::json!({
                    "product_id": id,
                    "installed_version": ver
                })
            })
            .collect();
        let body = serde_json::json!({ "installed": entries }).to_string();
        api_client::http_post_json_value(&endpoint, "/v1/catalog/compare", &body, session_token)
    }

    pub fn sync_catalog_to_cache(
        &self,
        config_dir: &Path,
        session_token: Option<&str>,
    ) -> Result<RemoteCatalogCache, String> {
        let endpoint = self.require_endpoint()?;
        let resp = self.fetch_remote_catalog(session_token)?;
        let cache = RemoteCatalogCache {
            server_url: endpoint.normalized_base_url,
            catalog_version: resp.catalog_version,
            synced_at_unix: resp.synced_at_unix,
            products: resp.products,
        };
        save_remote_catalog_cache(config_dir, &cache)?;
        Ok(cache)
    }
}

impl ProductRegistryBackend for RemoteCatalogAdapter {
    fn source_label(&self) -> &'static str {
        "remote-server"
    }

    fn load_catalog(&self) -> Result<Vec<CatalogProduct>, String> {
        self.fetch_remote_catalog(None).map(|r| r.products)
    }
}

pub fn remote_cache_file_path(config_dir: &Path) -> PathBuf {
    config_dir.join(REMOTE_CATALOG_CACHE_FILENAME)
}

pub fn save_remote_catalog_cache(
    config_dir: &Path,
    cache: &RemoteCatalogCache,
) -> Result<PathBuf, String> {
    fs::create_dir_all(config_dir)
        .map_err(|e| format!("Failed creating config dir {}: {}", config_dir.display(), e))?;
    let path = remote_cache_file_path(config_dir);
    let tmp = config_dir.join("remote_catalog_cache.json.tmp");
    let json = serde_json::to_string_pretty(cache)
        .map_err(|e| format!("Failed serializing remote catalog cache: {}", e))?;
    fs::write(&tmp, json)
        .map_err(|e| format!("Failed writing temp cache {}: {}", tmp.display(), e))?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path)
        .map_err(|e| format!("Failed committing remote catalog cache {}: {}", path.display(), e))?;
    Ok(path)
}

pub fn load_remote_catalog_cache(config_dir: &Path) -> Option<RemoteCatalogCache> {
    let path = remote_cache_file_path(config_dir);
    if !path.is_file() {
        return None;
    }
    let raw = fs::read_to_string(&path).ok()?;
    let cache = serde_json::from_str::<RemoteCatalogCache>(raw.trim_start_matches('\u{feff}')).ok()?;
    if cache
        .products
        .iter()
        .any(|p| crate::addons::validate_package_id(&p.id).is_err())
    {
        return None;
    }
    Some(cache)
}

fn parse_version_tuple(v: &str) -> Option<(u64, u64, u64)> {
    let clean = v.trim().trim_start_matches('v').split('-').next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_version_newer(latest: &str, installed: &str) -> bool {
    match (parse_version_tuple(latest), parse_version_tuple(installed)) {
        (Some(l), Some(i)) => l > i,
        _ => latest.trim() != installed.trim(),
    }
}

#[derive(Debug, Deserialize)]
struct InstalledPkgManifest {
    id: String,
    version: String,
}

fn find_local_package_install(packages_dir: &Path, product: &CatalogProduct) -> Option<(String, String)> {
    if crate::addons::validate_package_id(&product.id).is_err() {
        return None;
    }
    let candidate = packages_dir.join(&product.id).join("manifest.json");
    if !candidate.is_file() {
        return None;
    }
    let raw = fs::read_to_string(&candidate).ok()?;
    let parsed: InstalledPkgManifest = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    if parsed.id == product.id {
        Some((
            parsed.version,
            packages_dir.join(&product.id).to_string_lossy().to_string(),
        ))
    } else {
        None
    }
}

pub fn build_catalog_snapshot(
    config_dir: &Path,
    packages_dir: &Path,
    cep_panels: &[CepExtensionInfo],
) -> Result<CatalogSnapshot, String> {
    build_catalog_snapshot_with_server(config_dir, packages_dir, cep_panels, None)
}

pub fn build_catalog_snapshot_with_server(
    config_dir: &Path,
    packages_dir: &Path,
    cep_panels: &[CepExtensionInfo],
    server_url: Option<&str>,
) -> Result<CatalogSnapshot, String> {
    let local_service = LocalCatalogService::new(config_dir.to_path_buf());
    let remote_adapter = RemoteCatalogAdapter::new(server_url.map(str::to_string));
    let local_products = local_service.load_catalog()?;
    let remote_cache = load_remote_catalog_cache(config_dir);

    let mut merged: Vec<(CatalogProduct, bool)> = Vec::new();
    let mut remote_synced_at_unix = None;

    if let Some(cache) = &remote_cache {
        remote_synced_at_unix = Some(cache.synced_at_unix);
        for rp in &cache.products {
            if let Some(lp) = local_products.iter().find(|l| l.id == rp.id) {
                let mut combined = rp.clone();
                combined.host = lp.host.clone();
                if is_version_newer(&lp.latest_version, &combined.latest_version) {
                    combined.latest_version = lp.latest_version.clone();
                }
                merged.push((combined, true));
            } else {
                merged.push((rp.clone(), true));
            }
        }
    }
    for lp in local_products {
        if !merged.iter().any(|(m, _)| m.id == lp.id) {
            merged.push((lp, false));
        }
    }

    let views = merged
        .into_iter()
        .map(|(p, remote_synced)| {
            let matched_cep = cep_panels.iter().find(|ext| {
                !ext.is_backup
                    && (ext.bundle_id.eq_ignore_ascii_case(&p.bundle_id)
                        || ext.folder_name.eq_ignore_ascii_case(&p.install_dir_name))
            });

            if let Some(ext) = matched_cep {
                let update_available = is_version_newer(&p.latest_version, &ext.version);
                ProductStatusView {
                    id: p.id,
                    initials: p.initials,
                    name: p.name,
                    description: p.description,
                    category: p.category,
                    bundle_id: p.bundle_id,
                    install_dir_name: p.install_dir_name,
                    host: p.host,
                    latest_version: p.latest_version,
                    available: p.available,
                    requires_license: p.requires_license,
                    compatibility: p.compatibility,
                    versions: p.versions,
                    remote_synced,
                    installed: true,
                    installed_version: Some(ext.version.clone()),
                    install_path: Some(ext.install_path.clone()),
                    install_source: Some(format!("cep-{}", ext.scope)),
                    update_available,
                    status_note: format!(
                        "Detected in Adobe CEP ({}) at {}",
                        ext.scope, ext.install_path
                    ),
                }
            } else if let Some((pkg_ver, pkg_path)) = find_local_package_install(packages_dir, &p) {
                let update_available = is_version_newer(&p.latest_version, &pkg_ver);
                ProductStatusView {
                    id: p.id,
                    initials: p.initials,
                    name: p.name,
                    description: p.description,
                    category: p.category,
                    bundle_id: p.bundle_id,
                    install_dir_name: p.install_dir_name,
                    host: p.host,
                    latest_version: p.latest_version,
                    available: p.available,
                    requires_license: p.requires_license,
                    compatibility: p.compatibility,
                    versions: p.versions,
                    remote_synced,
                    installed: true,
                    installed_version: Some(pkg_ver),
                    install_path: Some(pkg_path.clone()),
                    install_source: Some("local-package".to_string()),
                    update_available,
                    status_note: format!("Detected local package at {}", pkg_path),
                }
            } else {
                ProductStatusView {
                    id: p.id,
                    initials: p.initials,
                    name: p.name,
                    description: p.description,
                    category: p.category,
                    bundle_id: p.bundle_id,
                    install_dir_name: p.install_dir_name,
                    host: p.host,
                    latest_version: p.latest_version,
                    available: p.available,
                    requires_license: p.requires_license,
                    compatibility: p.compatibility,
                    versions: p.versions,
                    remote_synced,
                    installed: false,
                    installed_version: None,
                    install_path: None,
                    install_source: None,
                    update_available: false,
                    status_note: "Not detected in Adobe CEP folders or local package store.".to_string(),
                }
            }
        })
        .collect();

    Ok(CatalogSnapshot {
        catalog_path: local_service.catalog_file_path().to_string_lossy().to_string(),
        source: if remote_synced_at_unix.is_some() {
            "remote-synced+local".to_string()
        } else {
            local_service.source_label().to_string()
        },
        remote_backend_status: remote_adapter.status_label(),
        remote_synced_at_unix,
        products: views,
    })
}

pub fn scan_catalog_live(config_dir: &Path, packages_dir: &Path) -> Result<CatalogSnapshot, String> {
    scan_catalog_live_with_server(config_dir, packages_dir, None)
}

pub fn scan_catalog_live_with_server(
    config_dir: &Path,
    packages_dir: &Path,
    server_url: Option<&str>,
) -> Result<CatalogSnapshot, String> {
    let cep = panels::scan_system_panels();
    build_catalog_snapshot_with_server(config_dir, packages_dir, &cep.panels, server_url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_version_newer("2.4.0", "2.3.1"));
        assert!(is_version_newer("v1.0.1", "1.0.0"));
        assert!(!is_version_newer("1.0.0", "1.0.0"));
        assert!(!is_version_newer("1.0.0", "1.2.0"));
    }

    #[test]
    fn catalog_detects_installed_cep_panel_and_remote_is_fail_closed() {
        let base = std::env::temp_dir().join(format!("fpm_cat_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let cfg = base.join("cfg");
        let pkgs = base.join("pkgs");
        let cep_dir = base.join("cep");
        let ext = cep_dir.join("com.independent.samplepanel");
        fs::create_dir_all(ext.join("CSXS")).unwrap();
        fs::write(
            ext.join("CSXS").join("manifest.xml"),
            r#"<ExtensionManifest ExtensionBundleId="com.independent.samplepanel" ExtensionBundleVersion="0.9.0" ExtensionBundleName="Sample Studio Panel"><ExecutionEnvironment><HostList><Host Name="AEFT" Version="1.0"/></HostList></ExecutionEnvironment></ExtensionManifest>"#,
        )
        .unwrap();

        let (cep_panels, _) = panels::scan_single_dir(&cep_dir);
        let snap = build_catalog_snapshot(&cfg, &pkgs, &cep_panels).expect("snapshot");
        assert_eq!(snap.products.len(), 2);
        let sample = snap.products.iter().find(|p| p.id == "cep-sample-panel").unwrap();
        assert!(sample.installed);
        assert_eq!(sample.installed_version.as_deref(), Some("0.9.0"));
        assert!(sample.update_available);

        let remote = RemoteCatalogAdapter::new(None);
        assert!(remote.load_catalog().is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn rejects_traversal_and_reserved_catalog_product_ids() {
        let base = std::env::temp_dir().join(format!("fpm_cat_sec_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let svc = LocalCatalogService::new(base.clone());

        for bad_id in ["../escape", "a\\b", ".hidden", "CON", "NUL", "COM1", "LPT9", ""] {
            let item = CatalogProduct {
                id: bad_id.to_string(),
                initials: "XX".to_string(),
                name: "Bad Product".to_string(),
                description: "test".to_string(),
                category: "local-package".to_string(),
                bundle_id: "com.test.bad".to_string(),
                install_dir_name: "bad".to_string(),
                host: "Test".to_string(),
                latest_version: "1.0.0".to_string(),
                available: true,
                requires_license: false,
                compatibility: None,
                versions: Vec::new(),
            };
            assert!(
                svc.upsert_product(item.clone()).is_err(),
                "expected upsert_product to reject id '{}'",
                bad_id
            );
            assert!(find_local_package_install(&base, &item).is_none());
        }

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn syncs_remote_catalog_cache_and_merges_versions_compatibility() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let base = std::env::temp_dir().join(format!("fpm_cat_sync_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let cfg = base.join("cfg");
        let pkgs = base.join("pkgs");

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock catalog API");
        let port = listener.local_addr().unwrap().port();
        let token = "tok_test_sync";

        let catalog_json = serde_json::json!({
            "schema_version": 1,
            "catalog_version": "2026.12.17",
            "synced_at_unix": 1797500000u64,
            "products": [{
                "id": "cep-sample-panel",
                "initials": "SP",
                "name": "Sample Studio Panel",
                "description": "Synced panel",
                "category": "cep-panel",
                "bundle_id": "com.independent.samplepanel",
                "install_dir_name": "com.independent.samplepanel",
                "host": "After Effects",
                "latest_version": "1.2.0",
                "available": true,
                "requires_license": true,
                "compatibility": {
                    "os_targets": ["windows"],
                    "min_app_version": "0.1.0",
                    "adobe_hosts": ["After Effects"]
                },
                "versions": [{
                    "version": "1.2.0",
                    "released_at": "2026-12-10T00:00:00Z",
                    "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                    "size_bytes": 1024,
                    "changelog": "Release",
                    "package_url": "/v1/packages/cep-sample-panel/1.2.0"
                }]
            }]
        })
        .to_string();

        let srv_handle = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut req_buf = [0u8; 2048];
            let n = sock.read(&mut req_buf).unwrap();
            let req = String::from_utf8_lossy(&req_buf[..n]);
            assert!(req.contains("Authorization: Bearer tok_test_sync"));
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                catalog_json.len(),
                catalog_json
            );
            sock.write_all(resp.as_bytes()).unwrap();
        });

        let url = format!("http://127.0.0.1:{}", port);
        let adapter = RemoteCatalogAdapter::new(Some(url.clone()));
        let cache = adapter
            .sync_catalog_to_cache(&cfg, Some(token))
            .expect("sync remote catalog");
        assert_eq!(cache.products.len(), 1);
        srv_handle.join().unwrap();

        let snap = build_catalog_snapshot_with_server(&cfg, &pkgs, &[], Some(&url)).unwrap();
        assert_eq!(snap.source, "remote-synced+local");
        assert!(snap.remote_synced_at_unix.is_some());
        let sample = snap.products.iter().find(|p| p.id == "cep-sample-panel").unwrap();
        assert_eq!(sample.latest_version, "1.2.0");
        assert!(sample.remote_synced);
        assert!(sample.requires_license);
        assert_eq!(sample.versions.len(), 1);

        let _ = fs::remove_dir_all(&base);
    }
}

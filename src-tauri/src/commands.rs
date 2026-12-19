use crate::addons::{
    self, AddonsInventory, InstalledPackageInfo, PackageValidationResult,
};
use crate::api_client;
use crate::catalog::{
    self, CatalogProduct, CatalogSnapshot, LocalCatalogService, RemoteCatalogAdapter,
};
use crate::cep_deploy::{
    self, CepDeployResult, CepUninstallResult, QuarantineActionResult, RestoreQuarantineResult,
};
use crate::companion_apps::{
    self, CompanionAppLaunchResult, CompanionAppOperationError, CompanionAppProvisionResult,
    CompanionAppRemoveResult, CompanionAppRollbackResult, CompanionAppStagingCleanupResult,
    CompanionAppsScanReport,
};
use crate::crypto_p256;
use crate::device::{self, DeviceIdentityStatus};
use crate::diagnostics::{
    self, DiagnosticReportResult, DiagnosticsSnapshot, EnvironmentInfo, RemediationActionRequest,
    RemediationBatchResult,
};
use crate::helper_binaries::{
    self, HelperBinariesScanReport, HelperOperationError, HelperProvisionResult, HelperRemoveResult,
    HelperRollbackResult,
};
use crate::licensing::{self, DeactivateResult, LeaseVerificationView};
use crate::media_subtitles::{
    self, AudioExtractionResult, ExportedSubtitlesResult, ExtractedAudioInfo,
    MediaSubtitleError, MediaSubtitleReadinessSnapshot, ProvisionedSttRunner, SubtitleFormat,
    SubtitleSegment, SubtitleTranscriptionResult, VideoInputInspection,
    DEFAULT_FFMPEG_EXTRACT_TIMEOUT, SUPPORTED_VIDEO_EXTENSIONS,
};
use crate::model_manager::{
    self, CleanupStagingResult, DeleteModelResult, InterruptedModelStagingView,
    ManagedModelsDirInfo, ManagedModelsScanReport, ModelCatalogEntry, ModelCategory,
    ModelDownloadConfig, ModelDownloadError, ModelDownloadErrorKind, ModelDownloadResult,
    ModelInspectionResult,
};
use crate::models::{
    AppSettings, BackendLogEvent, BackendProgressEvent, CancelPythonOperationResult,
    ManagedPythonEnvironmentSummary, PythonCommandError, PythonInterpreterDiscoveryView,
    PythonInterpreterSelectionResult, RuntimeEnvInfo, StorageInfo,
};
use crate::native_plugins::{
    self, NativePluginOperationError, NativePluginProvisionResult, NativePluginRemoveResult,
    NativePluginRollbackResult, NativePluginStagingCleanupResult, NativePluginsScanReport,
};
use crate::panels::{self, PanelsScanResult};
use crate::permissions::{self, PermissionsSnapshot};
use crate::python_environment::{
    self, CreateEnvironmentResult, RemoveEnvironmentResult, RepairEnvironmentResult,
};
use crate::python_manager::{self, ManagedPythonInterpreter};
use crate::python_packages::{
    self, EnvironmentPackagesOverview, PackageOperationResult,
};
use crate::storage::{self, BackupEntry, DirectoryValidation};
use crate::stt_provisioning::{
    self, SttActionOutcomeKind, SttComputeBackend, SttDiscoveryReport,
    SttEngineProvisioningStatus, SttPipWheelSource, SttPrefetchActionResult,
    SttProvisionActionResult, SttProvisioningError, SttProvisioningErrorKind,
    SttProvisioningInventoryReport, SttRemoveEngineResult,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Default)]
pub struct RuntimeApiSession {
    pub session_token: Mutex<Option<String>>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ModelOperationStatusView {
    pub operation_id: String,
    pub model_id: String,
    pub found: bool,
    pub active: bool,
    pub cancelled: bool,
    pub stage: Option<String>,
    pub pct: Option<u8>,
    pub got_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub done: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ModelDownloadIpcResult {
    pub operation_id: String,
    pub download: ModelDownloadResult,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SttOperationStatusView {
    pub operation_id: String,
    pub engine_id: String,
    pub operation_kind: String,
    pub found: bool,
    pub active: bool,
    pub cancelled: bool,
    pub stage: Option<String>,
    pub pct: Option<u8>,
    pub got_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub done: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
struct RegisteredOperationEntry {
    kind: String,
    target_id: Option<String>,
    cancel_flag: Arc<AtomicBool>,
    stage: String,
    pct: u8,
    got_bytes: Option<u64>,
    total_bytes: Option<u64>,
    done: bool,
}

#[derive(Default)]
struct OperationRegistryState {
    ops: HashMap<String, RegisteredOperationEntry>,
    targets: HashMap<String, String>,
    stt_history: HashMap<String, SttOperationStatusView>,
}

#[derive(Default)]
pub struct PythonOperationRegistry {
    state: Arc<Mutex<OperationRegistryState>>,
    seq: AtomicU64,
}

pub struct RegisteredOperationGuard {
    op_id: String,
    target_key: Option<String>,
    state: Arc<Mutex<OperationRegistryState>>,
}

impl Drop for RegisteredOperationGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.ops.remove(&self.op_id);
            if let Some(ref tk) = self.target_key {
                if guard.targets.get(tk).is_some_and(|id| id == &self.op_id) {
                    guard.targets.remove(tk);
                }
            }
        }
    }
}

pub fn validate_operation_id(raw: &str) -> Result<String, PythonCommandError> {
    let trimmed = raw.trim();
    if trimmed != raw || trimmed.len() < 3 || trimmed.len() > 64 {
        return Err(PythonCommandError::new(
            "invalid_input",
            "Operation ID must be 3-64 characters without surrounding whitespace.",
            true,
            None,
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(PythonCommandError::new(
            "invalid_input",
            "Operation ID may contain only ASCII letters, digits, '-' and '_'.",
            true,
            None,
        ));
    }
    let first = trimmed.chars().next().unwrap_or('_');
    let last = trimmed.chars().last().unwrap_or('_');
    if !first.is_ascii_alphanumeric() || !last.is_ascii_alphanumeric() {
        return Err(PythonCommandError::new(
            "invalid_input",
            "Operation ID must begin and end with an ASCII letter or digit.",
            true,
            None,
        ));
    }
    Ok(trimmed.to_string())
}

impl PythonOperationRegistry {
    pub fn register_operation(
        &self,
        prefix: &str,
        requested_id: Option<&str>,
    ) -> Result<(String, Arc<AtomicBool>, RegisteredOperationGuard), PythonCommandError> {
        self.register_operation_with_kind(prefix, "python_package", None, None, requested_id)
    }

    pub fn register_targeted_operation(
        &self,
        prefix: &str,
        kind: &str,
        target_key: &str,
        target_id: &str,
        requested_id: Option<&str>,
    ) -> Result<(String, Arc<AtomicBool>, RegisteredOperationGuard), PythonCommandError> {
        self.register_operation_with_kind(
            prefix,
            kind,
            Some(target_key),
            Some(target_id),
            requested_id,
        )
    }

    fn register_operation_with_kind(
        &self,
        prefix: &str,
        kind: &str,
        target_key: Option<&str>,
        target_id: Option<&str>,
        requested_id: Option<&str>,
    ) -> Result<(String, Arc<AtomicBool>, RegisteredOperationGuard), PythonCommandError> {
        let op_id = match requested_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(id) => validate_operation_id(id)?,
            None => {
                let n = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
                format!("{}-{}", prefix, n)
            }
        };
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let tk_owned = target_key.map(str::to_string);
        {
            let mut map = self.state.lock().map_err(|_| {
                PythonCommandError::new(
                    "internal_error",
                    "Operation registry lock poisoned.",
                    false,
                    None,
                )
            })?;
            if map.ops.contains_key(&op_id) {
                return Err(PythonCommandError::new(
                    "lock_contended",
                    format!("Operation '{}' is already active.", op_id),
                    true,
                    Some("Use a distinct operation ID or wait for the active operation to complete.".to_string()),
                ));
            }
            if let Some(ref tk) = tk_owned {
                if map.targets.contains_key(tk) {
                    return Err(PythonCommandError::new(
                        "lock_contended",
                        format!(
                            "Another operation is already in progress for '{}'.",
                            target_id.unwrap_or(tk)
                        ),
                        true,
                        Some("Wait for the active operation on this target to finish and retry.".to_string()),
                    ));
                }
                map.targets.insert(tk.clone(), op_id.clone());
            }
            map.ops.insert(
                op_id.clone(),
                RegisteredOperationEntry {
                    kind: kind.to_string(),
                    target_id: target_id.map(str::to_string),
                    cancel_flag: Arc::clone(&cancel_flag),
                    stage: "Queued".to_string(),
                    pct: 0,
                    got_bytes: None,
                    total_bytes: None,
                    done: false,
                },
            );
        }
        Ok((
            op_id.clone(),
            cancel_flag,
            RegisteredOperationGuard {
                op_id,
                target_key: tk_owned,
                state: Arc::clone(&self.state),
            },
        ))
    }

    pub fn cancel_operation(
        &self,
        operation_id: &str,
    ) -> Result<CancelPythonOperationResult, PythonCommandError> {
        self.cancel_operation_for_kind(operation_id, Some("python_package"))
    }

    pub fn cancel_operation_for_kind(
        &self,
        operation_id: &str,
        expected_kind: Option<&str>,
    ) -> Result<CancelPythonOperationResult, PythonCommandError> {
        let valid_id = validate_operation_id(operation_id)?;
        let maybe_flag = {
            let map = self.state.lock().map_err(|_| {
                PythonCommandError::new(
                    "internal_error",
                    "Operation registry lock poisoned.",
                    false,
                    None,
                )
            })?;
            map.ops.get(&valid_id).and_then(|entry| {
                if expected_kind.is_none_or(|k| entry.kind == k) {
                    Some(Arc::clone(&entry.cancel_flag))
                } else {
                    None
                }
            })
        };

        if let Some(flag) = maybe_flag {
            flag.store(true, Ordering::Release);
            Ok(CancelPythonOperationResult {
                operation_id: valid_id.clone(),
                found: true,
                cancelled: true,
                message: format!("Cancellation requested for operation '{}'.", valid_id),
            })
        } else {
            let label = match expected_kind {
                Some("model_download") => "model download",
                Some("python_package") => "Python package",
                Some("stt_operation") => "STT provisioning",
                Some("media_operation") => "media/subtitle",
                Some("helper_operation") => "helper binary",
                Some("native_plugin_operation") => "native plug-in",
                Some("companion_app_operation") => "companion app",
                _ => "active",
            };
            Ok(CancelPythonOperationResult {
                operation_id: valid_id.clone(),
                found: false,
                cancelled: false,
                message: format!(
                    "No active {} operation found for '{}'.",
                    label, valid_id
                ),
            })
        }
    }

    fn state_arc(&self) -> Arc<Mutex<OperationRegistryState>> {
        Arc::clone(&self.state)
    }

    fn update_progress_in_state(
        state: &Arc<Mutex<OperationRegistryState>>,
        ev: &BackendProgressEvent,
    ) {
        if let Ok(mut guard) = state.lock() {
            if let Some(entry) = guard.ops.get_mut(&ev.job_id) {
                entry.stage = model_manager::sanitize_model_log_text(&ev.stage);
                entry.pct = ev.pct;
                entry.got_bytes = ev.got_bytes;
                entry.total_bytes = ev.total_bytes;
                entry.done = ev.done;
            }
        }
    }

    pub fn get_model_operation_status(
        &self,
        operation_id: &str,
    ) -> Result<ModelOperationStatusView, PythonCommandError> {
        let valid_id = validate_operation_id(operation_id)?;
        let map = self.state.lock().map_err(|_| {
            PythonCommandError::new(
                "internal_error",
                "Operation registry lock poisoned.",
                false,
                None,
            )
        })?;
        match map.ops.get(&valid_id).filter(|e| e.kind == "model_download") {
            Some(entry) => Ok(ModelOperationStatusView {
                operation_id: valid_id,
                model_id: entry.target_id.clone().unwrap_or_default(),
                found: true,
                active: !entry.done,
                cancelled: entry.cancel_flag.load(Ordering::Acquire),
                stage: Some(entry.stage.clone()),
                pct: Some(entry.pct),
                got_bytes: entry.got_bytes,
                total_bytes: entry.total_bytes,
                done: entry.done,
            }),
            None => Ok(ModelOperationStatusView {
                operation_id: valid_id,
                model_id: String::new(),
                found: false,
                active: false,
                cancelled: false,
                stage: None,
                pct: None,
                got_bytes: None,
                total_bytes: None,
                done: false,
            }),
        }
    }

    pub fn list_active_model_operations(
        &self,
    ) -> Result<Vec<ModelOperationStatusView>, PythonCommandError> {
        let map = self.state.lock().map_err(|_| {
            PythonCommandError::new(
                "internal_error",
                "Operation registry lock poisoned.",
                false,
                None,
            )
        })?;
        let mut out: Vec<ModelOperationStatusView> = map
            .ops
            .iter()
            .filter(|(_, e)| e.kind == "model_download")
            .map(|(op_id, entry)| ModelOperationStatusView {
                operation_id: op_id.clone(),
                model_id: entry.target_id.clone().unwrap_or_default(),
                found: true,
                active: !entry.done,
                cancelled: entry.cancel_flag.load(Ordering::Acquire),
                stage: Some(entry.stage.clone()),
                pct: Some(entry.pct),
                got_bytes: entry.got_bytes,
                total_bytes: entry.total_bytes,
                done: entry.done,
            })
            .collect();
        out.sort_by(|a, b| a.operation_id.cmp(&b.operation_id));
        Ok(out)
    }

    pub fn active_count(&self) -> usize {
        self.state.lock().map(|m| m.ops.len()).unwrap_or(0)
    }

    pub fn record_stt_outcome(&self, outcome: SttOperationStatusView) {
        if let Ok(mut guard) = self.state.lock() {
            if guard.stt_history.len() >= 64 {
                if let Some(oldest_key) = guard.stt_history.keys().next().cloned() {
                    guard.stt_history.remove(&oldest_key);
                }
            }
            guard.stt_history.insert(
                outcome.operation_id.clone(),
                SttOperationStatusView {
                    stage: outcome
                        .stage
                        .map(|s| stt_provisioning::sanitize_stt_log_text(&s)),
                    error: outcome
                        .error
                        .map(|e| stt_provisioning::sanitize_stt_log_text(&e)),
                    active: false,
                    done: true,
                    found: true,
                    ..outcome
                },
            );
        }
    }

    pub fn get_stt_operation_status(
        &self,
        operation_id: &str,
    ) -> Result<SttOperationStatusView, PythonCommandError> {
        let valid_id = validate_operation_id(operation_id)?;
        let map = self.state.lock().map_err(|_| {
            PythonCommandError::new(
                "internal_error",
                "Operation registry lock poisoned.",
                false,
                None,
            )
        })?;
        if let Some(entry) = map.ops.get(&valid_id).filter(|e| e.kind == "stt_operation") {
            return Ok(SttOperationStatusView {
                operation_id: valid_id,
                engine_id: entry.target_id.clone().unwrap_or_default(),
                operation_kind: "stt_operation".to_string(),
                found: true,
                active: !entry.done,
                cancelled: entry.cancel_flag.load(Ordering::Acquire),
                stage: Some(stt_provisioning::sanitize_stt_log_text(&entry.stage)),
                pct: Some(entry.pct),
                got_bytes: entry.got_bytes,
                total_bytes: entry.total_bytes,
                done: entry.done,
                error: None,
            });
        }
        if let Some(hist) = map.stt_history.get(&valid_id) {
            return Ok(hist.clone());
        }
        Ok(SttOperationStatusView {
            operation_id: valid_id,
            engine_id: String::new(),
            operation_kind: "stt_operation".to_string(),
            found: false,
            active: false,
            cancelled: false,
            stage: None,
            pct: None,
            got_bytes: None,
            total_bytes: None,
            done: false,
            error: None,
        })
    }
}

pub(crate) struct MonotonicProgressBridge<F: FnMut(BackendProgressEvent)> {
    job_id: String,
    target_id: String,
    max_pct: u8,
    saw_done: bool,
    emit_fn: F,
}

impl<F: FnMut(BackendProgressEvent)> MonotonicProgressBridge<F> {
    pub(crate) fn new(job_id: impl Into<String>, target_id: impl Into<String>, emit_fn: F) -> Self {
        Self {
            job_id: job_id.into(),
            target_id: target_id.into(),
            max_pct: 0,
            saw_done: false,
            emit_fn,
        }
    }

    pub(crate) fn on_progress(
        &mut self,
        stage: &str,
        pct: u8,
        got_bytes: Option<u64>,
        total_bytes: Option<u64>,
        done: bool,
    ) {
        if self.saw_done {
            return;
        }
        let mut clamped = pct.max(self.max_pct).min(100);
        if done {
            clamped = 100;
            self.saw_done = true;
        }
        self.max_pct = clamped;
        (self.emit_fn)(BackendProgressEvent {
            job_id: self.job_id.clone(),
            target_id: Some(self.target_id.clone()),
            stage: model_manager::sanitize_model_log_text(stage),
            pct: clamped,
            got_bytes,
            total_bytes,
            done,
        });
    }

    pub(crate) fn ensure_done(&mut self, stage: &str) {
        if !self.saw_done {
            self.on_progress(stage, 100, None, None, true);
        }
    }
}

fn resolve_config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map_err(|e| format!("Unable to resolve app config directory: {}", e))
}

fn resolve_local_data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map_err(|e| format!("Unable to resolve app local data directory: {}", e))
}

fn resolve_packages_dir(app: &AppHandle) -> Result<PathBuf, String> {
    resolve_local_data_dir(app).map(|base| base.join("packages"))
}

fn emit_log(app: &AppHandle, level: &str, message: impl Into<String>) {
    let _ = app.emit(
        "pm-log",
        BackendLogEvent {
            level: level.to_string(),
            message: message.into(),
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn emit_progress(
    app: &AppHandle,
    job_id: &str,
    target_id: Option<&str>,
    stage: impl Into<String>,
    pct: u8,
    got_bytes: Option<u64>,
    total_bytes: Option<u64>,
    done: bool,
) {
    let _ = app.emit(
        "pm-progress",
        BackendProgressEvent {
            job_id: job_id.to_string(),
            target_id: target_id.map(str::to_string),
            stage: stage.into(),
            pct,
            got_bytes,
            total_bytes,
            done,
        },
    );
}

#[tauri::command]
pub fn get_runtime_env() -> RuntimeEnvInfo {
    RuntimeEnvInfo {
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        mode: "phase3b-local".to_string(),
    }
}

#[tauri::command]
pub async fn get_catalog_snapshot(app: AppHandle) -> Result<CatalogSnapshot, String> {
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    let local_data_dir = resolve_local_data_dir(&app).ok();
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    emit_progress(
        &app,
        "scan-catalog",
        Some("catalog-scan"),
        "Scanning local product catalog & CEP folders...",
        25,
        None,
        None,
        false,
    );
    let app_clone = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let dev = device::read_machine_guid_identity();
        let panels_res = panels::scan_system_panels_with_receipts(
            local_data_dir.as_deref(),
            dev.device_binding_hash.as_deref(),
            settings.trusted_public_key_b64.as_deref(),
        );
        catalog::build_catalog_snapshot_with_server(
            &config_dir,
            &packages_dir,
            &panels_res.panels,
            settings.catalog_server_url.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Catalog scan task failed: {}", e))?;
    match res {
        Ok(snapshot) => {
            emit_progress(
                &app_clone,
                "scan-catalog",
                Some("catalog-scan"),
                "Catalog scan complete",
                100,
                None,
                None,
                true,
            );
            emit_log(
                &app_clone,
                "info",
                format!(
                    "Loaded catalog ({} entries, source: {}) from {}",
                    snapshot.products.len(),
                    snapshot.source,
                    snapshot.catalog_path
                ),
            );
            Ok(snapshot)
        }
        Err(err) => {
            emit_progress(
                &app_clone,
                "scan-catalog",
                Some("catalog-scan"),
                "Catalog scan failed",
                100,
                None,
                None,
                true,
            );
            Err(err)
        }
    }
}

#[tauri::command]
pub fn upsert_catalog_product(
    app: AppHandle,
    product: CatalogProduct,
) -> Result<CatalogSnapshot, String> {
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    let service = LocalCatalogService::new(config_dir.clone());
    let id = product.id.clone();
    service.upsert_product(product)?;
    emit_log(
        &app,
        "success",
        format!("Saved catalog entry '{}' to {}", id, service.catalog_file_path().display()),
    );
    catalog::scan_catalog_live_with_server(
        &config_dir,
        &packages_dir,
        settings.catalog_server_url.as_deref(),
    )
}

#[tauri::command]
pub fn remove_catalog_product(
    app: AppHandle,
    product_id: String,
) -> Result<CatalogSnapshot, String> {
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    let service = LocalCatalogService::new(config_dir.clone());
    service.remove_product(&product_id)?;
    emit_log(
        &app,
        "info",
        format!("Removed catalog entry '{}' from local catalog", product_id),
    );
    catalog::scan_catalog_live_with_server(
        &config_dir,
        &packages_dir,
        settings.catalog_server_url.as_deref(),
    )
}

#[tauri::command]
pub async fn sync_remote_catalog(
    app: AppHandle,
    session_state: State<'_, RuntimeApiSession>,
    server_url: Option<String>,
    session_token: Option<String>,
) -> Result<CatalogSnapshot, String> {
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    let local_data_dir = resolve_local_data_dir(&app).ok();
    let (settings, _, _) = storage::load_or_default(&config_dir)?;

    let effective_url = server_url
        .filter(|s| !s.trim().is_empty())
        .or(settings.catalog_server_url.clone());

    if let Some(tok) = session_token.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(mut guard) = session_state.session_token.lock() {
            *guard = Some(tok.to_string());
        }
    }
    let effective_token = session_token
        .filter(|s| !s.trim().is_empty())
        .or_else(|| session_state.session_token.lock().ok().and_then(|g| g.clone()));

    emit_progress(
        &app,
        "sync-catalog",
        Some("catalog-scan"),
        "Synchronizing catalog from configured API...",
        35,
        None,
        None,
        false,
    );

    let trusted_pk = settings.trusted_public_key_b64.clone();
    let app_clone = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let adapter = RemoteCatalogAdapter::new(effective_url.clone());
        let cache = adapter.sync_catalog_to_cache(&config_dir, effective_token.as_deref())?;
        let dev = device::read_machine_guid_identity();
        let panels_res = panels::scan_system_panels_with_receipts(
            local_data_dir.as_deref(),
            dev.device_binding_hash.as_deref(),
            trusted_pk.as_deref(),
        );
        let snap = catalog::build_catalog_snapshot_with_server(
            &config_dir,
            &packages_dir,
            &panels_res.panels,
            Some(&cache.server_url),
        )?;
        Ok::<(CatalogSnapshot, catalog::RemoteCatalogCache), String>((snap, cache))
    })
    .await
    .map_err(|e| format!("Catalog sync worker failed: {}", e))?;

    match res {
        Ok((snap, cache)) => {
            emit_progress(
                &app_clone,
                "sync-catalog",
                Some("catalog-scan"),
                "Remote catalog synchronized",
                100,
                None,
                None,
                true,
            );
            emit_log(
                &app_clone,
                "info",
                format!(
                    "Synchronized {} catalog product(s) from {} (catalog version {})",
                    cache.products.len(),
                    cache.server_url,
                    cache.catalog_version
                ),
            );
            Ok(snap)
        }
        Err(msg) => {
            emit_progress(
                &app_clone,
                "sync-catalog",
                Some("catalog-scan"),
                "Catalog sync failed",
                100,
                None,
                None,
                true,
            );
            emit_log(&app_clone, "warn", msg.clone());
            Err(msg)
        }
    }
}

#[tauri::command]
pub async fn scan_panels(app: AppHandle) -> PanelsScanResult {
    let config_dir = resolve_config_dir(&app).ok();
    let local_data_dir = resolve_local_data_dir(&app).ok();
    let settings = config_dir
        .as_deref()
        .and_then(|d| storage::load_or_default(d).ok())
        .map(|(s, _, _)| s)
        .unwrap_or_default();
    emit_progress(
        &app,
        "scan-panels",
        Some("panels-scan"),
        "Scanning Adobe CEP extensions, CSXS registry & receipts...",
        35,
        None,
        None,
        false,
    );
    let result = tauri::async_runtime::spawn_blocking(move || {
        let dev = device::read_machine_guid_identity();
        panels::scan_system_panels_with_receipts(
            local_data_dir.as_deref(),
            dev.device_binding_hash.as_deref(),
            settings.trusted_public_key_b64.as_deref(),
        )
    })
    .await
    .unwrap_or_else(|_| panels::scan_system_panels());
    emit_progress(
        &app,
        "scan-panels",
        Some("panels-scan"),
        "CEP scan complete",
        100,
        None,
        None,
        true,
    );
    emit_log(
        &app,
        "info",
        format!(
            "Scanned {} CEP root(s): found {} extension folder(s); CSXS PlayerDebugMode={}",
            result.scanned_roots.len(),
            result.panels.len(),
            result.cep_debug_enabled
        ),
    );
    result
}

#[tauri::command]
pub async fn scan_addons_inventory(app: AppHandle) -> Result<AddonsInventory, String> {
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    emit_progress(
        &app,
        "addons-scan",
        Some("addons-inventory"),
        "Scanning local packages & model cache folders...",
        30,
        None,
        None,
        false,
    );
    let stt_dir = settings.stt_models_dir.clone();
    let inventory = tauri::async_runtime::spawn_blocking(move || {
        addons::scan_addons_inventory(&stt_dir, &packages_dir)
    })
    .await
    .map_err(|e| format!("Add-ons scan task failed: {}", e))?;
    emit_progress(
        &app,
        "addons-scan",
        Some("addons-inventory"),
        "Add-ons inventory scan complete",
        100,
        None,
        None,
        true,
    );
    emit_log(
        &app,
        "info",
        format!(
            "Scanned {} local package(s) in {} and {} cache path(s)",
            inventory.packages.len(),
            inventory.packages_dir,
            inventory.caches.len()
        ),
    );
    Ok(inventory)
}

#[tauri::command]
pub async fn validate_package_zip(
    app: AppHandle,
    zip_path: String,
    expected_sha256: Option<String>,
) -> PackageValidationResult {
    let app_cb = app.clone();
    let zip_trimmed = zip_path.trim().to_string();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let mut cb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>| {
            emit_progress(
                &app_cb,
                "addons-zip",
                Some("zip-runner"),
                stage,
                pct,
                got,
                total,
                false,
            );
        };
        addons::validate_local_zip_package_with_progress(
            Path::new(&zip_trimmed),
            expected_sha256.as_deref(),
            Some(&mut cb),
        )
    })
    .await
    .unwrap_or_else(|e| PackageValidationResult {
        valid: false,
        zip_path: zip_path.clone(),
        sha256: String::new(),
        manifest: None,
        entry_count: 0,
        total_uncompressed_bytes: 0,
        error: Some(format!("Validation worker failed: {}", e)),
    });
    emit_progress(
        &app,
        "addons-zip",
        Some("zip-runner"),
        if res.valid {
            "Package validation complete"
        } else {
            "Package validation rejected"
        },
        100,
        Some(res.total_uncompressed_bytes),
        Some(res.total_uncompressed_bytes),
        true,
    );
    if res.valid {
        emit_log(
            &app,
            "info",
            format!("Validated zip '{}' (SHA-256: {})", res.zip_path, res.sha256),
        );
    } else {
        emit_log(
            &app,
            "warn",
            format!(
                "Package validation rejected '{}': {}",
                res.zip_path,
                res.error.clone().unwrap_or_default()
            ),
        );
    }
    res
}

#[tauri::command]
pub async fn install_package_zip(
    app: AppHandle,
    zip_path: String,
    expected_sha256: Option<String>,
) -> Result<InstalledPackageInfo, String> {
    let packages_dir = resolve_packages_dir(&app)?;
    let app_cb = app.clone();
    let zip_trimmed = zip_path.trim().to_string();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let mut cb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>| {
            emit_progress(
                &app_cb,
                "addons-zip",
                Some("zip-runner"),
                stage,
                pct,
                got,
                total,
                false,
            );
        };
        addons::install_local_zip_package_with_progress(
            &packages_dir,
            Path::new(&zip_trimmed),
            expected_sha256.as_deref(),
            Some(&mut cb),
        )
    })
    .await
    .map_err(|e| format!("Install worker failed: {}", e))?;

    match res {
        Ok(installed) => {
            emit_progress(
                &app,
                "addons-zip",
                Some("zip-runner"),
                format!("Installed {} v{}", installed.name, installed.version),
                100,
                Some(installed.total_bytes),
                Some(installed.total_bytes),
                true,
            );
            emit_log(
                &app,
                "success",
                format!(
                    "Installed local package '{}' v{} to {}",
                    installed.id, installed.version, installed.install_path
                ),
            );
            Ok(installed)
        }
        Err(err) => {
            emit_progress(
                &app,
                "addons-zip",
                Some("zip-runner"),
                "Package installation rejected",
                100,
                None,
                None,
                true,
            );
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn remove_package(app: AppHandle, package_id: String) -> Result<AddonsInventory, String> {
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    emit_progress(
        &app,
        "addons-remove",
        Some(&package_id),
        format!("Removing local package '{}'...", package_id),
        40,
        None,
        None,
        false,
    );
    let pkg_id = package_id.clone();
    let pkgs_dir_clone = packages_dir.clone();
    let rem_res = tauri::async_runtime::spawn_blocking(move || {
        addons::remove_local_package(&pkgs_dir_clone, &pkg_id)
    })
    .await
    .map_err(|e| format!("Remove worker failed: {}", e))?;
    if let Err(err) = rem_res {
        emit_progress(
            &app,
            "addons-remove",
            Some(&package_id),
            "Package removal failed",
            100,
            None,
            None,
            true,
        );
        return Err(err);
    }
    emit_progress(
        &app,
        "addons-remove",
        Some(&package_id),
        "Package removed",
        100,
        None,
        None,
        true,
    );
    emit_log(
        &app,
        "info",
        format!("Removed local package '{}' from {}", package_id, packages_dir.display()),
    );
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    Ok(addons::scan_addons_inventory(
        &settings.stt_models_dir,
        &packages_dir,
    ))
}

#[tauri::command]
pub async fn create_sample_package_zip(app: AppHandle) -> Result<PackageValidationResult, String> {
    let sample_dir = app
        .path()
        .app_local_data_dir()
        .map(|d| d.join("sample-packages"))
        .map_err(|e| format!("Unable to resolve app local data directory: {}", e))?;
    emit_progress(
        &app,
        "addons-zip",
        Some("zip-runner"),
        "Generating clean-room sample package archive...",
        45,
        None,
        None,
        false,
    );
    let res = tauri::async_runtime::spawn_blocking(move || {
        addons::create_sample_package_zip(&sample_dir)
    })
    .await
    .map_err(|e| format!("Sample zip worker failed: {}", e))?;
    match res {
        Ok(val) => {
            emit_progress(
                &app,
                "addons-zip",
                Some("zip-runner"),
                "Sample package ready",
                100,
                Some(val.total_uncompressed_bytes),
                Some(val.total_uncompressed_bytes),
                true,
            );
            emit_log(
                &app,
                "info",
                format!("Generated clean-room sample package '{}' (SHA-256: {})", val.zip_path, val.sha256),
            );
            Ok(val)
        }
        Err(err) => {
            emit_progress(
                &app,
                "addons-zip",
                Some("zip-runner"),
                "Sample generation failed",
                100,
                None,
                None,
                true,
            );
            Err(err)
        }
    }
}

#[tauri::command]
pub fn ensure_cache_folder(app: AppHandle, cache_id: String) -> Result<AddonsInventory, String> {
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    let caches = addons::inspect_cache_dirs(&settings.stt_models_dir, &packages_dir);
    let target = caches
        .into_iter()
        .find(|c| c.id == cache_id)
        .ok_or_else(|| format!("Unknown cache directory id '{}'.", cache_id))?;
    if !target.creatable {
        return Err(format!(
            "Cache '{}' ({}) is read-only external cache.",
            target.label, target.path
        ));
    }
    addons::ensure_cache_dir(Path::new(&target.path))?;
    emit_log(&app, "info", format!("Ensured cache folder exists: {}", target.path));
    Ok(addons::scan_addons_inventory(
        &settings.stt_models_dir,
        &packages_dir,
    ))
}

#[tauri::command]
pub fn open_existing_folder(path: String) -> Result<(), String> {
    let validated = storage::validate_windows_local_path(&path)?;
    let meta = std::fs::symlink_metadata(&validated)
        .map_err(|_| format!("Folder does not exist on disk: {}", validated.display()))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(format!(
            "Target path is not a regular local directory: {}",
            validated.display()
        ));
    }
    let canonical = storage::canonicalize_existing_or_ancestor(&validated)?;
    let explorer = storage::resolve_system_executable("explorer")?;
    std::process::Command::new(explorer)
        .arg(&canonical)
        .spawn()
        .map_err(|e| format!("Failed launching Explorer for {}: {}", canonical.display(), e))?;
    Ok(())
}

#[tauri::command]
pub fn pick_zip_file() -> Result<Option<String>, String> {
    let ps_exe = storage::resolve_system_executable("powershell")?;
    let script = concat!(
        "Add-Type -AssemblyName System.Windows.Forms; ",
        "$dlg = New-Object System.Windows.Forms.OpenFileDialog; ",
        "$dlg.Filter = 'Zip Packages (*.zip)|*.zip'; ",
        "$dlg.Title = 'Select Local Package (.zip)'; ",
        "if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { ",
        "Write-Output $dlg.FileName }"
    );
    let out = std::process::Command::new(ps_exe)
        .args(["-NoProfile", "-STA", "-Command", script])
        .output()
        .map_err(|e| format!("Failed launching file picker: {}", e))?;
    if !out.status.success() {
        return Err("File picker dialog exited with an error.".to_string());
    }
    let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if chosen.is_empty() {
        Ok(None)
    } else {
        Ok(Some(chosen))
    }
}

#[tauri::command]
pub async fn run_system_diagnostics(app: AppHandle) -> Result<DiagnosticsSnapshot, String> {
    let config_dir = resolve_config_dir(&app)?;
    let local_data_dir = resolve_local_data_dir(&app).ok();
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    emit_progress(
        &app,
        "fix-diag",
        Some("fix-scan"),
        "Running read-only Adobe CEP, receipt & Python 3 diagnostics...",
        40,
        None,
        None,
        false,
    );
    let snapshot = tauri::async_runtime::spawn_blocking(move || {
        let dev = device::read_machine_guid_identity();
        diagnostics::run_read_only_diagnostics_with_context(
            settings.cep_debug_mode,
            settings.active_python_path.as_deref(),
            &settings.stt_models_dir,
            local_data_dir.as_deref(),
            dev.device_binding_hash.as_deref(),
            settings.trusted_public_key_b64.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("Diagnostics worker failed: {}", e))?;
    emit_progress(
        &app,
        "fix-diag",
        Some("fix-scan"),
        "Diagnostics complete",
        100,
        None,
        None,
        true,
    );
    emit_log(
        &app,
        "info",
        format!(
            "Read-only diagnostics complete: {} issue(s), {} recommendation(s), {} Python interpreter(s) detected",
            snapshot.issue_count,
            snapshot.recommendation_count,
            snapshot.interpreters.len()
        ),
    );
    Ok(snapshot)
}

#[tauri::command]
pub async fn inspect_permissions(app: AppHandle) -> Result<PermissionsSnapshot, String> {
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    emit_progress(
        &app,
        "perm-scan",
        Some("perm-scan"),
        "Probing folder writability, ConsentStore & CSXS registry...",
        45,
        None,
        None,
        false,
    );
    let snap = tauri::async_runtime::spawn_blocking(move || {
        permissions::inspect_permissions_snapshot(&config_dir, &packages_dir)
    })
    .await
    .map_err(|e| format!("Permissions worker failed: {}", e))?;
    emit_progress(
        &app,
        "perm-scan",
        Some("perm-scan"),
        "Permissions inspection complete",
        100,
        None,
        None,
        true,
    );
    emit_log(
        &app,
        "info",
        format!(
            "Inspected {} folder permissions and {} Windows ConsentStore capabilities",
            snap.folders.len(),
            snap.consent_entries.len()
        ),
    );
    Ok(snap)
}

#[tauri::command]
pub fn apply_csxs_debug_registry(
    app: AppHandle,
    enable: bool,
    confirmed: bool,
) -> Result<PermissionsSnapshot, String> {
    permissions::apply_csxs_debug_registry(enable, confirmed)?;
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    let (mut settings, _, _) = storage::load_or_default(&config_dir)?;
    settings.cep_debug_mode = enable;
    storage::write_settings(&config_dir, &settings)?;
    emit_log(
        &app,
        "info",
        format!(
            "Confirmed registry update: HKCU\\Software\\Adobe\\CSXS.9..14 PlayerDebugMode={}",
            if enable { "1" } else { "0" }
        ),
    );
    Ok(permissions::inspect_permissions_snapshot(
        &config_dir,
        &packages_dir,
    ))
}

#[tauri::command]
pub fn open_windows_privacy(
    app: AppHandle,
    capability: String,
    confirmed: bool,
) -> Result<String, String> {
    let uri = permissions::open_windows_privacy_settings(&capability, confirmed)?;
    emit_log(
        &app,
        "info",
        format!("Confirmed Windows Privacy launch: {}", uri),
    );
    Ok(uri.to_string())
}

#[tauri::command]
pub fn open_python_download(app: AppHandle, confirmed: bool) -> Result<String, String> {
    let url = permissions::open_official_python_download(confirmed)?;
    emit_log(
        &app,
        "info",
        format!("Confirmed official Python download page launch: {}", url),
    );
    Ok(url.to_string())
}

#[tauri::command]
pub fn request_shared_folder_permission(
    app: AppHandle,
    target_id: String,
    confirmed: bool,
) -> Result<PermissionsSnapshot, String> {
    let target_path = permissions::request_shared_folder_acl_elevation(&target_id, confirmed)?;
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    emit_log(
        &app,
        "info",
        format!(
            "Completed confirmed UAC ACL request on shared Adobe folder: {}",
            target_path
        ),
    );
    Ok(permissions::inspect_permissions_snapshot(
        &config_dir,
        &packages_dir,
    ))
}

#[tauri::command]
pub fn load_settings(app: AppHandle) -> Result<StorageInfo, String> {
    let dir = resolve_config_dir(&app)?;
    let (settings, persisted, path) = storage::load_or_default(&dir)?;
    emit_log(
        &app,
        "info",
        format!(
            "Loaded local settings ({}) from {}",
            if persisted { "existing JSON" } else { "defaults" },
            path.display()
        ),
    );
    Ok(StorageInfo {
        settings_path: path.to_string_lossy().to_string(),
        persisted_on_disk: persisted,
        settings,
    })
}

#[tauri::command]
pub fn save_settings(app: AppHandle, settings: AppSettings) -> Result<StorageInfo, String> {
    let dir = resolve_config_dir(&app)?;
    let (prev, _, _) = storage::load_or_default(&dir)?;
    let validated = storage::validate_app_settings(&settings, prev.active_python_path.as_deref())?;
    let path = storage::write_settings(&dir, &validated)?;
    emit_log(
        &app,
        "info",
        format!("Saved local settings JSON to {}", path.display()),
    );
    Ok(StorageInfo {
        settings_path: path.to_string_lossy().to_string(),
        persisted_on_disk: true,
        settings: validated,
    })
}

#[tauri::command]
pub fn reset_settings(app: AppHandle) -> Result<StorageInfo, String> {
    let dir = resolve_config_dir(&app)?;
    let defaults = AppSettings::default();
    let path = storage::write_settings(&dir, &defaults)?;
    emit_log(
        &app,
        "warn",
        format!("Reset local settings JSON to defaults at {}", path.display()),
    );
    Ok(StorageInfo {
        settings_path: path.to_string_lossy().to_string(),
        persisted_on_disk: true,
        settings: defaults,
    })
}

#[tauri::command]
pub fn update_cep_debug(app: AppHandle, enabled: bool) -> Result<StorageInfo, String> {
    let dir = resolve_config_dir(&app)?;
    let (mut settings, _, _) = storage::load_or_default(&dir)?;
    settings.cep_debug_mode = enabled;
    let path = storage::write_settings(&dir, &settings)?;
    emit_log(
        &app,
        "info",
        format!(
            "Saved CEP PlayerDebugMode UI preference: cep_debug_mode={} (HKCU registry requires explicit confirmation on Permissions)",
            enabled
        ),
    );
    Ok(StorageInfo {
        settings_path: path.to_string_lossy().to_string(),
        persisted_on_disk: true,
        settings,
    })
}

#[tauri::command]
pub fn set_stt_models_dir(app: AppHandle, dir_path: String) -> Result<StorageInfo, String> {
    let validation = storage::validate_directory_path(&dir_path);
    if !validation.valid {
        return Err(validation
            .error
            .unwrap_or_else(|| "Invalid directory path.".to_string()));
    }
    let dir = resolve_config_dir(&app)?;
    let (mut settings, _, _) = storage::load_or_default(&dir)?;
    settings.stt_models_dir = validation.path.clone();
    let path = storage::write_settings(&dir, &settings)?;
    emit_log(
        &app,
        "info",
        format!("Validated and saved stt_models_dir in settings.json: {}", validation.path),
    );
    Ok(StorageInfo {
        settings_path: path.to_string_lossy().to_string(),
        persisted_on_disk: true,
        settings,
    })
}

#[tauri::command]
pub fn set_catalog_server_config(
    app: AppHandle,
    session_state: State<'_, RuntimeApiSession>,
    server_url: Option<String>,
    session_token: Option<String>,
    trusted_public_key_b64: Option<String>,
) -> Result<StorageInfo, String> {
    let dir = resolve_config_dir(&app)?;
    let (mut settings, _, _) = storage::load_or_default(&dir)?;

    settings.catalog_server_url = match server_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(url) => Some(api_client::validate_api_base_url(url)?.normalized_base_url),
        None => None,
    };

    if let Some(pk_raw) = trusted_public_key_b64 {
        let trimmed = pk_raw.trim();
        if trimmed.is_empty() {
            settings.trusted_public_key_b64 = None;
        } else {
            let _ = crypto_p256::parse_p256_spki_b64_to_xy(trimmed)?;
            settings.trusted_public_key_b64 = Some(trimmed.to_string());
        }
    }

    if let Some(tok_raw) = session_token {
        let trimmed = tok_raw.trim();
        if trimmed.chars().any(|c| c == '\r' || c == '\n' || c == '\0') {
            return Err("Session token contains invalid control characters.".to_string());
        }
        if let Ok(mut guard) = session_state.session_token.lock() {
            *guard = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            };
        }
    }

    let path = storage::write_settings(&dir, &settings)?;
    emit_log(
        &app,
        "info",
        format!(
            "Updated catalog API configuration: {}",
            settings.catalog_server_url.as_deref().unwrap_or("disabled (local-only)")
        ),
    );
    Ok(StorageInfo {
        settings_path: path.to_string_lossy().to_string(),
        persisted_on_disk: true,
        settings,
    })
}

#[tauri::command]
pub fn get_device_identity(app: AppHandle) -> DeviceIdentityStatus {
    let status = device::read_machine_guid_identity();
    emit_log(
        &app,
        if status.status == "verified" { "info" } else { "warn" },
        format!(
            "Inspected hardware device binding read-only: status={} (raw MachineGuid not logged)",
            status.status
        ),
    );
    status
}

#[tauri::command]
pub fn get_license_states(app: AppHandle) -> Result<Vec<LeaseVerificationView>, String> {
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    let dev = device::read_machine_guid_identity();
    let snap = catalog::build_catalog_snapshot_with_server(
        &config_dir,
        &packages_dir,
        &[],
        settings.catalog_server_url.as_deref(),
    )?;
    let ids: Vec<String> = snap.products.into_iter().map(|p| p.id).collect();
    Ok(licensing::list_product_leases(
        &config_dir,
        &ids,
        dev.device_binding_hash.as_deref(),
        settings.trusted_public_key_b64.as_deref(),
    ))
}

#[tauri::command]
pub async fn activate_product_license(
    app: AppHandle,
    session_state: State<'_, RuntimeApiSession>,
    product_id: String,
    license_key: String,
) -> Result<LeaseVerificationView, String> {
    let config_dir = resolve_config_dir(&app)?;
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    let server_url = settings
        .catalog_server_url
        .clone()
        .ok_or_else(|| "Configure Catalog API URL in Settings before activating a license key.".to_string())?;
    let token = session_state.session_token.lock().ok().and_then(|g| g.clone());
    let pk = licensing::effective_public_key(settings.trusted_public_key_b64.as_deref()).to_string();

    let res = tauri::async_runtime::spawn_blocking(move || {
        let dev = device::read_machine_guid_identity();
        let dev_hash = dev.device_binding_hash.ok_or_else(|| {
            dev.error
                .unwrap_or_else(|| "Windows MachineGuid device identity is unavailable.".to_string())
        })?;
        licensing::activate_license_via_api(
            &config_dir,
            &server_url,
            token.as_deref(),
            &pk,
            &product_id,
            &license_key,
            &dev_hash,
        )
    })
    .await
    .map_err(|e| format!("Activation task failed: {}", e))?;

    match res {
        Ok(view) => {
            emit_log(
                &app,
                "info",
                format!(
                    "Activated product '{}' license ({}) and verified offline lease.json",
                    view.product_id,
                    view.license_key_masked.as_deref().unwrap_or("masked")
                ),
            );
            Ok(view)
        }
        Err(err) => {
            emit_log(&app, "warn", format!("License activation rejected: {}", err));
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn refresh_product_lease(
    app: AppHandle,
    session_state: State<'_, RuntimeApiSession>,
    product_id: String,
    license_key: String,
) -> Result<LeaseVerificationView, String> {
    let config_dir = resolve_config_dir(&app)?;
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    let server_url = settings
        .catalog_server_url
        .clone()
        .ok_or_else(|| "Configure Catalog API URL in Settings before refreshing a lease.".to_string())?;
    let token = session_state.session_token.lock().ok().and_then(|g| g.clone());
    let pk = licensing::effective_public_key(settings.trusted_public_key_b64.as_deref()).to_string();

    let res = tauri::async_runtime::spawn_blocking(move || {
        let dev = device::read_machine_guid_identity();
        let dev_hash = dev.device_binding_hash.ok_or_else(|| {
            dev.error
                .unwrap_or_else(|| "Windows MachineGuid device identity is unavailable.".to_string())
        })?;
        licensing::refresh_lease_via_api(
            &config_dir,
            &server_url,
            token.as_deref(),
            &pk,
            &product_id,
            &license_key,
            &dev_hash,
        )
    })
    .await
    .map_err(|e| format!("Lease refresh task failed: {}", e))?;

    match res {
        Ok(view) => {
            emit_log(
                &app,
                "info",
                format!("Refreshed signed offline lease.json for '{}'", view.product_id),
            );
            Ok(view)
        }
        Err(err) => {
            emit_log(&app, "warn", format!("Lease refresh failed: {}", err));
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn deactivate_product_license(
    app: AppHandle,
    session_state: State<'_, RuntimeApiSession>,
    product_id: String,
    license_key: Option<String>,
    confirmed: bool,
) -> Result<DeactivateResult, String> {
    let config_dir = resolve_config_dir(&app)?;
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    let token = session_state.session_token.lock().ok().and_then(|g| g.clone());
    let server_url = settings.catalog_server_url.clone();

    let res = tauri::async_runtime::spawn_blocking(move || {
        let dev = device::read_machine_guid_identity();
        licensing::deactivate_lease(
            &config_dir,
            server_url.as_deref(),
            token.as_deref(),
            &product_id,
            license_key.as_deref(),
            dev.device_binding_hash.as_deref(),
            confirmed,
        )
    })
    .await
    .map_err(|e| format!("Deactivate task failed: {}", e))??;

    emit_log(&app, "info", res.message.clone());
    Ok(res)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn deploy_cep_product(
    app: AppHandle,
    session_state: State<'_, RuntimeApiSession>,
    product_id: String,
    version: Option<String>,
    local_zip_path: Option<String>,
    scope: Option<String>,
    allow_shared_scope: Option<bool>,
    confirmed: bool,
) -> Result<CepDeployResult, String> {
    if !confirmed {
        return Err("Explicit confirmation is required before deploying a CEP package.".to_string());
    }
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    let local_data_dir = resolve_local_data_dir(&app)?;
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    let (chosen_scope, cep_root) =
        cep_deploy::select_cep_target_root(scope.as_deref().unwrap_or("user"), allow_shared_scope.unwrap_or(false))?;

    let token = session_state.session_token.lock().ok().and_then(|g| g.clone());
    let app_cb = app.clone();
    let pid_for_event = product_id.clone();

    let res = tauri::async_runtime::spawn_blocking(move || {
        let dev = device::read_machine_guid_identity();
        let dev_hash = dev.device_binding_hash.ok_or_else(|| {
            dev.error
                .unwrap_or_else(|| "Windows MachineGuid device binding is required for managed CEP deployment.".to_string())
        })?;

        let mut cb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>| {
            emit_progress(
                &app_cb,
                "cep-deploy",
                Some(&pid_for_event),
                stage,
                pct,
                got,
                total,
                false,
            );
        };

        if let Some(zip_raw) = local_zip_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            cep_deploy::deploy_cep_package_to_root(
                &cep_root,
                &chosen_scope,
                &local_data_dir,
                Path::new(zip_raw),
                None,
                None,
                settings.trusted_public_key_b64.as_deref(),
                &dev_hash,
                confirmed,
                Some(&mut cb),
            )
        } else {
            let server_url = settings
                .catalog_server_url
                .clone()
                .ok_or_else(|| "Catalog API URL is not configured for remote deployment.".to_string())?;
            let snap = catalog::build_catalog_snapshot_with_server(
                &config_dir,
                &packages_dir,
                &[],
                Some(&server_url),
            )?;
            let product = snap
                .products
                .into_iter()
                .find(|p| p.id == product_id)
                .ok_or_else(|| format!("Product '{}' not found in catalog.", product_id))?;

            if product.requires_license {
                let lease = licensing::verify_product_lease(
                    &config_dir,
                    &product.id,
                    Some(&dev_hash),
                    settings.trusted_public_key_b64.as_deref(),
                );
                if !lease.valid {
                    return Err(format!(
                        "Valid signed license lease required before deploying '{}' ({}).",
                        product.name, lease.reason
                    ));
                }
            }

            let target_ver = version.unwrap_or_else(|| product.latest_version.clone());
            let ver_entry = product
                .versions
                .iter()
                .find(|v| v.version == target_ver)
                .ok_or_else(|| {
                    format!(
                        "Version '{}' not found in synced catalog for '{}'. Sync catalog first.",
                        target_ver, product.id
                    )
                })?;

            cep_deploy::deploy_from_server_version(
                &server_url,
                &ver_entry.package_url,
                &ver_entry.sha256,
                ver_entry.package_signature_b64.as_deref(),
                token.as_deref(),
                settings.trusted_public_key_b64.as_deref(),
                &cep_root,
                &chosen_scope,
                &local_data_dir,
                &dev_hash,
                confirmed,
                Some(&mut cb),
            )
        }
    })
    .await
    .map_err(|e| format!("CEP deploy worker failed: {}", e))?;

    match res {
        Ok(deploy) => {
            emit_progress(
                &app,
                "cep-deploy",
                Some(&deploy.product_id),
                format!("Deployed v{} ({})", deploy.version, deploy.receipt_status),
                100,
                None,
                None,
                true,
            );
            emit_log(
                &app,
                "info",
                format!(
                    "Deployed CEP '{}' v{} to {} (receipt: {})",
                    deploy.product_id, deploy.version, deploy.install_path, deploy.receipt_status
                ),
            );
            Ok(deploy)
        }
        Err(err) => {
            emit_progress(
                &app,
                "cep-deploy",
                Some("cep-deploy"),
                "CEP deployment rejected",
                100,
                None,
                None,
                true,
            );
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn rollback_cep_product(
    app: AppHandle,
    product_id: String,
    install_dir_name: String,
    scope: Option<String>,
    allow_shared_scope: Option<bool>,
    confirmed: bool,
) -> Result<CepDeployResult, String> {
    let config_dir = resolve_config_dir(&app)?;
    let local_data_dir = resolve_local_data_dir(&app)?;
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    let (chosen_scope, cep_root) =
        cep_deploy::select_cep_target_root(scope.as_deref().unwrap_or("user"), allow_shared_scope.unwrap_or(false))?;

    let pid_for_event = product_id.clone();
    emit_progress(
        &app,
        "cep-rollback",
        Some(&pid_for_event),
        format!("Rolling back CEP extension '{}'...", pid_for_event),
        45,
        None,
        None,
        false,
    );

    let res = tauri::async_runtime::spawn_blocking(move || {
        let dev = device::read_machine_guid_identity();
        let dev_hash = dev.device_binding_hash.ok_or_else(|| {
            dev.error
                .unwrap_or_else(|| "Windows MachineGuid device identity unavailable.".to_string())
        })?;
        cep_deploy::rollback_cep_in_root(
            &cep_root,
            &chosen_scope,
            &local_data_dir,
            &install_dir_name,
            &product_id,
            &dev_hash,
            settings.trusted_public_key_b64.as_deref(),
            confirmed,
        )
    })
    .await
    .map_err(|e| format!("CEP rollback worker failed: {}", e));

    let res = match res {
        Ok(Ok(ok)) => ok,
        Ok(Err(err)) | Err(err) => {
            emit_progress(
                &app,
                "cep-rollback",
                Some(&pid_for_event),
                "CEP rollback rejected",
                100,
                None,
                None,
                true,
            );
            return Err(err);
        }
    };

    emit_progress(
        &app,
        "cep-rollback",
        Some(&pid_for_event),
        format!("Rolled back to v{}", res.version),
        100,
        None,
        None,
        true,
    );
    emit_log(
        &app,
        "info",
        format!(
            "Rolled back CEP '{}' to v{} at {}",
            res.product_id, res.version, res.install_path
        ),
    );
    Ok(res)
}

#[tauri::command]
pub async fn uninstall_cep_panel(
    app: AppHandle,
    target_path: String,
    confirmed: bool,
) -> Result<CepUninstallResult, String> {
    let config_dir = resolve_config_dir(&app)?;
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    let res = tauri::async_runtime::spawn_blocking(move || {
        let dev = device::read_machine_guid_identity();
        cep_deploy::uninstall_managed_cep_dir(
            &panels::default_cep_roots(),
            Path::new(target_path.trim()),
            dev.device_binding_hash.as_deref(),
            settings.trusted_public_key_b64.as_deref(),
            confirmed,
        )
    })
    .await
    .map_err(|e| format!("CEP uninstall worker failed: {}", e))??;

    emit_log(
        &app,
        "info",
        format!(
            "Uninstalled managed CEP folder {} ({})",
            res.target_path, res.scope
        ),
    );
    Ok(res)
}

#[tauri::command]
pub fn validate_directory_path(dir_path: String) -> DirectoryValidation {
    storage::validate_directory_path(&dir_path)
}

#[tauri::command]
pub fn pick_directory(initial_dir: Option<String>) -> Result<Option<String>, String> {
    let ps_exe = storage::resolve_system_executable("powershell")?;
    let safe_init = initial_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| storage::validate_windows_local_path(s).ok())
        .filter(|p| p.is_dir())
        .and_then(|p| storage::canonicalize_existing_or_ancestor(&p).ok());

    let script = concat!(
        "Add-Type -AssemblyName System.Windows.Forms; ",
        "$dlg = New-Object System.Windows.Forms.FolderBrowserDialog; ",
        "$dlg.Description = 'Select Directory'; ",
        "if ($env:FPM_PICK_INITIAL_DIR -and (Test-Path -LiteralPath $env:FPM_PICK_INITIAL_DIR)) { $dlg.SelectedPath = $env:FPM_PICK_INITIAL_DIR }; ",
        "if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $dlg.SelectedPath }"
    );
    let mut cmd = std::process::Command::new(ps_exe);
    cmd.args(["-NoProfile", "-STA", "-Command", script]);
    if let Some(dir) = safe_init {
        cmd.env("FPM_PICK_INITIAL_DIR", dir);
    } else {
        cmd.env_remove("FPM_PICK_INITIAL_DIR");
    }
    let out = cmd
        .output()
        .map_err(|e| format!("Failed launching directory picker: {}", e))?;
    if !out.status.success() {
        return Err("Directory picker dialog exited with an error.".to_string());
    }
    let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if chosen.is_empty() {
        Ok(None)
    } else {
        Ok(Some(chosen))
    }
}

#[tauri::command]
pub fn list_config_backups(app: AppHandle) -> Result<Vec<BackupEntry>, String> {
    let config_dir = resolve_config_dir(&app)?;
    Ok(storage::list_config_backups(&config_dir))
}

#[tauri::command]
pub fn export_config_backup(
    app: AppHandle,
    dest_path: Option<String>,
    overwrite: Option<bool>,
) -> Result<BackupEntry, String> {
    let config_dir = resolve_config_dir(&app)?;
    let entry = storage::export_config_backup_checked(
        &config_dir,
        dest_path.as_deref().map(Path::new),
        "manual-backup",
        overwrite.unwrap_or(false),
    )?;
    emit_log(
        &app,
        "info",
        format!("Exported configuration backup to {}", entry.path),
    );
    Ok(entry)
}

#[tauri::command]
pub fn restore_config_backup(
    app: AppHandle,
    backup_path: String,
    confirmed: bool,
) -> Result<StorageInfo, String> {
    let config_dir = resolve_config_dir(&app)?;
    let (settings, settings_path, pre_restore) = storage::restore_config_backup(
        &config_dir,
        Path::new(backup_path.trim()),
        confirmed,
    )?;
    emit_log(
        &app,
        "info",
        format!(
            "Restored configuration from {} (safety pre-restore saved at {})",
            backup_path, pre_restore.path
        ),
    );
    Ok(StorageInfo {
        settings_path: settings_path.to_string_lossy().to_string(),
        persisted_on_disk: true,
        settings,
    })
}

#[tauri::command]
pub fn pick_backup_json_file(app: AppHandle) -> Result<Option<String>, String> {
    let ps_exe = storage::resolve_system_executable("powershell")?;
    let config_dir = resolve_config_dir(&app)?;
    let backups_dir = storage::backups_dir_path(&config_dir);
    let script = concat!(
        "Add-Type -AssemblyName System.Windows.Forms; ",
        "$dlg = New-Object System.Windows.Forms.OpenFileDialog; ",
        "$dlg.Filter = 'Configuration Backup (*.json)|*.json'; ",
        "$dlg.Title = 'Select Configuration Backup JSON'; ",
        "if ($env:FPM_PICK_INITIAL_DIR -and (Test-Path -LiteralPath $env:FPM_PICK_INITIAL_DIR)) { $dlg.InitialDirectory = $env:FPM_PICK_INITIAL_DIR }; ",
        "if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $dlg.FileName }"
    );
    let mut cmd = std::process::Command::new(ps_exe);
    cmd.args(["-NoProfile", "-STA", "-Command", script]);
    if backups_dir.is_dir() {
        cmd.env("FPM_PICK_INITIAL_DIR", &backups_dir);
    } else {
        cmd.env_remove("FPM_PICK_INITIAL_DIR");
    }
    let out = cmd
        .output()
        .map_err(|e| format!("Failed launching backup file picker: {}", e))?;
    if !out.status.success() {
        return Err("Backup file picker dialog exited with an error.".to_string());
    }
    let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if chosen.is_empty() {
        Ok(None)
    } else {
        Ok(Some(chosen))
    }
}

#[tauri::command]
pub fn get_environment_info(app: AppHandle) -> Result<EnvironmentInfo, String> {
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    let panels_scan = panels::scan_system_panels();
    let pythons = diagnostics::discover_python_interpreters();
    Ok(diagnostics::collect_environment_info(
        &config_dir,
        &packages_dir,
        panels_scan.panels.len(),
        pythons.len(),
    ))
}

#[tauri::command]
pub fn export_diagnostic_report(
    app: AppHandle,
    write_file: bool,
) -> Result<DiagnosticReportResult, String> {
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    let local_data_dir = resolve_local_data_dir(&app).ok();
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    let dev = device::read_machine_guid_identity();
    let panels_scan = panels::scan_system_panels_with_receipts(
        local_data_dir.as_deref(),
        dev.device_binding_hash.as_deref(),
        settings.trusted_public_key_b64.as_deref(),
    );
    let diag = diagnostics::run_read_only_diagnostics_with_context(
        settings.cep_debug_mode,
        settings.active_python_path.as_deref(),
        &settings.stt_models_dir,
        local_data_dir.as_deref(),
        dev.device_binding_hash.as_deref(),
        settings.trusted_public_key_b64.as_deref(),
    );
    let perm = permissions::inspect_permissions_snapshot(&config_dir, &packages_dir);
    let installed_pkgs = addons::list_installed_packages(&packages_dir);
    let env_info = diagnostics::collect_environment_info(
        &config_dir,
        &packages_dir,
        panels_scan.panels.len(),
        diag.interpreters.len(),
    );
    let content = diagnostics::build_diagnostic_report_text(
        &env_info,
        &diag,
        &perm,
        &panels_scan,
        &installed_pkgs,
        &settings.stt_models_dir,
    );

    if write_file {
        let written = diagnostics::write_diagnostic_report(&config_dir, None, &content)?;
        emit_log(
            &app,
            "info",
            format!("Exported diagnostic report to {}", written.path),
        );
        Ok(written)
    } else {
        Ok(DiagnosticReportResult {
            path: String::new(),
            size_bytes: content.len(),
            content,
        })
    }
}

#[tauri::command]
pub fn set_active_python(
    app: AppHandle,
    executable: Option<String>,
) -> Result<StorageInfo, String> {
    let dir = resolve_config_dir(&app)?;
    let res = match executable.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => select_python_interpreter_core(&dir, raw, None).map_err(|e| e.to_string())?,
        None => clear_selected_python_interpreter_core(&dir, None).map_err(|e| e.to_string())?,
    };
    emit_log(
        &app,
        "info",
        format!(
            "Updated active_python_path in settings.json: {}",
            res.selected_executable.as_deref().unwrap_or("System Default")
        ),
    );
    Ok(res.settings_info)
}

// ---------------------------------------------------------------------------
// Step 4: Controlled Python Management IPC Commands & Testable Core Functions
// ---------------------------------------------------------------------------

pub(crate) fn discover_python_interpreters_core(
    config_dir: &Path,
) -> Result<PythonInterpreterDiscoveryView, PythonCommandError> {
    let (settings, _, _) = storage::load_or_default(config_dir).map_err(PythonCommandError::from)?;
    let report = python_manager::discover_python_interpreters_detailed();

    let (selected_valid, selected_err) = match settings
        .active_python_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(selected) => {
            match python_manager::probe_validated_interpreter(
                selected,
                false,
                vec!["settings_selected".to_string()],
            ) {
                Ok(info) if info.supported_python && !info.is_embedded_pth => (Some(true), None),
                Ok(info) => (
                    Some(false),
                    Some(format!(
                        "Selected interpreter ({}) is {} for managed environments.",
                        info.version, info.compatibility_status
                    )),
                ),
                Err(err) => (Some(false), Some(err)),
            }
        }
        None => (None, None),
    };

    Ok(PythonInterpreterDiscoveryView {
        selected_executable: settings.active_python_path,
        selected_interpreter_valid: selected_valid,
        selected_interpreter_error: selected_err,
        interpreters: report.interpreters,
        rejected_candidates: report.rejected_candidates,
    })
}

pub(crate) fn select_python_interpreter_core(
    config_dir: &Path,
    executable: &str,
    managed_root: Option<&Path>,
) -> Result<PythonInterpreterSelectionResult, PythonCommandError> {
    let trimmed = executable.trim();
    if trimmed.is_empty() {
        return Err(PythonCommandError::new(
            "invalid_input",
            "Interpreter executable path cannot be empty (use clear command to reset).",
            true,
            None,
        ));
    }

    let canon = python_manager::validate_python_candidate_path(trimmed)
        .map_err(PythonCommandError::from)?;
    let canon_str = canon.to_string_lossy().to_string();

    let probed = python_manager::probe_validated_interpreter(
        &canon_str,
        false,
        vec!["user_selected".to_string()],
    )
    .map_err(PythonCommandError::from)?;

    if !probed.supported_python || probed.is_embedded_pth || probed.is_venv {
        return Err(PythonCommandError::new(
            "incompatible_interpreter",
            format!(
                "Selected Python interpreter ({}) cannot serve as a managed base runtime (status={}).",
                probed.version, probed.compatibility_status
            ),
            true,
            Some("Choose a standard Python 3.9+ 64-bit base installation.".to_string()),
        ));
    }

    let discovered = python_manager::discover_python_interpreters_detailed();
    if !discovered
        .interpreters
        .iter()
        .any(|i| i.executable.eq_ignore_ascii_case(&canon_str))
    {
        return Err(PythonCommandError::new(
            "invalid_input",
            "Selected Python executable is not among verified local Python 3 interpreters.",
            true,
            Some("Run interpreter discovery and select a verified local installation.".to_string()),
        ));
    }

    let (mut settings, _, _) =
        storage::load_or_default(config_dir).map_err(PythonCommandError::from)?;
    let prev = settings.active_python_path.clone();
    settings.active_python_path = Some(canon_str.clone());
    let validated = storage::validate_app_settings(&settings, prev.as_deref())
        .map_err(PythonCommandError::from)?;
    let path = storage::write_settings(config_dir, &validated).map_err(PythonCommandError::from)?;

    let env_count = match managed_root {
        Some(r) => python_environment::list_environments_in_root(r)
            .map(|v| v.len())
            .unwrap_or(0),
        None => python_environment::list_environments()
            .map(|v| v.len())
            .unwrap_or(0),
    };

    Ok(PythonInterpreterSelectionResult {
        selected_executable: validated.active_python_path.clone(),
        interpreter: Some(probed),
        settings_info: StorageInfo {
            settings_path: path.to_string_lossy().to_string(),
            persisted_on_disk: true,
            settings: validated,
        },
        preserved_environments_count: env_count,
    })
}

pub(crate) fn clear_selected_python_interpreter_core(
    config_dir: &Path,
    managed_root: Option<&Path>,
) -> Result<PythonInterpreterSelectionResult, PythonCommandError> {
    let (mut settings, _, _) =
        storage::load_or_default(config_dir).map_err(PythonCommandError::from)?;
    let prev = settings.active_python_path.clone();
    settings.active_python_path = None;
    let validated = storage::validate_app_settings(&settings, prev.as_deref())
        .map_err(PythonCommandError::from)?;
    let path = storage::write_settings(config_dir, &validated).map_err(PythonCommandError::from)?;

    let env_count = match managed_root {
        Some(r) => python_environment::list_environments_in_root(r)
            .map(|v| v.len())
            .unwrap_or(0),
        None => python_environment::list_environments()
            .map(|v| v.len())
            .unwrap_or(0),
    };

    Ok(PythonInterpreterSelectionResult {
        selected_executable: None,
        interpreter: None,
        settings_info: StorageInfo {
            settings_path: path.to_string_lossy().to_string(),
            persisted_on_disk: true,
            settings: validated,
        },
        preserved_environments_count: env_count,
    })
}

pub(crate) fn get_python_interpreter_details_core(
    executable: &str,
) -> Result<ManagedPythonInterpreter, PythonCommandError> {
    let trimmed = executable.trim();
    if trimmed.is_empty() {
        return Err(PythonCommandError::new(
            "invalid_input",
            "Interpreter executable path cannot be empty.",
            true,
            None,
        ));
    }
    python_manager::probe_validated_interpreter(
        trimmed,
        false,
        vec!["detail_probe".to_string()],
    )
    .map_err(PythonCommandError::from)
}

pub(crate) fn list_managed_python_environments_core(
    managed_root: Option<&Path>,
) -> Result<Vec<ManagedPythonEnvironmentSummary>, PythonCommandError> {
    let items = match managed_root {
        Some(r) => python_environment::list_environments_in_root(r),
        None => python_environment::list_environments(),
    }
    .map_err(PythonCommandError::from)?;

    Ok(items
        .into_iter()
        .map(ManagedPythonEnvironmentSummary::from)
        .collect())
}

pub(crate) fn inspect_managed_python_environment_core(
    managed_root: Option<&Path>,
    env_id: &str,
) -> Result<ManagedPythonEnvironmentSummary, PythonCommandError> {
    let valid_id =
        python_environment::validate_environment_id(env_id).map_err(PythonCommandError::from)?;
    let insp = match managed_root {
        Some(r) => python_environment::inspect_environment_in_root(r, &valid_id),
        None => python_environment::inspect_environment(&valid_id),
    }
    .map_err(PythonCommandError::from)?;

    Ok(ManagedPythonEnvironmentSummary::from(insp))
}

pub(crate) fn create_managed_python_environment_core(
    managed_root: Option<&Path>,
    base_interpreter_path: &str,
    purpose_label: Option<&str>,
) -> Result<CreateEnvironmentResult, PythonCommandError> {
    let trimmed_base = base_interpreter_path.trim();
    if trimmed_base.is_empty() {
        return Err(PythonCommandError::new(
            "invalid_input",
            "Base interpreter path cannot be empty.",
            true,
            None,
        ));
    }
    let _ = python_manager::validate_python_candidate_path(trimmed_base)
        .map_err(PythonCommandError::from)?;

    match managed_root {
        Some(r) => python_environment::create_environment_from_path_in_root(
            r,
            trimmed_base,
            purpose_label,
        ),
        None => python_environment::create_environment_from_path(trimmed_base, purpose_label),
    }
    .map_err(PythonCommandError::from)
}

pub(crate) fn repair_managed_python_environment_core(
    managed_root: Option<&Path>,
    env_id: &str,
    override_base_interpreter_path: Option<&str>,
    confirmed: bool,
) -> Result<RepairEnvironmentResult, PythonCommandError> {
    if !confirmed {
        return Err(PythonCommandError::new(
            "confirmation_required",
            "Explicit confirmation is required before repairing and replacing a managed Python environment.",
            true,
            Some("Confirm the staged repair action and retry.".to_string()),
        ));
    }
    let valid_id =
        python_environment::validate_environment_id(env_id).map_err(PythonCommandError::from)?;
    if let Some(raw_override) = override_base_interpreter_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        python_manager::validate_python_candidate_path(raw_override)
            .map_err(PythonCommandError::from)?;
    }

    match managed_root {
        Some(r) => python_environment::prepare_repair_environment_in_root(
            r,
            &valid_id,
            override_base_interpreter_path,
        ),
        None => python_environment::prepare_repair_environment(
            &valid_id,
            override_base_interpreter_path,
        ),
    }
    .map_err(PythonCommandError::from)
}

pub(crate) fn remove_managed_python_environment_core(
    managed_root: Option<&Path>,
    env_id: &str,
    confirmed: bool,
) -> Result<RemoveEnvironmentResult, PythonCommandError> {
    if !confirmed {
        return Err(PythonCommandError::new(
            "confirmation_required",
            "Explicit confirmation is required before removing a managed Python environment.",
            true,
            Some("Confirm environment removal explicitly before retrying.".to_string()),
        ));
    }
    let valid_id =
        python_environment::validate_environment_id(env_id).map_err(PythonCommandError::from)?;

    match managed_root {
        Some(r) => python_environment::remove_environment_in_root(r, &valid_id, confirmed),
        None => python_environment::remove_environment(&valid_id, confirmed),
    }
    .map_err(PythonCommandError::from)
}

pub(crate) fn get_python_packages_status_core(
    managed_root: Option<&Path>,
    env_id: &str,
) -> Result<EnvironmentPackagesOverview, PythonCommandError> {
    let valid_id =
        python_environment::validate_environment_id(env_id).map_err(PythonCommandError::from)?;
    match managed_root {
        Some(r) => python_packages::list_environment_packages_in_root(r, &valid_id),
        None => python_packages::list_environment_packages(&valid_id),
    }
    .map_err(PythonCommandError::from)
}

pub(crate) fn verify_python_environment_packages_core(
    managed_root: Option<&Path>,
    env_id: &str,
) -> Result<EnvironmentPackagesOverview, PythonCommandError> {
    let valid_id =
        python_environment::validate_environment_id(env_id).map_err(PythonCommandError::from)?;
    match managed_root {
        Some(r) => python_packages::verify_environment_packages_in_root(r, &valid_id),
        None => python_packages::verify_environment_packages(&valid_id),
    }
    .map_err(PythonCommandError::from)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn install_python_feature_module_core<FP, FL>(
    managed_root: Option<&Path>,
    registry: &PythonOperationRegistry,
    env_id: &str,
    module_id: &str,
    operation_id: Option<&str>,
    emit_prog: FP,
    emit_log_fn: FL,
) -> Result<(String, PackageOperationResult), PythonCommandError>
where
    FP: FnMut(BackendProgressEvent),
    FL: FnMut(&str, &str),
{
    let valid_id =
        python_environment::validate_environment_id(env_id).map_err(PythonCommandError::from)?;
    let spec = python_packages::resolve_allowlisted_module(module_id)
        .map_err(PythonCommandError::from)?;
    let (op_id, cancel_flag, _guard) =
        registry.register_operation("py-pkg-install", operation_id)?;
    let out = run_registered_package_install_module(
        managed_root,
        &valid_id,
        spec.id,
        &op_id,
        &cancel_flag,
        emit_prog,
        emit_log_fn,
    )?;
    Ok((op_id, out))
}

#[allow(clippy::too_many_arguments)]
fn run_registered_package_install_module<FP, FL>(
    managed_root: Option<&Path>,
    valid_id: &str,
    spec_id: &str,
    op_id: &str,
    cancel_flag: &AtomicBool,
    emit_prog: FP,
    mut emit_log_fn: FL,
) -> Result<PackageOperationResult, PythonCommandError>
where
    FP: FnMut(BackendProgressEvent),
    FL: FnMut(&str, &str),
{
    let mut prog_bridge =
        MonotonicProgressBridge::new(op_id.to_string(), valid_id.to_string(), emit_prog);
    let mut prog_cb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>, done: bool| {
        prog_bridge.on_progress(stage, pct, got, total, done);
    };
    let mut log_cb = |lvl: &str, msg: &str| {
        emit_log_fn(lvl, &python_packages::sanitize_pip_log_line(msg));
    };

    let res = match managed_root {
        Some(r) => python_packages::install_module_in_root(
            r,
            valid_id,
            spec_id,
            Some(cancel_flag),
            Some(&mut prog_cb),
            Some(&mut log_cb),
        ),
        None => python_packages::install_module(
            valid_id,
            spec_id,
            Some(cancel_flag),
            Some(&mut prog_cb),
            Some(&mut log_cb),
        ),
    };

    match res {
        Ok(ok) => {
            prog_bridge.ensure_done("Package installation finished");
            Ok(ok)
        }
        Err(err) => {
            prog_bridge.ensure_done("Package installation rejected");
            Err(PythonCommandError::from_backend_error(err))
        }
    }
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn install_python_feature_group_core<FP, FL>(
    managed_root: Option<&Path>,
    registry: &PythonOperationRegistry,
    env_id: &str,
    group_id: &str,
    operation_id: Option<&str>,
    emit_prog: FP,
    emit_log_fn: FL,
) -> Result<(String, PackageOperationResult), PythonCommandError>
where
    FP: FnMut(BackendProgressEvent),
    FL: FnMut(&str, &str),
{
    let valid_id =
        python_environment::validate_environment_id(env_id).map_err(PythonCommandError::from)?;
    let grp =
        python_packages::resolve_allowlisted_group(group_id).map_err(PythonCommandError::from)?;
    let (op_id, cancel_flag, _guard) =
        registry.register_operation("py-grp-install", operation_id)?;
    let out = run_registered_package_install_group(
        managed_root,
        &valid_id,
        grp.id,
        &op_id,
        &cancel_flag,
        emit_prog,
        emit_log_fn,
    )?;
    Ok((op_id, out))
}

#[allow(clippy::too_many_arguments)]
fn run_registered_package_install_group<FP, FL>(
    managed_root: Option<&Path>,
    valid_id: &str,
    group_id: &str,
    op_id: &str,
    cancel_flag: &AtomicBool,
    emit_prog: FP,
    mut emit_log_fn: FL,
) -> Result<PackageOperationResult, PythonCommandError>
where
    FP: FnMut(BackendProgressEvent),
    FL: FnMut(&str, &str),
{
    let mut prog_bridge =
        MonotonicProgressBridge::new(op_id.to_string(), valid_id.to_string(), emit_prog);
    let mut prog_cb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>, done: bool| {
        prog_bridge.on_progress(stage, pct, got, total, done);
    };
    let mut log_cb = |lvl: &str, msg: &str| {
        emit_log_fn(lvl, &python_packages::sanitize_pip_log_line(msg));
    };

    let res = match managed_root {
        Some(r) => python_packages::install_group_in_root(
            r,
            valid_id,
            group_id,
            Some(cancel_flag),
            Some(&mut prog_cb),
            Some(&mut log_cb),
        ),
        None => python_packages::install_group(
            valid_id,
            group_id,
            Some(cancel_flag),
            Some(&mut prog_cb),
            Some(&mut log_cb),
        ),
    };

    match res {
        Ok(ok) => {
            prog_bridge.ensure_done("Feature group installation finished");
            Ok(ok)
        }
        Err(err) => {
            prog_bridge.ensure_done("Feature group installation rejected");
            Err(PythonCommandError::from_backend_error(err))
        }
    }
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn uninstall_python_feature_module_core<FP, FL>(
    managed_root: Option<&Path>,
    registry: &PythonOperationRegistry,
    env_id: &str,
    module_id: &str,
    operation_id: Option<&str>,
    emit_prog: FP,
    emit_log_fn: FL,
) -> Result<(String, PackageOperationResult), PythonCommandError>
where
    FP: FnMut(BackendProgressEvent),
    FL: FnMut(&str, &str),
{
    let valid_id =
        python_environment::validate_environment_id(env_id).map_err(PythonCommandError::from)?;
    let spec = python_packages::resolve_allowlisted_module(module_id)
        .map_err(PythonCommandError::from)?;
    let (op_id, cancel_flag, _guard) =
        registry.register_operation("py-pkg-uninstall", operation_id)?;
    let out = run_registered_package_uninstall_module(
        managed_root,
        &valid_id,
        spec.id,
        &op_id,
        &cancel_flag,
        emit_prog,
        emit_log_fn,
    )?;
    Ok((op_id, out))
}

#[allow(clippy::too_many_arguments)]
fn run_registered_package_uninstall_module<FP, FL>(
    managed_root: Option<&Path>,
    valid_id: &str,
    spec_id: &str,
    op_id: &str,
    cancel_flag: &AtomicBool,
    emit_prog: FP,
    mut emit_log_fn: FL,
) -> Result<PackageOperationResult, PythonCommandError>
where
    FP: FnMut(BackendProgressEvent),
    FL: FnMut(&str, &str),
{
    let mut prog_bridge =
        MonotonicProgressBridge::new(op_id.to_string(), valid_id.to_string(), emit_prog);
    let mut prog_cb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>, done: bool| {
        prog_bridge.on_progress(stage, pct, got, total, done);
    };
    let mut log_cb = |lvl: &str, msg: &str| {
        emit_log_fn(lvl, &python_packages::sanitize_pip_log_line(msg));
    };

    let res = match managed_root {
        Some(r) => python_packages::uninstall_module_in_root(
            r,
            valid_id,
            spec_id,
            Some(cancel_flag),
            Some(&mut prog_cb),
            Some(&mut log_cb),
        ),
        None => python_packages::uninstall_module(
            valid_id,
            spec_id,
            Some(cancel_flag),
            Some(&mut prog_cb),
            Some(&mut log_cb),
        ),
    };

    match res {
        Ok(ok) => {
            prog_bridge.ensure_done("Package uninstall finished");
            Ok(ok)
        }
        Err(err) => {
            prog_bridge.ensure_done("Package uninstall rejected");
            Err(PythonCommandError::from_backend_error(err))
        }
    }
}

#[tauri::command]
pub async fn discover_python_interpreters(
    app: AppHandle,
) -> Result<PythonInterpreterDiscoveryView, PythonCommandError> {
    let config_dir = resolve_config_dir(&app).map_err(PythonCommandError::from)?;
    tauri::async_runtime::spawn_blocking(move || discover_python_interpreters_core(&config_dir))
        .await
        .map_err(|e| {
            PythonCommandError::new(
                "internal_error",
                format!("Python discovery task failed: {}", e),
                true,
                None,
            )
        })?
}

#[tauri::command]
pub async fn select_python_interpreter(
    app: AppHandle,
    executable: String,
) -> Result<PythonInterpreterSelectionResult, PythonCommandError> {
    let config_dir = resolve_config_dir(&app).map_err(PythonCommandError::from)?;
    let res = tauri::async_runtime::spawn_blocking(move || {
        select_python_interpreter_core(&config_dir, &executable, None)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Interpreter selection task failed: {}", e),
            true,
            None,
        )
    })??;
    emit_log(
        &app,
        "info",
        format!(
            "Selected verified Python interpreter ({})",
            res.interpreter
                .as_ref()
                .map(|i| i.version.as_str())
                .unwrap_or("unknown")
        ),
    );
    Ok(res)
}

#[tauri::command]
pub async fn clear_selected_python_interpreter(
    app: AppHandle,
) -> Result<PythonInterpreterSelectionResult, PythonCommandError> {
    let config_dir = resolve_config_dir(&app).map_err(PythonCommandError::from)?;
    let res = tauri::async_runtime::spawn_blocking(move || {
        clear_selected_python_interpreter_core(&config_dir, None)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Clear interpreter task failed: {}", e),
            true,
            None,
        )
    })??;
    emit_log(
        &app,
        "info",
        format!(
            "Cleared active Python interpreter selection ({} managed environment(s) preserved)",
            res.preserved_environments_count
        ),
    );
    Ok(res)
}

#[tauri::command]
pub async fn get_python_interpreter_details(
    executable: String,
) -> Result<ManagedPythonInterpreter, PythonCommandError> {
    tauri::async_runtime::spawn_blocking(move || get_python_interpreter_details_core(&executable))
        .await
        .map_err(|e| {
            PythonCommandError::new(
                "internal_error",
                format!("Interpreter detail probe task failed: {}", e),
                true,
                None,
            )
        })?
}

#[tauri::command]
pub async fn list_managed_python_environments(
) -> Result<Vec<ManagedPythonEnvironmentSummary>, PythonCommandError> {
    tauri::async_runtime::spawn_blocking(move || list_managed_python_environments_core(None))
        .await
        .map_err(|e| {
            PythonCommandError::new(
                "internal_error",
                format!("Environment listing task failed: {}", e),
                true,
                None,
            )
        })?
}

#[tauri::command]
pub async fn inspect_managed_python_environment(
    env_id: String,
) -> Result<ManagedPythonEnvironmentSummary, PythonCommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        inspect_managed_python_environment_core(None, &env_id)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Environment inspection task failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn create_managed_python_environment(
    app: AppHandle,
    base_interpreter_path: String,
    purpose_label: Option<String>,
) -> Result<CreateEnvironmentResult, PythonCommandError> {
    let op_id = format!(
        "py-env-create-{}",
        purpose_label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("default")
    );
    emit_progress(
        &app,
        &op_id,
        Some("python-env"),
        "Creating managed Python virtual environment...",
        15,
        None,
        None,
        false,
    );
    let res = tauri::async_runtime::spawn_blocking(move || {
        create_managed_python_environment_core(
            None,
            &base_interpreter_path,
            purpose_label.as_deref(),
        )
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Environment creation task failed: {}", e),
            true,
            None,
        )
    })?;

    match res {
        Ok(created) => {
            emit_progress(
                &app,
                &op_id,
                Some(&created.env_id),
                "Managed Python environment created and verified",
                100,
                None,
                None,
                true,
            );
            emit_log(
                &app,
                "info",
                format!(
                    "Created managed Python environment '{}' (Python {})",
                    created.env_id, created.receipt.base_python_version
                ),
            );
            Ok(created)
        }
        Err(err) => {
            emit_progress(
                &app,
                &op_id,
                Some("python-env"),
                "Managed Python environment creation failed",
                100,
                None,
                None,
                true,
            );
            emit_log(&app, "warn", format!("Environment creation rejected: {}", err));
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn repair_managed_python_environment(
    app: AppHandle,
    env_id: String,
    override_base_interpreter_path: Option<String>,
    confirmed: bool,
) -> Result<RepairEnvironmentResult, PythonCommandError> {
    if !confirmed {
        return Err(PythonCommandError::new(
            "confirmation_required",
            "Explicit confirmation is required before repairing and replacing a managed Python environment.",
            true,
            Some("Confirm the staged repair action and retry.".to_string()),
        ));
    }
    let op_id = format!("py-env-repair-{}", env_id.trim());
    emit_progress(
        &app,
        &op_id,
        Some(env_id.trim()),
        "Staging replacement Python virtual environment...",
        25,
        None,
        None,
        false,
    );
    let env_for_worker = env_id.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        repair_managed_python_environment_core(
            None,
            &env_for_worker,
            override_base_interpreter_path.as_deref(),
            confirmed,
        )
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Environment repair task failed: {}", e),
            true,
            None,
        )
    })?;

    match res {
        Ok(repaired) => {
            emit_progress(
                &app,
                &op_id,
                Some(&repaired.env_id),
                "Managed Python environment repaired and verified",
                100,
                None,
                None,
                true,
            );
            emit_log(
                &app,
                "info",
                format!("Repaired managed Python environment '{}'", repaired.env_id),
            );
            Ok(repaired)
        }
        Err(err) => {
            emit_progress(
                &app,
                &op_id,
                Some(env_id.trim()),
                "Managed Python environment repair failed",
                100,
                None,
                None,
                true,
            );
            emit_log(&app, "warn", format!("Environment repair failed: {}", err));
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn remove_managed_python_environment(
    app: AppHandle,
    env_id: String,
    confirmed: bool,
) -> Result<RemoveEnvironmentResult, PythonCommandError> {
    if !confirmed {
        return Err(PythonCommandError::new(
            "confirmation_required",
            "Explicit confirmation is required before removing a managed Python environment.",
            true,
            Some("Confirm environment removal explicitly before retrying.".to_string()),
        ));
    }
    let res = tauri::async_runtime::spawn_blocking(move || {
        remove_managed_python_environment_core(None, &env_id, confirmed)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Environment removal task failed: {}", e),
            true,
            None,
        )
    })??;
    emit_log(
        &app,
        "info",
        format!("Removed managed Python environment '{}'", res.env_id),
    );
    Ok(res)
}

#[tauri::command]
pub async fn get_python_packages_status(
    env_id: String,
) -> Result<EnvironmentPackagesOverview, PythonCommandError> {
    tauri::async_runtime::spawn_blocking(move || get_python_packages_status_core(None, &env_id))
        .await
        .map_err(|e| {
            PythonCommandError::new(
                "internal_error",
                format!("Package status inspection task failed: {}", e),
                true,
                None,
            )
        })?
}

#[tauri::command]
pub async fn verify_python_environment_packages(
    app: AppHandle,
    env_id: String,
) -> Result<EnvironmentPackagesOverview, PythonCommandError> {
    let res = tauri::async_runtime::spawn_blocking(move || {
        verify_python_environment_packages_core(None, &env_id)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Package verification task failed: {}", e),
            true,
            None,
        )
    })??;
    emit_log(
        &app,
        "info",
        format!(
            "Verified environment '{}' (env_healthy={}, package_health={:?})",
            res.env_id, res.environment_healthy, res.package_health
        ),
    );
    Ok(res)
}

#[tauri::command]
pub async fn install_python_feature_module(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    env_id: String,
    module_id: String,
    operation_id: Option<String>,
) -> Result<PackageOperationResult, PythonCommandError> {
    let valid_id =
        python_environment::validate_environment_id(&env_id).map_err(PythonCommandError::from)?;
    let spec = python_packages::resolve_allowlisted_module(&module_id)
        .map_err(PythonCommandError::from)?;
    let (op_id, cancel_flag, guard) =
        op_registry.register_operation("py-pkg-install", operation_id.as_deref())?;

    let app_prog = app.clone();
    let app_log = app.clone();
    let op_id_for_worker = op_id.clone();

    let res = tauri::async_runtime::spawn_blocking(move || {
        let _keep_guard = guard;
        run_registered_package_install_module(
            None,
            &valid_id,
            spec.id,
            &op_id_for_worker,
            &cancel_flag,
            |ev| {
                let _ = app_prog.emit("pm-progress", ev);
            },
            |lvl, msg| emit_log(&app_log, lvl, msg),
        )
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Package install task failed: {}", e),
            true,
            None,
        )
    })??;

    emit_log(
        &app,
        if res.all_succeeded { "info" } else { "warn" },
        format!(
            "Package operation '{}' ({}) finished: {:?}",
            op_id, res.operation, res.outcome
        ),
    );
    Ok(res)
}

#[tauri::command]
pub async fn install_python_feature_group(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    env_id: String,
    group_id: String,
    operation_id: Option<String>,
) -> Result<PackageOperationResult, PythonCommandError> {
    let valid_id =
        python_environment::validate_environment_id(&env_id).map_err(PythonCommandError::from)?;
    let grp = python_packages::resolve_allowlisted_group(&group_id)
        .map_err(PythonCommandError::from)?;
    let (op_id, cancel_flag, guard) =
        op_registry.register_operation("py-grp-install", operation_id.as_deref())?;

    let app_prog = app.clone();
    let app_log = app.clone();
    let op_id_for_worker = op_id.clone();

    let res = tauri::async_runtime::spawn_blocking(move || {
        let _keep_guard = guard;
        run_registered_package_install_group(
            None,
            &valid_id,
            grp.id,
            &op_id_for_worker,
            &cancel_flag,
            |ev| {
                let _ = app_prog.emit("pm-progress", ev);
            },
            |lvl, msg| emit_log(&app_log, lvl, msg),
        )
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Feature group install task failed: {}", e),
            true,
            None,
        )
    })??;

    emit_log(
        &app,
        if res.all_succeeded { "info" } else { "warn" },
        format!(
            "Group operation '{}' ({}) finished: {:?}",
            op_id,
            res.group_id.as_deref().unwrap_or(""),
            res.outcome
        ),
    );
    Ok(res)
}

#[tauri::command]
pub async fn uninstall_python_feature_module(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    env_id: String,
    module_id: String,
    operation_id: Option<String>,
) -> Result<PackageOperationResult, PythonCommandError> {
    let valid_id =
        python_environment::validate_environment_id(&env_id).map_err(PythonCommandError::from)?;
    let spec = python_packages::resolve_allowlisted_module(&module_id)
        .map_err(PythonCommandError::from)?;
    let (op_id, cancel_flag, guard) =
        op_registry.register_operation("py-pkg-uninstall", operation_id.as_deref())?;

    let app_prog = app.clone();
    let app_log = app.clone();
    let op_id_for_worker = op_id.clone();

    let res = tauri::async_runtime::spawn_blocking(move || {
        let _keep_guard = guard;
        run_registered_package_uninstall_module(
            None,
            &valid_id,
            spec.id,
            &op_id_for_worker,
            &cancel_flag,
            |ev| {
                let _ = app_prog.emit("pm-progress", ev);
            },
            |lvl, msg| emit_log(&app_log, lvl, msg),
        )
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Package uninstall task failed: {}", e),
            true,
            None,
        )
    })??;

    emit_log(
        &app,
        if res.all_succeeded { "info" } else { "warn" },
        format!("Uninstall operation '{}' finished: {:?}", op_id, res.outcome),
    );
    Ok(res)
}

#[tauri::command]
pub fn cancel_python_package_operation(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    operation_id: String,
) -> Result<CancelPythonOperationResult, PythonCommandError> {
    let res = op_registry.cancel_operation(&operation_id)?;
    emit_log(&app, "info", res.message.clone());
    Ok(res)
}

// =========================================================================
// Milestone 5 Step 4: Secure Model Management Tauri IPC
// =========================================================================

fn model_target_lock_key(model_id: &str) -> String {
    format!("model::{}", model_id)
}

fn model_backend_error_to_command_error(raw: String) -> PythonCommandError {
    let sanitized = model_manager::sanitize_model_log_text(&raw);
    let lower = sanitized.to_ascii_lowercase();
    if lower.contains("confirmation is required") || lower.contains("explicit confirmation") {
        return PythonCommandError::new(
            "confirmation_required",
            sanitized,
            true,
            Some("Confirm the requested model action explicitly before retrying.".to_string()),
        );
    }
    if lower.contains("unknown model identifier")
        || lower.contains("model identifier")
        || lower.contains("invalid model category")
        || lower.contains("feature identifier")
    {
        return PythonCommandError::new("invalid_input", sanitized, true, None);
    }
    PythonCommandError::from_backend_error(sanitized)
}

fn model_download_error_to_command_error(err: ModelDownloadError) -> PythonCommandError {
    let msg = model_manager::sanitize_model_log_text(&err.message);
    match err.kind {
        ModelDownloadErrorKind::UnresolvedMetadata => PythonCommandError::new(
            "unresolved_metadata",
            msg,
            false,
            Some("Remote download remains disabled until a verified source URL, expected size, and SHA-256 checksum are configured.".to_string()),
        ),
        ModelDownloadErrorKind::ValidationRejected => {
            PythonCommandError::new("invalid_input", msg, true, None)
        }
        ModelDownloadErrorKind::LockContended => PythonCommandError::new(
            "lock_contended",
            msg,
            true,
            Some("Wait for the active operation on this model to finish and retry.".to_string()),
        ),
        ModelDownloadErrorKind::InsufficientDiskSpace => PythonCommandError::new(
            "insufficient_disk_space",
            msg,
            true,
            Some("Free disk space on the Local AppData drive and retry.".to_string()),
        ),
        ModelDownloadErrorKind::RedirectRejected => {
            PythonCommandError::new("redirect_rejected", msg, false, None)
        }
        ModelDownloadErrorKind::HttpError(_) => {
            PythonCommandError::new("download_http_error", msg, true, None)
        }
        ModelDownloadErrorKind::InvalidRangeResponse => {
            PythonCommandError::new("invalid_range_response", msg, true, None)
        }
        ModelDownloadErrorKind::NetworkError => {
            PythonCommandError::new("network_error", msg, true, None)
        }
        ModelDownloadErrorKind::SizeMismatch => {
            PythonCommandError::new("size_mismatch", msg, false, None)
        }
        ModelDownloadErrorKind::IntegrityMismatch => {
            PythonCommandError::new("integrity_mismatch", msg, false, None)
        }
        ModelDownloadErrorKind::Cancelled => {
            PythonCommandError::new("operation_cancelled", msg, true, None)
        }
        ModelDownloadErrorKind::TimedOut => {
            PythonCommandError::new("operation_timed_out", msg, true, None)
        }
        ModelDownloadErrorKind::PromotionFailed => {
            PythonCommandError::new("promotion_failed", msg, true, None)
        }
    }
}

pub(crate) fn list_model_catalog_core(
    category: Option<&str>,
    feature_id: Option<&str>,
) -> Result<Vec<ModelCatalogEntry>, PythonCommandError> {
    let cat_filter = match category.map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            if raw != category.unwrap_or(raw) {
                return Err(PythonCommandError::new(
                    "invalid_input",
                    "Model category must not contain surrounding whitespace.",
                    true,
                    None,
                ));
            }
            Some(ModelCategory::parse(raw).map_err(model_backend_error_to_command_error)?)
        }
        None => None,
    };

    let base_entries: Vec<ModelCatalogEntry> =
        match feature_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw_feat) => {
                if raw_feat != feature_id.unwrap_or(raw_feat) {
                    return Err(PythonCommandError::new(
                        "invalid_input",
                        "Feature identifier must not contain surrounding whitespace.",
                        true,
                        None,
                    ));
                }
                model_manager::list_models_for_feature(raw_feat)
                    .map_err(model_backend_error_to_command_error)?
                    .into_iter()
                    .cloned()
                    .collect()
            }
            None => model_manager::list_model_catalog().to_vec(),
        };

    Ok(match cat_filter {
        Some(cat) => base_entries
            .into_iter()
            .filter(|m| m.category == cat)
            .collect(),
        None => base_entries,
    })
}

pub(crate) fn get_managed_models_dir_info_core(
    managed_root: Option<&Path>,
) -> Result<ManagedModelsDirInfo, PythonCommandError> {
    let root = match managed_root {
        Some(r) => r.to_path_buf(),
        None => model_manager::default_managed_models_root()
            .map_err(model_backend_error_to_command_error)?,
    };
    model_manager::get_managed_models_dir_info_in_root(&root)
        .map_err(model_backend_error_to_command_error)
}

pub(crate) fn scan_managed_models_core(
    managed_root: Option<&Path>,
) -> Result<ManagedModelsScanReport, PythonCommandError> {
    let root = match managed_root {
        Some(r) => r.to_path_buf(),
        None => model_manager::default_managed_models_root()
            .map_err(model_backend_error_to_command_error)?,
    };
    model_manager::scan_managed_models_in_root(&root).map_err(model_backend_error_to_command_error)
}

pub(crate) fn inspect_managed_model_core(
    managed_root: Option<&Path>,
    model_id: &str,
) -> Result<ModelInspectionResult, PythonCommandError> {
    let entry =
        model_manager::lookup_model_entry(model_id).map_err(model_backend_error_to_command_error)?;
    let root = match managed_root {
        Some(r) => r.to_path_buf(),
        None => model_manager::default_managed_models_root()
            .map_err(model_backend_error_to_command_error)?,
    };
    model_manager::inspect_model_in_root(&root, entry.id)
        .map_err(model_backend_error_to_command_error)
}

pub(crate) fn inspect_model_interrupted_staging_core(
    managed_root: Option<&Path>,
    model_id: Option<&str>,
) -> Result<InterruptedModelStagingView, PythonCommandError> {
    if let Some(id) = model_id {
        model_manager::lookup_model_entry(id).map_err(model_backend_error_to_command_error)?;
    }
    let root = match managed_root {
        Some(r) => r.to_path_buf(),
        None => model_manager::default_managed_models_root()
            .map_err(model_backend_error_to_command_error)?,
    };
    model_manager::inspect_interrupted_staging_in_root(&root, model_id)
        .map_err(model_backend_error_to_command_error)
}

#[cfg(test)]
pub(crate) fn delete_managed_model_core(
    managed_root: Option<&Path>,
    registry: &PythonOperationRegistry,
    model_id: &str,
    confirmed: bool,
) -> Result<DeleteModelResult, PythonCommandError> {
    if !confirmed {
        return Err(PythonCommandError::new(
            "confirmation_required",
            "Explicit confirmation is required before deleting a managed AI model.",
            true,
            Some("Confirm deletion of this managed model and retry.".to_string()),
        ));
    }
    let entry =
        model_manager::lookup_model_entry(model_id).map_err(model_backend_error_to_command_error)?;
    let (_op_id, _cancel, _guard) = registry.register_targeted_operation(
        "mdl-del",
        "model_delete",
        &model_target_lock_key(entry.id),
        entry.id,
        None,
    )?;
    let root = match managed_root {
        Some(r) => r.to_path_buf(),
        None => model_manager::default_managed_models_root()
            .map_err(model_backend_error_to_command_error)?,
    };
    model_manager::delete_managed_model_in_root(&root, entry.id, confirmed)
        .map_err(model_backend_error_to_command_error)
}

#[cfg(test)]
pub(crate) fn cleanup_interrupted_model_staging_core(
    managed_root: Option<&Path>,
    registry: &PythonOperationRegistry,
    model_id: &str,
    confirmed: bool,
) -> Result<CleanupStagingResult, PythonCommandError> {
    if !confirmed {
        return Err(PythonCommandError::new(
            "confirmation_required",
            "Explicit confirmation is required before discarding interrupted model staging data.",
            true,
            Some("Confirm cleanup of interrupted staging files and retry.".to_string()),
        ));
    }
    let entry =
        model_manager::lookup_model_entry(model_id).map_err(model_backend_error_to_command_error)?;
    let (_op_id, _cancel, _guard) = registry.register_targeted_operation(
        "mdl-clean",
        "model_staging_cleanup",
        &model_target_lock_key(entry.id),
        entry.id,
        None,
    )?;
    let root = match managed_root {
        Some(r) => r.to_path_buf(),
        None => model_manager::default_managed_models_root()
            .map_err(model_backend_error_to_command_error)?,
    };
    model_manager::discard_interrupted_staging_in_root(&root, entry.id, confirmed)
        .map_err(model_backend_error_to_command_error)
}

#[allow(clippy::too_many_arguments)]
fn run_registered_model_download<FP, FL>(
    managed_root: Option<&Path>,
    model_id: &str,
    op_id: &str,
    cancel_flag: &AtomicBool,
    replace_existing_confirmed: bool,
    registry_state: Option<&Arc<Mutex<OperationRegistryState>>>,
    mut emit_prog: FP,
    mut emit_log_fn: FL,
) -> Result<ModelDownloadResult, PythonCommandError>
where
    FP: FnMut(BackendProgressEvent),
    FL: FnMut(&str, &str),
{
    let mut prog_bridge = MonotonicProgressBridge::new(op_id.to_string(), model_id.to_string(), |ev| {
        if let Some(st) = registry_state {
            PythonOperationRegistry::update_progress_in_state(st, &ev);
        }
        emit_prog(ev);
    });
    let mut prog_cb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>, done: bool| {
        prog_bridge.on_progress(stage, pct, got, total, done);
    };
    let mut log_cb = |lvl: &str, msg: &str| {
        emit_log_fn(lvl, &model_manager::sanitize_model_log_text(msg));
    };

    let cfg = ModelDownloadConfig {
        replace_existing_confirmed,
        ..Default::default()
    };

    let res = match managed_root {
        Some(r) => model_manager::download_managed_model_in_root(
            r,
            model_id,
            &cfg,
            Some(cancel_flag),
            Some(&mut prog_cb),
            Some(&mut log_cb),
        ),
        None => model_manager::download_managed_model(
            model_id,
            &cfg,
            Some(cancel_flag),
            Some(&mut prog_cb),
            Some(&mut log_cb),
        ),
    };

    match res {
        Ok(ok) => {
            prog_bridge.ensure_done("Download complete");
            Ok(ok)
        }
        Err(err) => {
            let done_stage = match err.kind {
                ModelDownloadErrorKind::Cancelled => "Download cancelled",
                ModelDownloadErrorKind::TimedOut => "Download timed out",
                _ => "Download rejected",
            };
            prog_bridge.ensure_done(done_stage);
            Err(model_download_error_to_command_error(err))
        }
    }
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn download_managed_model_core<FP, FL>(
    managed_root: Option<&Path>,
    registry: &PythonOperationRegistry,
    model_id: &str,
    operation_id: Option<&str>,
    replace_existing_confirmed: bool,
    emit_prog: FP,
    emit_log_fn: FL,
) -> Result<ModelDownloadIpcResult, PythonCommandError>
where
    FP: FnMut(BackendProgressEvent),
    FL: FnMut(&str, &str),
{
    let entry =
        model_manager::lookup_model_entry(model_id).map_err(model_backend_error_to_command_error)?;
    let (op_id, cancel_flag, _guard) = registry.register_targeted_operation(
        "mdl-dl",
        "model_download",
        &model_target_lock_key(entry.id),
        entry.id,
        operation_id,
    )?;
    let state_arc = registry.state_arc();
    let download = run_registered_model_download(
        managed_root,
        entry.id,
        &op_id,
        &cancel_flag,
        replace_existing_confirmed,
        Some(&state_arc),
        emit_prog,
        emit_log_fn,
    )?;
    Ok(ModelDownloadIpcResult {
        operation_id: op_id,
        download,
    })
}

#[tauri::command]
pub async fn list_model_catalog(
    category: Option<String>,
    feature_id: Option<String>,
) -> Result<Vec<ModelCatalogEntry>, PythonCommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        list_model_catalog_core(category.as_deref(), feature_id.as_deref())
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Model catalog listing task failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn get_managed_models_dir_info() -> Result<ManagedModelsDirInfo, PythonCommandError> {
    tauri::async_runtime::spawn_blocking(move || get_managed_models_dir_info_core(None))
        .await
        .map_err(|e| {
            PythonCommandError::new(
                "internal_error",
                format!("Managed models directory inspection task failed: {}", e),
                true,
                None,
            )
        })?
}

#[tauri::command]
pub async fn scan_managed_models() -> Result<ManagedModelsScanReport, PythonCommandError> {
    tauri::async_runtime::spawn_blocking(move || scan_managed_models_core(None))
        .await
        .map_err(|e| {
            PythonCommandError::new(
                "internal_error",
                format!("Managed models scan task failed: {}", e),
                true,
                None,
            )
        })?
}

#[tauri::command]
pub async fn inspect_managed_model(
    model_id: String,
) -> Result<ModelInspectionResult, PythonCommandError> {
    tauri::async_runtime::spawn_blocking(move || inspect_managed_model_core(None, &model_id))
        .await
        .map_err(|e| {
            PythonCommandError::new(
                "internal_error",
                format!("Managed model inspection task failed: {}", e),
                true,
                None,
            )
        })?
}

#[tauri::command]
pub async fn download_managed_model(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    model_id: String,
    operation_id: Option<String>,
    replace_existing_confirmed: Option<bool>,
) -> Result<ModelDownloadIpcResult, PythonCommandError> {
    let entry =
        model_manager::lookup_model_entry(&model_id).map_err(model_backend_error_to_command_error)?;
    let (op_id, cancel_flag, guard) = op_registry.register_targeted_operation(
        "mdl-dl",
        "model_download",
        &model_target_lock_key(entry.id),
        entry.id,
        operation_id.as_deref(),
    )?;

    let app_prog = app.clone();
    let app_log = app.clone();
    let op_id_for_worker = op_id.clone();
    let state_arc = op_registry.state_arc();
    let replace_confirmed = replace_existing_confirmed.unwrap_or(false);

    let download = tauri::async_runtime::spawn_blocking(move || {
        let _keep_guard = guard;
        run_registered_model_download(
            None,
            entry.id,
            &op_id_for_worker,
            &cancel_flag,
            replace_confirmed,
            Some(&state_arc),
            |ev| {
                let _ = app_prog.emit("pm-progress", ev);
            },
            |lvl, msg| emit_log(&app_log, lvl, model_manager::sanitize_model_log_text(msg)),
        )
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Model download task failed: {}", e),
            true,
            None,
        )
    })??;

    emit_log(
        &app,
        "info",
        model_manager::sanitize_model_log_text(&format!(
            "Model download operation '{}' completed for '{}' ({} bytes).",
            op_id, download.model_id, download.total_bytes
        )),
    );

    Ok(ModelDownloadIpcResult {
        operation_id: op_id,
        download,
    })
}

#[tauri::command]
pub fn get_model_operation_status(
    op_registry: State<'_, PythonOperationRegistry>,
    operation_id: String,
) -> Result<ModelOperationStatusView, PythonCommandError> {
    op_registry.get_model_operation_status(&operation_id)
}

#[tauri::command]
pub fn list_active_model_operations(
    op_registry: State<'_, PythonOperationRegistry>,
) -> Result<Vec<ModelOperationStatusView>, PythonCommandError> {
    op_registry.list_active_model_operations()
}

#[tauri::command]
pub fn cancel_model_operation(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    operation_id: String,
) -> Result<CancelPythonOperationResult, PythonCommandError> {
    let res = op_registry.cancel_operation_for_kind(&operation_id, Some("model_download"))?;
    emit_log(
        &app,
        "info",
        model_manager::sanitize_model_log_text(&res.message),
    );
    Ok(res)
}

#[tauri::command]
pub async fn delete_managed_model(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    model_id: String,
    confirmed: bool,
) -> Result<DeleteModelResult, PythonCommandError> {
    if !confirmed {
        return Err(PythonCommandError::new(
            "confirmation_required",
            "Explicit confirmation is required before deleting a managed AI model.",
            true,
            Some("Confirm deletion of this managed model and retry.".to_string()),
        ));
    }
    let entry =
        model_manager::lookup_model_entry(&model_id).map_err(model_backend_error_to_command_error)?;
    let (_op_id, _cancel, guard) = op_registry.register_targeted_operation(
        "mdl-del",
        "model_delete",
        &model_target_lock_key(entry.id),
        entry.id,
        None,
    )?;
    let res = tauri::async_runtime::spawn_blocking(move || {
        let _keep_guard = guard;
        let root = model_manager::default_managed_models_root()
            .map_err(model_backend_error_to_command_error)?;
        model_manager::delete_managed_model_in_root(&root, entry.id, confirmed)
            .map_err(model_backend_error_to_command_error)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Model deletion task failed: {}", e),
            true,
            None,
        )
    })??;
    emit_log(
        &app,
        "info",
        model_manager::sanitize_model_log_text(&res.message),
    );
    Ok(res)
}

#[tauri::command]
pub async fn inspect_model_interrupted_staging(
    model_id: Option<String>,
) -> Result<InterruptedModelStagingView, PythonCommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        inspect_model_interrupted_staging_core(None, model_id.as_deref())
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Interrupted staging inspection task failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn cleanup_interrupted_model_staging(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    model_id: String,
    confirmed: bool,
) -> Result<CleanupStagingResult, PythonCommandError> {
    if !confirmed {
        return Err(PythonCommandError::new(
            "confirmation_required",
            "Explicit confirmation is required before discarding interrupted model staging data.",
            true,
            Some("Confirm cleanup of interrupted staging files and retry.".to_string()),
        ));
    }
    let entry =
        model_manager::lookup_model_entry(&model_id).map_err(model_backend_error_to_command_error)?;
    let (_op_id, _cancel, guard) = op_registry.register_targeted_operation(
        "mdl-clean",
        "model_staging_cleanup",
        &model_target_lock_key(entry.id),
        entry.id,
        None,
    )?;
    let res = tauri::async_runtime::spawn_blocking(move || {
        let _keep_guard = guard;
        let root = model_manager::default_managed_models_root()
            .map_err(model_backend_error_to_command_error)?;
        model_manager::discard_interrupted_staging_in_root(&root, entry.id, confirmed)
            .map_err(model_backend_error_to_command_error)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Interrupted staging cleanup task failed: {}", e),
            true,
            None,
        )
    })??;
    emit_log(
        &app,
        "info",
        model_manager::sanitize_model_log_text(&res.message),
    );
    Ok(res)
}

// =========================================================================
// Phase 4B Milestone 6 (Step 2): Read-only Discovery IPC
// =========================================================================

pub(crate) fn scan_native_plugins_core(
    target_dir: Option<&Path>,
) -> Result<NativePluginsScanReport, PythonCommandError> {
    match target_dir {
        Some(d) => native_plugins::scan_native_plugins_in_dir(d)
            .map_err(model_backend_error_to_command_error),
        None => {
            let dir = native_plugins::default_mediacore_flex_plugins_dir()
                .map_err(model_backend_error_to_command_error)?;
            let state_root = native_plugins::default_managed_native_plugins_state_root()
                .map_err(model_backend_error_to_command_error)?;
            native_plugins::scan_native_plugins_in_roots(&dir, Some(&state_root))
                .map_err(model_backend_error_to_command_error)
        }
    }
}

pub(crate) fn scan_companion_apps_core(
    roots: Option<&[PathBuf]>,
) -> Result<CompanionAppsScanReport, PythonCommandError> {
    match roots {
        Some(r) => companion_apps::scan_companion_apps_in_roots(r)
            .map_err(model_backend_error_to_command_error),
        None => {
            let search_roots = companion_apps::default_windows_app_search_roots();
            let apps_root = companion_apps::default_managed_companion_apps_root()
                .map_err(model_backend_error_to_command_error)?;
            let state_root = companion_apps::default_managed_companion_apps_state_root()
                .map_err(model_backend_error_to_command_error)?;
            companion_apps::scan_companion_apps_in_all_roots(
                &search_roots,
                Some(&apps_root),
                Some(&state_root),
            )
            .map_err(model_backend_error_to_command_error)
        }
    }
}

fn validate_helper_probe_timeout(probe_timeout_ms: Option<u64>) -> Result<Option<u64>, PythonCommandError> {
    if let Some(ms) = probe_timeout_ms {
        if !(helper_binaries::MIN_HELPER_PROBE_TIMEOUT_MS
            ..=helper_binaries::MAX_HELPER_PROBE_TIMEOUT_MS)
            .contains(&ms)
        {
            return Err(PythonCommandError::new(
                "invalid_input",
                format!(
                    "probe_timeout_ms must be between {} and {} ms.",
                    helper_binaries::MIN_HELPER_PROBE_TIMEOUT_MS,
                    helper_binaries::MAX_HELPER_PROBE_TIMEOUT_MS
                ),
                true,
                None,
            ));
        }
    }
    Ok(probe_timeout_ms)
}

pub(crate) fn scan_helper_binaries_core(
    tools_root: Option<&Path>,
    probe_timeout_ms: Option<u64>,
) -> Result<HelperBinariesScanReport, PythonCommandError> {
    let validated_timeout = validate_helper_probe_timeout(probe_timeout_ms)?;
    let root = match tools_root {
        Some(r) => r.to_path_buf(),
        None => helper_binaries::default_managed_tools_root()
            .map_err(model_backend_error_to_command_error)?,
    };
    helper_binaries::scan_helper_binaries_in_root(&root, validated_timeout)
        .map_err(model_backend_error_to_command_error)
}

pub(crate) fn scan_stt_engines_core(
    stt_models_dir: Option<&Path>,
    python_envs_root: Option<&Path>,
) -> Result<SttDiscoveryReport, PythonCommandError> {
    let models_dir = match stt_models_dir {
        Some(p) => p.to_path_buf(),
        None => PathBuf::from(crate::models::default_stt_models_dir()),
    };
    let envs_root = match python_envs_root {
        Some(p) => p.to_path_buf(),
        None => python_environment::default_managed_envs_root()
            .map_err(model_backend_error_to_command_error)?,
    };
    stt_provisioning::scan_stt_engines_readonly(&models_dir, &envs_root)
        .map_err(model_backend_error_to_command_error)
}

#[tauri::command]
pub async fn scan_native_plugins() -> Result<NativePluginsScanReport, PythonCommandError> {
    tauri::async_runtime::spawn_blocking(move || scan_native_plugins_core(None))
        .await
        .map_err(|e| {
            PythonCommandError::new(
                "internal_error",
                format!("Native plug-ins scan task failed: {}", e),
                true,
                None,
            )
        })?
}

#[tauri::command]
pub async fn scan_companion_apps() -> Result<CompanionAppsScanReport, PythonCommandError> {
    tauri::async_runtime::spawn_blocking(move || scan_companion_apps_core(None))
        .await
        .map_err(|e| {
            PythonCommandError::new(
                "internal_error",
                format!("Companion apps scan task failed: {}", e),
                true,
                None,
            )
        })?
}

#[tauri::command]
pub async fn scan_helper_binaries(
    probe_timeout_ms: Option<u64>,
) -> Result<HelperBinariesScanReport, PythonCommandError> {
    let validated_timeout = validate_helper_probe_timeout(probe_timeout_ms)?;
    tauri::async_runtime::spawn_blocking(move || {
        scan_helper_binaries_core(None, validated_timeout)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Helper binaries scan task failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn scan_stt_engines(app: AppHandle) -> Result<SttDiscoveryReport, PythonCommandError> {
    let config_dir = resolve_config_dir(&app).map_err(model_backend_error_to_command_error)?;
    tauri::async_runtime::spawn_blocking(move || {
        let (settings, _, _) =
            storage::load_or_default(&config_dir).map_err(model_backend_error_to_command_error)?;
        scan_stt_engines_core(Some(Path::new(&settings.stt_models_dir)), None)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("STT engines scan task failed: {}", e),
            true,
            None,
        )
    })?
}

// =========================================================================
// Phase 4B Milestone 6 - Step 4C: STT Provisioning IPC Commands
// =========================================================================

fn stt_target_lock_key(engine_id: &str) -> String {
    format!("stt:{}", engine_id)
}

fn stt_error_to_command_error(err: SttProvisioningError) -> PythonCommandError {
    let code = match err.kind {
        SttProvisioningErrorKind::InvalidEngineId
        | SttProvisioningErrorKind::ValidationRejected => "invalid_input",
        SttProvisioningErrorKind::GatedAccessUnavailable => "gated_access_unavailable",
        SttProvisioningErrorKind::DependencyUnverified => "dependency_unverified",
        SttProvisioningErrorKind::UnsupportedComputeBackend => "unsupported_compute_backend",
        SttProvisioningErrorKind::MetadataPending => "metadata_pending",
        SttProvisioningErrorKind::LockContended => "lock_contended",
        SttProvisioningErrorKind::InsufficientDiskSpace => "insufficient_disk_space",
        SttProvisioningErrorKind::EnvironmentError => "environment_error",
        SttProvisioningErrorKind::PackageInstallFailed => "package_install_failed",
        SttProvisioningErrorKind::RunnerFailed => "runner_failed",
        SttProvisioningErrorKind::SizeMismatch => "size_mismatch",
        SttProvisioningErrorKind::IntegrityMismatch => "integrity_mismatch",
        SttProvisioningErrorKind::Cancelled => "operation_cancelled",
        SttProvisioningErrorKind::TimedOut => "operation_timed_out",
        SttProvisioningErrorKind::PromotionFailed => "promotion_failed",
    };
    let hint = match err.kind {
        SttProvisioningErrorKind::GatedAccessUnavailable => Some(
            "Gated Hugging Face engines remain disabled until Windows Credential Manager/DPAPI storage is explicitly approved."
                .to_string(),
        ),
        SttProvisioningErrorKind::DependencyUnverified => Some(
            "All engine package pins must be verified under the CPU-only baseline before installation."
                .to_string(),
        ),
        SttProvisioningErrorKind::MetadataPending => Some(
            "Verified model artifact metadata and SHA-256 hashes are pending; production downloads remain disabled."
                .to_string(),
        ),
        SttProvisioningErrorKind::LockContended => Some(
            "Wait for the active operation on this STT engine to complete and retry.".to_string(),
        ),
        _ => None,
    };
    PythonCommandError::new(
        code,
        stt_provisioning::sanitize_stt_log_text(&err.message),
        true,
        hint,
    )
}

fn resolve_stt_roots(
    stt_root: Option<&Path>,
    envs_root: Option<&Path>,
) -> Result<(PathBuf, PathBuf), PythonCommandError> {
    let stt = match stt_root {
        Some(p) => p.to_path_buf(),
        None => stt_provisioning::default_managed_stt_root().map_err(stt_error_to_command_error)?,
    };
    let envs = match envs_root {
        Some(p) => p.to_path_buf(),
        None => python_environment::default_managed_envs_root()
            .map_err(model_backend_error_to_command_error)?,
    };
    Ok((stt, envs))
}

pub(crate) fn inspect_stt_provisioning_inventory_core(
    stt_root: Option<&Path>,
    envs_root: Option<&Path>,
    active_python_path: Option<&str>,
) -> Result<SttProvisioningInventoryReport, PythonCommandError> {
    let (stt, envs) = resolve_stt_roots(stt_root, envs_root)?;
    stt_provisioning::inspect_stt_provisioning_inventory_in_roots(&stt, &envs, active_python_path)
        .map_err(stt_error_to_command_error)
}

pub(crate) fn inspect_stt_engine_status_core(
    stt_root: Option<&Path>,
    envs_root: Option<&Path>,
    engine_id: &str,
) -> Result<SttEngineProvisioningStatus, PythonCommandError> {
    let spec = stt_provisioning::lookup_stt_engine_spec(engine_id)
        .map_err(stt_error_to_command_error)?;
    let (stt, envs) = resolve_stt_roots(stt_root, envs_root)?;
    stt_provisioning::inspect_stt_engine_status_in_roots(&stt, &envs, spec.id)
        .map_err(stt_error_to_command_error)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn provision_stt_engine_core<FP, FL>(
    stt_root: Option<&Path>,
    envs_root: Option<&Path>,
    registry: &PythonOperationRegistry,
    engine_id: &str,
    operation_id: Option<&str>,
    active_python_path: Option<&str>,
    custom_dep_spec: Option<&stt_provisioning::SttCustomDependencySpec>,
    wheel_source: &SttPipWheelSource<'_>,
    mut emit_prog: FP,
    mut emit_log_fn: FL,
) -> Result<SttProvisionActionResult, PythonCommandError>
where
    FP: FnMut(BackendProgressEvent),
    FL: FnMut(&str, &str),
{
    let spec = stt_provisioning::lookup_stt_engine_spec(engine_id)
        .map_err(stt_error_to_command_error)?;
    let (op_id, cancel_flag, _guard) = registry.register_targeted_operation(
        "stt-prov",
        "stt_operation",
        &stt_target_lock_key(spec.id),
        spec.id,
        operation_id,
    )?;

    let state_arc = registry.state_arc();
    let (stt, envs) = resolve_stt_roots(stt_root, envs_root)?;
    let resolved_interp = active_python_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|p| python_manager::probe_validated_interpreter(p, false, vec!["settings".to_string()]).ok());

    let mut bridge = MonotonicProgressBridge::new(op_id.clone(), spec.id, |ev| {
        PythonOperationRegistry::update_progress_in_state(&state_arc, &ev);
        emit_prog(ev);
    });
    bridge.on_progress(&format!("Checking STT provisioning policy for '{}'...", spec.id), 5, None, None, false);

    let mut prog_cb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>, done: bool| {
        bridge.on_progress(&stt_provisioning::sanitize_stt_log_text(stage), pct, got, total, done);
    };
    let mut log_cb = |lvl: &str, msg: &str| {
        emit_log_fn(lvl, &stt_provisioning::sanitize_stt_log_text(msg));
    };

    let res = stt_provisioning::provision_stt_engine_action_in_roots(
        &stt,
        &envs,
        spec.id,
        &op_id,
        resolved_interp.as_ref(),
        custom_dep_spec,
        wheel_source,
        SttComputeBackend::Cpu,
        Some(&cancel_flag),
        Some(&mut prog_cb),
        Some(&mut log_cb),
    );

    match res {
        Ok(action) => {
            let final_stage = stt_provisioning::sanitize_stt_log_text(&action.message);
            bridge.ensure_done(&final_stage);
            registry.record_stt_outcome(SttOperationStatusView {
                operation_id: op_id.clone(),
                engine_id: spec.id.to_string(),
                operation_kind: "provision".to_string(),
                found: true,
                active: false,
                cancelled: action.outcome == SttActionOutcomeKind::Cancelled,
                stage: Some(final_stage.clone()),
                pct: Some(100),
                got_bytes: None,
                total_bytes: None,
                done: true,
                error: if action.executed { None } else { Some(final_stage) },
            });
            Ok(action)
        }
        Err(err) => {
            let cancelled = err.kind == SttProvisioningErrorKind::Cancelled;
            let cmd_err = stt_error_to_command_error(err);
            bridge.ensure_done(&cmd_err.message);
            registry.record_stt_outcome(SttOperationStatusView {
                operation_id: op_id,
                engine_id: spec.id.to_string(),
                operation_kind: "provision".to_string(),
                found: true,
                active: false,
                cancelled,
                stage: Some(cmd_err.message.clone()),
                pct: Some(100),
                got_bytes: None,
                total_bytes: None,
                done: true,
                error: Some(cmd_err.message.clone()),
            });
            Err(cmd_err)
        }
    }
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn prefetch_stt_engine_core<FP, FL>(
    stt_root: Option<&Path>,
    envs_root: Option<&Path>,
    registry: &PythonOperationRegistry,
    engine_id: &str,
    operation_id: Option<&str>,
    prefetch_metadata: Option<&stt_provisioning::SttPrefetchMetadata>,
    custom_dep_spec: Option<&stt_provisioning::SttCustomDependencySpec>,
    transport: &dyn model_manager::HttpStreamTransport,
    mut emit_prog: FP,
    mut emit_log_fn: FL,
) -> Result<SttPrefetchActionResult, PythonCommandError>
where
    FP: FnMut(BackendProgressEvent),
    FL: FnMut(&str, &str),
{
    let spec = stt_provisioning::lookup_stt_engine_spec(engine_id)
        .map_err(stt_error_to_command_error)?;
    let (op_id, cancel_flag, _guard) = registry.register_targeted_operation(
        "stt-pre",
        "stt_operation",
        &stt_target_lock_key(spec.id),
        spec.id,
        operation_id,
    )?;

    let state_arc = registry.state_arc();
    let (stt, envs) = resolve_stt_roots(stt_root, envs_root)?;
    let mut bridge = MonotonicProgressBridge::new(op_id.clone(), spec.id, |ev| {
        PythonOperationRegistry::update_progress_in_state(&state_arc, &ev);
        emit_prog(ev);
    });
    bridge.on_progress(&format!("Checking STT prefetch eligibility for '{}'...", spec.id), 5, None, None, false);

    let mut prog_cb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>, done: bool| {
        bridge.on_progress(&stt_provisioning::sanitize_stt_log_text(stage), pct, got, total, done);
    };
    let mut log_cb = |lvl: &str, msg: &str| {
        emit_log_fn(lvl, &stt_provisioning::sanitize_stt_log_text(msg));
    };

    let res = stt_provisioning::prefetch_stt_engine_action_in_roots(
        &stt,
        &envs,
        spec.id,
        &op_id,
        prefetch_metadata,
        custom_dep_spec,
        SttComputeBackend::Cpu,
        transport,
        &ModelDownloadConfig::default(),
        Some(&cancel_flag),
        Some(&mut prog_cb),
        Some(&mut log_cb),
    );

    match res {
        Ok(action) => {
            let final_stage = stt_provisioning::sanitize_stt_log_text(&action.message);
            bridge.ensure_done(&final_stage);
            registry.record_stt_outcome(SttOperationStatusView {
                operation_id: op_id.clone(),
                engine_id: spec.id.to_string(),
                operation_kind: "prefetch".to_string(),
                found: true,
                active: false,
                cancelled: action.outcome == SttActionOutcomeKind::Cancelled,
                stage: Some(final_stage.clone()),
                pct: Some(100),
                got_bytes: None,
                total_bytes: None,
                done: true,
                error: if action.executed { None } else { Some(final_stage) },
            });
            Ok(action)
        }
        Err(err) => {
            let cancelled = err.kind == SttProvisioningErrorKind::Cancelled;
            let cmd_err = stt_error_to_command_error(err);
            bridge.ensure_done(&cmd_err.message);
            registry.record_stt_outcome(SttOperationStatusView {
                operation_id: op_id,
                engine_id: spec.id.to_string(),
                operation_kind: "prefetch".to_string(),
                found: true,
                active: false,
                cancelled,
                stage: Some(cmd_err.message.clone()),
                pct: Some(100),
                got_bytes: None,
                total_bytes: None,
                done: true,
                error: Some(cmd_err.message.clone()),
            });
            Err(cmd_err)
        }
    }
}

#[cfg(test)]
pub(crate) fn repair_stt_engine_environment_core(
    envs_root: Option<&Path>,
    registry: &PythonOperationRegistry,
    engine_id: &str,
    confirmed: bool,
    override_base_python: Option<&str>,
    operation_id: Option<&str>,
) -> Result<RepairEnvironmentResult, PythonCommandError> {
    if !confirmed {
        return Err(PythonCommandError::new(
            "confirmation_required",
            "Explicit confirmation is required before repairing an STT Python environment.",
            true,
            Some("Confirm the staged STT environment repair and retry.".to_string()),
        ));
    }
    let spec = stt_provisioning::lookup_stt_engine_spec(engine_id)
        .map_err(stt_error_to_command_error)?;
    let (op_id, _cancel, _guard) = registry.register_targeted_operation(
        "stt-rep",
        "stt_operation",
        &stt_target_lock_key(spec.id),
        spec.id,
        operation_id,
    )?;
    let envs = match envs_root {
        Some(p) => p.to_path_buf(),
        None => python_environment::default_managed_envs_root()
            .map_err(model_backend_error_to_command_error)?,
    };
    let provider = stt_provisioning::DisabledSttCredentialProvider;
    match stt_provisioning::repair_stt_engine_environment_in_root(
        &envs,
        spec.id,
        override_base_python,
        &provider,
    ) {
        Ok(res) => {
            registry.record_stt_outcome(SttOperationStatusView {
                operation_id: op_id,
                engine_id: spec.id.to_string(),
                operation_kind: "repair".to_string(),
                found: true,
                active: false,
                cancelled: false,
                stage: Some(res.message.clone()),
                pct: Some(100),
                got_bytes: None,
                total_bytes: None,
                done: true,
                error: None,
            });
            Ok(res)
        }
        Err(err) => {
            let cmd_err = stt_error_to_command_error(err);
            registry.record_stt_outcome(SttOperationStatusView {
                operation_id: op_id,
                engine_id: spec.id.to_string(),
                operation_kind: "repair".to_string(),
                found: true,
                active: false,
                cancelled: false,
                stage: Some(cmd_err.message.clone()),
                pct: Some(100),
                got_bytes: None,
                total_bytes: None,
                done: true,
                error: Some(cmd_err.message.clone()),
            });
            Err(cmd_err)
        }
    }
}

#[cfg(test)]
pub(crate) fn remove_stt_engine_environment_core(
    stt_root: Option<&Path>,
    envs_root: Option<&Path>,
    registry: &PythonOperationRegistry,
    engine_id: &str,
    confirmed: bool,
    operation_id: Option<&str>,
) -> Result<SttRemoveEngineResult, PythonCommandError> {
    if !confirmed {
        return Err(PythonCommandError::new(
            "confirmation_required",
            "Explicit confirmation is required before removing an STT engine environment.",
            true,
            Some("Confirm removal of this STT environment and retry.".to_string()),
        ));
    }
    let spec = stt_provisioning::lookup_stt_engine_spec(engine_id)
        .map_err(stt_error_to_command_error)?;
    let (op_id, _cancel, _guard) = registry.register_targeted_operation(
        "stt-rem",
        "stt_operation",
        &stt_target_lock_key(spec.id),
        spec.id,
        operation_id,
    )?;
    let (stt, envs) = resolve_stt_roots(stt_root, envs_root)?;
    match stt_provisioning::remove_stt_engine_all_in_roots(&stt, &envs, spec.id, confirmed) {
        Ok(res) => {
            registry.record_stt_outcome(SttOperationStatusView {
                operation_id: op_id,
                engine_id: spec.id.to_string(),
                operation_kind: "remove".to_string(),
                found: true,
                active: false,
                cancelled: false,
                stage: Some(res.message.clone()),
                pct: Some(100),
                got_bytes: None,
                total_bytes: None,
                done: true,
                error: None,
            });
            Ok(res)
        }
        Err(err) => {
            let cmd_err = stt_error_to_command_error(err);
            registry.record_stt_outcome(SttOperationStatusView {
                operation_id: op_id,
                engine_id: spec.id.to_string(),
                operation_kind: "remove".to_string(),
                found: true,
                active: false,
                cancelled: false,
                stage: Some(cmd_err.message.clone()),
                pct: Some(100),
                got_bytes: None,
                total_bytes: None,
                done: true,
                error: Some(cmd_err.message.clone()),
            });
            Err(cmd_err)
        }
    }
}

#[tauri::command]
pub async fn inspect_stt_provisioning_inventory(
    app: AppHandle,
) -> Result<SttProvisioningInventoryReport, PythonCommandError> {
    let config_dir = resolve_config_dir(&app).map_err(model_backend_error_to_command_error)?;
    tauri::async_runtime::spawn_blocking(move || {
        let (settings, _, _) =
            storage::load_or_default(&config_dir).map_err(model_backend_error_to_command_error)?;
        inspect_stt_provisioning_inventory_core(None, None, settings.active_python_path.as_deref())
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("STT provisioning inventory task failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn inspect_stt_engine_status(
    engine_id: String,
) -> Result<SttEngineProvisioningStatus, PythonCommandError> {
    let spec = stt_provisioning::lookup_stt_engine_spec(&engine_id)
        .map_err(stt_error_to_command_error)?;
    let valid_id = spec.id.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        inspect_stt_engine_status_core(None, None, &valid_id)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("STT engine status inspection task failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn provision_stt_engine(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    engine_id: String,
    operation_id: Option<String>,
) -> Result<SttProvisionActionResult, PythonCommandError> {
    let spec = stt_provisioning::lookup_stt_engine_spec(&engine_id)
        .map_err(stt_error_to_command_error)?;
    let valid_id = spec.id.to_string();
    let config_dir = resolve_config_dir(&app).map_err(model_backend_error_to_command_error)?;
    let registry_clone = PythonOperationRegistry {
        state: op_registry.state_arc(),
        seq: AtomicU64::new(0),
    };
    let (op_id, cancel_flag, guard) = op_registry.register_targeted_operation(
        "stt-prov",
        "stt_operation",
        &stt_target_lock_key(&valid_id),
        &valid_id,
        operation_id.as_deref(),
    )?;

    let app_prog = app.clone();
    let app_log = app.clone();
    let op_id_worker = op_id.clone();
    let state_arc = op_registry.state_arc();

    tauri::async_runtime::spawn_blocking(move || {
        let _keep_guard = guard;
        let (settings, _, _) =
            storage::load_or_default(&config_dir).map_err(model_backend_error_to_command_error)?;
        let (stt, envs) = resolve_stt_roots(None, None)?;
        let resolved_interp = settings
            .active_python_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|p| {
                python_manager::probe_validated_interpreter(p, false, vec!["settings".to_string()])
                    .ok()
            });

        let mut bridge = MonotonicProgressBridge::new(op_id_worker.clone(), &valid_id, |ev| {
            PythonOperationRegistry::update_progress_in_state(&state_arc, &ev);
            let _ = app_prog.emit("pm-progress", ev);
        });
        let mut prog_cb =
            |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>, done: bool| {
                bridge.on_progress(
                    &stt_provisioning::sanitize_stt_log_text(stage),
                    pct,
                    got,
                    total,
                    done,
                );
            };
        let mut log_cb = |lvl: &str, msg: &str| {
            emit_log(&app_log, lvl, stt_provisioning::sanitize_stt_log_text(msg));
        };

        let res = stt_provisioning::provision_stt_engine_action_in_roots(
            &stt,
            &envs,
            &valid_id,
            &op_id_worker,
            resolved_interp.as_ref(),
            None,
            &SttPipWheelSource::DefaultPyPi,
            SttComputeBackend::Cpu,
            Some(&cancel_flag),
            Some(&mut prog_cb),
            Some(&mut log_cb),
        );
        match res {
            Ok(action) => {
                let stage = stt_provisioning::sanitize_stt_log_text(&action.message);
                bridge.ensure_done(&stage);
                registry_clone.record_stt_outcome(SttOperationStatusView {
                    operation_id: op_id_worker.clone(),
                    engine_id: valid_id.clone(),
                    operation_kind: "provision".to_string(),
                    found: true,
                    active: false,
                    cancelled: action.outcome == SttActionOutcomeKind::Cancelled,
                    stage: Some(stage.clone()),
                    pct: Some(100),
                    got_bytes: None,
                    total_bytes: None,
                    done: true,
                    error: if action.executed { None } else { Some(stage) },
                });
                Ok(action)
            }
            Err(err) => {
                let cancelled = err.kind == SttProvisioningErrorKind::Cancelled;
                let cmd_err = stt_error_to_command_error(err);
                bridge.ensure_done(&cmd_err.message);
                registry_clone.record_stt_outcome(SttOperationStatusView {
                    operation_id: op_id_worker,
                    engine_id: valid_id,
                    operation_kind: "provision".to_string(),
                    found: true,
                    active: false,
                    cancelled,
                    stage: Some(cmd_err.message.clone()),
                    pct: Some(100),
                    got_bytes: None,
                    total_bytes: None,
                    done: true,
                    error: Some(cmd_err.message.clone()),
                });
                Err(cmd_err)
            }
        }
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("STT provisioning task failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn prefetch_stt_engine_weights(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    engine_id: String,
    operation_id: Option<String>,
) -> Result<SttPrefetchActionResult, PythonCommandError> {
    let spec = stt_provisioning::lookup_stt_engine_spec(&engine_id)
        .map_err(stt_error_to_command_error)?;
    let valid_id = spec.id.to_string();
    let registry_clone = PythonOperationRegistry {
        state: op_registry.state_arc(),
        seq: AtomicU64::new(0),
    };
    let (op_id, cancel_flag, guard) = op_registry.register_targeted_operation(
        "stt-pre",
        "stt_operation",
        &stt_target_lock_key(&valid_id),
        &valid_id,
        operation_id.as_deref(),
    )?;

    let app_prog = app.clone();
    let app_log = app.clone();
    let op_id_worker = op_id.clone();
    let state_arc = op_registry.state_arc();

    tauri::async_runtime::spawn_blocking(move || {
        let _keep_guard = guard;
        let (stt, envs) = resolve_stt_roots(None, None)?;
        let transport = model_manager::WinHttpStreamTransport;
        let mut bridge = MonotonicProgressBridge::new(op_id_worker.clone(), &valid_id, |ev| {
            PythonOperationRegistry::update_progress_in_state(&state_arc, &ev);
            let _ = app_prog.emit("pm-progress", ev);
        });
        let mut prog_cb =
            |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>, done: bool| {
                bridge.on_progress(
                    &stt_provisioning::sanitize_stt_log_text(stage),
                    pct,
                    got,
                    total,
                    done,
                );
            };
        let mut log_cb = |lvl: &str, msg: &str| {
            emit_log(&app_log, lvl, stt_provisioning::sanitize_stt_log_text(msg));
        };

        let res = stt_provisioning::prefetch_stt_engine_action_in_roots(
            &stt,
            &envs,
            &valid_id,
            &op_id_worker,
            None,
            None,
            SttComputeBackend::Cpu,
            &transport,
            &ModelDownloadConfig::default(),
            Some(&cancel_flag),
            Some(&mut prog_cb),
            Some(&mut log_cb),
        );
        match res {
            Ok(action) => {
                let stage = stt_provisioning::sanitize_stt_log_text(&action.message);
                bridge.ensure_done(&stage);
                registry_clone.record_stt_outcome(SttOperationStatusView {
                    operation_id: op_id_worker.clone(),
                    engine_id: valid_id.clone(),
                    operation_kind: "prefetch".to_string(),
                    found: true,
                    active: false,
                    cancelled: action.outcome == SttActionOutcomeKind::Cancelled,
                    stage: Some(stage.clone()),
                    pct: Some(100),
                    got_bytes: None,
                    total_bytes: None,
                    done: true,
                    error: if action.executed { None } else { Some(stage) },
                });
                Ok(action)
            }
            Err(err) => {
                let cancelled = err.kind == SttProvisioningErrorKind::Cancelled;
                let cmd_err = stt_error_to_command_error(err);
                bridge.ensure_done(&cmd_err.message);
                registry_clone.record_stt_outcome(SttOperationStatusView {
                    operation_id: op_id_worker,
                    engine_id: valid_id,
                    operation_kind: "prefetch".to_string(),
                    found: true,
                    active: false,
                    cancelled,
                    stage: Some(cmd_err.message.clone()),
                    pct: Some(100),
                    got_bytes: None,
                    total_bytes: None,
                    done: true,
                    error: Some(cmd_err.message.clone()),
                });
                Err(cmd_err)
            }
        }
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("STT prefetch task failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn repair_stt_engine_environment(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    engine_id: String,
    confirmed: bool,
    override_base_python: Option<String>,
    operation_id: Option<String>,
) -> Result<RepairEnvironmentResult, PythonCommandError> {
    if !confirmed {
        return Err(PythonCommandError::new(
            "confirmation_required",
            "Explicit confirmation is required before repairing an STT Python environment.",
            true,
            Some("Confirm the staged STT environment repair and retry.".to_string()),
        ));
    }
    let spec = stt_provisioning::lookup_stt_engine_spec(&engine_id)
        .map_err(stt_error_to_command_error)?;
    let valid_id = spec.id.to_string();
    let registry_clone = PythonOperationRegistry {
        state: op_registry.state_arc(),
        seq: AtomicU64::new(0),
    };
    let (op_id, _cancel, guard) = op_registry.register_targeted_operation(
        "stt-rep",
        "stt_operation",
        &stt_target_lock_key(&valid_id),
        &valid_id,
        operation_id.as_deref(),
    )?;

    let app_log = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let _keep_guard = guard;
        let envs = python_environment::default_managed_envs_root()
            .map_err(model_backend_error_to_command_error)?;
        let provider = stt_provisioning::DisabledSttCredentialProvider;
        match stt_provisioning::repair_stt_engine_environment_in_root(
            &envs,
            &valid_id,
            override_base_python.as_deref(),
            &provider,
        ) {
            Ok(out) => {
                registry_clone.record_stt_outcome(SttOperationStatusView {
                    operation_id: op_id,
                    engine_id: valid_id,
                    operation_kind: "repair".to_string(),
                    found: true,
                    active: false,
                    cancelled: false,
                    stage: Some(out.message.clone()),
                    pct: Some(100),
                    got_bytes: None,
                    total_bytes: None,
                    done: true,
                    error: None,
                });
                Ok(out)
            }
            Err(err) => {
                let cmd_err = stt_error_to_command_error(err);
                registry_clone.record_stt_outcome(SttOperationStatusView {
                    operation_id: op_id,
                    engine_id: valid_id,
                    operation_kind: "repair".to_string(),
                    found: true,
                    active: false,
                    cancelled: false,
                    stage: Some(cmd_err.message.clone()),
                    pct: Some(100),
                    got_bytes: None,
                    total_bytes: None,
                    done: true,
                    error: Some(cmd_err.message.clone()),
                });
                Err(cmd_err)
            }
        }
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("STT environment repair task failed: {}", e),
            true,
            None,
        )
    })??;

    emit_log(&app_log, "info", stt_provisioning::sanitize_stt_log_text(&res.message));
    Ok(res)
}

#[tauri::command]
pub async fn remove_stt_engine_environment(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    engine_id: String,
    confirmed: bool,
    operation_id: Option<String>,
) -> Result<SttRemoveEngineResult, PythonCommandError> {
    if !confirmed {
        return Err(PythonCommandError::new(
            "confirmation_required",
            "Explicit confirmation is required before removing an STT engine environment.",
            true,
            Some("Confirm removal of this STT environment and retry.".to_string()),
        ));
    }
    let spec = stt_provisioning::lookup_stt_engine_spec(&engine_id)
        .map_err(stt_error_to_command_error)?;
    let valid_id = spec.id.to_string();
    let registry_clone = PythonOperationRegistry {
        state: op_registry.state_arc(),
        seq: AtomicU64::new(0),
    };
    let (op_id, _cancel, guard) = op_registry.register_targeted_operation(
        "stt-rem",
        "stt_operation",
        &stt_target_lock_key(&valid_id),
        &valid_id,
        operation_id.as_deref(),
    )?;

    let app_log = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let _keep_guard = guard;
        let (stt, envs) = resolve_stt_roots(None, None)?;
        match stt_provisioning::remove_stt_engine_all_in_roots(&stt, &envs, &valid_id, confirmed) {
            Ok(out) => {
                registry_clone.record_stt_outcome(SttOperationStatusView {
                    operation_id: op_id,
                    engine_id: valid_id,
                    operation_kind: "remove".to_string(),
                    found: true,
                    active: false,
                    cancelled: false,
                    stage: Some(out.message.clone()),
                    pct: Some(100),
                    got_bytes: None,
                    total_bytes: None,
                    done: true,
                    error: None,
                });
                Ok(out)
            }
            Err(err) => {
                let cmd_err = stt_error_to_command_error(err);
                registry_clone.record_stt_outcome(SttOperationStatusView {
                    operation_id: op_id,
                    engine_id: valid_id,
                    operation_kind: "remove".to_string(),
                    found: true,
                    active: false,
                    cancelled: false,
                    stage: Some(cmd_err.message.clone()),
                    pct: Some(100),
                    got_bytes: None,
                    total_bytes: None,
                    done: true,
                    error: Some(cmd_err.message.clone()),
                });
                Err(cmd_err)
            }
        }
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("STT environment removal task failed: {}", e),
            true,
            None,
        )
    })??;

    emit_log(&app_log, "info", stt_provisioning::sanitize_stt_log_text(&res.message));
    Ok(res)
}

#[tauri::command]
pub fn cancel_stt_operation(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    operation_id: String,
) -> Result<CancelPythonOperationResult, PythonCommandError> {
    let res = op_registry.cancel_operation_for_kind(&operation_id, Some("stt_operation"))?;
    emit_log(&app, "info", stt_provisioning::sanitize_stt_log_text(&res.message));
    Ok(res)
}

#[tauri::command]
pub fn get_stt_operation_status(
    op_registry: State<'_, PythonOperationRegistry>,
    operation_id: String,
) -> Result<SttOperationStatusView, PythonCommandError> {
    op_registry.get_stt_operation_status(&operation_id)
}

#[tauri::command]
pub fn confirm_tool_permission(
    app: AppHandle,
    tool_id: String,
    confirmed: bool,
) -> Result<StorageInfo, String> {
    addons::validate_package_id(&tool_id)?;
    let dir = resolve_config_dir(&app)?;
    let (mut settings, _, _) = storage::load_or_default(&dir)?;
    settings.confirmed_permissions.insert(tool_id.clone(), confirmed);
    let path = storage::write_settings(&dir, &settings)?;
    emit_log(
        &app,
        "info",
        format!("Persisted permission confirmation for '{}' = {}", tool_id, confirmed),
    );
    Ok(StorageInfo {
        settings_path: path.to_string_lossy().to_string(),
        persisted_on_disk: true,
        settings,
    })
}

pub(crate) fn quarantine_duplicate_cep_core(
    allowed_roots: &[(String, PathBuf)],
    local_data_dir: &Path,
    target_path: &str,
    device_binding_hash: Option<&str>,
    trusted_public_key_b64: Option<&str>,
    confirmed: bool,
) -> Result<QuarantineActionResult, String> {
    if !confirmed {
        return Err(
            "Explicit user confirmation is required before quarantining a duplicate CEP extension."
                .to_string(),
        );
    }
    cep_deploy::quarantine_cep_extension(
        allowed_roots,
        local_data_dir,
        Path::new(target_path.trim()),
        device_binding_hash,
        trusted_public_key_b64,
        confirmed,
        None,
    )
}

#[cfg(test)]
pub(crate) fn restore_quarantined_cep_core(
    allowed_roots: &[(String, PathBuf)],
    local_data_dir: &Path,
    quarantine_id: &str,
    confirmed: bool,
) -> Result<RestoreQuarantineResult, String> {
    if !confirmed {
        return Err(
            "Explicit user confirmation is required before restoring a quarantined CEP extension."
                .to_string(),
        );
    }
    cep_deploy::restore_quarantined_cep_in_roots(
        allowed_roots,
        local_data_dir,
        quarantine_id,
        confirmed,
        None,
    )
}

#[tauri::command]
pub async fn enable_csxs_debug_from_fix(
    app: AppHandle,
    confirmed: bool,
) -> Result<DiagnosticsSnapshot, String> {
    if !confirmed {
        return Err(
            "Explicit user confirmation is required before enabling HKCU CSXS PlayerDebugMode."
                .to_string(),
        );
    }
    let config_dir = resolve_config_dir(&app)?;
    let local_data_dir = resolve_local_data_dir(&app).ok();
    emit_progress(
        &app,
        "fix-csxs",
        Some("fix-scan"),
        "Enabling HKCU CSXS.9..14 PlayerDebugMode...",
        45,
        None,
        None,
        false,
    );
    let res = tauri::async_runtime::spawn_blocking(move || {
        permissions::apply_csxs_debug_registry(true, confirmed)?;
        let (mut settings, _, _) = storage::load_or_default(&config_dir)?;
        settings.cep_debug_mode = true;
        storage::write_settings(&config_dir, &settings)?;
        let dev = device::read_machine_guid_identity();
        Ok::<DiagnosticsSnapshot, String>(diagnostics::run_read_only_diagnostics_with_context(
            settings.cep_debug_mode,
            settings.active_python_path.as_deref(),
            &settings.stt_models_dir,
            local_data_dir.as_deref(),
            dev.device_binding_hash.as_deref(),
            settings.trusted_public_key_b64.as_deref(),
        ))
    })
    .await
    .map_err(|e| format!("CSXS repair worker failed: {}", e))?;

    match res {
        Ok(snap) => {
            emit_progress(
                &app,
                "fix-csxs",
                Some("fix-scan"),
                "CSXS debug mode enabled and verified",
                100,
                None,
                None,
                true,
            );
            emit_log(
                &app,
                "info",
                "Fix remediation: enabled HKCU\\Software\\Adobe\\CSXS.9..14 PlayerDebugMode=1 and re-verified diagnostics",
            );
            Ok(snap)
        }
        Err(err) => {
            emit_progress(
                &app,
                "fix-csxs",
                Some("fix-scan"),
                "CSXS remediation failed",
                100,
                None,
                None,
                true,
            );
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn quarantine_duplicate_cep(
    app: AppHandle,
    target_path: String,
    confirmed: bool,
) -> Result<QuarantineActionResult, String> {
    if !confirmed {
        return Err(
            "Explicit user confirmation is required before quarantining a duplicate CEP extension."
                .to_string(),
        );
    }
    let config_dir = resolve_config_dir(&app)?;
    let local_data_dir = resolve_local_data_dir(&app)?;
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    emit_progress(
        &app,
        "cep-quarantine",
        Some("fix-scan"),
        "Quarantining selected duplicate CEP folder...",
        40,
        None,
        None,
        false,
    );
    let app_cb = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let dev = device::read_machine_guid_identity();
        let mut cb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>| {
            emit_progress(
                &app_cb,
                "cep-quarantine",
                Some("fix-scan"),
                stage,
                pct,
                got,
                total,
                false,
            );
        };
        cep_deploy::quarantine_cep_extension(
            &panels::default_cep_roots(),
            &local_data_dir,
            Path::new(target_path.trim()),
            dev.device_binding_hash.as_deref(),
            settings.trusted_public_key_b64.as_deref(),
            confirmed,
            Some(&mut cb),
        )
    })
    .await
    .map_err(|e| format!("Quarantine worker failed: {}", e))?;

    match res {
        Ok(q) => {
            emit_progress(
                &app,
                "cep-quarantine",
                Some("fix-scan"),
                "Duplicate CEP extension quarantined",
                100,
                None,
                None,
                true,
            );
            emit_log(
                &app,
                "info",
                format!(
                    "Quarantined duplicate CEP bundle '{}' [{}] ({} file(s), id: {})",
                    q.bundle_id, q.original_scope, q.file_count, q.quarantine_id
                ),
            );
            Ok(q)
        }
        Err(err) => {
            emit_progress(
                &app,
                "cep-quarantine",
                Some("fix-scan"),
                "Quarantine failed",
                100,
                None,
                None,
                true,
            );
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn restore_quarantined_cep(
    app: AppHandle,
    quarantine_id: String,
    confirmed: bool,
) -> Result<RestoreQuarantineResult, String> {
    if !confirmed {
        return Err(
            "Explicit user confirmation is required before restoring a quarantined CEP extension."
                .to_string(),
        );
    }
    let local_data_dir = resolve_local_data_dir(&app)?;
    emit_progress(
        &app,
        "cep-restore",
        Some("fix-scan"),
        "Restoring quarantined CEP folder...",
        40,
        None,
        None,
        false,
    );
    let app_cb = app.clone();
    let res = tauri::async_runtime::spawn_blocking(move || {
        let mut cb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>| {
            emit_progress(
                &app_cb,
                "cep-restore",
                Some("fix-scan"),
                stage,
                pct,
                got,
                total,
                false,
            );
        };
        cep_deploy::restore_quarantined_cep_in_roots(
            &panels::default_cep_roots(),
            &local_data_dir,
            &quarantine_id,
            confirmed,
            Some(&mut cb),
        )
    })
    .await
    .map_err(|e| format!("Restore quarantine worker failed: {}", e))?;

    match res {
        Ok(r) => {
            emit_progress(
                &app,
                "cep-restore",
                Some("fix-scan"),
                "Quarantined CEP folder restored",
                100,
                None,
                None,
                true,
            );
            emit_log(
                &app,
                "info",
                format!(
                    "Restored quarantined CEP '{}' to {} ({} file(s) verified)",
                    r.bundle_id, r.scope, r.file_count
                ),
            );
            Ok(r)
        }
        Err(err) => {
            emit_progress(
                &app,
                "cep-restore",
                Some("fix-scan"),
                "Quarantine restore failed",
                100,
                None,
                None,
                true,
            );
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn apply_cep_remediation_plan(
    app: AppHandle,
    requests: Vec<RemediationActionRequest>,
    confirmed: bool,
) -> Result<RemediationBatchResult, String> {
    if !confirmed {
        return Err(
            "Explicit user confirmation is required before applying batch CEP remediation."
                .to_string(),
        );
    }
    let config_dir = resolve_config_dir(&app)?;
    let local_data_dir = resolve_local_data_dir(&app)?;
    let (settings, _, _) = storage::load_or_default(&config_dir)?;
    emit_progress(
        &app,
        "fix-batch",
        Some("fix-scan"),
        "Applying confirmed CEP remediation plan...",
        30,
        None,
        None,
        false,
    );

    let res = tauri::async_runtime::spawn_blocking(move || {
        let dev = device::read_machine_guid_identity();
        let dev_hash = dev.device_binding_hash.as_deref();
        let pk = settings.trusted_public_key_b64.as_deref();
        let roots = panels::default_cep_roots();

        let batch = diagnostics::execute_cep_remediation_plan(
            &requests,
            confirmed,
            || permissions::apply_csxs_debug_registry(true, confirmed),
            |target_path| {
                quarantine_duplicate_cep_core(
                    &roots,
                    &local_data_dir,
                    target_path,
                    dev_hash,
                    pk,
                    confirmed,
                )
            },
            |product_id, install_dir_name, scope| {
                let d_hash = dev_hash.ok_or_else(|| {
                    "Windows MachineGuid device identity unavailable for rollback.".to_string()
                })?;
                let (chosen_scope, cep_root) = cep_deploy::select_cep_target_root(
                    scope,
                    scope.eq_ignore_ascii_case("shared"),
                )?;
                cep_deploy::rollback_cep_in_root(
                    &cep_root,
                    &chosen_scope,
                    &local_data_dir,
                    install_dir_name,
                    product_id,
                    d_hash,
                    pk,
                    confirmed,
                )
            },
            || {
                let scan = panels::scan_system_panels_with_receipts(
                    Some(&local_data_dir),
                    dev_hash,
                    pk,
                );
                (scan.panels, scan.scanned_roots, scan.cep_debug_keys)
            },
        )?;

        if batch
            .steps
            .iter()
            .any(|s| s.action == "enable_csxs_debug" && s.status == "succeeded")
        {
            let (mut cur_settings, _, _) = storage::load_or_default(&config_dir)?;
            cur_settings.cep_debug_mode = true;
            let _ = storage::write_settings(&config_dir, &cur_settings);
        }
        Ok::<RemediationBatchResult, String>(batch)
    })
    .await
    .map_err(|e| format!("Batch remediation worker failed: {}", e))?;

    match res {
        Ok(batch) => {
            emit_progress(
                &app,
                "fix-batch",
                Some("fix-scan"),
                "CEP remediation finished",
                100,
                None,
                None,
                true,
            );
            let ok_count = batch.steps.iter().filter(|s| s.status == "succeeded").count();
            let fail_count = batch.steps.iter().filter(|s| s.status == "failed").count();
            let skip_count = batch.steps.iter().filter(|s| s.status == "skipped").count();
            emit_log(
                &app,
                if fail_count > 0 { "warn" } else { "info" },
                format!(
                    "Batch CEP remediation: {} succeeded, {} failed, {} skipped (issues {} -> {})",
                    ok_count, fail_count, skip_count, batch.pre_issue_count, batch.post_issue_count
                ),
            );
            Ok(batch)
        }
        Err(err) => {
            emit_progress(
                &app,
                "fix-batch",
                Some("fix-scan"),
                "CEP remediation rejected",
                100,
                None,
                None,
                true,
            );
            Err(err)
        }
    }
}

#[tauri::command]
pub async fn export_report_to_desktop(
    app: AppHandle,
    confirmed: bool,
) -> Result<DiagnosticReportResult, String> {
    if !confirmed {
        return Err(
            "Explicit user confirmation is required before writing a diagnostic report to Desktop."
                .to_string(),
        );
    }
    let config_dir = resolve_config_dir(&app)?;
    let packages_dir = resolve_packages_dir(&app)?;
    let local_data_dir = resolve_local_data_dir(&app).ok();
    let (settings, _, _) = storage::load_or_default(&config_dir)?;

    let res = tauri::async_runtime::spawn_blocking(move || {
        let dev = device::read_machine_guid_identity();
        let panels_scan = panels::scan_system_panels_with_receipts(
            local_data_dir.as_deref(),
            dev.device_binding_hash.as_deref(),
            settings.trusted_public_key_b64.as_deref(),
        );
        let diag = diagnostics::run_read_only_diagnostics_with_context(
            settings.cep_debug_mode,
            settings.active_python_path.as_deref(),
            &settings.stt_models_dir,
            local_data_dir.as_deref(),
            dev.device_binding_hash.as_deref(),
            settings.trusted_public_key_b64.as_deref(),
        );
        let perm = permissions::inspect_permissions_snapshot(&config_dir, &packages_dir);
        let installed_pkgs = addons::list_installed_packages(&packages_dir);
        let env_info = diagnostics::collect_environment_info(
            &config_dir,
            &packages_dir,
            panels_scan.panels.len(),
            diag.interpreters.len(),
        );
        let content = diagnostics::build_diagnostic_report_text(
            &env_info,
            &diag,
            &perm,
            &panels_scan,
            &installed_pkgs,
            &settings.stt_models_dir,
        );
        diagnostics::write_desktop_diagnostic_report(None, &content, confirmed)
    })
    .await
    .map_err(|e| format!("Desktop report worker failed: {}", e))??;

    emit_log(
        &app,
        "info",
        format!("Exported sanitized diagnostic report to Desktop ({} bytes)", res.size_bytes),
    );
    Ok(res)
}

// =========================================================================
// Day 1 Parity Workflow: Video Audio Extraction & Subtitle Generation IPC
// =========================================================================

fn media_error_to_command_error(err: MediaSubtitleError) -> PythonCommandError {
    let mut hint = err.hint.clone();
    if let Some(ref preserved) = err.preserved_audio_path {
        let extra = format!("Preserved audio: {}", preserved);
        hint = Some(match hint {
            Some(existing) => format!("{} ({})", existing, extra),
            None => extra,
        });
    }
    PythonCommandError::new(&err.code, err.message, true, hint)
}

fn open_file_picker_dialog(
    filter: &str,
    title: &str,
    context_label: &str,
) -> Result<Option<String>, String> {
    let ps_exe = storage::resolve_system_executable("powershell")?;
    let script = concat!(
        "Add-Type -AssemblyName System.Windows.Forms; ",
        "$dlg = New-Object System.Windows.Forms.OpenFileDialog; ",
        "$dlg.Filter = $env:FPM_DLG_FILTER; ",
        "$dlg.Title = $env:FPM_DLG_TITLE; ",
        "if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { ",
        "Write-Output $dlg.FileName }"
    );
    let out = std::process::Command::new(ps_exe)
        .env("FPM_DLG_FILTER", filter)
        .env("FPM_DLG_TITLE", title)
        .args(["-NoProfile", "-STA", "-Command", script])
        .output()
        .map_err(|e| format!("Failed opening {} file picker dialog: {}", context_label, e))?;
    if !out.status.success() {
        return Ok(None);
    }
    let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if chosen.is_empty() {
        Ok(None)
    } else {
        Ok(Some(chosen))
    }
}

#[tauri::command]
pub fn pick_video_file() -> Result<Option<String>, String> {
    open_file_picker_dialog(
        "Supported Video Files (*.mp4;*.mov;*.mkv;*.avi;*.webm;*.m4v)|*.mp4;*.mov;*.mkv;*.avi;*.webm;*.m4v",
        "Select Local Video File",
        "video",
    )
}

#[tauri::command]
pub fn pick_local_helper_package() -> Result<Option<String>, String> {
    open_file_picker_dialog(
        "Helper Package or Executable (*.zip;*.exe)|*.zip;*.exe",
        "Select Signed Helper Package (.zip or .exe)",
        "helper package",
    )
}

#[tauri::command]
pub fn inspect_video_input_file(video_path: String) -> Result<VideoInputInspection, PythonCommandError> {
    media_subtitles::inspect_video_input(&video_path).map_err(media_error_to_command_error)
}

#[tauri::command]
pub fn inspect_extracted_audio_file(audio_path: String) -> Result<ExtractedAudioInfo, PythonCommandError> {
    media_subtitles::inspect_extracted_audio(&audio_path).map_err(media_error_to_command_error)
}

#[tauri::command]
pub async fn inspect_media_subtitle_readiness(
    app: AppHandle,
) -> Result<MediaSubtitleReadinessSnapshot, PythonCommandError> {
    let config_dir = resolve_config_dir(&app).map_err(model_backend_error_to_command_error)?;
    tauri::async_runtime::spawn_blocking(move || {
        let (settings, _, _) =
            storage::load_or_default(&config_dir).map_err(model_backend_error_to_command_error)?;
        let default_output = media_subtitles::default_media_output_root()
            .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?;
        let ffmpeg = media_subtitles::resolve_managed_ffmpeg_status(None)
            .map_err(media_error_to_command_error)?;
        let stt = media_subtitles::inspect_media_stt_readiness_in_roots(
            None,
            None,
            None,
            settings.active_python_path.as_deref(),
        );
        Ok(MediaSubtitleReadinessSnapshot {
            default_output_dir: default_output.to_string_lossy().to_string(),
            supported_video_extensions: SUPPORTED_VIDEO_EXTENSIONS
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            supported_subtitle_formats: vec![SubtitleFormat::Srt, SubtitleFormat::Vtt],
            ffmpeg,
            stt,
        })
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Media subtitle readiness task failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn extract_audio_from_video_command(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    video_path: String,
    output_dir: Option<String>,
    operation_id: Option<String>,
) -> Result<AudioExtractionResult, PythonCommandError> {
    let (op_id, cancel_flag, _guard) = op_registry.register_targeted_operation(
        "media-ext",
        "media_operation",
        "media:extract",
        "media-extract",
        operation_id.as_deref(),
    )?;

    let out_dir = match output_dir.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => storage::validate_windows_local_path(raw)
            .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?,
        None => media_subtitles::default_media_output_root()
            .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?,
    };

    let state_arc = op_registry.state_arc();
    let app_prog = app.clone();
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let mut bridge = MonotonicProgressBridge::new(op_id.clone(), "media-extract", |ev| {
            PythonOperationRegistry::update_progress_in_state(&state_arc, &ev);
            let _ = app_prog.emit("pm-progress", ev);
        });
        let mut prog_cb = |stage: &str, pct: u8| {
            bridge.on_progress(stage, pct, None, None, false);
        };
        let res = media_subtitles::extract_audio_from_managed_ffmpeg(
            None,
            Path::new(video_path.trim()),
            &out_dir,
            Some(&cancel_flag),
            DEFAULT_FFMPEG_EXTRACT_TIMEOUT,
            Some(&mut prog_cb),
        );
        match res {
            Ok(extracted) => {
                bridge.ensure_done(&extracted.message);
                emit_log(&app_log, "info", extracted.message.clone());
                Ok(extracted)
            }
            Err(err) => {
                let cmd_err = media_error_to_command_error(err);
                bridge.ensure_done(&cmd_err.message);
                emit_log(&app_log, "warn", cmd_err.message.clone());
                Err(cmd_err)
            }
        }
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Audio extraction worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn transcribe_audio_to_subtitles(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    audio_path: String,
    language: String,
    engine_id: Option<String>,
    operation_id: Option<String>,
) -> Result<SubtitleTranscriptionResult, PythonCommandError> {
    let (_op_id, cancel_flag, _guard) = op_registry.register_targeted_operation(
        "media-stt",
        "media_operation",
        "media:transcribe",
        "media-transcribe",
        operation_id.as_deref(),
    )?;
    let config_dir = resolve_config_dir(&app).map_err(model_backend_error_to_command_error)?;
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let (settings, _, _) =
            storage::load_or_default(&config_dir).map_err(model_backend_error_to_command_error)?;
        let readiness = media_subtitles::inspect_media_stt_readiness_in_roots(
            None,
            None,
            None,
            settings.active_python_path.as_deref(),
        );
        let runner = ProvisionedSttRunner { readiness };
        let res = media_subtitles::transcribe_extracted_audio_with_runner(
            Path::new(audio_path.trim()),
            &language,
            engine_id.as_deref(),
            Some(&cancel_flag),
            &runner,
        );
        match res {
            Ok(ok) => {
                emit_log(&app_log, "info", ok.message.clone());
                Ok(ok)
            }
            Err(err) => {
                let cmd_err = media_error_to_command_error(err);
                emit_log(&app_log, "warn", cmd_err.message.clone());
                Err(cmd_err)
            }
        }
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Transcription worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub fn validate_and_export_subtitles(
    app: AppHandle,
    output_dir: Option<String>,
    base_name: String,
    format: SubtitleFormat,
    segments: Vec<SubtitleSegment>,
) -> Result<ExportedSubtitlesResult, PythonCommandError> {
    let target_dir = match output_dir.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => storage::validate_windows_local_path(raw)
            .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?,
        None => media_subtitles::default_media_output_root()
            .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?,
    };
    let res = media_subtitles::export_subtitles_file(&target_dir, &base_name, format, &segments)
        .map_err(media_error_to_command_error)?;
    emit_log(&app, "info", res.message.clone());
    Ok(res)
}

#[tauri::command]
pub fn cancel_media_operation(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    operation_id: String,
) -> Result<CancelPythonOperationResult, PythonCommandError> {
    let res = op_registry.cancel_operation_for_kind(&operation_id, Some("media_operation"))?;
    emit_log(&app, "info", stt_provisioning::sanitize_stt_log_text(&res.message));
    Ok(res)
}

// =========================================================================
// Day 2 Parity Workflow: Helper Binaries Provisioning & Lifecycle IPC
// =========================================================================

fn helper_error_to_command_error(err: HelperOperationError) -> PythonCommandError {
    PythonCommandError::new(&err.code, err.message, true, err.hint)
}

#[tauri::command]
pub async fn install_or_update_helper_binary(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    helper_id: String,
    signed_manifest_json: String,
    operation_id: Option<String>,
) -> Result<HelperProvisionResult, PythonCommandError> {
    let entry = helper_binaries::lookup_helper_binary(&helper_id)
        .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?;
    let target_key = format!("helper:{}", entry.id);
    let (op_id, cancel_flag, _guard) = op_registry.register_targeted_operation(
        "helper-inst",
        "helper_operation",
        &target_key,
        entry.id,
        operation_id.as_deref(),
    )?;

    let tools_root = helper_binaries::default_managed_tools_root()
        .map_err(model_backend_error_to_command_error)?;
    let state_arc = op_registry.state_arc();
    let app_prog = app.clone();
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let mut bridge = MonotonicProgressBridge::new(op_id.clone(), entry.id, |ev| {
            PythonOperationRegistry::update_progress_in_state(&state_arc, &ev);
            let _ = app_prog.emit("pm-progress", ev);
        });
        bridge.on_progress(
            &format!("Checking trusted release policy for '{}'...", entry.display_name),
            1,
            None,
            None,
            false,
        );
        let mut pcb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>, done: bool| {
            bridge.on_progress(stage, pct, got, total, done);
        };
        let mut lcb = |lvl: &str, msg: &str| {
            emit_log(&app_log, lvl, msg.to_string());
        };
        let res = helper_binaries::install_helper_binary_in_root(
            &tools_root,
            entry.id,
            &op_id,
            &signed_manifest_json,
            Some(&cancel_flag),
            Some(&mut pcb),
            Some(&mut lcb),
        );
        match res {
            Ok(ok) => {
                bridge.ensure_done(&ok.message);
                emit_log(&app_log, "info", ok.message.clone());
                Ok(ok)
            }
            Err(err) => {
                let cmd_err = helper_error_to_command_error(err);
                bridge.ensure_done(&cmd_err.message);
                emit_log(&app_log, "warn", cmd_err.message.clone());
                Err(cmd_err)
            }
        }
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Helper binary install worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn import_local_helper_package(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    helper_id: String,
    local_package_path: String,
    signed_manifest_json: String,
    operation_id: Option<String>,
) -> Result<HelperProvisionResult, PythonCommandError> {
    let entry = helper_binaries::lookup_helper_binary(&helper_id)
        .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?;
    let validated_local = storage::validate_windows_local_path(&local_package_path)
        .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?;
    let local_str = validated_local.to_string_lossy().to_string();
    let target_key = format!("helper:{}", entry.id);
    let (op_id, cancel_flag, _guard) = op_registry.register_targeted_operation(
        "helper-imp",
        "helper_operation",
        &target_key,
        entry.id,
        operation_id.as_deref(),
    )?;

    let tools_root = helper_binaries::default_managed_tools_root()
        .map_err(model_backend_error_to_command_error)?;
    let state_arc = op_registry.state_arc();
    let app_prog = app.clone();
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let mut bridge = MonotonicProgressBridge::new(op_id.clone(), entry.id, |ev| {
            PythonOperationRegistry::update_progress_in_state(&state_arc, &ev);
            let _ = app_prog.emit("pm-progress", ev);
        });
        bridge.on_progress(
            &format!("Verifying trusted signature and local package for '{}'...", entry.display_name),
            1,
            None,
            None,
            false,
        );
        let mut pcb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>, done: bool| {
            bridge.on_progress(stage, pct, got, total, done);
        };
        let mut lcb = |lvl: &str, msg: &str| {
            emit_log(&app_log, lvl, msg.to_string());
        };
        let res = helper_binaries::import_local_helper_package_in_root(
            &tools_root,
            entry.id,
            &op_id,
            &local_str,
            &signed_manifest_json,
            Some(&cancel_flag),
            Some(&mut pcb),
            Some(&mut lcb),
        );
        match res {
            Ok(ok) => {
                bridge.ensure_done(&ok.message);
                emit_log(&app_log, "info", ok.message.clone());
                Ok(ok)
            }
            Err(err) => {
                let cmd_err = helper_error_to_command_error(err);
                bridge.ensure_done(&cmd_err.message);
                emit_log(&app_log, "warn", cmd_err.message.clone());
                Err(cmd_err)
            }
        }
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Helper package local import worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn remove_helper_binary_command(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    helper_id: String,
    confirmed: bool,
    operation_id: Option<String>,
) -> Result<HelperRemoveResult, PythonCommandError> {
    let entry = helper_binaries::lookup_helper_binary(&helper_id)
        .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?;
    let target_key = format!("helper:{}", entry.id);
    let (_op_id, _cancel, _guard) = op_registry.register_targeted_operation(
        "helper-rm",
        "helper_operation",
        &target_key,
        entry.id,
        operation_id.as_deref(),
    )?;
    let tools_root = helper_binaries::default_managed_tools_root()
        .map_err(model_backend_error_to_command_error)?;
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let res = helper_binaries::remove_helper_binary_in_root(&tools_root, entry.id, confirmed)
            .map_err(helper_error_to_command_error)?;
        emit_log(&app_log, "info", res.message.clone());
        Ok(res)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Helper removal worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn rollback_helper_binary_command(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    helper_id: String,
    confirmed: bool,
    operation_id: Option<String>,
) -> Result<HelperRollbackResult, PythonCommandError> {
    let entry = helper_binaries::lookup_helper_binary(&helper_id)
        .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?;
    let target_key = format!("helper:{}", entry.id);
    let (_op_id, _cancel, _guard) = op_registry.register_targeted_operation(
        "helper-rb",
        "helper_operation",
        &target_key,
        entry.id,
        operation_id.as_deref(),
    )?;
    let tools_root = helper_binaries::default_managed_tools_root()
        .map_err(model_backend_error_to_command_error)?;
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let res = helper_binaries::rollback_helper_binary_in_root(&tools_root, entry.id, confirmed)
            .map_err(helper_error_to_command_error)?;
        emit_log(&app_log, "info", res.message.clone());
        Ok(res)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Helper rollback worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub fn cancel_helper_operation(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    operation_id: String,
) -> Result<CancelPythonOperationResult, PythonCommandError> {
    let res = op_registry.cancel_operation_for_kind(&operation_id, Some("helper_operation"))?;
    emit_log(&app, "info", res.message.clone());
    Ok(res)
}

// =========================================================================
// Day 3 Parity Workflow: Native Plugins Lifecycle & MediaCore IPC
// =========================================================================

fn native_plugin_error_to_command_error(err: NativePluginOperationError) -> PythonCommandError {
    PythonCommandError::new(&err.code, err.message, true, err.hint)
}

#[tauri::command]
pub async fn install_or_update_native_plugin(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    plugin_id: String,
    signed_manifest_json: String,
    operation_id: Option<String>,
) -> Result<NativePluginProvisionResult, PythonCommandError> {
    let entry = native_plugins::lookup_native_plugin(&plugin_id)
        .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?;
    let target_key = format!("native_plugin:{}", entry.id);
    let (op_id, cancel_flag, _guard) = op_registry.register_targeted_operation(
        "plug-inst",
        "native_plugin_operation",
        &target_key,
        entry.id,
        operation_id.as_deref(),
    )?;

    let target_dir = native_plugins::default_mediacore_flex_plugins_dir()
        .map_err(model_backend_error_to_command_error)?;
    let state_root = native_plugins::default_managed_native_plugins_state_root()
        .map_err(model_backend_error_to_command_error)?;
    let state_arc = op_registry.state_arc();
    let app_prog = app.clone();
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let mut bridge = MonotonicProgressBridge::new(op_id.clone(), entry.id, |ev| {
            PythonOperationRegistry::update_progress_in_state(&state_arc, &ev);
            let _ = app_prog.emit("pm-progress", ev);
        });
        bridge.on_progress(
            &format!("Checking trusted release policy & MediaCore permissions for '{}'...", entry.display_name),
            1,
            None,
            None,
            false,
        );
        let mut pcb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>, done: bool| {
            bridge.on_progress(stage, pct, got, total, done);
        };
        let mut lcb = |lvl: &str, msg: &str| {
            emit_log(&app_log, lvl, msg.to_string());
        };
        let res = native_plugins::install_native_plugin_in_roots(
            &target_dir,
            &state_root,
            entry.id,
            &op_id,
            &signed_manifest_json,
            Some(&cancel_flag),
            Some(&mut pcb),
            Some(&mut lcb),
        );
        match res {
            Ok(ok) => {
                bridge.ensure_done(&ok.message);
                emit_log(&app_log, "info", ok.message.clone());
                Ok(ok)
            }
            Err(err) => {
                let cmd_err = native_plugin_error_to_command_error(err);
                bridge.ensure_done(&cmd_err.message);
                emit_log(&app_log, "warn", cmd_err.message.clone());
                Err(cmd_err)
            }
        }
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Native plug-in install worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn remove_native_plugin_command(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    plugin_id: String,
    confirmed: bool,
    operation_id: Option<String>,
) -> Result<NativePluginRemoveResult, PythonCommandError> {
    let entry = native_plugins::lookup_native_plugin(&plugin_id)
        .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?;
    let target_key = format!("native_plugin:{}", entry.id);
    let (_op_id, _cancel, _guard) = op_registry.register_targeted_operation(
        "plug-rm",
        "native_plugin_operation",
        &target_key,
        entry.id,
        operation_id.as_deref(),
    )?;
    let target_dir = native_plugins::default_mediacore_flex_plugins_dir()
        .map_err(model_backend_error_to_command_error)?;
    let state_root = native_plugins::default_managed_native_plugins_state_root()
        .map_err(model_backend_error_to_command_error)?;
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let res = native_plugins::remove_native_plugin_in_roots(
            &target_dir,
            &state_root,
            entry.id,
            confirmed,
        )
        .map_err(native_plugin_error_to_command_error)?;
        emit_log(&app_log, "info", res.message.clone());
        Ok(res)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Native plug-in removal worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn rollback_native_plugin_command(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    plugin_id: String,
    confirmed: bool,
    operation_id: Option<String>,
) -> Result<NativePluginRollbackResult, PythonCommandError> {
    let entry = native_plugins::lookup_native_plugin(&plugin_id)
        .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?;
    let target_key = format!("native_plugin:{}", entry.id);
    let (_op_id, _cancel, _guard) = op_registry.register_targeted_operation(
        "plug-rb",
        "native_plugin_operation",
        &target_key,
        entry.id,
        operation_id.as_deref(),
    )?;
    let target_dir = native_plugins::default_mediacore_flex_plugins_dir()
        .map_err(model_backend_error_to_command_error)?;
    let state_root = native_plugins::default_managed_native_plugins_state_root()
        .map_err(model_backend_error_to_command_error)?;
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let res = native_plugins::rollback_native_plugin_in_roots(
            &target_dir,
            &state_root,
            entry.id,
            confirmed,
        )
        .map_err(native_plugin_error_to_command_error)?;
        emit_log(&app_log, "info", res.message.clone());
        Ok(res)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Native plug-in rollback worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn cleanup_native_plugin_staging_command(
    app: AppHandle,
) -> Result<NativePluginStagingCleanupResult, PythonCommandError> {
    let target_dir = native_plugins::default_mediacore_flex_plugins_dir()
        .map_err(model_backend_error_to_command_error)?;
    let state_root = native_plugins::default_managed_native_plugins_state_root()
        .map_err(model_backend_error_to_command_error)?;
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let res = native_plugins::cleanup_abandoned_native_plugin_staging_in_roots(
            &target_dir,
            &state_root,
        )
        .map_err(native_plugin_error_to_command_error)?;
        emit_log(&app_log, "info", res.message.clone());
        Ok(res)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Native plug-in staging cleanup worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub fn cancel_native_plugin_operation(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    operation_id: String,
) -> Result<CancelPythonOperationResult, PythonCommandError> {
    let res =
        op_registry.cancel_operation_for_kind(&operation_id, Some("native_plugin_operation"))?;
    emit_log(&app, "info", res.message.clone());
    Ok(res)
}

// =========================================================================
// Day 4 Parity Workflow: Companion Flex Apps Lifecycle & Safe Launch IPC
// =========================================================================

fn companion_app_error_to_command_error(err: CompanionAppOperationError) -> PythonCommandError {
    PythonCommandError::new(&err.code, err.message, true, err.hint)
}

#[tauri::command]
pub async fn install_or_update_companion_app(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    app_id: String,
    signed_manifest_json: String,
    operation_id: Option<String>,
) -> Result<CompanionAppProvisionResult, PythonCommandError> {
    let entry = companion_apps::lookup_companion_app(&app_id)
        .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?;
    let target_key = format!("companion_app:{}", entry.id);
    let (op_id, cancel_flag, _guard) = op_registry.register_targeted_operation(
        "app-inst",
        "companion_app_operation",
        &target_key,
        entry.id,
        operation_id.as_deref(),
    )?;

    let apps_root = companion_apps::default_managed_companion_apps_root()
        .map_err(model_backend_error_to_command_error)?;
    let state_root = companion_apps::default_managed_companion_apps_state_root()
        .map_err(model_backend_error_to_command_error)?;
    let state_arc = op_registry.state_arc();
    let app_prog = app.clone();
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let mut bridge = MonotonicProgressBridge::new(op_id.clone(), entry.id, |ev| {
            PythonOperationRegistry::update_progress_in_state(&state_arc, &ev);
            let _ = app_prog.emit("pm-progress", ev);
        });
        bridge.on_progress(
            &format!("Checking trusted release policy for '{}'...", entry.display_name),
            1,
            None,
            None,
            false,
        );
        let mut pcb = |stage: &str, pct: u8, got: Option<u64>, total: Option<u64>, done: bool| {
            bridge.on_progress(stage, pct, got, total, done);
        };
        let mut lcb = |lvl: &str, msg: &str| {
            emit_log(&app_log, lvl, msg.to_string());
        };
        let res = companion_apps::install_companion_app_in_roots(
            &apps_root,
            &state_root,
            entry.id,
            &op_id,
            &signed_manifest_json,
            Some(&cancel_flag),
            Some(&mut pcb),
            Some(&mut lcb),
        );
        match res {
            Ok(ok) => {
                bridge.ensure_done(&ok.message);
                emit_log(&app_log, "info", ok.message.clone());
                Ok(ok)
            }
            Err(err) => {
                let cmd_err = companion_app_error_to_command_error(err);
                bridge.ensure_done(&cmd_err.message);
                emit_log(&app_log, "warn", cmd_err.message.clone());
                Err(cmd_err)
            }
        }
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Companion app install worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn launch_companion_app_command(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    app_id: String,
    operation_id: Option<String>,
) -> Result<CompanionAppLaunchResult, PythonCommandError> {
    let entry = companion_apps::lookup_companion_app(&app_id)
        .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?;
    let target_key = format!("companion_app:{}", entry.id);
    let (_op_id, _cancel, _guard) = op_registry.register_targeted_operation(
        "app-open",
        "companion_app_operation",
        &target_key,
        entry.id,
        operation_id.as_deref(),
    )?;
    let apps_root = companion_apps::default_managed_companion_apps_root()
        .map_err(model_backend_error_to_command_error)?;
    let state_root = companion_apps::default_managed_companion_apps_state_root()
        .map_err(model_backend_error_to_command_error)?;
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let res = companion_apps::launch_companion_app_in_roots(&apps_root, &state_root, entry.id)
            .map_err(companion_app_error_to_command_error)?;
        emit_log(&app_log, "info", res.message.clone());
        Ok(res)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Companion app launch worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn remove_companion_app_command(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    app_id: String,
    confirmed: bool,
    operation_id: Option<String>,
) -> Result<CompanionAppRemoveResult, PythonCommandError> {
    let entry = companion_apps::lookup_companion_app(&app_id)
        .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?;
    let target_key = format!("companion_app:{}", entry.id);
    let (_op_id, _cancel, _guard) = op_registry.register_targeted_operation(
        "app-rm",
        "companion_app_operation",
        &target_key,
        entry.id,
        operation_id.as_deref(),
    )?;
    let apps_root = companion_apps::default_managed_companion_apps_root()
        .map_err(model_backend_error_to_command_error)?;
    let state_root = companion_apps::default_managed_companion_apps_state_root()
        .map_err(model_backend_error_to_command_error)?;
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let res = companion_apps::remove_companion_app_in_roots(
            &apps_root,
            &state_root,
            entry.id,
            confirmed,
        )
        .map_err(companion_app_error_to_command_error)?;
        emit_log(&app_log, "info", res.message.clone());
        Ok(res)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Companion app removal worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn rollback_companion_app_command(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    app_id: String,
    confirmed: bool,
    operation_id: Option<String>,
) -> Result<CompanionAppRollbackResult, PythonCommandError> {
    let entry = companion_apps::lookup_companion_app(&app_id)
        .map_err(|e| PythonCommandError::new("invalid_input", e, true, None))?;
    let target_key = format!("companion_app:{}", entry.id);
    let (_op_id, _cancel, _guard) = op_registry.register_targeted_operation(
        "app-rb",
        "companion_app_operation",
        &target_key,
        entry.id,
        operation_id.as_deref(),
    )?;
    let apps_root = companion_apps::default_managed_companion_apps_root()
        .map_err(model_backend_error_to_command_error)?;
    let state_root = companion_apps::default_managed_companion_apps_state_root()
        .map_err(model_backend_error_to_command_error)?;
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let res = companion_apps::rollback_companion_app_in_roots(
            &apps_root,
            &state_root,
            entry.id,
            confirmed,
        )
        .map_err(companion_app_error_to_command_error)?;
        emit_log(&app_log, "info", res.message.clone());
        Ok(res)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Companion app rollback worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub async fn cleanup_companion_app_staging_command(
    app: AppHandle,
) -> Result<CompanionAppStagingCleanupResult, PythonCommandError> {
    let apps_root = companion_apps::default_managed_companion_apps_root()
        .map_err(model_backend_error_to_command_error)?;
    let state_root = companion_apps::default_managed_companion_apps_state_root()
        .map_err(model_backend_error_to_command_error)?;
    let app_log = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let res = companion_apps::cleanup_abandoned_companion_app_staging_in_roots(
            &apps_root,
            &state_root,
        )
        .map_err(companion_app_error_to_command_error)?;
        emit_log(&app_log, "info", res.message.clone());
        Ok(res)
    })
    .await
    .map_err(|e| {
        PythonCommandError::new(
            "internal_error",
            format!("Companion app staging cleanup worker failed: {}", e),
            true,
            None,
        )
    })?
}

#[tauri::command]
pub fn cancel_companion_app_operation(
    app: AppHandle,
    op_registry: State<'_, PythonOperationRegistry>,
    operation_id: String,
) -> Result<CancelPythonOperationResult, PythonCommandError> {
    let res =
        op_registry.cancel_operation_for_kind(&operation_id, Some("companion_app_operation"))?;
    emit_log(&app, "info", res.message.clone());
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_existing_folder_rejects_relative_unc_traversal_and_files() {
        let base = std::env::temp_dir().join(format!(
            "fpm_cmd_folder_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let file_path = base.join("sample.txt");
        std::fs::write(&file_path, b"hello").unwrap();

        for bad in [
            "",
            ".",
            "relative\\folder",
            "\\\\server\\share\\folder",
            "C:\\Windows\\..\\Windows\\System32",
            "C:\\Temp\\CON",
            &file_path.to_string_lossy(),
        ] {
            assert!(
                open_existing_folder(bad.to_string()).is_err(),
                "expected open_existing_folder to reject '{}'",
                bad
            );
        }

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn resolves_trusted_windows_system_executables() {
        for k in ["powershell", "cmd", "icacls", "where", "explorer"] {
            let exe = storage::resolve_system_executable(k).expect("system exe resolves");
            assert!(exe.is_absolute());
            assert!(exe.is_file());
        }
        assert!(storage::resolve_system_executable("unknown_bin").is_err());
    }

    #[test]
    fn quarantine_and_restore_command_cores_enforce_confirmation() {
        let base = std::env::temp_dir().join(format!(
            "fpm_cmd_q_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let user_root = base.join("user_cep");
        let local_data = base.join("local_data");
        let ext = user_root.join("com.dup.test");
        std::fs::create_dir_all(ext.join("CSXS")).unwrap();
        std::fs::write(
            ext.join("CSXS").join("manifest.xml"),
            r#"<ExtensionManifest ExtensionBundleId="com.dup.test" ExtensionBundleVersion="1.0.0" ExtensionBundleName="Dup"/>"#,
        )
        .unwrap();

        let roots = vec![("user".to_string(), user_root.clone())];

        assert!(quarantine_duplicate_cep_core(
            &roots,
            &local_data,
            &ext.to_string_lossy(),
            None,
            None,
            false,
        )
        .is_err());

        let q = quarantine_duplicate_cep_core(
            &roots,
            &local_data,
            &ext.to_string_lossy(),
            None,
            None,
            true,
        )
        .expect("confirmed quarantine core succeeds");
        assert!(!ext.exists());

        assert!(restore_quarantined_cep_core(&roots, &local_data, &q.quarantine_id, false).is_err());
        let r = restore_quarantined_cep_core(&roots, &local_data, &q.quarantine_id, true)
            .expect("confirmed restore core succeeds");
        assert!(Path::new(&r.restored_path).is_dir());

        let _ = std::fs::remove_dir_all(&base);
    }

    fn fresh_cmd_temp_dir(prefix: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("{}_{}_{}", prefix, std::process::id(), nanos));
        std::fs::create_dir_all(&dir).unwrap();
        crate::storage::strip_verbatim_disk_prefix(&std::fs::canonicalize(&dir).unwrap()).unwrap()
    }

    #[test]
    fn step4_1_and_2_ipc_argument_validation_and_unknown_module_group_rejection() {
        let base = fresh_cmd_temp_dir("fpm_step4_ipc_val");
        let managed_root = base.join("python_envs");
        python_environment::validate_managed_root(&managed_root, true).unwrap();

        // Invalid operation IDs rejected
        for bad_op in ["", "ab", "op;calc", "../op", "-leading", "trailing_"] {
            assert_eq!(
                validate_operation_id(bad_op).unwrap_err().code,
                "invalid_input"
            );
        }

        // Invalid env_ids rejected across IPC cores
        for bad_env in ["", "../escape", r"C:\Python312", r"\\server\share", "CON"] {
            assert_eq!(
                inspect_managed_python_environment_core(Some(&managed_root), bad_env)
                    .unwrap_err()
                    .code,
                "invalid_input"
            );
            assert_eq!(
                get_python_packages_status_core(Some(&managed_root), bad_env)
                    .unwrap_err()
                    .code,
                "invalid_input"
            );
            assert_eq!(
                remove_managed_python_environment_core(Some(&managed_root), bad_env, true)
                    .unwrap_err()
                    .code,
                "invalid_input"
            );
        }

        // Unknown / injected module and group IDs rejected before touching anything
        let reg = PythonOperationRegistry::default();
        let valid_env_id = "env-default-1234567890ab";
        for bad_mod in ["", "requests", "numpy==1.26", "torch;calc", "--trusted-host"] {
            let err = install_python_feature_module_core(
                Some(&managed_root),
                &reg,
                valid_env_id,
                bad_mod,
                None,
                |_| {},
                |_, _| {},
            )
            .unwrap_err();
            assert_eq!(err.code, "invalid_input");
            assert_eq!(reg.active_count(), 0);

            let err_un = uninstall_python_feature_module_core(
                Some(&managed_root),
                &reg,
                valid_env_id,
                bad_mod,
                None,
                |_| {},
                |_, _| {},
            )
            .unwrap_err();
            assert_eq!(err_un.code, "invalid_input");
            assert_eq!(reg.active_count(), 0);
        }

        for bad_grp in ["", "all", "../captions", "imagen;whoami"] {
            let err = install_python_feature_group_core(
                Some(&managed_root),
                &reg,
                valid_env_id,
                bad_grp,
                None,
                |_| {},
                |_, _| {},
            )
            .unwrap_err();
            assert_eq!(err.code, "invalid_input");
            assert_eq!(reg.active_count(), 0);
        }

        // Empty or non-Python interpreter path rejected
        assert_eq!(
            get_python_interpreter_details_core("").unwrap_err().code,
            "invalid_input"
        );
        assert!(create_managed_python_environment_core(
            Some(&managed_root),
            r"C:\Windows\System32\cmd.exe",
            None
        )
        .is_err());

        let _ = python_environment::remove_dir_no_follow(&base);
    }

    #[test]
    fn step4_3_environment_removal_and_repair_confirmation_gates() {
        let base = fresh_cmd_temp_dir("fpm_step4_confirm");
        let managed_root = base.join("python_envs");
        python_environment::validate_managed_root(&managed_root, true).unwrap();

        let env_id = "env-default-abcdef123456";
        let env_dir = managed_root.join(env_id);
        std::fs::create_dir_all(&env_dir).unwrap();

        let err_rm =
            remove_managed_python_environment_core(Some(&managed_root), env_id, false).unwrap_err();
        assert_eq!(err_rm.code, "confirmation_required");
        assert!(err_rm.recoverable);
        assert!(env_dir.is_dir());

        let err_rep =
            repair_managed_python_environment_core(Some(&managed_root), env_id, None, false)
                .unwrap_err();
        assert_eq!(err_rep.code, "confirmation_required");
        assert!(err_rep.recoverable);
        assert!(env_dir.is_dir());

        let _ = python_environment::remove_dir_no_follow(&base);
    }

    #[test]
    fn step4_4_and_5_interpreter_selection_clearing_and_settings_backward_compat() {
        let base = fresh_cmd_temp_dir("fpm_step4_settings");
        let cfg_dir = base.join("cfg");
        let managed_root = base.join("python_envs");
        std::fs::create_dir_all(&cfg_dir).unwrap();

        // Backward-compatible load of legacy settings.json lacking newer optional fields
        let legacy_json = r#"{
            "cep_debug_mode": false,
            "last_page": "settings"
        }"#;
        std::fs::write(storage::settings_file_path(&cfg_dir), legacy_json).unwrap();
        let (loaded, persisted, _) = storage::load_or_default(&cfg_dir).unwrap();
        assert!(persisted);
        assert!(!loaded.cep_debug_mode);
        assert_eq!(loaded.last_page, "settings");
        assert!(loaded.active_python_path.is_none());

        // Reject arbitrary unverified interpreter path selection
        assert!(select_python_interpreter_core(
            &cfg_dir,
            r"C:\Windows\System32\cmd.exe",
            Some(&managed_root)
        )
        .is_err());

        // Discovery must NOT silently overwrite active_python_path
        let disc_before = discover_python_interpreters_core(&cfg_dir).unwrap();
        assert!(disc_before.selected_executable.is_none());
        let (still_none, _, _) = storage::load_or_default(&cfg_dir).unwrap();
        assert!(still_none.active_python_path.is_none());

        // If a valid host Python exists, test selecting, creating env, and clearing without deleting env
        if let Some(first_ok) = disc_before
            .interpreters
            .iter()
            .find(|i| i.supported_python && i.has_venv && !i.is_embedded_pth && !i.is_venv)
        {
            let created = create_managed_python_environment_core(
                Some(&managed_root),
                &first_ok.executable,
                Some("default"),
            )
            .unwrap();
            assert!(Path::new(&created.environment_path).is_dir());

            let sel =
                select_python_interpreter_core(&cfg_dir, &first_ok.executable, Some(&managed_root))
                    .unwrap();
            assert_eq!(
                sel.selected_executable.as_deref(),
                Some(first_ok.executable.as_str())
            );
            assert_eq!(sel.preserved_environments_count, 1);

            let disc_after_sel = discover_python_interpreters_core(&cfg_dir).unwrap();
            assert_eq!(
                disc_after_sel.selected_executable.as_deref(),
                Some(first_ok.executable.as_str())
            );
            assert_eq!(disc_after_sel.selected_interpreter_valid, Some(true));

            // Clearing interpreter must NOT delete managed environments
            let cleared =
                clear_selected_python_interpreter_core(&cfg_dir, Some(&managed_root)).unwrap();
            assert!(cleared.selected_executable.is_none());
            assert_eq!(cleared.preserved_environments_count, 1);
            assert!(Path::new(&created.environment_path).is_dir());

            // Existing non-python settings remain preserved
            let (after_clear, _, _) = storage::load_or_default(&cfg_dir).unwrap();
            assert!(!after_clear.cep_debug_mode);
            assert_eq!(after_clear.last_page, "settings");
            assert!(after_clear.active_python_path.is_none());
        }

        let _ = python_environment::remove_dir_no_follow(&base);
    }

    #[test]
    fn step4_6_structured_error_conversion_and_redaction() {
        let conf = PythonCommandError::from_backend_error(
            "Explicit confirmation is required before removing a managed Python environment.",
        );
        assert_eq!(conf.code, "confirmation_required");
        assert!(conf.recoverable);
        assert!(conf.recovery_hint.is_some());

        let lock = PythonCommandError::from_backend_error(
            "Another operation is already in progress for managed environment 'env-a'.",
        );
        assert_eq!(lock.code, "lock_contended");

        let untrusted = PythonCommandError::from_backend_error(
            "Refusing removal of untrusted environment: SHA-256 mismatch",
        );
        assert_eq!(untrusted.code, "untrusted_environment");
        assert!(!untrusted.recoverable);

        let redacted = PythonCommandError::from_backend_error(
            "Failed accessing https://alice:secret123@example.com/pkg token=abc123",
        );
        assert!(!redacted.message.contains("secret123"));
        assert!(!redacted.message.contains("abc123"));
        assert!(redacted.message.contains("[REDACTED]"));
    }

    #[test]
    fn step4_7_progress_event_operation_id_monotonic_and_no_duplicates() {
        let mut events: Vec<BackendProgressEvent> = Vec::new();
        let mut bridge = MonotonicProgressBridge::new("py-pkg-install-7", "env-captions-1", |ev| {
            events.push(ev);
        });

        bridge.on_progress("Validating...", 10, None, None, false);
        bridge.on_progress("Regressing pct ignored", 5, None, None, false);
        bridge.on_progress("Installing...", 60, Some(1), Some(2), false);
        bridge.on_progress("Done", 100, Some(2), Some(2), true);
        // Duplicate done or ensure_done after done must be suppressed
        bridge.on_progress("Duplicate done", 100, None, None, true);
        bridge.ensure_done("Fallback done");

        assert_eq!(events.len(), 4);
        assert!(events.iter().all(|e| e.job_id == "py-pkg-install-7"));
        assert!(events
            .iter()
            .all(|e| e.target_id.as_deref() == Some("env-captions-1")));
        assert_eq!(events.iter().map(|e| e.pct).collect::<Vec<_>>(), vec![10, 10, 60, 100]);
        assert_eq!(events.iter().filter(|e| e.done).count(), 1);
    }

    #[test]
    fn step4_8_and_9_cancellation_routing_and_concurrent_operation_isolation() {
        let reg = PythonOperationRegistry::default();
        let (op1, flag1, guard1) = reg.register_operation("py-pkg-install", Some("op-alpha")).unwrap();
        let (op2, flag2, guard2) = reg.register_operation("py-pkg-install", Some("op-beta")).unwrap();

        assert_eq!(op1, "op-alpha");
        assert_eq!(op2, "op-beta");
        assert_eq!(reg.active_count(), 2);

        // Duplicate active operation ID fails closed
        let dup = reg.register_operation("py-pkg-install", Some("op-alpha"));
        assert!(dup.is_err());
        assert_eq!(dup.err().unwrap().code, "lock_contended");

        // Cancelling op-alpha must ONLY flip flag1, leaving flag2 untouched
        let cancel_res = reg.cancel_operation("op-alpha").unwrap();
        assert!(cancel_res.found);
        assert!(cancel_res.cancelled);
        assert!(flag1.load(Ordering::Acquire));
        assert!(!flag2.load(Ordering::Acquire));

        // Cancelling unknown operation reports found=false cleanly
        let missing_res = reg.cancel_operation("op-does-not-exist").unwrap();
        assert!(!missing_res.found);
        assert!(!missing_res.cancelled);

        // Dropping guards removes operations cleanly so IDs can be reused
        drop(guard1);
        assert_eq!(reg.active_count(), 1);
        drop(guard2);
        assert_eq!(reg.active_count(), 0);
    }

    #[test]
    fn step4_m5_1_catalog_dir_and_input_validation() {
        let all = list_model_catalog_core(None, None).unwrap();
        assert_eq!(all.len(), 16);
        for item in &all {
            assert!(!item.metadata_verified);
            assert!(item.source.is_none());
            assert!(item.expected_sha256.is_none());
            assert!(item.expected_size_bytes.is_none());
        }

        assert_eq!(list_model_catalog_core(Some("whisper"), None).unwrap().len(), 10);
        assert_eq!(list_model_catalog_core(Some("rembg"), None).unwrap().len(), 4);
        assert_eq!(list_model_catalog_core(None, Some("imagen")).unwrap().len(), 2);
        assert_eq!(
            list_model_catalog_core(Some("whisper"), Some("captions"))
                .unwrap()
                .len(),
            10
        );
        assert_eq!(
            list_model_catalog_core(Some("whisper"), Some("bgremove"))
                .unwrap()
                .len(),
            0
        );

        assert_eq!(
            list_model_catalog_core(Some("invalid-cat"), None)
                .unwrap_err()
                .code,
            "invalid_input"
        );
        assert_eq!(
            list_model_catalog_core(None, Some("unknown-feature"))
                .unwrap_err()
                .code,
            "invalid_input"
        );

        let base = fresh_cmd_temp_dir("fpm_step4_m5_val");
        let models_root = base.join("models");
        let reg = PythonOperationRegistry::default();

        // get_managed_models_dir_info must stay read-only when root does not exist yet
        let info = get_managed_models_dir_info_core(Some(&models_root)).unwrap();
        assert!(!info.root_exists);
        assert!(!models_root.exists());
        assert!(info.available_disk_bytes > 0);

        for bad_id in ["", "../whisper-tiny", "CON", "ffmpeg", "hf:stabilityai/sd-turbo"] {
            assert_eq!(
                inspect_managed_model_core(Some(&models_root), bad_id)
                    .unwrap_err()
                    .code,
                "invalid_input"
            );
            assert_eq!(
                download_managed_model_core(
                    Some(&models_root),
                    &reg,
                    bad_id,
                    None,
                    false,
                    |_| {},
                    |_, _| {}
                )
                .unwrap_err()
                .code,
                "invalid_input"
            );
            assert_eq!(
                delete_managed_model_core(Some(&models_root), &reg, bad_id, true)
                    .unwrap_err()
                    .code,
                "invalid_input"
            );
            assert_eq!(
                inspect_model_interrupted_staging_core(Some(&models_root), Some(bad_id))
                    .unwrap_err()
                    .code,
                "invalid_input"
            );
            assert_eq!(
                cleanup_interrupted_model_staging_core(Some(&models_root), &reg, bad_id, true)
                    .unwrap_err()
                    .code,
                "invalid_input"
            );
        }

        for bad_op in ["", "ab", "../bad", "op;whoami", "-bad"] {
            assert_eq!(
                reg.get_model_operation_status(bad_op).unwrap_err().code,
                "invalid_input"
            );
            assert_eq!(
                reg.cancel_operation_for_kind(bad_op, Some("model_download"))
                    .unwrap_err()
                    .code,
                "invalid_input"
            );
        }

        let _ = python_environment::remove_dir_no_follow(&base);
    }

    #[test]
    fn step4_m5_2_unresolved_metadata_rejected_and_error_redacted() {
        let base = fresh_cmd_temp_dir("fpm_step4_m5_unresolved");
        let models_root = base.join("models");
        let reg = PythonOperationRegistry::default();

        for model_id in ["whisper-turbo", "u2net", "hf-stabilityai-sd-turbo"] {
            let mut events: Vec<BackendProgressEvent> = Vec::new();
            let err = download_managed_model_core(
                Some(&models_root),
                &reg,
                model_id,
                Some("mdl-dl-unresolved-1"),
                false,
                |ev| events.push(ev),
                |_, _| {},
            )
            .unwrap_err();
            assert_eq!(err.code, "unresolved_metadata");
            assert!(!err.recoverable);
            assert_eq!(reg.active_count(), 0);
            assert_eq!(events.len(), 1);
            assert!(events[0].done);
            assert_eq!(events[0].job_id, "mdl-dl-unresolved-1");
            assert_eq!(events[0].target_id.as_deref(), Some(model_id));

            let insp = inspect_managed_model_core(Some(&models_root), model_id).unwrap();
            assert_eq!(insp.install_state, model_manager::ModelInstallState::NotInstalled);
            assert!(!insp.artifact_present);
        }

        let err = model_download_error_to_command_error(ModelDownloadError {
            kind: ModelDownloadErrorKind::NetworkError,
            message: "Failed fetching https://user:secret99@cdn.example.invalid/m.pt?token=tok123"
                .to_string(),
            partial_preserved: false,
            staging_dir: None,
            bytes_written: 0,
        });
        assert!(!err.message.contains("secret99"));
        assert!(!err.message.contains("tok123"));
        assert!(err.message.contains("[REDACTED]"));

        let _ = python_environment::remove_dir_no_follow(&base);
    }

    #[test]
    fn step4_m5_3_duplicate_operation_rejection_and_target_isolation() {
        let base = fresh_cmd_temp_dir("fpm_step4_m5_dup");
        let models_root = base.join("models");
        let reg = PythonOperationRegistry::default();

        let (op1, _flag1, guard1) = reg
            .register_targeted_operation(
                "mdl-dl",
                "model_download",
                &model_target_lock_key("whisper-tiny"),
                "whisper-tiny",
                Some("mdl-dl-one"),
            )
            .unwrap();
        let (op2, _flag2, guard2) = reg
            .register_targeted_operation(
                "mdl-dl",
                "model_download",
                &model_target_lock_key("u2net"),
                "u2net",
                Some("mdl-dl-two"),
            )
            .unwrap();
        assert_eq!(op1, "mdl-dl-one");
        assert_eq!(op2, "mdl-dl-two");
        assert_eq!(reg.active_count(), 2);

        // Same model with a different operation ID must fail closed
        let dup_model = reg.register_targeted_operation(
            "mdl-dl",
            "model_download",
            &model_target_lock_key("whisper-tiny"),
            "whisper-tiny",
            Some("mdl-dl-other"),
        );
        assert_eq!(dup_model.err().unwrap().code, "lock_contended");

        // Different model with an already-active operation ID must fail closed
        let dup_op_id = reg.register_targeted_operation(
            "mdl-dl",
            "model_download",
            &model_target_lock_key("silueta"),
            "silueta",
            Some("mdl-dl-one"),
        );
        assert_eq!(dup_op_id.err().unwrap().code, "lock_contended");

        // Delete & staging cleanup on active model must be blocked by registry guard
        assert_eq!(
            delete_managed_model_core(Some(&models_root), &reg, "whisper-tiny", true)
                .unwrap_err()
                .code,
            "lock_contended"
        );
        assert_eq!(
            cleanup_interrupted_model_staging_core(Some(&models_root), &reg, "whisper-tiny", true)
                .unwrap_err()
                .code,
            "lock_contended"
        );

        drop(guard1);
        drop(guard2);
        assert_eq!(reg.active_count(), 0);

        // Once dropped, model target can be registered again cleanly
        let (_op3, _f3, guard3) = reg
            .register_targeted_operation(
                "mdl-dl",
                "model_download",
                &model_target_lock_key("whisper-tiny"),
                "whisper-tiny",
                Some("mdl-dl-one"),
            )
            .unwrap();
        drop(guard3);

        let _ = python_environment::remove_dir_no_follow(&base);
    }

    #[test]
    fn step4_m5_4_cancellation_and_cross_kind_isolation() {
        let reg = PythonOperationRegistry::default();
        let (_py_id, py_flag, py_guard) =
            reg.register_operation("py-pkg-install", Some("py-pkg-1")).unwrap();
        let (_m1_id, m1_flag, m1_guard) = reg
            .register_targeted_operation(
                "mdl-dl",
                "model_download",
                &model_target_lock_key("whisper-tiny"),
                "whisper-tiny",
                Some("mdl-dl-alpha"),
            )
            .unwrap();
        let (_m2_id, m2_flag, m2_guard) = reg
            .register_targeted_operation(
                "mdl-dl",
                "model_download",
                &model_target_lock_key("u2net"),
                "u2net",
                Some("mdl-dl-beta"),
            )
            .unwrap();

        // Model cancel must NOT cancel Python op; Python cancel must NOT cancel Model op
        let cross1 = reg
            .cancel_operation_for_kind("py-pkg-1", Some("model_download"))
            .unwrap();
        assert!(!cross1.found);
        assert!(!cross1.cancelled);
        assert!(!py_flag.load(Ordering::Acquire));

        let cross2 = reg.cancel_operation("mdl-dl-alpha").unwrap();
        assert!(!cross2.found);
        assert!(!cross2.cancelled);
        assert!(!m1_flag.load(Ordering::Acquire));

        // Status lookup must not expose Python op as a model op
        assert!(!reg.get_model_operation_status("py-pkg-1").unwrap().found);
        let listed = reg.list_active_model_operations().unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(
            listed
                .iter()
                .map(|s| s.operation_id.as_str())
                .collect::<Vec<_>>(),
            vec!["mdl-dl-alpha", "mdl-dl-beta"]
        );

        // Cancelling mdl-dl-alpha flips ONLY m1_flag
        let ok_cancel = reg
            .cancel_operation_for_kind("mdl-dl-alpha", Some("model_download"))
            .unwrap();
        assert!(ok_cancel.found);
        assert!(ok_cancel.cancelled);
        assert!(m1_flag.load(Ordering::Acquire));
        assert!(!m2_flag.load(Ordering::Acquire));
        assert!(!py_flag.load(Ordering::Acquire));

        let st_a = reg.get_model_operation_status("mdl-dl-alpha").unwrap();
        assert!(st_a.found);
        assert!(st_a.cancelled);
        assert_eq!(st_a.model_id, "whisper-tiny");

        drop(m1_guard);
        drop(m2_guard);
        drop(py_guard);
        assert_eq!(reg.active_count(), 0);
    }

    #[test]
    fn step4_m5_5_spawn_blocking_progress_isolation_and_live_cancellation() {
        use sha2::{Digest, Sha256};
        use std::io::{Read, Write};

        let base = fresh_cmd_temp_dir("fpm_step4_m5_spawn");
        let models_root = base.join("models");
        model_manager::validate_managed_models_root(&models_root, true).unwrap();

        let payload_a: Vec<u8> = (0..(192 * 1024)).map(|i| (i % 251) as u8).collect();
        let sha_a = hex::encode(Sha256::digest(&payload_a));
        let sha_a_static: &'static str = Box::leak(sha_a.clone().into_boxed_str());

        let payload_b: Vec<u8> = (0..(256 * 1024)).map(|i| ((i * 7) % 241) as u8).collect();
        let sha_b = hex::encode(Sha256::digest(&payload_b));
        let sha_b_static: &'static str = Box::leak(sha_b.clone().into_boxed_str());

        let mut entry_a = model_manager::lookup_model_entry("whisper-tiny").unwrap().clone();
        entry_a.artifact_filename = Some("tiny.pt");
        entry_a.expected_size_bytes = Some(payload_a.len() as u64);
        entry_a.expected_sha256 = Some(sha_a_static);
        entry_a.source = Some(model_manager::ModelSourceMetadata {
            host: "cdn-a.example.invalid",
            https_url: "https://cdn-a.example.invalid/tiny.pt?token=secretA",
            supports_range: Some(true),
            manifest_signed: false,
        });
        entry_a.integrity_mode = model_manager::IntegrityMode::VerifiedSha256;
        entry_a.provenance = model_manager::ModelProvenance::VerifiedTrusted;
        entry_a.metadata_status = model_manager::ModelMetadataStatus::Verified;
        entry_a.metadata_verified = true;
        entry_a.availability = model_manager::ModelAvailability::VerifiedSourceReady;

        let mut entry_b = model_manager::lookup_model_entry("u2net").unwrap().clone();
        entry_b.artifact_filename = Some("u2net.onnx");
        entry_b.expected_size_bytes = Some(payload_b.len() as u64);
        entry_b.expected_sha256 = Some(sha_b_static);
        entry_b.source = Some(model_manager::ModelSourceMetadata {
            host: "cdn-b.example.invalid",
            https_url: "https://cdn-b.example.invalid/u2net.onnx?token=secretB",
            supports_range: Some(true),
            manifest_signed: false,
        });
        entry_b.integrity_mode = model_manager::IntegrityMode::VerifiedSha256;
        entry_b.provenance = model_manager::ModelProvenance::VerifiedTrusted;
        entry_b.metadata_status = model_manager::ModelMetadataStatus::Verified;
        entry_b.metadata_verified = true;
        entry_b.availability = model_manager::ModelAvailability::VerifiedSourceReady;

        let listener_a = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port_a = listener_a.local_addr().unwrap().port();
        let p_a_srv = payload_a.clone();
        let srv_a = std::thread::spawn(move || {
            let (mut s, _) = listener_a.accept().unwrap();
            let mut req = [0u8; 1024];
            let _ = s.read(&mut req);
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"a-1\"\r\nConnection: close\r\n\r\n",
                p_a_srv.len()
            );
            s.write_all(hdr.as_bytes()).unwrap();
            s.write_all(&p_a_srv).unwrap();
        });

        let listener_b = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port_b = listener_b.local_addr().unwrap().port();
        let p_b_srv = payload_b.clone();
        let (tx_b_cancelled, rx_b_cancelled) = std::sync::mpsc::channel::<()>();
        let srv_b = std::thread::spawn(move || {
            let (mut s, _) = listener_b.accept().unwrap();
            let mut req = [0u8; 1024];
            let _ = s.read(&mut req);
            let hdr = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: \"b-1\"\r\nConnection: close\r\n\r\n",
                p_b_srv.len()
            );
            let _ = s.write_all(hdr.as_bytes());
            let _ = s.write_all(&p_b_srv[..64 * 1024]);
            let _ = s.flush();
            let _ = rx_b_cancelled.recv();
            let _ = s.write_all(&p_b_srv[64 * 1024..65 * 1024]);
            let _ = s.flush();
        });

        let reg = Arc::new(PythonOperationRegistry::default());
        let events_a = Arc::new(Mutex::new(Vec::<BackendProgressEvent>::new()));
        let events_b = Arc::new(Mutex::new(Vec::<BackendProgressEvent>::new()));
        let logs = Arc::new(Mutex::new(Vec::<String>::new()));

        let (op_a, flag_a, guard_a) = reg
            .register_targeted_operation(
                "mdl-dl",
                "model_download",
                &model_target_lock_key("whisper-tiny"),
                "whisper-tiny",
                Some("mdl-dl-stream-a"),
            )
            .unwrap();
        let (op_b, flag_b, guard_b) = reg
            .register_targeted_operation(
                "mdl-dl",
                "model_download",
                &model_target_lock_key("u2net"),
                "u2net",
                Some("mdl-dl-stream-b"),
            )
            .unwrap();

        let (tx_b_chunk, rx_b_chunk) = std::sync::mpsc::channel::<()>();
        let (res_a, res_b) = tauri::async_runtime::block_on(async {
            let root_a = models_root.clone();
            let state_a = reg.state_arc();
            let ev_a = Arc::clone(&events_a);
            let logs_a = Arc::clone(&logs);
            let op_a_w = op_a.clone();

            let h_a = tauri::async_runtime::spawn_blocking(move || {
                let _keep = guard_a;
                let mut bridge = MonotonicProgressBridge::new(op_a_w, "whisper-tiny", |ev| {
                    PythonOperationRegistry::update_progress_in_state(&state_a, &ev);
                    ev_a.lock().unwrap().push(ev);
                });
                let mut pcb = |s: &str, p: u8, g: Option<u64>, t: Option<u64>, d: bool| {
                    bridge.on_progress(s, p, g, t, d);
                };
                let mut lcb = |_lvl: &str, msg: &str| {
                    logs_a
                        .lock()
                        .unwrap()
                        .push(model_manager::sanitize_model_log_text(msg));
                };
                let r = model_manager::download_with_test_entry_and_loopback_in_root(
                    &root_a,
                    &entry_a,
                    &ModelDownloadConfig::default(),
                    vec![("cdn-a.example.invalid", 443, port_a)],
                    Some(&flag_a),
                    Some(&mut pcb),
                    Some(&mut lcb),
                )
                .map_err(model_download_error_to_command_error);
                match &r {
                    Ok(_) => bridge.ensure_done("Download complete"),
                    Err(_) => bridge.ensure_done("Download rejected"),
                }
                r
            });

            let root_b = models_root.clone();
            let state_b = reg.state_arc();
            let ev_b = Arc::clone(&events_b);
            let logs_b = Arc::clone(&logs);
            let op_b_w = op_b.clone();

            let mut signaled_b = false;
            let h_b = tauri::async_runtime::spawn_blocking(move || {
                let _keep = guard_b;
                let mut bridge = MonotonicProgressBridge::new(op_b_w, "u2net", |ev| {
                    PythonOperationRegistry::update_progress_in_state(&state_b, &ev);
                    ev_b.lock().unwrap().push(ev);
                });
                let mut pcb = |s: &str, p: u8, g: Option<u64>, t: Option<u64>, d: bool| {
                    bridge.on_progress(s, p, g, t, d);
                    if !signaled_b && g.unwrap_or(0) >= 64 * 1024 {
                        signaled_b = true;
                        let _ = tx_b_chunk.send(());
                    }
                };
                let mut lcb = |_lvl: &str, msg: &str| {
                    logs_b
                        .lock()
                        .unwrap()
                        .push(model_manager::sanitize_model_log_text(msg));
                };
                let cfg_b = ModelDownloadConfig {
                    max_retries: 0,
                    ..Default::default()
                };
                let r = model_manager::download_with_test_entry_and_loopback_in_root(
                    &root_b,
                    &entry_b,
                    &cfg_b,
                    vec![("cdn-b.example.invalid", 443, port_b)],
                    Some(&flag_b),
                    Some(&mut pcb),
                    Some(&mut lcb),
                )
                .map_err(model_download_error_to_command_error);
                match &r {
                    Ok(_) => bridge.ensure_done("Download complete"),
                    Err(_) => bridge.ensure_done("Download cancelled"),
                }
                r
            });

            // Wait for client B to write its first 64 KB, then cancel ONLY op_b
            rx_b_chunk.recv().unwrap();
            let cancel_b = reg
                .cancel_operation_for_kind("mdl-dl-stream-b", Some("model_download"))
                .unwrap();
            assert!(cancel_b.cancelled);
            let _ = tx_b_cancelled.send(());

            (h_a.await.unwrap(), h_b.await.unwrap())
        });

        srv_a.join().unwrap();
        srv_b.join().unwrap();

        let ok_a = res_a.unwrap();
        assert_eq!(ok_a.actual_sha256, sha_a);

        let err_b = res_b.unwrap_err();
        assert_eq!(err_b.code, "operation_cancelled");

        assert_eq!(reg.active_count(), 0);

        // Progress isolation: events_a only carry op_a/whisper-tiny; events_b only carry op_b/u2net
        let evs_a = events_a.lock().unwrap();
        assert!(evs_a
            .iter()
            .all(|e| e.job_id == "mdl-dl-stream-a" && e.target_id.as_deref() == Some("whisper-tiny")));
        assert_eq!(evs_a.iter().filter(|e| e.done).count(), 1);

        let evs_b = events_b.lock().unwrap();
        assert!(evs_b
            .iter()
            .all(|e| e.job_id == "mdl-dl-stream-b" && e.target_id.as_deref() == Some("u2net")));
        assert_eq!(evs_b.iter().filter(|e| e.done).count(), 1);

        // Secret query strings must never leak into logs or progress stages
        for line in logs.lock().unwrap().iter() {
            assert!(!line.contains("secretA"));
            assert!(!line.contains("secretB"));
        }

        // u2net must NOT be installed; it remains PartialResumable
        let insp_b = inspect_managed_model_core(Some(&models_root), "u2net").unwrap();
        assert_eq!(
            insp_b.install_state,
            model_manager::ModelInstallState::PartialResumable
        );
        assert!(!insp_b.artifact_present);

        let _ = python_environment::remove_dir_no_follow(&base);
    }

    #[test]
    fn step4_m5_6_receipt_inspection_staging_cleanup_and_confirmed_deletion() {
        let base = fresh_cmd_temp_dir("fpm_step4_m5_lifecycle");
        let models_root = base.join("models");
        let canon_root = model_manager::validate_managed_models_root(&models_root, true).unwrap();
        let reg = PythonOperationRegistry::default();

        // 1. Seed interrupted staging for u2net and inspect via IPC core
        {
            let lock = model_manager::ModelOperationLock::acquire(&canon_root, "u2net").unwrap();
            let mut ws =
                model_manager::prepare_model_staging_in_root(&canon_root, "u2net", &lock, None)
                    .unwrap();
            std::fs::write(ws.staging_dir.join("payload.part"), vec![0x33; 4096]).unwrap();
            ws.preserve_interrupted_state();
        }

        let staging_view =
            inspect_model_interrupted_staging_core(Some(&models_root), Some("u2net")).unwrap();
        assert_eq!(staging_view.entries.len(), 1);
        assert_eq!(staging_view.entries[0].model_id, "u2net");
        assert_eq!(staging_view.entries[0].partial_file_bytes, 4096);

        let staging_all = inspect_model_interrupted_staging_core(Some(&models_root), None).unwrap();
        assert_eq!(staging_all.entries.len(), 1);

        // Unconfirmed staging cleanup fails closed
        assert_eq!(
            cleanup_interrupted_model_staging_core(Some(&models_root), &reg, "u2net", false)
                .unwrap_err()
                .code,
            "confirmation_required"
        );
        assert_eq!(
            inspect_model_interrupted_staging_core(Some(&models_root), Some("u2net"))
                .unwrap()
                .entries
                .len(),
            1
        );

        // Confirmed staging cleanup succeeds
        let cleaned =
            cleanup_interrupted_model_staging_core(Some(&models_root), &reg, "u2net", true)
                .unwrap();
        assert_eq!(cleaned.removed_dirs, 1);
        assert_eq!(
            inspect_managed_model_core(Some(&models_root), "u2net")
                .unwrap()
                .install_state,
            model_manager::ModelInstallState::NotInstalled
        );

        // 2. Promote staged unverified model -> inspection reflects InstalledUnverifiedSource
        {
            let lock = model_manager::ModelOperationLock::acquire(&canon_root, "silueta").unwrap();
            let ws =
                model_manager::prepare_model_staging_in_root(&canon_root, "silueta", &lock, None)
                    .unwrap();
            std::fs::write(ws.staging_dir.join("silueta.onnx"), b"local-import-bytes").unwrap();
            model_manager::promote_staged_model_in_root(ws, "silueta.onnx", &lock, false).unwrap();
        }

        let scan = scan_managed_models_core(Some(&models_root)).unwrap();
        assert_eq!(scan.total_installed_bytes, 18);
        let insp = inspect_managed_model_core(Some(&models_root), "silueta").unwrap();
        assert_eq!(
            insp.install_state,
            model_manager::ModelInstallState::InstalledUnverifiedSource
        );
        assert!(!insp.trusted_provenance);
        assert!(!insp.metadata_verified);

        // Unconfirmed deletion fails closed
        assert_eq!(
            delete_managed_model_core(Some(&models_root), &reg, "silueta", false)
                .unwrap_err()
                .code,
            "confirmation_required"
        );

        // Confirmed deletion removes owned model cleanly
        let deleted = delete_managed_model_core(Some(&models_root), &reg, "silueta", true).unwrap();
        assert!(deleted.deleted);
        assert_eq!(deleted.freed_bytes, 18);
        assert_eq!(
            inspect_managed_model_core(Some(&models_root), "silueta")
                .unwrap()
                .install_state,
            model_manager::ModelInstallState::NotInstalled
        );

        // Untrusted directory (missing receipt) refuses deletion even with confirmed=true
        let untrusted_dir = canon_root
            .join(model_manager::INSTALLED_MODELS_SUBDIR)
            .join("silueta");
        std::fs::create_dir_all(&untrusted_dir).unwrap();
        std::fs::write(untrusted_dir.join("untrusted.bin"), b"foreign").unwrap();
        let del_untrusted =
            delete_managed_model_core(Some(&models_root), &reg, "silueta", true).unwrap_err();
        assert_eq!(del_untrusted.code, "untrusted_environment");
        assert!(untrusted_dir.join("untrusted.bin").is_file());

        let _ = python_environment::remove_dir_no_follow(&base);
    }

    #[test]
    fn step4_m6_step2_readonly_discovery_cores_validate_args_and_preserve_side_effects() {
        let base = fresh_cmd_temp_dir("fpm_m6_step2_ipc");
        let mc_dir = base.join("MediaCore").join("Flex Plugins");
        let apps_root = base.join("Programs");
        let tools_root = base.join("tools");
        let stt_dir = base.join("stt_models");
        let envs_dir = base.join("python_envs");

        // Missing directories succeed read-only without creating anything on disk.
        let plugins_missing = scan_native_plugins_core(Some(&mc_dir)).unwrap();
        assert!(!plugins_missing.directory_exists);
        assert_eq!(plugins_missing.catalog_entries.len(), 12);
        assert!(!mc_dir.exists());

        let apps_missing = scan_companion_apps_core(Some(std::slice::from_ref(&apps_root))).unwrap();
        assert_eq!(apps_missing.apps.len(), 12);
        let dial = apps_missing.apps.iter().find(|a| a.app_id == "flex-dial").unwrap();
        assert!(dial.macos_only);
        assert!(!dial.installable_on_current_os);
        assert_eq!(
            dial.install_state,
            companion_apps::CompanionAppInstallState::UnsupportedPlatform
        );
        assert!(!apps_root.exists());

        // Invalid probe_timeout_ms rejected before spawning or touching disk.
        assert_eq!(
            scan_helper_binaries_core(Some(&tools_root), Some(0))
                .unwrap_err()
                .code,
            "invalid_input"
        );
        assert_eq!(
            scan_helper_binaries_core(Some(&tools_root), Some(60_000))
                .unwrap_err()
                .code,
            "invalid_input"
        );
        let helpers_missing = scan_helper_binaries_core(Some(&tools_root), Some(200)).unwrap();
        assert!(!helpers_missing.root_exists);
        assert_eq!(helpers_missing.helpers.len(), 3);
        assert!(!tools_root.exists());

        let stt_missing = scan_stt_engines_core(Some(&stt_dir), Some(&envs_dir)).unwrap();
        assert!(!stt_missing.stt_models_dir_exists);
        assert_eq!(stt_missing.engines.len(), 5);
        assert!(stt_missing.engines.iter().all(|e| !e.ready_for_inference));
        assert!(!stt_dir.exists());
        assert!(!envs_dir.exists());

        // Traversal path rejected with sanitized error.
        let bad_mc = scan_native_plugins_core(Some(Path::new("C:\\Program Files\\..\\Temp")))
            .unwrap_err();
        assert!(!bad_mc.message.is_empty());

        let _ = python_environment::remove_dir_no_follow(&base);
    }

    #[test]
    fn step4_m6_step4c_stt_ipc_inventory_fail_closed_isolation_and_confirmation() {
        let base = fresh_cmd_temp_dir("m6_step4c_ipc");
        let stt_dir = base.join("stt_models");
        let envs_dir = base.join("python_envs");
        std::fs::create_dir_all(&stt_dir).unwrap();
        std::fs::create_dir_all(&envs_dir).unwrap();

        let reg = Arc::new(PythonOperationRegistry::default());

        // 1. Inventory covers all 5 engines with honest multi-dimensional states
        let inv = inspect_stt_provisioning_inventory_core(Some(&stt_dir), Some(&envs_dir), None)
            .unwrap();
        assert_eq!(inv.engines.len(), 5);
        for id in ["qwen3-asr", "moonshine", "canary", "indicconformer", "sravaani"] {
            let st = inspect_stt_engine_status_core(Some(&stt_dir), Some(&envs_dir), id).unwrap();
            assert!(!st.engine_ready);
            assert!(!st.package_install_allowed);
            assert!(!st.prefetch_allowed);
        }

        // Invalid engine IDs rejected
        assert_eq!(
            inspect_stt_engine_status_core(Some(&stt_dir), Some(&envs_dir), "whisper")
                .unwrap_err()
                .code,
            "invalid_input"
        );
        assert_eq!(
            inspect_stt_engine_status_core(Some(&stt_dir), Some(&envs_dir), "../qwen3-asr")
                .unwrap_err()
                .code,
            "invalid_input"
        );

        // 2. Dependency-unverified & gated engines fail closed without attempting pip/download
        let mut events = Vec::new();
        let prov_qwen = provision_stt_engine_core(
            Some(&stt_dir),
            Some(&envs_dir),
            &reg,
            "qwen3-asr",
            Some("stt-prov-qwen-1"),
            None,
            None,
            &SttPipWheelSource::DefaultPyPi,
            |ev| events.push(ev),
            |_, _| {},
        )
        .unwrap();
        assert!(!prov_qwen.executed);
        assert_eq!(prov_qwen.outcome, SttActionOutcomeKind::BlockedDependencyUnverified);
        assert!(!prov_qwen.status.engine_ready);
        assert!(events.iter().all(|e| e.job_id == "stt-prov-qwen-1"));

        let prov_gated = provision_stt_engine_core(
            Some(&stt_dir),
            Some(&envs_dir),
            &reg,
            "indicconformer",
            Some("stt-prov-indic-1"),
            None,
            None,
            &SttPipWheelSource::DefaultPyPi,
            |_| {},
            |_, _| {},
        )
        .unwrap();
        assert!(!prov_gated.executed);
        assert_eq!(prov_gated.outcome, SttActionOutcomeKind::BlockedGatedAccess);

        let pre_qwen = prefetch_stt_engine_core(
            Some(&stt_dir),
            Some(&envs_dir),
            &reg,
            "qwen3-asr",
            Some("stt-pre-qwen-1"),
            None,
            None,
            &model_manager::WinHttpStreamTransport,
            |_| {},
            |_, _| {},
        )
        .unwrap();
        assert!(!pre_qwen.executed);
        assert_eq!(pre_qwen.outcome, SttActionOutcomeKind::BlockedDependencyUnverified);

        let status_hist = reg.get_stt_operation_status("stt-prov-qwen-1").unwrap();
        assert!(status_hist.found);
        assert!(status_hist.done);
        assert!(!status_hist.active);

        // 3. Duplicate concurrent operation prevented; cancellation isolated by job ID & kind
        let (_op_a, flag_a, guard_a) = reg
            .register_targeted_operation(
                "stt-prov",
                "stt_operation",
                &stt_target_lock_key("qwen3-asr"),
                "qwen3-asr",
                Some("stt-job-qwen"),
            )
            .unwrap();
        let (_op_b, flag_b, guard_b) = reg
            .register_targeted_operation(
                "stt-prov",
                "stt_operation",
                &stt_target_lock_key("moonshine"),
                "moonshine",
                Some("stt-job-moon"),
            )
            .unwrap();

        let dup_err = provision_stt_engine_core(
            Some(&stt_dir),
            Some(&envs_dir),
            &reg,
            "qwen3-asr",
            Some("stt-job-qwen-dup"),
            None,
            None,
            &SttPipWheelSource::DefaultPyPi,
            |_| {},
            |_, _| {},
        )
        .unwrap_err();
        assert_eq!(dup_err.code, "lock_contended");

        // Cancelling stt-job-qwen must NOT cancel stt-job-moon, and cancel_model_operation cannot cancel STT ops
        assert!(
            !reg.cancel_operation_for_kind("stt-job-qwen", Some("model_download"))
                .unwrap()
                .cancelled
        );
        assert!(
            reg.cancel_operation_for_kind("stt-job-qwen", Some("stt_operation"))
                .unwrap()
                .cancelled
        );
        assert!(flag_a.load(Ordering::Acquire));
        assert!(!flag_b.load(Ordering::Acquire));
        drop(guard_a);
        drop(guard_b);

        // 4. Repair & removal require explicit confirmation
        assert_eq!(
            repair_stt_engine_environment_core(
                Some(&envs_dir),
                &reg,
                "qwen3-asr",
                false,
                None,
                None,
            )
            .unwrap_err()
            .code,
            "confirmation_required"
        );
        assert_eq!(
            remove_stt_engine_environment_core(
                Some(&stt_dir),
                Some(&envs_dir),
                &reg,
                "qwen3-asr",
                false,
                None,
            )
            .unwrap_err()
            .code,
            "confirmation_required"
        );

        // 5. Creating an isolated environment does NOT imply model readiness!
        if let Some(host_py) = python_manager::discover_python_interpreters_detailed()
            .interpreters
            .into_iter()
            .find(|i| i.supported_python && i.has_venv && !i.is_embedded_pth && !i.is_venv)
        {
            let provider = stt_provisioning::DisabledSttCredentialProvider;
            stt_provisioning::create_stt_engine_environment_in_root(
                &envs_dir,
                "moonshine",
                &host_py,
                &provider,
            )
            .unwrap();
            let after_env =
                inspect_stt_engine_status_core(Some(&stt_dir), Some(&envs_dir), "moonshine")
                    .unwrap();
            assert_eq!(
                after_env.environment_integrity,
                stt_provisioning::SttEnvironmentIntegrityState::Valid
            );
            assert!(!after_env.engine_ready);
            assert_eq!(
                after_env.package_installation,
                stt_provisioning::SttPackageInstallState::NotInstalled
            );
            assert_eq!(
                after_env.model_integrity,
                stt_provisioning::SttModelIntegrityState::Missing
            );

            // Confirmed removal cleans up stt-moonshine safely
            let rm = remove_stt_engine_environment_core(
                Some(&stt_dir),
                Some(&envs_dir),
                &reg,
                "moonshine",
                true,
                Some("stt-rem-moon-1"),
            )
            .unwrap();
            assert!(rm.env_removed);
            assert_eq!(
                rm.status.environment_integrity,
                stt_provisioning::SttEnvironmentIntegrityState::Missing
            );
        }

        // 6. Sanitized error conversion redacts simulated HF tokens
        let raw_err = stt_error_to_command_error(SttProvisioningError::new(
            SttProvisioningErrorKind::RunnerFailed,
            "Failed with HF_TOKEN=hf_SecretTokenForTest9999",
        ));
        assert!(!raw_err.message.contains("hf_SecretTokenForTest9999"));
        assert!(raw_err.message.contains("REDACTED"));

        let _ = python_environment::remove_dir_no_follow(&base);
    }

    #[test]
    fn day7_cross_module_cep_catalog_panels_rollback_settings_backup_and_redaction() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let base = std::env::temp_dir().join(format!(
            "flex_pm_day7_int_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let config_dir = base.join("config");
        let packages_dir = base.join("packages");
        let local_data = base.join("local_data");
        let cep_user = base.join("user_cep");
        let models_dir = base.join("models_valid");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::create_dir_all(&packages_dir).unwrap();
        std::fs::create_dir_all(&local_data).unwrap();
        std::fs::create_dir_all(&cep_user).unwrap();
        std::fs::create_dir_all(&models_dir).unwrap();

        let kp = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let dev_hash = "c".repeat(64);
        let product_id = "day7-cep-panel";
        let bundle_id = "com.independent.day7panel";

        let write_cep_zip = |zip_path: &Path, version: &str| -> (String, String) {
            let file = std::fs::File::create(zip_path).unwrap();
            let mut w = zip::ZipWriter::new(file);
            let opts = SimpleFileOptions::default();
            let pkg_manifest = crate::addons::PackageManifest {
                id: product_id.to_string(),
                name: "Day 7 Panel".to_string(),
                version: version.to_string(),
                description: "Integration test CEP archive".to_string(),
                kind: "cep-panel".to_string(),
                host: Some("After Effects".to_string()),
                entry_point: Some("client/index.html".to_string()),
                bundle_id: Some(bundle_id.to_string()),
                install_dir_name: Some(bundle_id.to_string()),
                format: Some(crate::cep_deploy::CLEAN_ROOM_PACKAGE_FORMAT.to_string()),
            };
            w.start_file("manifest.json", opts).unwrap();
            w.write_all(serde_json::to_string_pretty(&pkg_manifest).unwrap().as_bytes())
                .unwrap();
            w.start_file("CSXS/manifest.xml", opts).unwrap();
            w.write_all(
                format!(
                    r#"<ExtensionManifest ExtensionBundleId="{}" ExtensionBundleVersion="{}" ExtensionBundleName="Day 7 Panel"><ExecutionEnvironment><HostList><Host Name="AEFT" Version="1.0"/></HostList></ExecutionEnvironment></ExtensionManifest>"#,
                    bundle_id, version
                )
                .as_bytes(),
            )
            .unwrap();
            w.start_file("client/index.html", opts).unwrap();
            w.write_all(format!("<html>v{}</html>", version).as_bytes())
                .unwrap();
            w.finish().unwrap();
            let sha = crate::addons::compute_file_sha256(zip_path).unwrap();
            let msg = crate::cep_deploy::canonical_package_sig_message(
                product_id, version, bundle_id, &sha,
            );
            let sig = kp.sign(msg.as_bytes());
            (sha, sig)
        };

        // 1. Register local catalog product targeting v1.2.0
        let cat_service = crate::catalog::LocalCatalogService::new(config_dir.clone());
        cat_service
            .upsert_product(crate::catalog::CatalogProduct {
                id: product_id.to_string(),
                initials: "D7".to_string(),
                name: "Day 7 Panel".to_string(),
                description: "Integration panel".to_string(),
                category: "cep-panel".to_string(),
                bundle_id: bundle_id.to_string(),
                install_dir_name: bundle_id.to_string(),
                host: "After Effects".to_string(),
                latest_version: "1.2.0".to_string(),
                available: true,
                requires_license: false,
                compatibility: None,
                versions: Vec::new(),
            })
            .unwrap();

        // 2. Deploy v1.0.0 -> Panels discovers receipt-verified install -> Catalog sees update_available=true
        let z1 = base.join("day7-1.0.0.fpmpkg.zip");
        let (sha1, sig1) = write_cep_zip(&z1, "1.0.0");
        let d1 = crate::cep_deploy::deploy_cep_package_to_root(
            &cep_user,
            "user",
            &local_data,
            &z1,
            Some(&sha1),
            Some(&sig1),
            Some(&kp.public_spki_b64),
            &dev_hash,
            true,
            None,
        )
        .unwrap();
        assert_eq!(d1.version, "1.0.0");
        assert_eq!(d1.receipt_status, "verified");

        let roots = vec![("user".to_string(), cep_user.clone())];
        let (panels_v1, _) = crate::panels::scan_cep_roots_with_receipts(
            &roots,
            Some(&local_data),
            Some(&dev_hash),
            Some(&kp.public_spki_b64),
        );
        assert_eq!(panels_v1.len(), 1);
        assert_eq!(panels_v1[0].receipt_status, "verified");

        let cat_v1 = crate::catalog::build_catalog_snapshot(&config_dir, &packages_dir, &panels_v1)
            .unwrap();
        let entry_v1 = cat_v1
            .products
            .iter()
            .find(|p| p.id == product_id)
            .unwrap();
        assert!(entry_v1.installed);
        assert!(entry_v1.update_available);

        // 3. Upgrade to v1.2.0 -> Catalog reports up-to-date & Rollback available -> Rollback restores v1.0.0
        let z2 = base.join("day7-1.2.0.fpmpkg.zip");
        let (sha2, sig2) = write_cep_zip(&z2, "1.2.0");
        let d2 = crate::cep_deploy::deploy_cep_package_to_root(
            &cep_user,
            "user",
            &local_data,
            &z2,
            Some(&sha2),
            Some(&sig2),
            Some(&kp.public_spki_b64),
            &dev_hash,
            true,
            None,
        )
        .unwrap();
        assert!(d2.rollback_created);

        let (panels_v2, _) = crate::panels::scan_cep_roots_with_receipts(
            &roots,
            Some(&local_data),
            Some(&dev_hash),
            Some(&kp.public_spki_b64),
        );
        let cat_v2 = crate::catalog::build_catalog_snapshot(&config_dir, &packages_dir, &panels_v2)
            .unwrap();
        let entry_v2 = cat_v2
            .products
            .iter()
            .find(|p| p.id == product_id)
            .unwrap();
        assert!(!entry_v2.update_available);

        let rb = crate::cep_deploy::rollback_cep_in_root(
            &cep_user,
            "user",
            &local_data,
            bundle_id,
            product_id,
            &dev_hash,
            Some(&kp.public_spki_b64),
            true,
        )
        .unwrap();
        assert_eq!(rb.version, "1.0.0");

        let (panels_after_rb, _) = crate::panels::scan_cep_roots_with_receipts(
            &roots,
            Some(&local_data),
            Some(&dev_hash),
            Some(&kp.public_spki_b64),
        );
        assert_eq!(panels_after_rb[0].version, "1.0.0");

        // 4. Settings persistence + Backup Export -> Modify -> Confirmed Restore round-trip
        let s1 = AppSettings {
            stt_models_dir: models_dir.to_string_lossy().to_string(),
            technical_drawer_open: true,
            ..AppSettings::default()
        };
        crate::storage::write_settings(&config_dir, &s1).unwrap();
        let backup = crate::storage::export_config_backup(&config_dir, None, "day7").unwrap();

        let s2 = AppSettings {
            stt_models_dir: models_dir.to_string_lossy().to_string(),
            technical_drawer_open: false,
            ..AppSettings::default()
        };
        crate::storage::write_settings(&config_dir, &s2).unwrap();

        let (restored, _, _) =
            crate::storage::restore_config_backup(&config_dir, Path::new(&backup.path), true)
                .unwrap();
        assert!(restored.technical_drawer_open);

        // 5. MonotonicProgressBridge clamps out-of-order pct and sanitizes tokens
        let mut emitted = Vec::new();
        {
            let mut bridge = MonotonicProgressBridge::new("day7-job", "day7-target", |ev| {
                emitted.push(ev);
            });
            bridge.on_progress("Bearer secret_token_value", 45, Some(10), Some(100), false);
            bridge.on_progress("Backwards phase", 12, Some(20), Some(100), false);
            bridge.ensure_done("Done");
        }
        assert_eq!(emitted.len(), 3);
        assert!(!emitted[0].stage.contains("secret_token_value"));
        assert_eq!(emitted[1].pct, 45);
        assert!(emitted[2].done);

        let _ = std::fs::remove_dir_all(&base);
    }
}

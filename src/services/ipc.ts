import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";
import type {
  AddonsInventory,
  AppSettings,
  BackendProgressEvent,
  BackupEntry,
  CancelPythonOperationResult,
  CatalogProduct,
  CatalogSnapshot,
  CepDeployResult,
  CepUninstallResult,
  CleanupStagingResult,
  CompanionAppDiscoveryStatus,
  CompanionAppLaunchResult,
  CompanionAppProvisionResult,
  CompanionAppRemoveResult,
  CompanionAppRollbackResult,
  CompanionAppsScanReport,
  CompanionAppStagingCleanupResult,
  CreateEnvironmentResult,
  DeactivateResult,
  DeleteModelResult,
  DeviceIdentityStatus,
  DiagnosticReportResult,
  DiagnosticsSnapshot,
  DirectoryValidation,
  EnvironmentInfo,
  EnvironmentPackagesOverview,
  HelperBinariesScanReport,
  HelperBinaryDiscoveryStatus,
  HelperProvisionResult,
  HelperRemoveResult,
  HelperRollbackResult,
  InstalledPackageInfo,
  InterruptedModelStagingView,
  LeaseVerificationView,
  ManagedModelsDirInfo,
  ManagedModelsScanReport,
  ManagedPythonEnvironmentSummary,
  ManagedPythonInterpreter,
  ModelCatalogEntry,
  ModelCategory,
  ModelDownloadIpcResult,
  ModelInspectionResult,
  ModelOperationStatusView,
  NativePluginDiscoveryStatus,
  NativePluginInstallKind,
  NativePluginProvisionResult,
  NativePluginRemoveResult,
  NativePluginRollbackResult,
  NativePluginsScanReport,
  NativePluginStagingCleanupResult,
  PackageOperationResult,
  PackageValidationResult,
  PanelsScanResult,
  PermissionsSnapshot,
  PythonCommandError,
  PythonInterpreterDiscoveryView,
  PythonInterpreterSelectionResult,
  QuarantineActionResult,
  RemediationActionRequest,
  RemediationBatchResult,
  RemoveEnvironmentResult,
  RepairEnvironmentResult,
  RestoreQuarantineResult,
  RuntimeEnvInfo,
  StorageInfo,
  SttDiscoveryReport,
  SttEngineDiscoveryStatus,
  SttEngineProvisioningStatus,
  SttEngineStack,
  SttEngineTier,
  SttInstalledDependencyRecord,
  SttOperationStatusView,
  SttPrefetchActionResult,
  SttProvisionActionResult,
  SttProvisioningInventoryReport,
  SttRemoveEngineResult,
  SubtitleFormat,
  SubtitleSegment,
  SubtitleTranscriptionResult,
  AudioExtractionResult,
  ExportedSubtitlesResult,
  ExtractedAudioInfo,
  MediaSubtitleReadinessSnapshot,
  VideoInputInspection,
} from "../types/app";

const FALLBACK_KEY = "fpm_phase2_settings_v1";

export const DEFAULT_SETTINGS: AppSettings = {
  cep_debug_mode: true,
  stt_models_dir: "C:\\Users\\Public\\FlexProductManager\\stt_models",
  active_python_path: null,
  confirmed_permissions: {},
  show_all_whisper: false,
  last_page: "home",
  technical_drawer_open: false,
  catalog_server_url: null,
  trusted_public_key_b64: null,
};

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function loadBrowserFallback(): StorageInfo {
  try {
    const raw = localStorage.getItem(FALLBACK_KEY);
    if (!raw) {
      return {
        settings_path: "browser://localStorage/fpm_phase2_settings_v1",
        persisted_on_disk: false,
        settings: { ...DEFAULT_SETTINGS },
      };
    }
    const parsed = JSON.parse(raw) as Partial<AppSettings>;
    return {
      settings_path: "browser://localStorage/fpm_phase2_settings_v1",
      persisted_on_disk: true,
      settings: { ...DEFAULT_SETTINGS, ...parsed },
    };
  } catch {
    return {
      settings_path: "browser://localStorage/fpm_phase2_settings_v1",
      persisted_on_disk: false,
      settings: { ...DEFAULT_SETTINGS },
    };
  }
}

function saveBrowserFallback(settings: AppSettings): StorageInfo {
  localStorage.setItem(FALLBACK_KEY, JSON.stringify(settings));
  return {
    settings_path: "browser://localStorage/fpm_phase2_settings_v1",
    persisted_on_disk: true,
    settings,
  };
}

export async function getRuntimeEnv(): Promise<RuntimeEnvInfo> {
  if (!isTauriRuntime()) {
    return {
      os: "browser-preview",
      arch: "web",
      app_version: "0.1.0",
      mode: "vite-browser-mock",
    };
  }
  return invoke<RuntimeEnvInfo>("get_runtime_env");
}

export async function loadPersistedSettings(): Promise<StorageInfo> {
  if (!isTauriRuntime()) {
    return loadBrowserFallback();
  }
  return invoke<StorageInfo>("load_settings");
}

export async function savePersistedSettings(settings: AppSettings): Promise<StorageInfo> {
  if (!isTauriRuntime()) {
    return saveBrowserFallback(settings);
  }
  return invoke<StorageInfo>("save_settings", { settings });
}

export async function resetPersistedSettings(): Promise<StorageInfo> {
  if (!isTauriRuntime()) {
    localStorage.removeItem(FALLBACK_KEY);
    return saveBrowserFallback({ ...DEFAULT_SETTINGS });
  }
  return invoke<StorageInfo>("reset_settings");
}

export async function updateCepDebugSetting(enabled: boolean): Promise<StorageInfo> {
  if (!isTauriRuntime()) {
    const cur = loadBrowserFallback().settings;
    return saveBrowserFallback({ ...cur, cep_debug_mode: enabled });
  }
  return invoke<StorageInfo>("update_cep_debug", { enabled });
}

export async function updateSttModelsDirSetting(dirPath: string): Promise<StorageInfo> {
  if (!isTauriRuntime()) {
    const cur = loadBrowserFallback().settings;
    return saveBrowserFallback({ ...cur, stt_models_dir: dirPath });
  }
  return invoke<StorageInfo>("set_stt_models_dir", { dirPath });
}

export async function updateActivePythonSetting(executable: string | null): Promise<StorageInfo> {
  if (!isTauriRuntime()) {
    const cur = loadBrowserFallback().settings;
    return saveBrowserFallback({ ...cur, active_python_path: executable });
  }
  return invoke<StorageInfo>("set_active_python", { executable });
}

export async function confirmToolPermissionSetting(
  toolId: string,
  confirmed: boolean
): Promise<StorageInfo> {
  if (!isTauriRuntime()) {
    const cur = loadBrowserFallback().settings;
    return saveBrowserFallback({
      ...cur,
      confirmed_permissions: { ...cur.confirmed_permissions, [toolId]: confirmed },
    });
  }
  return invoke<StorageInfo>("confirm_tool_permission", { toolId, confirmed });
}

export async function subscribeBackendLogs(
  onLog: (level: "info" | "warn" | "error", message: string) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<{ level: string; message: string }>("pm-log", (event) => {
    const lvl =
      event.payload.level === "warn" || event.payload.level === "error"
        ? event.payload.level
        : "info";
    onLog(lvl, event.payload.message);
  });
}

export async function subscribeProgressEvents(
  onProgress: (ev: BackendProgressEvent) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<BackendProgressEvent>("pm-progress", (event) => {
    onProgress(event.payload);
  });
}

const BROWSER_CATALOG_KEY = "flex_pm_phase3b_browser_catalog_v1";

function loadBrowserCatalogFallback(): CatalogProduct[] {
  try {
    const raw = window.localStorage.getItem(BROWSER_CATALOG_KEY);
    if (raw) {
      return JSON.parse(raw) as CatalogProduct[];
    }
  } catch {
    // ignore browser preview storage error
  }
  const defaults: CatalogProduct[] = [
    {
      id: "cep-sample-panel",
      initials: "SP",
      name: "Sample Studio Panel",
      description:
        "Independent local CEP panel template detected via CSXS/manifest.xml or local package manifest.",
      category: "cep-panel",
      bundle_id: "com.independent.samplepanel",
      install_dir_name: "com.independent.samplepanel",
      host: "After Effects & Premiere Pro",
      latest_version: "1.0.0",
    },
    {
      id: "local-workflow-pack",
      initials: "WP",
      name: "Local Workflow Pack",
      description:
        "Managed local package slot installed into app_local_data_dir/packages.",
      category: "local-package",
      bundle_id: "com.independent.workflowpack",
      install_dir_name: "local-workflow-pack",
      host: "Desktop Local Package",
      latest_version: "1.0.0",
    },
  ];
  return defaults;
}

function buildBrowserCatalogSnapshot(items: CatalogProduct[]): CatalogSnapshot {
  return {
    catalog_path: "browser-localStorage-preview",
    source: "local-json-browser-preview",
    remote_backend_status: "not-configured (desktop Tauri runtime required for disk & registry scans)",
    remote_synced_at_unix: null,
    products: items.map((p) => ({
      ...p,
      available: true,
      requires_license: false,
      compatibility: null,
      versions: [],
      remote_synced: false,
      installed: false,
      installed_version: null,
      install_path: null,
      install_source: null,
      update_available: false,
      status_note: "Browser UI preview cannot scan Windows filesystem; launch desktop app.",
    })),
  };
}

export async function getCatalogSnapshot(): Promise<CatalogSnapshot> {
  if (!isTauriRuntime()) {
    return buildBrowserCatalogSnapshot(loadBrowserCatalogFallback());
  }
  return invoke<CatalogSnapshot>("get_catalog_snapshot");
}

export async function upsertCatalogProduct(
  product: CatalogProduct
): Promise<CatalogSnapshot> {
  if (!isTauriRuntime()) {
    const cur = loadBrowserCatalogFallback();
    const idx = cur.findIndex((p) => p.id === product.id);
    const next = idx >= 0 ? cur.map((p) => (p.id === product.id ? product : p)) : [...cur, product];
    window.localStorage.setItem(BROWSER_CATALOG_KEY, JSON.stringify(next));
    return buildBrowserCatalogSnapshot(next);
  }
  return invoke<CatalogSnapshot>("upsert_catalog_product", { product });
}

export async function removeCatalogProduct(
  productId: string
): Promise<CatalogSnapshot> {
  if (!isTauriRuntime()) {
    const next = loadBrowserCatalogFallback().filter((p) => p.id !== productId);
    window.localStorage.setItem(BROWSER_CATALOG_KEY, JSON.stringify(next));
    return buildBrowserCatalogSnapshot(next);
  }
  return invoke<CatalogSnapshot>("remove_catalog_product", { productId });
}

export async function syncRemoteCatalog(
  serverUrl?: string,
  sessionToken?: string
): Promise<CatalogSnapshot> {
  if (!isTauriRuntime()) {
    throw new Error(
      "Remote catalog sync requires a configured server API contract and desktop runtime."
    );
  }
  return invoke<CatalogSnapshot>("sync_remote_catalog", {
    serverUrl: serverUrl ?? null,
    sessionToken: sessionToken ?? null,
  });
}

export async function setCatalogServerConfig(
  serverUrl: string | null,
  sessionToken: string | null,
  trustedPublicKeyB64: string | null
): Promise<StorageInfo> {
  if (!isTauriRuntime()) {
    throw new Error("API configuration requires the desktop Tauri runtime.");
  }
  return invoke<StorageInfo>("set_catalog_server_config", {
    serverUrl,
    sessionToken,
    trustedPublicKeyB64,
  });
}

export async function getDeviceIdentity(): Promise<DeviceIdentityStatus> {
  if (!isTauriRuntime()) {
    return {
      status: "unavailable",
      device_id_masked: null,
      device_binding_hash: null,
      registry_source: "HKLM\\SOFTWARE\\Microsoft\\Cryptography\\MachineGuid (read-only)",
      privacy_explanation: "Windows hardware device identification requires the desktop Tauri runtime.",
      error: "Browser preview cannot inspect Windows Registry.",
    };
  }
  return invoke<DeviceIdentityStatus>("get_device_identity");
}

export async function getLicenseStates(): Promise<LeaseVerificationView[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  return invoke<LeaseVerificationView[]>("get_license_states");
}

export async function activateProductLicense(
  productId: string,
  licenseKey: string
): Promise<LeaseVerificationView> {
  if (!isTauriRuntime()) {
    throw new Error("License activation requires the desktop Tauri runtime.");
  }
  return invoke<LeaseVerificationView>("activate_product_license", {
    productId,
    licenseKey,
  });
}

export async function refreshProductLease(
  productId: string,
  licenseKey: string
): Promise<LeaseVerificationView> {
  if (!isTauriRuntime()) {
    throw new Error("Lease refresh requires the desktop Tauri runtime.");
  }
  return invoke<LeaseVerificationView>("refresh_product_lease", {
    productId,
    licenseKey,
  });
}

export async function deactivateProductLicense(
  productId: string,
  licenseKey: string | null,
  confirmed: boolean
): Promise<DeactivateResult> {
  if (!isTauriRuntime()) {
    throw new Error("License deactivation requires the desktop Tauri runtime.");
  }
  return invoke<DeactivateResult>("deactivate_product_license", {
    productId,
    licenseKey,
    confirmed,
  });
}

export async function deployCepProduct(params: {
  productId: string;
  version?: string;
  localZipPath?: string;
  scope?: "user" | "shared";
  allowSharedScope?: boolean;
  confirmed: boolean;
}): Promise<CepDeployResult> {
  if (!isTauriRuntime()) {
    throw new Error("CEP package deployment requires the desktop Tauri runtime.");
  }
  return invoke<CepDeployResult>("deploy_cep_product", {
    productId: params.productId,
    version: params.version ?? null,
    localZipPath: params.localZipPath ?? null,
    scope: params.scope ?? "user",
    allowSharedScope: params.allowSharedScope ?? false,
    confirmed: params.confirmed,
  });
}

export async function rollbackCepProduct(params: {
  productId: string;
  installDirName: string;
  scope?: "user" | "shared";
  allowSharedScope?: boolean;
  confirmed: boolean;
}): Promise<CepDeployResult> {
  if (!isTauriRuntime()) {
    throw new Error("CEP rollback requires the desktop Tauri runtime.");
  }
  return invoke<CepDeployResult>("rollback_cep_product", {
    productId: params.productId,
    installDirName: params.installDirName,
    scope: params.scope ?? "user",
    allowSharedScope: params.allowSharedScope ?? false,
    confirmed: params.confirmed,
  });
}

export async function uninstallCepPanel(
  targetPath: string,
  confirmed: boolean
): Promise<CepUninstallResult> {
  if (!isTauriRuntime()) {
    throw new Error("CEP panel uninstall requires the desktop Tauri runtime.");
  }
  return invoke<CepUninstallResult>("uninstall_cep_panel", {
    targetPath,
    confirmed,
  });
}

export async function scanPanels(): Promise<PanelsScanResult> {
  if (!isTauriRuntime()) {
    return {
      panels: [],
      scanned_roots: [],
      cep_debug_enabled: false,
      cep_debug_keys: [],
    };
  }
  return invoke<PanelsScanResult>("scan_panels");
}

export async function scanAddonsInventory(): Promise<AddonsInventory> {
  if (!isTauriRuntime()) {
    return {
      packages_dir: "browser-preview (desktop Tauri runtime required)",
      packages: [],
      caches: [],
    };
  }
  return invoke<AddonsInventory>("scan_addons_inventory");
}

export async function validatePackageZip(
  zipPath: string,
  expectedSha256?: string
): Promise<PackageValidationResult> {
  if (!isTauriRuntime()) {
    throw new Error("Local zip package validation requires the desktop Tauri runtime.");
  }
  return invoke<PackageValidationResult>("validate_package_zip", {
    zipPath,
    expectedSha256: expectedSha256?.trim() ? expectedSha256.trim() : null,
  });
}

export async function installPackageZip(
  zipPath: string,
  expectedSha256?: string
): Promise<InstalledPackageInfo> {
  if (!isTauriRuntime()) {
    throw new Error("Local package installation requires the desktop Tauri runtime.");
  }
  return invoke<InstalledPackageInfo>("install_package_zip", {
    zipPath,
    expectedSha256: expectedSha256?.trim() ? expectedSha256.trim() : null,
  });
}

export async function removePackage(packageId: string): Promise<AddonsInventory> {
  if (!isTauriRuntime()) {
    throw new Error("Local package removal requires the desktop Tauri runtime.");
  }
  return invoke<AddonsInventory>("remove_package", { packageId });
}

export async function createSamplePackageZip(): Promise<PackageValidationResult> {
  if (!isTauriRuntime()) {
    throw new Error("Generating sample package zip requires the desktop Tauri runtime.");
  }
  return invoke<PackageValidationResult>("create_sample_package_zip");
}

export async function ensureCacheFolder(cacheId: string): Promise<AddonsInventory> {
  if (!isTauriRuntime()) {
    throw new Error("Creating cache folders requires the desktop Tauri runtime.");
  }
  return invoke<AddonsInventory>("ensure_cache_folder", { cacheId });
}

export async function openExistingFolder(path: string): Promise<void> {
  if (!isTauriRuntime()) {
    throw new Error("Opening Explorer folders requires the desktop Tauri runtime.");
  }
  return invoke<void>("open_existing_folder", { path });
}

export async function pickZipFile(): Promise<string | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  return invoke<string | null>("pick_zip_file");
}

export async function runSystemDiagnostics(): Promise<DiagnosticsSnapshot> {
  if (!isTauriRuntime()) {
    return {
      checks: [
        {
          id: "browser_preview",
          title: "Desktop Runtime Diagnostics",
          kind: "recommendation",
          category: "adobe-cep",
          detail: "Live registry, Adobe CEP, and Python inspection requires the desktop Tauri runtime.",
          recommended_action: "Run flex-product-manager.exe to inspect your Windows environment.",
          fixable: false,
          fix_action: null,
        },
      ],
      interpreters: [],
      csxs_keys: [],
      cep_logs_dir: null,
      cep_log_count: 0,
      adobe_cep_present: false,
      issue_count: 0,
      recommendation_count: 1,
      scanned_roots: [],
      duplicate_groups: [],
      quarantined_ceps: [],
      cep_logs_inspection: {
        logs_dir: null,
        exists: false,
        is_reparse_point: false,
        total_files: 0,
        inspected_files: [],
        total_error_lines: 0,
        flex_log_note: "Browser preview cannot inspect local CEP logs.",
      },
      remediation_plan: {
        steps: [],
        auto_fixable_count: 0,
        manual_choice_count: 0,
        summary: "Requires desktop runtime.",
      },
      python_feature_readiness: {
        env_id: null,
        environment_path: null,
        environment_status: null,
        env_readiness: "environment_unavailable",
        package_health: null,
        requires_verification: false,
        any_mappings_verified: false,
        summary: "Desktop Tauri runtime required to inspect managed Python feature modules.",
        inspection_error: null,
        modules: [],
        groups: [],
      },
    };
  }
  return invoke<DiagnosticsSnapshot>("run_system_diagnostics");
}

export async function enableCsxsDebugFromFix(
  confirmed: boolean
): Promise<DiagnosticsSnapshot> {
  if (!isTauriRuntime()) {
    throw new Error("Modifying HKCU CSXS registry requires the desktop Tauri runtime.");
  }
  return invoke<DiagnosticsSnapshot>("enable_csxs_debug_from_fix", { confirmed });
}

export async function quarantineDuplicateCep(
  targetPath: string,
  confirmed: boolean
): Promise<QuarantineActionResult> {
  if (!isTauriRuntime()) {
    throw new Error("Quarantining duplicate CEP folders requires the desktop Tauri runtime.");
  }
  return invoke<QuarantineActionResult>("quarantine_duplicate_cep", {
    targetPath,
    confirmed,
  });
}

export async function restoreQuarantinedCep(
  quarantineId: string,
  confirmed: boolean
): Promise<RestoreQuarantineResult> {
  if (!isTauriRuntime()) {
    throw new Error("Restoring quarantined CEP folders requires the desktop Tauri runtime.");
  }
  return invoke<RestoreQuarantineResult>("restore_quarantined_cep", {
    quarantineId,
    confirmed,
  });
}

export async function applyCepRemediationPlan(
  requests: RemediationActionRequest[],
  confirmed: boolean
): Promise<RemediationBatchResult> {
  if (!isTauriRuntime()) {
    throw new Error("CEP batch remediation requires the desktop Tauri runtime.");
  }
  return invoke<RemediationBatchResult>("apply_cep_remediation_plan", {
    requests,
    confirmed,
  });
}

export async function exportReportToDesktop(
  confirmed: boolean
): Promise<DiagnosticReportResult> {
  if (!isTauriRuntime()) {
    throw new Error("Exporting Desktop reports requires the desktop Tauri runtime.");
  }
  return invoke<DiagnosticReportResult>("export_report_to_desktop", { confirmed });
}

export async function inspectPermissions(): Promise<PermissionsSnapshot> {
  if (!isTauriRuntime()) {
    return {
      folders: [],
      consent_entries: [],
      csxs_keys: [],
      csxs_debug_enabled: false,
    };
  }
  return invoke<PermissionsSnapshot>("inspect_permissions");
}

export async function applyCsxsDebugRegistry(
  enable: boolean,
  confirmed: boolean
): Promise<PermissionsSnapshot> {
  if (!isTauriRuntime()) {
    throw new Error("Modifying Windows HKCU registry requires the desktop Tauri runtime.");
  }
  return invoke<PermissionsSnapshot>("apply_csxs_debug_registry", {
    enable,
    confirmed,
  });
}

export async function openWindowsPrivacy(
  capability: string,
  confirmed: boolean
): Promise<string> {
  if (!isTauriRuntime()) {
    throw new Error("Launching Windows Settings requires the desktop Tauri runtime.");
  }
  return invoke<string>("open_windows_privacy", { capability, confirmed });
}

export async function openPythonDownload(confirmed: boolean): Promise<string> {
  if (!confirmed) {
    throw new Error(
      "Explicit confirmation is required before opening the official Python download page."
    );
  }
  if (!isTauriRuntime()) {
    throw new Error("Opening external download links requires the desktop Tauri runtime.");
  }
  return invoke<string>("open_python_download", { confirmed });
}

export async function requestSharedFolderPermission(
  targetId: string,
  confirmed: boolean
): Promise<PermissionsSnapshot> {
  if (!isTauriRuntime()) {
    throw new Error("Requesting UAC folder ACL permission requires the desktop Tauri runtime.");
  }
  return invoke<PermissionsSnapshot>("request_shared_folder_permission", {
    targetId,
    confirmed,
  });
}

export async function validateDirectoryPath(
  dirPath: string
): Promise<DirectoryValidation> {
  if (!isTauriRuntime()) {
    const trimmed = dirPath.trim();
    const valid = trimmed.length > 0 && (/^[a-zA-Z]:[\\/]/.test(trimmed) || trimmed.startsWith("\\\\"));
    return {
      path: trimmed,
      valid,
      exists: false,
      writable: valid,
      error: valid ? null : "Must be an absolute Windows folder path.",
    };
  }
  return invoke<DirectoryValidation>("validate_directory_path", { dirPath });
}

export async function pickDirectory(initialDir?: string): Promise<string | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  return invoke<string | null>("pick_directory", {
    initialDir: initialDir ?? null,
  });
}

export async function listConfigBackups(): Promise<BackupEntry[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  return invoke<BackupEntry[]>("list_config_backups");
}

export async function exportConfigBackup(
  destPath?: string
): Promise<BackupEntry> {
  if (!isTauriRuntime()) {
    throw new Error("Configuration backup export requires the desktop Tauri runtime.");
  }
  return invoke<BackupEntry>("export_config_backup", {
    destPath: destPath ?? null,
  });
}

export async function restoreConfigBackup(
  backupPath: string,
  confirmed: boolean
): Promise<StorageInfo> {
  if (!isTauriRuntime()) {
    throw new Error("Configuration backup restore requires the desktop Tauri runtime.");
  }
  return invoke<StorageInfo>("restore_config_backup", {
    backupPath,
    confirmed,
  });
}

export async function pickBackupJsonFile(): Promise<string | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  return invoke<string | null>("pick_backup_json_file");
}

export async function getEnvironmentInfo(): Promise<EnvironmentInfo> {
  if (!isTauriRuntime()) {
    return {
      app_name: "Flex Product Manager",
      app_version: "0.1.0",
      mode: "browser-preview",
      os: "windows",
      arch: "x86_64",
      windows_product_name: "Browser Preview",
      windows_display_version: "N/A",
      windows_build: "N/A",
      config_dir: "browser-localStorage",
      packages_dir: "browser-preview",
      cep_panel_count: 0,
      installed_package_count: 0,
      python_count: 0,
    };
  }
  return invoke<EnvironmentInfo>("get_environment_info");
}

export async function exportDiagnosticReport(
  writeFile: boolean
): Promise<DiagnosticReportResult> {
  if (!isTauriRuntime()) {
    return {
      path: "",
      size_bytes: 0,
      content: "Diagnostic reports require the desktop Tauri runtime to inspect Windows paths and registry keys.",
    };
  }
  return invoke<DiagnosticReportResult>("export_diagnostic_report", {
    writeFile,
  });
}

// =========================================================================
// Phase 4B Milestone 4 (Step 4 -> Step 5): Controlled Python Management IPC
// =========================================================================

export function parsePythonCommandError(err: unknown): PythonCommandError | null {
  if (typeof err === "object" && err !== null) {
    const rec = err as Record<string, unknown>;
    if (typeof rec.code === "string" && typeof rec.message === "string") {
      return {
        code: rec.code,
        message: rec.message,
        recoverable: typeof rec.recoverable === "boolean" ? rec.recoverable : true,
        recovery_hint: typeof rec.recovery_hint === "string" ? rec.recovery_hint : null,
      };
    }
    if (typeof rec.message === "string") {
      return {
        code: "operation_failed",
        message: rec.message,
        recoverable: true,
        recovery_hint: null,
      };
    }
  }
  if (typeof err === "string" && err.trim().length > 0) {
    try {
      const parsed: unknown = JSON.parse(err);
      if (typeof parsed === "object" && parsed !== null) {
        const rec = parsed as Record<string, unknown>;
        if (typeof rec.code === "string" && typeof rec.message === "string") {
          return {
            code: rec.code,
            message: rec.message,
            recoverable: typeof rec.recoverable === "boolean" ? rec.recoverable : true,
            recovery_hint: typeof rec.recovery_hint === "string" ? rec.recovery_hint : null,
          };
        }
      }
    } catch {
      return {
        code: "operation_failed",
        message: err,
        recoverable: true,
        recovery_hint: null,
      };
    }
  }
  return null;
}

export function formatIpcError(err: unknown): string {
  const pyErr = parsePythonCommandError(err);
  if (pyErr) {
    return pyErr.recovery_hint
      ? `${pyErr.message} (${pyErr.recovery_hint})`
      : pyErr.message;
  }
  if (err instanceof Error) {
    return err.message;
  }
  if (typeof err === "string") {
    return err;
  }
  return "Unexpected application error.";
}

export async function discoverPythonInterpreters(): Promise<PythonInterpreterDiscoveryView> {
  if (!isTauriRuntime()) {
    const info = loadBrowserFallback();
    return {
      selected_executable: info.settings.active_python_path,
      selected_interpreter_valid: null,
      selected_interpreter_error: info.settings.active_python_path
        ? "Interpreter validation requires the desktop Tauri runtime."
        : null,
      interpreters: [],
      rejected_candidates: [],
    };
  }
  return invoke<PythonInterpreterDiscoveryView>("discover_python_interpreters");
}

export async function selectPythonInterpreter(
  executable: string
): Promise<PythonInterpreterSelectionResult> {
  if (!isTauriRuntime()) {
    throw new Error("Selecting a validated Python interpreter requires the desktop Tauri runtime.");
  }
  return invoke<PythonInterpreterSelectionResult>("select_python_interpreter", {
    executable,
  });
}

export async function clearSelectedPythonInterpreter(): Promise<PythonInterpreterSelectionResult> {
  if (!isTauriRuntime()) {
    const current = loadBrowserFallback();
    const updated: StorageInfo = {
      ...current,
      settings: {
        ...current.settings,
        active_python_path: null,
      },
    };
    return {
      selected_executable: null,
      interpreter: null,
      settings_info: updated,
      preserved_environments_count: 0,
    };
  }
  return invoke<PythonInterpreterSelectionResult>("clear_selected_python_interpreter");
}

export async function getPythonInterpreterDetails(
  executable: string
): Promise<ManagedPythonInterpreter> {
  if (!isTauriRuntime()) {
    throw new Error("Probing Python interpreter details requires the desktop Tauri runtime.");
  }
  return invoke<ManagedPythonInterpreter>("get_python_interpreter_details", {
    executable,
  });
}

export async function listManagedPythonEnvironments(): Promise<
  ManagedPythonEnvironmentSummary[]
> {
  if (!isTauriRuntime()) {
    return [];
  }
  return invoke<ManagedPythonEnvironmentSummary[]>("list_managed_python_environments");
}

export async function inspectManagedPythonEnvironment(
  envId: string
): Promise<ManagedPythonEnvironmentSummary> {
  if (!isTauriRuntime()) {
    throw new Error("Inspecting managed environments requires the desktop Tauri runtime.");
  }
  return invoke<ManagedPythonEnvironmentSummary>("inspect_managed_python_environment", {
    envId,
  });
}

export async function createManagedPythonEnvironment(
  baseInterpreterPath: string,
  purposeLabel: string | null = null
): Promise<CreateEnvironmentResult> {
  if (!isTauriRuntime()) {
    throw new Error("Creating managed Python environments requires the desktop Tauri runtime.");
  }
  return invoke<CreateEnvironmentResult>("create_managed_python_environment", {
    baseInterpreterPath,
    purposeLabel,
  });
}

export async function repairManagedPythonEnvironment(
  envId: string,
  confirmed: boolean,
  overrideBaseInterpreterPath: string | null = null
): Promise<RepairEnvironmentResult> {
  if (!confirmed) {
    throw new Error("Explicit confirmation is required before repairing a managed Python environment.");
  }
  if (!isTauriRuntime()) {
    throw new Error("Repairing managed Python environments requires the desktop Tauri runtime.");
  }
  return invoke<RepairEnvironmentResult>("repair_managed_python_environment", {
    envId,
    overrideBaseInterpreterPath,
    confirmed,
  });
}

export async function removeManagedPythonEnvironment(
  envId: string,
  confirmed: boolean
): Promise<RemoveEnvironmentResult> {
  if (!confirmed) {
    throw new Error("Explicit confirmation is required before removing a managed Python environment.");
  }
  if (!isTauriRuntime()) {
    throw new Error("Removing managed Python environments requires the desktop Tauri runtime.");
  }
  return invoke<RemoveEnvironmentResult>("remove_managed_python_environment", {
    envId,
    confirmed,
  });
}

export async function getPythonPackagesStatus(
  envId: string
): Promise<EnvironmentPackagesOverview> {
  if (!isTauriRuntime()) {
    throw new Error("Package status requires the desktop Tauri runtime.");
  }
  return invoke<EnvironmentPackagesOverview>("get_python_packages_status", {
    envId,
  });
}

export async function verifyPythonEnvironmentPackages(
  envId: string
): Promise<EnvironmentPackagesOverview> {
  if (!isTauriRuntime()) {
    throw new Error("Package verification requires the desktop Tauri runtime.");
  }
  return invoke<EnvironmentPackagesOverview>("verify_python_environment_packages", {
    envId,
  });
}

export async function installPythonFeatureModule(
  envId: string,
  moduleId: string,
  operationId: string | null = null
): Promise<PackageOperationResult> {
  if (!isTauriRuntime()) {
    throw new Error("Installing Python packages requires the desktop Tauri runtime.");
  }
  return invoke<PackageOperationResult>("install_python_feature_module", {
    envId,
    moduleId,
    operationId,
  });
}

export async function installPythonFeatureGroup(
  envId: string,
  groupId: string,
  operationId: string | null = null
): Promise<PackageOperationResult> {
  if (!isTauriRuntime()) {
    throw new Error("Installing Python feature groups requires the desktop Tauri runtime.");
  }
  return invoke<PackageOperationResult>("install_python_feature_group", {
    envId,
    groupId,
    operationId,
  });
}

export async function uninstallPythonFeatureModule(
  envId: string,
  moduleId: string,
  operationId: string | null = null
): Promise<PackageOperationResult> {
  if (!isTauriRuntime()) {
    throw new Error("Uninstalling Python packages requires the desktop Tauri runtime.");
  }
  return invoke<PackageOperationResult>("uninstall_python_feature_module", {
    envId,
    moduleId,
    operationId,
  });
}

export async function cancelPythonPackageOperation(
  operationId: string
): Promise<CancelPythonOperationResult> {
  if (!isTauriRuntime()) {
    return {
      operation_id: operationId,
      found: false,
      cancelled: false,
      message: "Cancellation requires the desktop Tauri runtime.",
    };
  }
  return invoke<CancelPythonOperationResult>("cancel_python_package_operation", {
    operationId,
  });
}

// =========================================================================
// Phase 4B Milestone 5 (Step 4 -> Step 5): Secure Model Management IPC
// =========================================================================

export async function listModelCatalog(
  category: ModelCategory | null = null,
  featureId: string | null = null
): Promise<ModelCatalogEntry[]> {
  if (!isTauriRuntime()) {
    return [];
  }
  return invoke<ModelCatalogEntry[]>("list_model_catalog", {
    category,
    featureId,
  });
}

export async function getManagedModelsDirInfo(): Promise<ManagedModelsDirInfo> {
  if (!isTauriRuntime()) {
    return {
      managed_root: "desktop-tauri-runtime-required",
      root_exists: false,
      installed_dir: "desktop-tauri-runtime-required/installed",
      staging_dir: "desktop-tauri-runtime-required/.staging",
      available_disk_bytes: 0,
      total_disk_bytes: 0,
      min_required_free_bytes: 16 * 1024 * 1024,
    };
  }
  return invoke<ManagedModelsDirInfo>("get_managed_models_dir_info");
}

export async function scanManagedModels(): Promise<ManagedModelsScanReport> {
  if (!isTauriRuntime()) {
    return {
      managed_root: "desktop-tauri-runtime-required",
      root_exists: false,
      available_disk_bytes: 0,
      total_installed_bytes: 0,
      models: [],
      orphaned_install_dirs: [],
      interrupted_staging_dirs: [],
      issues: [],
    };
  }
  return invoke<ManagedModelsScanReport>("scan_managed_models");
}

export async function inspectManagedModel(
  modelId: string
): Promise<ModelInspectionResult> {
  if (!isTauriRuntime()) {
    throw new Error("Inspecting managed AI models requires the desktop Tauri runtime.");
  }
  return invoke<ModelInspectionResult>("inspect_managed_model", { modelId });
}

export async function downloadManagedModel(
  modelId: string,
  operationId: string | null = null,
  replaceExistingConfirmed = false
): Promise<ModelDownloadIpcResult> {
  if (!isTauriRuntime()) {
    throw new Error("Downloading managed AI models requires the desktop Tauri runtime.");
  }
  return invoke<ModelDownloadIpcResult>("download_managed_model", {
    modelId,
    operationId,
    replaceExistingConfirmed,
  });
}

export async function getModelOperationStatus(
  operationId: string
): Promise<ModelOperationStatusView> {
  if (!isTauriRuntime()) {
    return {
      operation_id: operationId,
      model_id: "",
      found: false,
      active: false,
      cancelled: false,
      stage: null,
      pct: null,
      got_bytes: null,
      total_bytes: null,
      done: false,
    };
  }
  return invoke<ModelOperationStatusView>("get_model_operation_status", {
    operationId,
  });
}

export async function listActiveModelOperations(): Promise<
  ModelOperationStatusView[]
> {
  if (!isTauriRuntime()) {
    return [];
  }
  return invoke<ModelOperationStatusView[]>("list_active_model_operations");
}

export async function cancelModelOperation(
  operationId: string
): Promise<CancelPythonOperationResult> {
  if (!isTauriRuntime()) {
    return {
      operation_id: operationId,
      found: false,
      cancelled: false,
      message: "Cancellation requires the desktop Tauri runtime.",
    };
  }
  return invoke<CancelPythonOperationResult>("cancel_model_operation", {
    operationId,
  });
}

export async function deleteManagedModel(
  modelId: string,
  confirmed: boolean
): Promise<DeleteModelResult> {
  if (!confirmed) {
    throw new Error("Explicit confirmation is required before deleting a managed AI model.");
  }
  if (!isTauriRuntime()) {
    throw new Error("Deleting managed AI models requires the desktop Tauri runtime.");
  }
  return invoke<DeleteModelResult>("delete_managed_model", {
    modelId,
    confirmed,
  });
}

export async function inspectModelInterruptedStaging(
  modelId: string | null = null
): Promise<InterruptedModelStagingView> {
  if (!isTauriRuntime()) {
    return {
      managed_root: "desktop-tauri-runtime-required",
      filter_model_id: modelId,
      entries: [],
      total_partial_bytes: 0,
      issues: [],
    };
  }
  return invoke<InterruptedModelStagingView>("inspect_model_interrupted_staging", {
    modelId,
  });
}

export async function cleanupInterruptedModelStaging(
  modelId: string,
  confirmed: boolean
): Promise<CleanupStagingResult> {
  if (!confirmed) {
    throw new Error(
      "Explicit confirmation is required before cleaning up interrupted model staging."
    );
  }
  if (!isTauriRuntime()) {
    throw new Error(
      "Cleaning up interrupted model staging requires the desktop Tauri runtime."
    );
  }
  return invoke<CleanupStagingResult>("cleanup_interrupted_model_staging", {
    modelId,
    confirmed,
  });
}

// =========================================================================
// Phase 4B Milestone 6 (Step 2): Read-only Discovery IPC & Browser Fallback
// =========================================================================

export const BROWSER_PREVIEW_DISCOVERY_WARNING =
  "Browser preview cannot scan local Windows directories or probe binaries; run the desktop application for real discovery.";

const BROWSER_PREVIEW_NATIVE_PLUGINS: ReadonlyArray<{
  plugin_id: string;
  display_name: string;
  aex_filename: string | null;
  install_kind: NativePluginInstallKind;
  requires_license_key: boolean;
}> = [
  { plugin_id: "flex-preview", display_name: "Flex Preview", aex_filename: "FlexPreview.aex", install_kind: "single", requires_license_key: false },
  { plugin_id: "flex-particles", display_name: "Flex Particle Simulator", aex_filename: "FlexParticleSimulator.aex", install_kind: "single", requires_license_key: false },
  { plugin_id: "flex-studio-effect", display_name: "Flex STUDIO", aex_filename: "FlexStudio.aex", install_kind: "single", requires_license_key: false },
  { plugin_id: "flex-studio-warp", display_name: "Flex Studio Warp", aex_filename: "FlexStudioWarp.aex", install_kind: "single", requires_license_key: false },
  { plugin_id: "flex-nemitrix", display_name: "Flex Nemitrix", aex_filename: null, install_kind: "suite", requires_license_key: true },
  { plugin_id: "flex-wheel", display_name: "Flex Wheel", aex_filename: "FlexWheel.aex", install_kind: "manual", requires_license_key: false },
  { plugin_id: "flex-liquid-glass", display_name: "Flex Liquid Glass", aex_filename: "FlexLiquidGlass.aex", install_kind: "single", requires_license_key: false },
  { plugin_id: "flex-masker", display_name: "Flex Masker", aex_filename: "FlexMasker.aex", install_kind: "single", requires_license_key: false },
  { plugin_id: "flex-mosaic-max", display_name: "Flex Mosaic MAX", aex_filename: "FlexMosaicMAX.aex", install_kind: "single", requires_license_key: false },
  { plugin_id: "flex-grid", display_name: "Flex Grid", aex_filename: "FlexGrid.aex", install_kind: "single", requires_license_key: false },
  { plugin_id: "flex-glow", display_name: "Flex Glow", aex_filename: "FlexGlow.aex", install_kind: "single", requires_license_key: false },
  { plugin_id: "flex-command-console", display_name: "Flex Command Console", aex_filename: "FlexSwitcher.aex", install_kind: "single", requires_license_key: false },
];

export function buildBrowserPreviewNativePluginsReport(): NativePluginsScanReport {
  const blockedReason =
    "Remote download is disabled until trusted ECDSA P-256 public key, approved HTTPS hosts, and signed FPM-MANIFEST-V1 release metadata are configured.";
  const catalog_entries: NativePluginDiscoveryStatus[] =
    BROWSER_PREVIEW_NATIVE_PLUGINS.map((item) => ({
      ...item,
      install_state: "not_installed",
      installed: false,
      install_path: null,
      detected_version: null,
      installed_version: null,
      latest_verified_version: null,
      update_available: false,
      rollback_available: false,
      blocked_reason: item.requires_license_key
        ? "Flex Nemitrix suite inventory, signed manifest, and license tool contract remain unresolved."
        : blockedReason,
      install_allowed: false,
      update_allowed: false,
      remove_allowed: false,
      size_bytes: null,
      sha256: null,
      authenticity_status: null,
      publisher_authenticity_verified: false,
      receipt: null,
      availability: "unavailable_unresolved_source",
      provenance: "unresolved",
      diagnostic_note:
        "Browser preview fallback only — launch the desktop Tauri app to scan MediaCore.",
    }));
  return {
    schema_version: 1,
    target_dir: "browser-preview (desktop Tauri runtime required)",
    directory_exists: false,
    target_writable: false,
    entries_examined: 0,
    truncated: false,
    skipped_reparse_entries: 0,
    acquisition_policy: {
      availability: "download_unavailable",
      production_downloads_enabled: false,
      trusted_manifest_public_key_configured: false,
      approved_release_hosts_configured: false,
      authenticode_verification_enforced: false,
      reason: blockedReason,
    },
    catalog_entries,
    detected_artifacts: [],
    unmanaged_aex_artifacts: [],
    scan_warnings: [BROWSER_PREVIEW_DISCOVERY_WARNING],
  };
}

const BROWSER_PREVIEW_COMPANION_APPS: ReadonlyArray<{
  app_id: string;
  display_name: string;
  expected_windows_executable: string | null;
  macos_only: boolean;
}> = [
  { app_id: "flex-maps", display_name: "Flex Maps (Beta)", expected_windows_executable: "MapRigs.exe", macos_only: false },
  { app_id: "flex-studio", display_name: "Flex Studio (Beta)", expected_windows_executable: "Flex Studio.exe", macos_only: false },
  { app_id: "flexbrowser", display_name: "FlexBrowser", expected_windows_executable: "FlexBrowser.exe", macos_only: false },
  { app_id: "flex-downloader", display_name: "Flex Downloader", expected_windows_executable: "Flex Downloader.exe", macos_only: false },
  { app_id: "flex-disk-analyzer", display_name: "Flex Disk Analyzer", expected_windows_executable: "Flex Disk Analyzer.exe", macos_only: false },
  { app_id: "flex-console", display_name: "Flex Console", expected_windows_executable: "Flex Console.exe", macos_only: false },
  { app_id: "flexhelper", display_name: "FlexHelper", expected_windows_executable: "FlexHelper.exe", macos_only: false },
  { app_id: "flex-notch", display_name: "Flex Dynamic Notch", expected_windows_executable: "Flex Dynamic Notch.exe", macos_only: false },
  { app_id: "flex-dial", display_name: "Flex Dial", expected_windows_executable: null, macos_only: true },
  { app_id: "flex-echo", display_name: "Flex Echo", expected_windows_executable: "Flex Echo.exe", macos_only: false },
  { app_id: "flex-void", display_name: "Flex VOID", expected_windows_executable: "Flex VOID.exe", macos_only: false },
  { app_id: "flex-ai", display_name: "Flex AI", expected_windows_executable: "FlexAI.exe", macos_only: false },
];

export function buildBrowserPreviewCompanionAppsReport(): CompanionAppsScanReport {
  const blockedReason =
    "Remote download is disabled until trusted ECDSA P-256 public key, approved HTTPS hosts, and signed FPM-MANIFEST-V1 release metadata are configured.";
  const apps: CompanionAppDiscoveryStatus[] = BROWSER_PREVIEW_COMPANION_APPS.map(
    (item) => ({
      ...item,
      installable_on_current_os: false,
      install_state: item.macos_only ? "unsupported_platform" : "not_installed",
      installed: false,
      install_path: null,
      detected_version: null,
      installed_version: null,
      latest_verified_version: null,
      update_available: false,
      rollback_available: false,
      blocked_reason: item.macos_only
        ? "macOS-only companion application; unsupported on Windows."
        : blockedReason,
      install_allowed: false,
      update_allowed: false,
      launch_allowed: false,
      remove_allowed: false,
      size_bytes: null,
      sha256: null,
      authenticity_status: null,
      publisher_authenticity_verified: false,
      receipt: null,
      availability: item.macos_only
        ? "unsupported_on_current_os"
        : "unavailable_unresolved_source",
      provenance: "unresolved",
      diagnostic_note: item.macos_only
        ? "macOS-only companion application; unavailable on Windows."
        : "Browser preview fallback only — launch the desktop Tauri app to scan Windows application roots.",
    })
  );
  return {
    schema_version: 1,
    scanned_roots: ["browser-preview (desktop Tauri runtime required)"],
    managed_apps_root: "browser-preview (desktop Tauri runtime required)",
    entries_examined: 0,
    truncated: false,
    skipped_reparse_entries: 0,
    acquisition_policy: {
      availability: "download_unavailable",
      production_downloads_enabled: false,
      trusted_manifest_public_key_configured: false,
      approved_release_hosts_configured: false,
      authenticode_verification_enforced: false,
      reason: blockedReason,
    },
    apps,
    scan_warnings: [BROWSER_PREVIEW_DISCOVERY_WARNING],
  };
}

const BROWSER_PREVIEW_HELPERS: ReadonlyArray<{
  helper_id: string;
  display_name: string;
  executable_name: string;
  feature_relationship: string;
}> = [
  { helper_id: "bin:ffmpeg", display_name: "FFmpeg", executable_name: "ffmpeg.exe", feature_relationship: "Audio extraction for Auto Captions and post-download transcode" },
  { helper_id: "bin:yt-dlp", display_name: "yt-dlp", executable_name: "yt-dlp.exe", feature_relationship: "Media downloader behind Editor / Reference tab" },
  { helper_id: "bin:deno", display_name: "Deno", executable_name: "deno.exe", feature_relationship: "JavaScript runtime required by yt-dlp for YouTube extraction" },
];

export function buildBrowserPreviewHelperBinariesReport(): HelperBinariesScanReport {
  const blockedReason =
    "Production release manifests, approved HTTPS hosts, and trusted ECDSA P-256 verification public key are not configured; remote downloads remain disabled (download_unavailable).";
  const helpers: HelperBinaryDiscoveryStatus[] = BROWSER_PREVIEW_HELPERS.map(
    (item) => ({
      ...item,
      install_state: "not_installed",
      installed: false,
      install_path: null,
      detected_version_output: null,
      installed_version: null,
      latest_verified_version: null,
      update_available: false,
      rollback_available: false,
      blocked_reason: blockedReason,
      install_allowed: false,
      update_allowed: false,
      remove_allowed: false,
      probe_exit_code: null,
      probe_timed_out: false,
      size_bytes: null,
      sha256: null,
      authenticity_status: null,
      publisher_authenticity_verified: false,
      receipt: null,
      availability: "unavailable_unresolved_source",
      provenance: "unresolved",
      diagnostic_note:
        "Browser preview fallback only — launch the desktop Tauri app to scan managed tools.",
    })
  );
  return {
    schema_version: 1,
    tools_root: "browser-preview (desktop Tauri runtime required)",
    root_exists: false,
    probe_timeout_ms: 3000,
    acquisition_policy: {
      availability: "download_unavailable",
      production_downloads_enabled: false,
      trusted_manifest_public_key_configured: false,
      approved_release_hosts_configured: false,
      authenticode_verification_enforced: false,
      reason: blockedReason,
    },
    helpers,
    scan_warnings: [BROWSER_PREVIEW_DISCOVERY_WARNING],
  };
}

const BROWSER_PREVIEW_STT_ENGINES: ReadonlyArray<{
  engine_id: string;
  display_name: string;
  provider: string;
  gated: boolean;
  terms_url: string | null;
  huggingface_repos: string[];
}> = [
  { engine_id: "qwen3-asr", display_name: "Qwen3-ASR 0.6B", provider: "Alibaba", gated: false, terms_url: null, huggingface_repos: ["Qwen/Qwen3-ASR-0.6B", "Qwen/Qwen3-ForcedAligner-0.6B"] },
  { engine_id: "moonshine", display_name: "Moonshine Medium", provider: "Moonshine AI", gated: false, terms_url: null, huggingface_repos: [] },
  { engine_id: "canary", display_name: "NVIDIA Canary 1B v2", provider: "NVIDIA", gated: false, terms_url: null, huggingface_repos: ["nvidia/canary-1b-v2"] },
  { engine_id: "indicconformer", display_name: "AI4Bharat IndicConformer 600M", provider: "AI4Bharat", gated: true, terms_url: "https://huggingface.co/ai4bharat/indic-conformer-600m-multilingual", huggingface_repos: ["ai4bharat/indic-conformer-600m-multilingual"] },
  { engine_id: "sravaani", display_name: "SraVaani 1.0", provider: "IISc / ARTPARK", gated: true, terms_url: "https://huggingface.co/ARTPARK-IISc/SraVaani-1.0", huggingface_repos: ["ARTPARK-IISc/SraVaani-1.0"] },
];

export function buildBrowserPreviewSttEnginesReport(): SttDiscoveryReport {
  const engines: SttEngineDiscoveryStatus[] = BROWSER_PREVIEW_STT_ENGINES.map(
    (item) => ({
      ...item,
      discovery_state: item.gated
        ? "gated_access_unavailable"
        : "provisioning_not_implemented",
      ready_for_inference: false,
      provisioning_enabled: false,
      huggingface_auth_supported: false,
      expected_cache_dir: `browser-preview/${item.engine_id}`,
      cache_dir_exists: false,
      detected_cache_file_count: 0,
      provenance: "unresolved",
      availability: "unavailable_unresolved_source",
      diagnostic_note: item.gated
        ? "Gated Hugging Face model; credential storage and provisioning remain disabled."
        : "Browser preview fallback only — launch the desktop Tauri app to inspect local STT caches.",
    })
  );
  return {
    schema_version: 1,
    stt_models_dir: "browser-preview (desktop Tauri runtime required)",
    stt_models_dir_exists: false,
    python_envs_root: "browser-preview (desktop Tauri runtime required)",
    valid_managed_env_count: 0,
    truncated: false,
    skipped_reparse_entries: 0,
    engines,
    scan_warnings: [BROWSER_PREVIEW_DISCOVERY_WARNING],
  };
}

export async function scanNativePlugins(): Promise<NativePluginsScanReport> {
  if (!isTauriRuntime()) {
    return buildBrowserPreviewNativePluginsReport();
  }
  return invoke<NativePluginsScanReport>("scan_native_plugins");
}

export async function scanCompanionApps(): Promise<CompanionAppsScanReport> {
  if (!isTauriRuntime()) {
    return buildBrowserPreviewCompanionAppsReport();
  }
  return invoke<CompanionAppsScanReport>("scan_companion_apps");
}

export async function scanHelperBinaries(
  probeTimeoutMs: number | null = null
): Promise<HelperBinariesScanReport> {
  if (probeTimeoutMs !== null) {
    if (
      !Number.isInteger(probeTimeoutMs) ||
      probeTimeoutMs < 100 ||
      probeTimeoutMs > 15000
    ) {
      throw new Error(
        "probeTimeoutMs must be an integer between 100 and 15000 ms."
      );
    }
  }
  if (!isTauriRuntime()) {
    return buildBrowserPreviewHelperBinariesReport();
  }
  return invoke<HelperBinariesScanReport>("scan_helper_binaries", {
    probeTimeoutMs,
  });
}

export async function scanSttEngines(): Promise<SttDiscoveryReport> {
  if (!isTauriRuntime()) {
    return buildBrowserPreviewSttEnginesReport();
  }
  return invoke<SttDiscoveryReport>("scan_stt_engines");
}

// =========================================================================
// Phase 4B Milestone 6 - Step 4C: STT Provisioning IPC Wrappers
// =========================================================================

const ALLOWLISTED_STT_ENGINE_IDS = new Set([
  "qwen3-asr",
  "moonshine",
  "canary",
  "indicconformer",
  "sravaani",
]);

function assertAllowlistedSttEngineId(engineId: string): string {
  const trimmed = engineId.trim();
  if (trimmed !== engineId || !ALLOWLISTED_STT_ENGINE_IDS.has(trimmed)) {
    throw new Error(
      `Unknown STT engine identifier '${engineId}': rejected by Milestone 6 allowlist.`
    );
  }
  return trimmed;
}

const BROWSER_PREVIEW_STT_PROVISIONING_SPECS: ReadonlyArray<{
  engine_id: string;
  environment_id: string;
  display_name: string;
  provider: string;
  tier: SttEngineTier;
  stack: SttEngineStack;
  gated: boolean;
  terms_url: string | null;
  huggingface_repos: string[];
  verified_pinned_packages: SttInstalledDependencyRecord[];
  unresolved_packages: string[];
}> = [
  {
    engine_id: "qwen3-asr",
    environment_id: "stt-qwen3-asr",
    display_name: "Qwen3-ASR 0.6B",
    provider: "Alibaba",
    tier: "top",
    stack: "qwen",
    gated: false,
    terms_url: null,
    huggingface_repos: ["Qwen/Qwen3-ASR-0.6B", "Qwen/Qwen3-ForcedAligner-0.6B"],
    verified_pinned_packages: [
      { pip_name: "qwen-asr", version: "0.0.6" },
      { pip_name: "transformers", version: "4.57.6" },
      { pip_name: "accelerate", version: "1.12.0" },
    ],
    unresolved_packages: ["torch"],
  },
  {
    engine_id: "moonshine",
    environment_id: "stt-moonshine",
    display_name: "Moonshine Medium",
    provider: "Moonshine AI",
    tier: "top",
    stack: "moonshine",
    gated: false,
    terms_url: null,
    huggingface_repos: [],
    verified_pinned_packages: [],
    unresolved_packages: ["moonshine-voice"],
  },
  {
    engine_id: "canary",
    environment_id: "stt-canary",
    display_name: "NVIDIA Canary 1B v2",
    provider: "NVIDIA",
    tier: "top",
    stack: "hf",
    gated: false,
    terms_url: null,
    huggingface_repos: ["nvidia/canary-1b-v2"],
    verified_pinned_packages: [
      { pip_name: "onnxruntime", version: "1.20.1" },
      { pip_name: "onnx", version: "1.20.1" },
    ],
    unresolved_packages: [
      "torch",
      "torchaudio",
      "transformers",
      "soundfile",
      "librosa",
      "sentencepiece",
      "huggingface_hub",
    ],
  },
  {
    engine_id: "indicconformer",
    environment_id: "stt-indicconformer",
    display_name: "AI4Bharat IndicConformer 600M",
    provider: "AI4Bharat",
    tier: "india",
    stack: "hf",
    gated: true,
    terms_url: "https://huggingface.co/ai4bharat/indic-conformer-600m-multilingual",
    huggingface_repos: ["ai4bharat/indic-conformer-600m-multilingual"],
    verified_pinned_packages: [
      { pip_name: "onnxruntime", version: "1.20.1" },
      { pip_name: "onnx", version: "1.20.1" },
    ],
    unresolved_packages: [
      "torch",
      "torchaudio",
      "transformers",
      "soundfile",
      "librosa",
      "sentencepiece",
      "huggingface_hub",
    ],
  },
  {
    engine_id: "sravaani",
    environment_id: "stt-sravaani",
    display_name: "SraVaani 1.0",
    provider: "IISc / ARTPARK",
    tier: "india",
    stack: "hf",
    gated: true,
    terms_url: "https://huggingface.co/ARTPARK-IISc/SraVaani-1.0",
    huggingface_repos: ["ARTPARK-IISc/SraVaani-1.0"],
    verified_pinned_packages: [
      { pip_name: "onnxruntime", version: "1.20.1" },
      { pip_name: "onnx", version: "1.20.1" },
    ],
    unresolved_packages: [
      "torch",
      "torchaudio",
      "transformers",
      "soundfile",
      "librosa",
      "sentencepiece",
      "huggingface_hub",
    ],
  },
];

export function buildBrowserPreviewSttProvisioningInventory(): SttProvisioningInventoryReport {
  const engines: SttEngineProvisioningStatus[] =
    BROWSER_PREVIEW_STT_PROVISIONING_SPECS.map((spec) => ({
      ...spec,
      torch_policy: "cpu_only_baseline",
      environment_integrity: "missing",
      environment_path: null,
      dependency_verification: "dependency_unverified",
      package_installation: "not_installed",
      model_download: "metadata_pending",
      model_integrity: "missing",
      gated_access: spec.gated ? "unavailable_gated" : "not_required",
      engine_ready: false,
      package_install_allowed: false,
      prefetch_allowed: false,
      repair_allowed: false,
      remove_allowed: false,
      model_dir: `browser-preview/stt_engines/${spec.engine_id}`,
      model_dir_exists: false,
      receipt: null,
      issues: [
        spec.gated
          ? "Gated Hugging Face model remains unavailable until Credential Manager/DPAPI approval."
          : `Unpinned packages remain unverified: ${spec.unresolved_packages.join(", ")}.`,
      ],
      recovery_hint: spec.gated
        ? "Accept the model terms on Hugging Face; gated provisioning stays disabled."
        : "Browser preview fallback only — launch the desktop Tauri app to inspect real STT state.",
    }));

  return {
    schema_version: 1,
    managed_stt_root: "browser-preview (desktop Tauri runtime required)",
    managed_stt_root_exists: false,
    python_envs_root: "browser-preview (desktop Tauri runtime required)",
    active_python_path: null,
    active_python_ready: false,
    engines,
    warnings: [BROWSER_PREVIEW_DISCOVERY_WARNING],
  };
}

export async function inspectSttProvisioningInventory(): Promise<SttProvisioningInventoryReport> {
  if (!isTauriRuntime()) {
    return buildBrowserPreviewSttProvisioningInventory();
  }
  return invoke<SttProvisioningInventoryReport>(
    "inspect_stt_provisioning_inventory"
  );
}

export async function inspectSttEngineStatus(
  engineId: string
): Promise<SttEngineProvisioningStatus> {
  const validId = assertAllowlistedSttEngineId(engineId);
  if (!isTauriRuntime()) {
    const found = buildBrowserPreviewSttProvisioningInventory().engines.find(
      (e) => e.engine_id === validId
    );
    if (!found) {
      throw new Error(`Unknown STT engine '${validId}'.`);
    }
    return found;
  }
  return invoke<SttEngineProvisioningStatus>("inspect_stt_engine_status", {
    engineId: validId,
  });
}

export async function provisionSttEngine(
  engineId: string,
  operationId: string | null = null
): Promise<SttProvisionActionResult> {
  const validId = assertAllowlistedSttEngineId(engineId);
  if (!isTauriRuntime()) {
    throw new Error(
      "STT provisioning requires the desktop Tauri runtime."
    );
  }
  return invoke<SttProvisionActionResult>("provision_stt_engine", {
    engineId: validId,
    operationId,
  });
}

export async function prefetchSttEngineWeights(
  engineId: string,
  operationId: string | null = null
): Promise<SttPrefetchActionResult> {
  const validId = assertAllowlistedSttEngineId(engineId);
  if (!isTauriRuntime()) {
    throw new Error(
      "STT weight prefetch requires the desktop Tauri runtime."
    );
  }
  return invoke<SttPrefetchActionResult>("prefetch_stt_engine_weights", {
    engineId: validId,
    operationId,
  });
}

export async function repairSttEngineEnvironment(
  engineId: string,
  confirmed: boolean,
  overrideBasePython: string | null = null,
  operationId: string | null = null
): Promise<RepairEnvironmentResult> {
  const validId = assertAllowlistedSttEngineId(engineId);
  if (!confirmed) {
    throw new Error(
      "Explicit confirmation is required before repairing an STT Python environment."
    );
  }
  if (!isTauriRuntime()) {
    throw new Error(
      "STT environment repair requires the desktop Tauri runtime."
    );
  }
  return invoke<RepairEnvironmentResult>("repair_stt_engine_environment", {
    engineId: validId,
    confirmed,
    overrideBasePython,
    operationId,
  });
}

export async function removeSttEngineEnvironment(
  engineId: string,
  confirmed: boolean,
  operationId: string | null = null
): Promise<SttRemoveEngineResult> {
  const validId = assertAllowlistedSttEngineId(engineId);
  if (!confirmed) {
    throw new Error(
      "Explicit confirmation is required before removing an STT engine environment."
    );
  }
  if (!isTauriRuntime()) {
    throw new Error(
      "STT environment removal requires the desktop Tauri runtime."
    );
  }
  return invoke<SttRemoveEngineResult>("remove_stt_engine_environment", {
    engineId: validId,
    confirmed,
    operationId,
  });
}

export async function cancelSttOperation(
  operationId: string
): Promise<CancelPythonOperationResult> {
  const trimmed = operationId.trim();
  if (!trimmed || trimmed !== operationId) {
    throw new Error("Invalid STT operation ID.");
  }
  if (!isTauriRuntime()) {
    return {
      operation_id: trimmed,
      found: false,
      cancelled: false,
      message: "Browser preview cannot cancel desktop STT operations.",
    };
  }
  return invoke<CancelPythonOperationResult>("cancel_stt_operation", {
    operationId: trimmed,
  });
}

export async function getSttOperationStatus(
  operationId: string
): Promise<SttOperationStatusView> {
  const trimmed = operationId.trim();
  if (!trimmed || trimmed !== operationId) {
    throw new Error("Invalid STT operation ID.");
  }
  if (!isTauriRuntime()) {
    return {
      operation_id: trimmed,
      engine_id: "",
      operation_kind: "stt_operation",
      found: false,
      active: false,
      cancelled: false,
      stage: null,
      pct: null,
      got_bytes: null,
      total_bytes: null,
      done: false,
      error: null,
    };
  }
  return invoke<SttOperationStatusView>("get_stt_operation_status", {
    operationId: trimmed,
  });
}

// =========================================================================
// Day 1 Parity Workflow: Video Audio Extraction & Subtitle Generation IPC
// =========================================================================

export function buildBrowserPreviewMediaReadiness(): MediaSubtitleReadinessSnapshot {
  return {
    default_output_dir: "browser-preview (desktop Tauri runtime required)",
    supported_video_extensions: ["mp4", "mov", "mkv", "avi", "webm", "m4v"],
    supported_subtitle_formats: ["srt", "vtt"],
    ffmpeg: {
      available: false,
      install_state: "not_installed",
      executable_path: null,
      detected_version: null,
      publisher_authenticity_verified: false,
      tools_root: "browser-preview (desktop Tauri runtime required)",
      note: "Browser preview only — launch the desktop Tauri app to inspect managed bin:ffmpeg.",
    },
    stt: {
      any_usable_stt_runtime: false,
      ready_engine_ids: [],
      ready_whisper_model_ids: [],
      python_captions_verified: false,
      active_python_path: null,
      hma_legal_blocked_note:
        "Hima-ASR-ONNX remains excluded pending Gemma Terms of Use legal review.",
      blocker_summary:
        "Browser preview only — launch the desktop Tauri app to inspect provisioned STT runtimes and models.",
    },
  };
}

export async function pickVideoFile(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string | null>("pick_video_file");
}

export async function inspectVideoInputFile(
  videoPath: string
): Promise<VideoInputInspection> {
  if (!isTauriRuntime()) {
    throw new Error("Video inspection requires the desktop Tauri runtime.");
  }
  return invoke<VideoInputInspection>("inspect_video_input_file", {
    videoPath,
  });
}

export async function inspectExtractedAudioFile(
  audioPath: string
): Promise<ExtractedAudioInfo> {
  if (!isTauriRuntime()) {
    throw new Error("Audio file inspection requires the desktop Tauri runtime.");
  }
  return invoke<ExtractedAudioInfo>("inspect_extracted_audio_file", {
    audioPath,
  });
}

export async function inspectMediaSubtitleReadiness(): Promise<MediaSubtitleReadinessSnapshot> {
  if (!isTauriRuntime()) {
    return buildBrowserPreviewMediaReadiness();
  }
  return invoke<MediaSubtitleReadinessSnapshot>(
    "inspect_media_subtitle_readiness"
  );
}

export async function extractAudioFromVideo(
  videoPath: string,
  outputDir: string | null = null,
  operationId: string | null = null
): Promise<AudioExtractionResult> {
  if (!isTauriRuntime()) {
    throw new Error("FFmpeg audio extraction requires the desktop Tauri runtime.");
  }
  return invoke<AudioExtractionResult>("extract_audio_from_video_command", {
    videoPath,
    outputDir,
    operationId,
  });
}

export async function transcribeAudioToSubtitles(
  audioPath: string,
  language: string,
  engineId: string | null = null,
  operationId: string | null = null
): Promise<SubtitleTranscriptionResult> {
  if (!isTauriRuntime()) {
    throw new Error("Speech-to-text transcription requires the desktop Tauri runtime.");
  }
  return invoke<SubtitleTranscriptionResult>("transcribe_audio_to_subtitles", {
    audioPath,
    language,
    engineId,
    operationId,
  });
}

export async function validateAndExportSubtitles(
  outputDir: string | null,
  baseName: string,
  format: SubtitleFormat,
  segments: SubtitleSegment[]
): Promise<ExportedSubtitlesResult> {
  if (!isTauriRuntime()) {
    throw new Error("Subtitle file export requires the desktop Tauri runtime.");
  }
  return invoke<ExportedSubtitlesResult>("validate_and_export_subtitles", {
    outputDir,
    baseName,
    format,
    segments,
  });
}

export async function cancelMediaOperation(
  operationId: string
): Promise<CancelPythonOperationResult> {
  const trimmed = operationId.trim();
  if (!trimmed || trimmed !== operationId) {
    throw new Error("Invalid media operation ID.");
  }
  if (!isTauriRuntime()) {
    return {
      operation_id: trimmed,
      found: false,
      cancelled: false,
      message: "Browser preview cannot cancel desktop media operations.",
    };
  }
  return invoke<CancelPythonOperationResult>("cancel_media_operation", {
    operationId: trimmed,
  });
}

// =========================================================================
// Day 2 Parity Workflow: Helper Binaries Lifecycle IPC
// =========================================================================

const ALLOWLISTED_HELPER_IDS = new Set(["bin:ffmpeg", "bin:yt-dlp", "bin:deno"]);

function assertAllowlistedHelperId(helperId: string): string {
  const trimmed = helperId.trim();
  if (trimmed !== helperId || !ALLOWLISTED_HELPER_IDS.has(trimmed)) {
    throw new Error(`Unsupported helper binary ID '${helperId}'.`);
  }
  return trimmed;
}

export async function pickLocalHelperPackage(): Promise<string | null> {
  if (!isTauriRuntime()) {
    return null;
  }
  return invoke<string | null>("pick_local_helper_package");
}

export async function importLocalHelperPackage(
  helperId: string,
  localPackagePath: string,
  signedManifestJson = "{}",
  operationId: string | null = null
): Promise<HelperProvisionResult> {
  const validId = assertAllowlistedHelperId(helperId);
  const trimmedPath = localPackagePath.trim();
  if (!trimmedPath) {
    throw new Error("Local helper package path cannot be empty.");
  }
  if (!isTauriRuntime()) {
    throw new Error(
      "Local helper package import requires the desktop Tauri runtime."
    );
  }
  return invoke<HelperProvisionResult>("import_local_helper_package", {
    helperId: validId,
    localPackagePath: trimmedPath,
    signedManifestJson,
    operationId,
  });
}

export async function installOrUpdateHelperBinary(
  helperId: string,
  signedManifestJson = "{}",
  operationId: string | null = null
): Promise<HelperProvisionResult> {
  const validId = assertAllowlistedHelperId(helperId);
  if (!isTauriRuntime()) {
    throw new Error(
      "Helper binary installation requires the desktop Tauri runtime."
    );
  }
  return invoke<HelperProvisionResult>("install_or_update_helper_binary", {
    helperId: validId,
    signedManifestJson,
    operationId,
  });
}

export async function removeHelperBinary(
  helperId: string,
  confirmed: boolean,
  operationId: string | null = null
): Promise<HelperRemoveResult> {
  const validId = assertAllowlistedHelperId(helperId);
  if (!confirmed) {
    throw new Error(
      "Explicit confirmation is required before removing a managed helper binary."
    );
  }
  if (!isTauriRuntime()) {
    throw new Error("Helper removal requires the desktop Tauri runtime.");
  }
  return invoke<HelperRemoveResult>("remove_helper_binary_command", {
    helperId: validId,
    confirmed,
    operationId,
  });
}

export async function rollbackHelperBinary(
  helperId: string,
  confirmed: boolean,
  operationId: string | null = null
): Promise<HelperRollbackResult> {
  const validId = assertAllowlistedHelperId(helperId);
  if (!confirmed) {
    throw new Error(
      "Explicit confirmation is required before rolling back a managed helper binary."
    );
  }
  if (!isTauriRuntime()) {
    throw new Error("Helper rollback requires the desktop Tauri runtime.");
  }
  return invoke<HelperRollbackResult>("rollback_helper_binary_command", {
    helperId: validId,
    confirmed,
    operationId,
  });
}

export async function cancelHelperOperation(
  operationId: string
): Promise<CancelPythonOperationResult> {
  const trimmed = operationId.trim();
  if (!trimmed || trimmed !== operationId) {
    throw new Error("Invalid helper operation ID.");
  }
  if (!isTauriRuntime()) {
    return {
      operation_id: trimmed,
      found: false,
      cancelled: false,
      message: "Browser preview cannot cancel desktop helper operations.",
    };
  }
  return invoke<CancelPythonOperationResult>("cancel_helper_operation", {
    operationId: trimmed,
  });
}

// =========================================================================
// Day 3 Parity Workflow: Native Plugins Lifecycle & MediaCore IPC
// =========================================================================

const ALLOWLISTED_NATIVE_PLUGIN_IDS = new Set(
  BROWSER_PREVIEW_NATIVE_PLUGINS.map((p) => p.plugin_id)
);

function assertAllowlistedNativePluginId(pluginId: string): string {
  const trimmed = pluginId.trim();
  if (trimmed !== pluginId || !ALLOWLISTED_NATIVE_PLUGIN_IDS.has(trimmed)) {
    throw new Error(
      `Unknown native plug-in identifier '${pluginId}': rejected by Milestone 6 allowlist.`
    );
  }
  return trimmed;
}

export async function installOrUpdateNativePlugin(
  pluginId: string,
  signedManifestJson = "{}",
  operationId: string | null = null
): Promise<NativePluginProvisionResult> {
  const validId = assertAllowlistedNativePluginId(pluginId);
  if (!isTauriRuntime()) {
    throw new Error(
      "Native plug-in installation requires the desktop Tauri runtime."
    );
  }
  return invoke<NativePluginProvisionResult>("install_or_update_native_plugin", {
    pluginId: validId,
    signedManifestJson,
    operationId,
  });
}

export async function removeNativePlugin(
  pluginId: string,
  confirmed: boolean,
  operationId: string | null = null
): Promise<NativePluginRemoveResult> {
  const validId = assertAllowlistedNativePluginId(pluginId);
  if (!confirmed) {
    throw new Error(
      "Explicit confirmation is required before removing a managed MediaCore plug-in."
    );
  }
  if (!isTauriRuntime()) {
    throw new Error(
      "Native plug-in removal requires the desktop Tauri runtime."
    );
  }
  return invoke<NativePluginRemoveResult>("remove_native_plugin_command", {
    pluginId: validId,
    confirmed,
    operationId,
  });
}

export async function rollbackNativePlugin(
  pluginId: string,
  confirmed: boolean,
  operationId: string | null = null
): Promise<NativePluginRollbackResult> {
  const validId = assertAllowlistedNativePluginId(pluginId);
  if (!confirmed) {
    throw new Error(
      "Explicit confirmation is required before rolling back a MediaCore native plug-in."
    );
  }
  if (!isTauriRuntime()) {
    throw new Error(
      "Native plug-in rollback requires the desktop Tauri runtime."
    );
  }
  return invoke<NativePluginRollbackResult>("rollback_native_plugin_command", {
    pluginId: validId,
    confirmed,
    operationId,
  });
}

export async function cleanupNativePluginStaging(): Promise<NativePluginStagingCleanupResult> {
  if (!isTauriRuntime()) {
    throw new Error(
      "Native plug-in staging cleanup requires the desktop Tauri runtime."
    );
  }
  return invoke<NativePluginStagingCleanupResult>(
    "cleanup_native_plugin_staging_command"
  );
}

export async function cancelNativePluginOperation(
  operationId: string
): Promise<CancelPythonOperationResult> {
  const trimmed = operationId.trim();
  if (!trimmed || trimmed !== operationId) {
    throw new Error("Invalid native plug-in operation ID.");
  }
  if (!isTauriRuntime()) {
    return {
      operation_id: trimmed,
      found: false,
      cancelled: false,
      message: "Browser preview cannot cancel desktop native plug-in operations.",
    };
  }
  return invoke<CancelPythonOperationResult>("cancel_native_plugin_operation", {
    operationId: trimmed,
  });
}

// =========================================================================
// Day 4 Parity Workflow: Companion Flex Apps Lifecycle & Safe Launch IPC
// =========================================================================

const ALLOWLISTED_COMPANION_APP_IDS = new Set(
  BROWSER_PREVIEW_COMPANION_APPS.map((a) => a.app_id)
);

function assertAllowlistedCompanionAppId(appId: string): string {
  const trimmed = appId.trim();
  if (trimmed !== appId || !ALLOWLISTED_COMPANION_APP_IDS.has(trimmed)) {
    throw new Error(
      `Unknown companion application identifier '${appId}': rejected by Milestone 6 allowlist.`
    );
  }
  return trimmed;
}

export async function installOrUpdateCompanionApp(
  appId: string,
  signedManifestJson = "{}",
  operationId: string | null = null
): Promise<CompanionAppProvisionResult> {
  const validId = assertAllowlistedCompanionAppId(appId);
  if (validId === "flex-dial") {
    throw new Error("Flex Dial is macOS-only and cannot be installed on Windows.");
  }
  if (!isTauriRuntime()) {
    throw new Error(
      "Companion app installation requires the desktop Tauri runtime."
    );
  }
  return invoke<CompanionAppProvisionResult>("install_or_update_companion_app", {
    appId: validId,
    signedManifestJson,
    operationId,
  });
}

export async function launchCompanionApp(
  appId: string,
  operationId: string | null = null
): Promise<CompanionAppLaunchResult> {
  const validId = assertAllowlistedCompanionAppId(appId);
  if (validId === "flex-dial") {
    throw new Error("Flex Dial is macOS-only and cannot be launched on Windows.");
  }
  if (!isTauriRuntime()) {
    throw new Error("Launching companion apps requires the desktop Tauri runtime.");
  }
  return invoke<CompanionAppLaunchResult>("launch_companion_app_command", {
    appId: validId,
    operationId,
  });
}

export async function removeCompanionApp(
  appId: string,
  confirmed: boolean,
  operationId: string | null = null
): Promise<CompanionAppRemoveResult> {
  const validId = assertAllowlistedCompanionAppId(appId);
  if (!confirmed) {
    throw new Error(
      "Explicit confirmation is required before removing a managed companion application."
    );
  }
  if (!isTauriRuntime()) {
    throw new Error(
      "Companion app removal requires the desktop Tauri runtime."
    );
  }
  return invoke<CompanionAppRemoveResult>("remove_companion_app_command", {
    appId: validId,
    confirmed,
    operationId,
  });
}

export async function rollbackCompanionApp(
  appId: string,
  confirmed: boolean,
  operationId: string | null = null
): Promise<CompanionAppRollbackResult> {
  const validId = assertAllowlistedCompanionAppId(appId);
  if (!confirmed) {
    throw new Error(
      "Explicit confirmation is required before rolling back a managed companion application."
    );
  }
  if (!isTauriRuntime()) {
    throw new Error(
      "Companion app rollback requires the desktop Tauri runtime."
    );
  }
  return invoke<CompanionAppRollbackResult>("rollback_companion_app_command", {
    appId: validId,
    confirmed,
    operationId,
  });
}

export async function cleanupCompanionAppStaging(): Promise<CompanionAppStagingCleanupResult> {
  if (!isTauriRuntime()) {
    throw new Error(
      "Companion app staging cleanup requires the desktop Tauri runtime."
    );
  }
  return invoke<CompanionAppStagingCleanupResult>(
    "cleanup_companion_app_staging_command"
  );
}

export async function cancelCompanionAppOperation(
  operationId: string
): Promise<CancelPythonOperationResult> {
  const trimmed = operationId.trim();
  if (!trimmed || trimmed !== operationId) {
    throw new Error("Invalid companion app operation ID.");
  }
  if (!isTauriRuntime()) {
    return {
      operation_id: trimmed,
      found: false,
      cancelled: false,
      message: "Browser preview cannot cancel desktop companion app operations.",
    };
  }
  return invoke<CancelPythonOperationResult>("cancel_companion_app_operation", {
    operationId: trimmed,
  });
}

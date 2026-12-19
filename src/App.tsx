import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { LogDrawer } from "./components/LogDrawer";
import type {
  Milestone6SubsystemState,
  SttOutcomeRecord,
} from "./components/Milestone6DiscoverySections";
import { Sidebar } from "./components/Sidebar";
import { StatusBar } from "./components/StatusBar";
import { Modal, Toast } from "./components/Toast";
import { AddonsScreen } from "./screens/AddonsScreen";
import { FixScreen } from "./screens/FixScreen";
import { HelpScreen } from "./screens/HelpScreen";
import { HomeScreen } from "./screens/HomeScreen";
import { LoginPreviewScreen } from "./screens/LoginPreviewScreen";
import { PanelsScreen } from "./screens/PanelsScreen";
import { PermissionsScreen } from "./screens/PermissionsScreen";
import { SettingsScreen } from "./screens/SettingsScreen";
import {
  activateProductLicense,
  applyCepRemediationPlan,
  applyCsxsDebugRegistry,
  cancelCompanionAppOperation,
  cancelHelperOperation,
  cancelMediaOperation,
  cancelModelOperation,
  cancelNativePluginOperation,
  cancelPythonPackageOperation,
  cancelSttOperation,
  cleanupCompanionAppStaging,
  cleanupInterruptedModelStaging,
  cleanupNativePluginStaging,
  clearSelectedPythonInterpreter,
  confirmToolPermissionSetting,
  createManagedPythonEnvironment,
  createSamplePackageZip,
  deactivateProductLicense,
  DEFAULT_SETTINGS,
  deleteManagedModel,
  deployCepProduct,
  discoverPythonInterpreters,
  downloadManagedModel,
  enableCsxsDebugFromFix,
  ensureCacheFolder,
  exportConfigBackup,
  exportDiagnosticReport,
  exportReportToDesktop,
  extractAudioFromVideo,
  formatIpcError,
  getCatalogSnapshot,
  getDeviceIdentity,
  getEnvironmentInfo,
  getLicenseStates,
  getManagedModelsDirInfo,
  getModelOperationStatus,
  getPythonInterpreterDetails,
  getPythonPackagesStatus,
  getRuntimeEnv,
  inspectManagedModel,
  inspectManagedPythonEnvironment,
  inspectMediaSubtitleReadiness,
  inspectModelInterruptedStaging,
  inspectPermissions,
  inspectSttEngineStatus,
  inspectSttProvisioningInventory,
  inspectVideoInputFile,
  installOrUpdateCompanionApp,
  installOrUpdateHelperBinary,
  importLocalHelperPackage,
  installOrUpdateNativePlugin,
  installPackageZip,
  launchCompanionApp,
  installPythonFeatureGroup,
  installPythonFeatureModule,
  listActiveModelOperations,
  listConfigBackups,
  listManagedPythonEnvironments,
  listModelCatalog,
  loadPersistedSettings,
  openExistingFolder,
  openPythonDownload,
  openWindowsPrivacy,
  parsePythonCommandError,
  pickBackupJsonFile,
  pickDirectory,
  pickLocalHelperPackage,
  pickVideoFile,
  pickZipFile,
  prefetchSttEngineWeights,
  provisionSttEngine,
  quarantineDuplicateCep,
  refreshProductLease,
  removeCatalogProduct,
  removeCompanionApp,
  removeHelperBinary,
  removeManagedPythonEnvironment,
  removeNativePlugin,
  removePackage,
  removeSttEngineEnvironment,
  repairManagedPythonEnvironment,
  repairSttEngineEnvironment,
  requestSharedFolderPermission,
  resetPersistedSettings,
  restoreConfigBackup,
  restoreQuarantinedCep,
  rollbackCepProduct,
  rollbackCompanionApp,
  rollbackHelperBinary,
  rollbackNativePlugin,
  runSystemDiagnostics,
  savePersistedSettings,
  scanAddonsInventory,
  scanCompanionApps,
  scanHelperBinaries,
  scanManagedModels,
  scanNativePlugins,
  scanPanels,
  scanSttEngines,
  selectPythonInterpreter,
  setCatalogServerConfig,
  subscribeBackendLogs,
  subscribeProgressEvents,
  syncRemoteCatalog,
  transcribeAudioToSubtitles,
  uninstallCepPanel,
  uninstallPythonFeatureModule,
  updateCepDebugSetting,
  updateSttModelsDirSetting,
  upsertCatalogProduct,
  validateDirectoryPath,
  validateAndExportSubtitles,
  validatePackageZip,
  verifyPythonEnvironmentPackages,
} from "./services/ipc";
import type {
  AddonFilter,
  AddonsInventory,
  AppSettings,
  BackupEntry,
  BusyJob,
  CatalogProduct,
  CatalogSnapshot,
  CompanionAppDiscoveryStatus,
  CompanionAppOutcomeRecord,
  CompanionAppsScanReport,
  DeviceIdentityStatus,
  DiagnosticReportResult,
  DiagnosticsSnapshot,
  DuplicateCopyInfo,
  EnvironmentInfo,
  EnvironmentPackagesOverview,
  ExportedSubtitlesResult,
  ExtractedAudioInfo,
  FixVerificationNotice,
  HelperBinariesScanReport,
  HelperBinaryDiscoveryStatus,
  HelperOutcomeRecord,
  InterruptedModelStagingView,
  InterruptedStagingEntry,
  LeaseVerificationView,
  LogEntry,
  ManagedModelsDirInfo,
  ManagedModelsScanReport,
  ManagedPythonEnvironmentSummary,
  ManagedPythonInterpreter,
  MediaSubtitleReadinessSnapshot,
  ModelCatalogEntry,
  ModelInspectionResult,
  ModelOperationOutcomeRecord,
  ModelOperationStatusView,
  NativePluginDiscoveryStatus,
  NativePluginOutcomeRecord,
  NativePluginsScanReport,
  PackageOperationResult,
  PackageValidationResult,
  PageId,
  PanelsScanResult,
  PermissionsSnapshot,
  PythonInterpreterDiscoveryView,
  QuarantineEntrySummary,
  RemediationActionRequest,
  RemediationBatchResult,
  RuntimeEnvInfo,
  SttDiscoveryReport,
  SttEngineProvisioningStatus,
  SttOperationStatusView,
  SttProvisioningInventoryReport,
  SubtitleFormat,
  SubtitleSegment,
  TranscriptionLanguage,
  VideoInputInspection,
} from "./types/app";
import {
  buildNextSttOperationId,
  executeSubsystemScan,
} from "./utils/milestone6Ui";
import {
  applyProgressEventToRowJobs,
  buildNextPythonOperationId,
  summarizePackageOperationOutcome,
} from "./utils/pythonUi";
import {
  buildNextModelOperationId,
  formatModelBytes,
  isTrustedManagedModelDeleteEligible,
} from "./utils/modelUi";
import {
  appendLogEntry,
  applyMonotonicBusyJob,
  computeShellBadges,
  copyTextSafely,
  formatLogsForClipboard,
} from "./utils/shellUi";

function nowTime(): string {
  return new Date().toTimeString().slice(0, 8);
}

export const App: React.FC = () => {
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [settingsPath, setSettingsPath] = useState<string>("loading...");
  const [persistedOnDisk, setPersistedOnDisk] = useState<boolean>(false);
  const [runtimeEnv, setRuntimeEnv] = useState<RuntimeEnvInfo>({
    os: "windows",
    arch: "x86_64",
    app_version: "0.1.0",
    mode: "initializing",
  });
  const [catalogSnapshot, setCatalogSnapshot] = useState<CatalogSnapshot | null>(null);
  const [panelsScan, setPanelsScan] = useState<PanelsScanResult | null>(null);
  const [addonsInventory, setAddonsInventory] = useState<AddonsInventory | null>(null);
  const [diagnosticsSnapshot, setDiagnosticsSnapshot] =
    useState<DiagnosticsSnapshot | null>(null);
  const [permissionsSnapshot, setPermissionsSnapshot] =
    useState<PermissionsSnapshot | null>(null);
  const [configBackups, setConfigBackups] = useState<BackupEntry[]>([]);
  const [environmentInfo, setEnvironmentInfo] =
    useState<EnvironmentInfo | null>(null);
  const [deviceIdentity, setDeviceIdentity] =
    useState<DeviceIdentityStatus | null>(null);
  const [licenseStates, setLicenseStates] = useState<
    Record<string, LeaseVerificationView>
  >({});
  const [batchResult, setBatchResult] =
    useState<RemediationBatchResult | null>(null);
  const [addonFilter, setAddonFilter] = useState<AddonFilter>("all");
  const [pythonDiscovery, setPythonDiscovery] =
    useState<PythonInterpreterDiscoveryView | null>(null);
  const [pythonEnvironments, setPythonEnvironments] = useState<
    ManagedPythonEnvironmentSummary[]
  >([]);
  const [selectedPythonEnvId, setSelectedPythonEnvId] = useState<string | null>(
    null
  );
  const [pythonPackagesOverview, setPythonPackagesOverview] =
    useState<EnvironmentPackagesOverview | null>(null);
  const [lastPackageResult, setLastPackageResult] =
    useState<PackageOperationResult | null>(null);
  const [loadingPythonDiscovery, setLoadingPythonDiscovery] =
    useState<boolean>(false);
  const [loadingPythonEnvironments, setLoadingPythonEnvironments] =
    useState<boolean>(false);
  const [loadingPythonPackages, setLoadingPythonPackages] =
    useState<boolean>(false);
  const [activePythonOperationId, setActivePythonOperationId] = useState<
    string | null
  >(null);
  const [activePythonOperationEnvId, setActivePythonOperationEnvId] = useState<
    string | null
  >(null);
  const [busyPythonEnvironmentAction, setBusyPythonEnvironmentAction] =
    useState<boolean>(false);
  const [pythonErrorBanner, setPythonErrorBanner] = useState<string | null>(
    null
  );
  const [modelCatalog, setModelCatalog] = useState<ModelCatalogEntry[]>([]);
  const [modelDirInfo, setModelDirInfo] = useState<ManagedModelsDirInfo | null>(
    null
  );
  const [modelScanReport, setModelScanReport] =
    useState<ManagedModelsScanReport | null>(null);
  const [modelInterruptedStaging, setModelInterruptedStaging] =
    useState<InterruptedModelStagingView | null>(null);
  const [activeModelOperations, setActiveModelOperations] = useState<
    ModelOperationStatusView[]
  >([]);
  const [lastModelOutcomes, setLastModelOutcomes] = useState<
    Record<string, ModelOperationOutcomeRecord>
  >({});
  const [loadingModelCatalog, setLoadingModelCatalog] =
    useState<boolean>(false);
  const [loadingModelScan, setLoadingModelScan] = useState<boolean>(false);
  const [modelErrorBanner, setModelErrorBanner] = useState<string | null>(null);
  const [nativePluginsState, setNativePluginsState] = useState<
    Milestone6SubsystemState<NativePluginsScanReport>
  >({ report: null, loading: false, error: null });
  const [companionAppsState, setCompanionAppsState] = useState<
    Milestone6SubsystemState<CompanionAppsScanReport>
  >({ report: null, loading: false, error: null });
  const [helperBinariesState, setHelperBinariesState] = useState<
    Milestone6SubsystemState<HelperBinariesScanReport>
  >({ report: null, loading: false, error: null });
  const [sttEnginesState, setSttEnginesState] = useState<
    Milestone6SubsystemState<SttDiscoveryReport>
  >({ report: null, loading: false, error: null });
  const [sttProvisioningState, setSttProvisioningState] = useState<
    Milestone6SubsystemState<SttProvisioningInventoryReport>
  >({ report: null, loading: false, error: null });
  const [activeSttOperations, setActiveSttOperations] = useState<
    Record<string, SttOperationStatusView>
  >({});
  const [lastSttOutcomes, setLastSttOutcomes] = useState<
    Record<string, SttOutcomeRecord>
  >({});
  const [mediaReadinessState, setMediaReadinessState] = useState<
    Milestone6SubsystemState<MediaSubtitleReadinessSnapshot>
  >({ report: null, loading: false, error: null });
  const [activeMediaExtractOpId, setActiveMediaExtractOpId] = useState<
    string | null
  >(null);
  const [activeHelperOperations, setActiveHelperOperations] = useState<
    Record<string, string>
  >({});
  const [lastHelperOutcomes, setLastHelperOutcomes] = useState<
    Record<string, HelperOutcomeRecord>
  >({});
  const inFlightHelperOpsRef = useRef<Set<string>>(new Set());
  const [activePluginOperations, setActivePluginOperations] = useState<
    Record<string, string>
  >({});
  const [lastPluginOutcomes, setLastPluginOutcomes] = useState<
    Record<string, NativePluginOutcomeRecord>
  >({});
  const inFlightPluginOpsRef = useRef<Set<string>>(new Set());
  const [activeAppOperations, setActiveAppOperations] = useState<
    Record<string, string>
  >({});
  const [lastAppOutcomes, setLastAppOutcomes] = useState<
    Record<string, CompanionAppOutcomeRecord>
  >({});
  const inFlightAppOpsRef = useRef<Set<string>>(new Set());
  const [deployingLocalZip, setDeployingLocalZip] = useState<boolean>(false);
  const deployingLocalZipRef = useRef<boolean>(false);
  const [panelsError, setPanelsError] = useState<string | null>(null);
  const [panelsDebugBusy, setPanelsDebugBusy] = useState<boolean>(false);
  const [diagnosticsError, setDiagnosticsError] = useState<string | null>(null);
  const [permissionsError, setPermissionsError] = useState<string | null>(null);
  const [settingsError, setSettingsError] = useState<string | null>(null);
  const [helpError, setHelpError] = useState<string | null>(null);
  const [lastFixVerificationNotice, setLastFixVerificationNotice] =
    useState<FixVerificationNotice | null>(null);
  const [loginPreviewOpen, setLoginPreviewOpen] = useState<boolean>(false);
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [busyJob, setBusyJob] = useState<BusyJob | null>(null);
  const [rowJobs, setRowJobs] = useState<Record<string, BusyJob>>({});
  const [toast, setToast] = useState<{ msg: string; err: boolean } | null>(null);
  const [modal, setModal] = useState<{
    title: string;
    detail: string;
    confirmLabel?: string;
    onConfirm?: () => void;
    onCancel?: () => void;
  } | null>(null);
  const toastTimerRef = useRef<number | null>(null);
  const pythonOpSeqRef = useRef<number>(1);
  const activePythonOpRef = useRef<string | null>(null);
  const modelOpSeqRef = useRef<number>(1);
  const sttOpSeqRef = useRef<number>(1);
  const nativePluginsScanRef = useRef<Promise<void> | null>(null);
  const companionAppsScanRef = useRef<Promise<void> | null>(null);
  const helperBinariesScanRef = useRef<Promise<void> | null>(null);
  const sttEnginesScanRef = useRef<Promise<void> | null>(null);
  const sttProvisioningScanRef = useRef<Promise<void> | null>(null);
  const mediaReadinessRef = useRef<Promise<void> | null>(null);

  const pushLog = useCallback(
    (level: "info" | "warn" | "error", message: string) => {
      setLogs((prev) => appendLogEntry(prev, level, message, nowTime()));
    },
    []
  );

  const showToast = useCallback((msg: string, err = false) => {
    setToast({ msg, err });
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    toastTimerRef.current = window.setTimeout(() => {
      setToast(null);
    }, err ? 3200 : 2200);
  }, []);

  const refreshNativePlugins = useCallback(async () => {
    await executeSubsystemScan(
      nativePluginsScanRef,
      setNativePluginsState,
      scanNativePlugins,
      formatIpcError,
      (msg) => pushLog("warn", `Adobe Native Plug-ins scan failed: ${msg}`)
    );
  }, [pushLog]);

  const refreshCompanionApps = useCallback(async () => {
    await executeSubsystemScan(
      companionAppsScanRef,
      setCompanionAppsState,
      scanCompanionApps,
      formatIpcError,
      (msg) => pushLog("warn", `Companion Flex Apps scan failed: ${msg}`)
    );
  }, [pushLog]);

  const refreshHelperBinaries = useCallback(async () => {
    await executeSubsystemScan(
      helperBinariesScanRef,
      setHelperBinariesState,
      () => scanHelperBinaries(null),
      formatIpcError,
      (msg) => pushLog("warn", `Helper Binaries scan failed: ${msg}`)
    );
  }, [pushLog]);

  const refreshSttEngines = useCallback(async () => {
    await executeSubsystemScan(
      sttEnginesScanRef,
      setSttEnginesState,
      scanSttEngines,
      formatIpcError,
      (msg) => pushLog("warn", `STT Engines scan failed: ${msg}`)
    );
  }, [pushLog]);

  const refreshSttProvisioning = useCallback(async () => {
    await executeSubsystemScan(
      sttProvisioningScanRef,
      setSttProvisioningState,
      inspectSttProvisioningInventory,
      formatIpcError,
      (msg) => pushLog("warn", `STT Provisioning inspection failed: ${msg}`)
    );
  }, [pushLog]);

  const refreshMediaReadiness = useCallback(async () => {
    await executeSubsystemScan(
      mediaReadinessRef,
      setMediaReadinessState,
      inspectMediaSubtitleReadiness,
      formatIpcError,
      (msg) => pushLog("warn", `Media subtitle readiness check failed: ${msg}`)
    );
  }, [pushLog]);

  useEffect(() => {
    let unlistenLog: (() => void) | undefined;
    let unlistenProgress: (() => void) | undefined;
    let active = true;

    (async () => {
      try {
        unlistenLog = await subscribeBackendLogs((lvl, message) => {
          if (active) pushLog(lvl, message);
        });
        unlistenProgress = await subscribeProgressEvents((ev) => {
          if (!active) return;
          setRowJobs((prev) => applyProgressEventToRowJobs(prev, ev));
          setActiveSttOperations((prev) => {
            const existing = prev[ev.job_id];
            if (!existing) return prev;
            if (ev.done) {
              const next = { ...prev };
              delete next[ev.job_id];
              return next;
            }
            return {
              ...prev,
              [ev.job_id]: {
                ...existing,
                stage: ev.stage,
                pct: ev.pct,
                got_bytes: ev.got_bytes ?? existing.got_bytes,
                total_bytes: ev.total_bytes ?? existing.total_bytes,
                done: ev.done,
                active: !ev.done,
              },
            };
          });
          setBusyJob((prev) => applyMonotonicBusyJob(prev, ev));
        });
        const [
          envRes,
          storageRes,
          catRes,
          panelsRes,
          addonsRes,
          diagRes,
          permRes,
          backupsRes,
          helpEnvRes,
          devRes,
          licRes,
          pyDiscRes,
          pyEnvsRes,
          mdlCatRes,
          mdlDirRes,
          mdlScanRes,
          mdlStgRes,
          mdlOpsRes,
        ] =
          await Promise.allSettled([
            getRuntimeEnv(),
            loadPersistedSettings(),
            getCatalogSnapshot(),
            scanPanels(),
            scanAddonsInventory(),
            runSystemDiagnostics(),
            inspectPermissions(),
            listConfigBackups(),
            getEnvironmentInfo(),
            getDeviceIdentity(),
            getLicenseStates(),
            discoverPythonInterpreters(),
            listManagedPythonEnvironments(),
            listModelCatalog(),
            getManagedModelsDirInfo(),
            scanManagedModels(),
            inspectModelInterruptedStaging(),
            listActiveModelOperations(),
          ]);
        if (!active) return;

        let activeEnv: RuntimeEnvInfo = {
          os: "windows",
          arch: "x86_64",
          app_version: "0.1.0",
          mode: "unknown",
        };
        if (envRes.status === "fulfilled") {
          activeEnv = envRes.value;
          setRuntimeEnv(envRes.value);
        } else {
          const msg =
            envRes.reason instanceof Error
              ? envRes.reason.message
              : String(envRes.reason);
          pushLog("error", `Runtime env check failed: ${msg}`);
        }

        if (storageRes.status === "fulfilled") {
          setSettings(storageRes.value.settings);
          setSettingsPath(storageRes.value.settings_path);
          setPersistedOnDisk(storageRes.value.persisted_on_disk);
        } else {
          const msg =
            storageRes.reason instanceof Error
              ? storageRes.reason.message
              : String(storageRes.reason);
          pushLog("error", `Settings load failed (using defaults): ${msg}`);
          showToast(msg, true);
        }

        if (catRes.status === "fulfilled") {
          setCatalogSnapshot(catRes.value);
        } else {
          const msg =
            catRes.reason instanceof Error
              ? catRes.reason.message
              : String(catRes.reason);
          pushLog("error", `Catalog load failed: ${msg}`);
        }

        if (panelsRes.status === "fulfilled") {
          setPanelsScan(panelsRes.value);
        } else {
          const msg =
            panelsRes.reason instanceof Error
              ? panelsRes.reason.message
              : String(panelsRes.reason);
          pushLog("error", `Panel scan failed: ${msg}`);
        }

        if (addonsRes.status === "fulfilled") {
          setAddonsInventory(addonsRes.value);
        } else {
          const msg =
            addonsRes.reason instanceof Error
              ? addonsRes.reason.message
              : String(addonsRes.reason);
          pushLog("error", `Add-ons scan failed: ${msg}`);
        }

        if (diagRes.status === "fulfilled") {
          setDiagnosticsSnapshot(diagRes.value);
        } else {
          const msg =
            diagRes.reason instanceof Error
              ? diagRes.reason.message
              : String(diagRes.reason);
          pushLog("error", `Diagnostics scan failed: ${msg}`);
        }

        if (permRes.status === "fulfilled") {
          setPermissionsSnapshot(permRes.value);
        } else {
          const msg =
            permRes.reason instanceof Error
              ? permRes.reason.message
              : String(permRes.reason);
          pushLog("error", `Permissions inspect failed: ${msg}`);
        }

        if (backupsRes.status === "fulfilled") {
          setConfigBackups(backupsRes.value);
        }

        if (helpEnvRes.status === "fulfilled") {
          setEnvironmentInfo(helpEnvRes.value);
        }

        if (devRes.status === "fulfilled") {
          setDeviceIdentity(devRes.value);
        }

        if (licRes.status === "fulfilled") {
          const map: Record<string, LeaseVerificationView> = {};
          for (const l of licRes.value) map[l.product_id] = l;
          setLicenseStates(map);
        }

        if (pyDiscRes.status === "fulfilled") {
          setPythonDiscovery(pyDiscRes.value);
        } else {
          pushLog(
            "warn",
            `Python discovery failed: ${formatIpcError(pyDiscRes.reason)}`
          );
        }

        if (pyEnvsRes.status === "fulfilled") {
          setPythonEnvironments(pyEnvsRes.value);
          if (pyEnvsRes.value.length > 0) {
            const firstId = pyEnvsRes.value[0].env_id;
            setSelectedPythonEnvId(firstId);
            void getPythonPackagesStatus(firstId)
              .then((ov) => {
                if (active) setPythonPackagesOverview(ov);
              })
              .catch(() => {
                // Detailed status stays on-demand if initial probe fails
              });
          }
        } else {
          pushLog(
            "warn",
            `Managed Python environments scan failed: ${formatIpcError(pyEnvsRes.reason)}`
          );
        }

        if (mdlCatRes.status === "fulfilled") {
          setModelCatalog(mdlCatRes.value);
        } else {
          pushLog(
            "warn",
            `Model catalog load failed: ${formatIpcError(mdlCatRes.reason)}`
          );
        }
        if (mdlDirRes.status === "fulfilled") {
          setModelDirInfo(mdlDirRes.value);
        }
        if (mdlScanRes.status === "fulfilled") {
          setModelScanReport(mdlScanRes.value);
        } else {
          pushLog(
            "warn",
            `Managed models scan failed: ${formatIpcError(mdlScanRes.reason)}`
          );
        }
        if (mdlStgRes.status === "fulfilled") {
          setModelInterruptedStaging(mdlStgRes.value);
        }
        if (mdlOpsRes.status === "fulfilled") {
          setActiveModelOperations(mdlOpsRes.value);
        }

        // Launch Milestone 6 read-only scans independently so a slow probe never blocks other sections.
        void refreshNativePlugins();
        void refreshCompanionApps();
        void refreshHelperBinaries();
        void refreshSttEngines();
        void refreshSttProvisioning();
        void refreshMediaReadiness();

        pushLog(
          "info",
          `Flex Product Manager v${activeEnv.app_version} initialized (${activeEnv.os}/${activeEnv.arch}, ${activeEnv.mode})`
        );
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        pushLog("error", `Startup initialization error: ${msg}`);
        showToast(msg, true);
      }
    })();

    return () => {
      active = false;
      if (unlistenLog) unlistenLog();
      if (unlistenProgress) unlistenProgress();
    };
  }, [
    pushLog,
    refreshCompanionApps,
    refreshHelperBinaries,
    refreshNativePlugins,
    refreshSttEngines,
    refreshSttProvisioning,
    refreshMediaReadiness,
    showToast,
  ]);

  const persistFullSettings = useCallback(
    async (next: AppSettings) => {
      setSettings(next);
      try {
        const info = await savePersistedSettings(next);
        setSettingsPath(info.settings_path);
        setPersistedOnDisk(info.persisted_on_disk);
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        pushLog("error", msg);
        showToast(msg, true);
      }
    },
    [pushLog, showToast]
  );

  const handleNavigate = useCallback(
    (page: PageId, nextAddonFilter?: AddonFilter) => {
      if (nextAddonFilter) setAddonFilter(nextAddonFilter);
      void persistFullSettings({ ...settings, last_page: page });
    },
    [persistFullSettings, settings]
  );

  const handleShowNotice = useCallback(
    (title: string, detail: string) => {
      pushLog("warn", `${title}: ${detail}`);
      setModal({ title, detail });
    },
    [pushLog]
  );

  const handleToggleCepDebug = useCallback(
    async (enabled: boolean) => {
      try {
        const info = await updateCepDebugSetting(enabled);
        setSettings(info.settings);
        setSettingsPath(info.settings_path);
        setPersistedOnDisk(info.persisted_on_disk);
        showToast(`CEP Debug Mode preference saved (${enabled ? "On" : "Off"})`);
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        showToast(msg, true);
      }
    },
    [showToast]
  );

  const handleSaveSttDir = useCallback(
    async (dirPath: string) => {
      try {
        const info = await updateSttModelsDirSetting(dirPath);
        setSettings(info.settings);
        setSettingsPath(info.settings_path);
        setPersistedOnDisk(info.persisted_on_disk);
        void refreshSttEngines();
        void refreshSttProvisioning();
        void refreshMediaReadiness();
        showToast("STT models folder path persisted");
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        showToast(msg, true);
      }
    },
    [refreshSttEngines, refreshSttProvisioning, showToast]
  );

  const refreshDiagnostics = useCallback(async () => {
    setDiagnosticsError(null);
    setBusyJob({ id: "diag", stage: "Running read-only diagnostics...", pct: 55 });
    try {
      const [snap, disc, envs] = await Promise.all([
        runSystemDiagnostics(),
        discoverPythonInterpreters(),
        listManagedPythonEnvironments(),
      ]);
      setDiagnosticsSnapshot(snap);
      setPythonDiscovery(disc);
      setPythonEnvironments(envs);
      const targetEnvId =
        selectedPythonEnvId && envs.some((e) => e.env_id === selectedPythonEnvId)
          ? selectedPythonEnvId
          : envs[0]?.env_id;
      if (targetEnvId) {
        try {
          const ov = await getPythonPackagesStatus(targetEnvId);
          setPythonPackagesOverview(ov);
        } catch {
          // Detailed status remains visible via snapshot.python_feature_readiness
        }
      } else {
        setPythonPackagesOverview(null);
      }
      showToast(
        `Diagnostics: ${snap.issue_count} issue(s), ${snap.recommendation_count} recommendation(s)`
      );
    } catch (err) {
      const msg = formatIpcError(err);
      setDiagnosticsError(msg);
      showToast(msg, true);
      pushLog("error", msg);
    } finally {
      setBusyJob(null);
    }
  }, [pushLog, selectedPythonEnvId, showToast]);

  const loadEnvPackagesStatus = useCallback(
    async (envId: string) => {
      setLoadingPythonPackages(true);
      try {
        const overview = await getPythonPackagesStatus(envId);
        setPythonPackagesOverview(overview);
      } catch (err) {
        const msg = formatIpcError(err);
        setPythonErrorBanner(msg);
        pushLog("warn", `Failed loading package status for ${envId}: ${msg}`);
      } finally {
        setLoadingPythonPackages(false);
      }
    },
    [pushLog]
  );

  const handleRefreshPythonInterpreters = useCallback(async () => {
    setLoadingPythonDiscovery(true);
    setPythonErrorBanner(null);
    try {
      const view = await discoverPythonInterpreters();
      setPythonDiscovery(view);
      showToast(`Found ${view.interpreters.length} Python 3 interpreter(s)`);
    } catch (err) {
      const msg = formatIpcError(err);
      setPythonErrorBanner(msg);
      showToast(msg, true);
    } finally {
      setLoadingPythonDiscovery(false);
    }
  }, [showToast]);

  const handleSelectPython = useCallback(
    async (executable: string | null) => {
      setPythonErrorBanner(null);
      try {
        const res = executable
          ? await selectPythonInterpreter(executable)
          : await clearSelectedPythonInterpreter();
        setSettings(res.settings_info.settings);
        setSettingsPath(res.settings_info.settings_path);
        setPersistedOnDisk(res.settings_info.persisted_on_disk);
        const [disc, snap] = await Promise.all([
          discoverPythonInterpreters(),
          runSystemDiagnostics(),
        ]);
        setPythonDiscovery(disc);
        setDiagnosticsSnapshot(snap);
        void refreshSttProvisioning();
        showToast(
          executable
            ? "Selected validated Python interpreter"
            : `Cleared selected interpreter (${res.preserved_environments_count} managed environment(s) preserved)`
        );
      } catch (err) {
        const msg = formatIpcError(err);
        setPythonErrorBanner(msg);
        showToast(msg, true);
      }
    },
    [refreshSttProvisioning, showToast]
  );

  const handleInspectInterpreterDetails = useCallback(
    async (executable: string): Promise<ManagedPythonInterpreter | null> => {
      setPythonErrorBanner(null);
      try {
        return await getPythonInterpreterDetails(executable);
      } catch (err) {
        const msg = formatIpcError(err);
        setPythonErrorBanner(msg);
        showToast(msg, true);
        return null;
      }
    },
    [showToast]
  );

  const handleRefreshPythonEnvironments = useCallback(async () => {
    setLoadingPythonEnvironments(true);
    setPythonErrorBanner(null);
    try {
      const list = await listManagedPythonEnvironments();
      setPythonEnvironments(list);
      const targetId =
        selectedPythonEnvId && list.some((e) => e.env_id === selectedPythonEnvId)
          ? selectedPythonEnvId
          : list[0]?.env_id ?? null;
      setSelectedPythonEnvId(targetId);
      if (targetId) {
        await loadEnvPackagesStatus(targetId);
      } else {
        setPythonPackagesOverview(null);
      }
    } catch (err) {
      const msg = formatIpcError(err);
      setPythonErrorBanner(msg);
      showToast(msg, true);
    } finally {
      setLoadingPythonEnvironments(false);
    }
  }, [loadEnvPackagesStatus, selectedPythonEnvId, showToast]);

  const handleSelectPythonEnv = useCallback(
    (envId: string) => {
      setSelectedPythonEnvId(envId);
      void loadEnvPackagesStatus(envId);
    },
    [loadEnvPackagesStatus]
  );

  const handleCreatePythonEnvironment = useCallback(
    async (baseInterpreterPath: string, purposeLabel: string | null) => {
      setBusyPythonEnvironmentAction(true);
      setPythonErrorBanner(null);
      try {
        const created = await createManagedPythonEnvironment(
          baseInterpreterPath,
          purposeLabel
        );
        const list = await listManagedPythonEnvironments();
        setPythonEnvironments(list);
        setSelectedPythonEnvId(created.env_id);
        await loadEnvPackagesStatus(created.env_id);
        void runSystemDiagnostics().then(setDiagnosticsSnapshot).catch(() => {});
        showToast(`Created managed environment '${created.env_id}'`);
      } catch (err) {
        const msg = formatIpcError(err);
        setPythonErrorBanner(msg);
        showToast(msg, true);
      } finally {
        setBusyPythonEnvironmentAction(false);
      }
    },
    [loadEnvPackagesStatus, showToast]
  );

  const handleInspectPythonEnvironment = useCallback(
    async (envId: string) => {
      setBusyPythonEnvironmentAction(true);
      setPythonErrorBanner(null);
      try {
        const summary = await inspectManagedPythonEnvironment(envId);
        setPythonEnvironments((prev) =>
          prev.map((item) => (item.env_id === summary.env_id ? summary : item))
        );
        if (selectedPythonEnvId === envId) {
          await loadEnvPackagesStatus(envId);
        }
        showToast(
          `Environment '${summary.env_id}': ${summary.environment_status}`
        );
      } catch (err) {
        const msg = formatIpcError(err);
        setPythonErrorBanner(msg);
        showToast(msg, true);
      } finally {
        setBusyPythonEnvironmentAction(false);
      }
    },
    [loadEnvPackagesStatus, selectedPythonEnvId, showToast]
  );

  const handleVerifyPythonPackages = useCallback(
    async (envId: string) => {
      setLoadingPythonPackages(true);
      setPythonErrorBanner(null);
      try {
        const overview = await verifyPythonEnvironmentPackages(envId);
        setSelectedPythonEnvId(envId);
        setPythonPackagesOverview(overview);
        const envs = await listManagedPythonEnvironments();
        setPythonEnvironments(envs);
        void runSystemDiagnostics().then(setDiagnosticsSnapshot).catch(() => {});
        showToast(
          `Verified '${envId}': env=${overview.environment_status}, packages=${overview.package_health}`
        );
      } catch (err) {
        const msg = formatIpcError(err);
        setPythonErrorBanner(msg);
        showToast(msg, true);
      } finally {
        setLoadingPythonPackages(false);
      }
    },
    [showToast]
  );

  const handleRequestRepairPythonEnvironment = useCallback(
    (env: ManagedPythonEnvironmentSummary) => {
      setModal({
        title: `Repair managed Python environment '${env.env_id}'?`,
        detail: [
          `Environment ID: ${env.env_id}`,
          `Path: ${env.environment_path}`,
          `Current status: ${env.environment_status}`,
          "",
          "Repair creates and validates a fresh replacement environment in a staging directory first. The existing environment is preserved if staging or validation fails.",
        ].join("\n"),
        confirmLabel: "Confirm Staged Repair",
        onConfirm: () => {
          setModal(null);
          setBusyPythonEnvironmentAction(true);
          setPythonErrorBanner(null);
          void repairManagedPythonEnvironment(env.env_id, true, null)
            .then(async (res) => {
              const envs = await listManagedPythonEnvironments();
              setPythonEnvironments(envs);
              setSelectedPythonEnvId(res.env_id);
              await loadEnvPackagesStatus(res.env_id);
              void runSystemDiagnostics().then(setDiagnosticsSnapshot).catch(() => {});
              showToast(res.message);
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              setPythonErrorBanner(msg);
              showToast(msg, true);
            })
            .finally(() => {
              setBusyPythonEnvironmentAction(false);
            });
        },
      });
    },
    [loadEnvPackagesStatus, showToast]
  );

  const handleRequestRemovePythonEnvironment = useCallback(
    (env: ManagedPythonEnvironmentSummary) => {
      setModal({
        title: `Remove managed Python environment '${env.env_id}'?`,
        detail: [
          `Environment ID: ${env.env_id}`,
          `Path: ${env.environment_path}`,
          "",
          "Removal verifies the environment receipt and containment inside application-owned storage. Your base Python installation will never be modified or deleted.",
        ].join("\n"),
        confirmLabel: "Confirm Removal",
        onConfirm: () => {
          setModal(null);
          setBusyPythonEnvironmentAction(true);
          setPythonErrorBanner(null);
          void removeManagedPythonEnvironment(env.env_id, true)
            .then(async (res) => {
              const envs = await listManagedPythonEnvironments();
              setPythonEnvironments(envs);
              if (selectedPythonEnvId === env.env_id) {
                const nextId = envs[0]?.env_id ?? null;
                setSelectedPythonEnvId(nextId);
                if (nextId) {
                  await loadEnvPackagesStatus(nextId);
                } else {
                  setPythonPackagesOverview(null);
                }
              }
              void runSystemDiagnostics().then(setDiagnosticsSnapshot).catch(() => {});
              showToast(res.message);
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              setPythonErrorBanner(msg);
              showToast(msg, true);
            })
            .finally(() => {
              setBusyPythonEnvironmentAction(false);
            });
        },
      });
    },
    [loadEnvPackagesStatus, selectedPythonEnvId, showToast]
  );

  const runControlledPackageOperation = useCallback(
    async (
      envId: string,
      prefix: "py-pkg-install" | "py-grp-install" | "py-pkg-uninstall",
      invokeFn: (operationId: string) => Promise<PackageOperationResult>
    ) => {
      const opId = buildNextPythonOperationId(prefix, pythonOpSeqRef.current++);
      activePythonOpRef.current = opId;
      setActivePythonOperationId(opId);
      setActivePythonOperationEnvId(envId);
      setPythonErrorBanner(null);

      try {
        const result = await invokeFn(opId);
        setLastPackageResult(result);
        const summary = summarizePackageOperationOutcome(result);
        showToast(summary.text, summary.isError);
      } catch (err) {
        const msg = formatIpcError(err);
        setPythonErrorBanner(msg);
        showToast(msg, true);
      } finally {
        if (activePythonOpRef.current === opId) {
          activePythonOpRef.current = null;
          setActivePythonOperationId(null);
          setActivePythonOperationEnvId(null);
        }
        try {
          const [envs, overview] = await Promise.all([
            listManagedPythonEnvironments(),
            getPythonPackagesStatus(envId),
          ]);
          setPythonEnvironments(envs);
          if (selectedPythonEnvId === envId || !selectedPythonEnvId) {
            setSelectedPythonEnvId(envId);
            setPythonPackagesOverview(overview);
          }
        } catch {
          // Leave existing state readable if post-op refresh encounters an issue
        }
      }
    },
    [selectedPythonEnvId, showToast]
  );

  const handleInstallPythonModule = useCallback(
    async (envId: string, moduleId: string) => {
      await runControlledPackageOperation(envId, "py-pkg-install", (opId) =>
        installPythonFeatureModule(envId, moduleId, opId)
      );
    },
    [runControlledPackageOperation]
  );

  const handleUninstallPythonModule = useCallback(
    async (envId: string, moduleId: string) => {
      await runControlledPackageOperation(envId, "py-pkg-uninstall", (opId) =>
        uninstallPythonFeatureModule(envId, moduleId, opId)
      );
    },
    [runControlledPackageOperation]
  );

  const handleInstallPythonGroup = useCallback(
    async (envId: string, groupId: string) => {
      await runControlledPackageOperation(envId, "py-grp-install", (opId) =>
        installPythonFeatureGroup(envId, groupId, opId)
      );
    },
    [runControlledPackageOperation]
  );

  const handleCancelPythonPackageOperation = useCallback(
    async (operationId: string) => {
      try {
        const res = await cancelPythonPackageOperation(operationId);
        showToast(res.message, !res.cancelled);
      } catch (err) {
        const msg = formatIpcError(err);
        showToast(msg, true);
      }
    },
    [showToast]
  );

  const refreshModelManagement = useCallback(async () => {
    setLoadingModelCatalog(true);
    setLoadingModelScan(true);
    setModelErrorBanner(null);
    try {
      const [cat, dir, scan, staging, ops] = await Promise.all([
        listModelCatalog(),
        getManagedModelsDirInfo(),
        scanManagedModels(),
        inspectModelInterruptedStaging(),
        listActiveModelOperations(),
      ]);
      setModelCatalog(cat);
      setModelDirInfo(dir);
      setModelScanReport(scan);
      setModelInterruptedStaging(staging);
      setActiveModelOperations(ops);
    } catch (err) {
      const msg = formatIpcError(err);
      setModelErrorBanner(msg);
      showToast(msg, true);
    } finally {
      setLoadingModelCatalog(false);
      setLoadingModelScan(false);
    }
  }, [showToast]);

  const handleInspectManagedModel = useCallback(
    async (modelId: string) => {
      setModelErrorBanner(null);
      try {
        const insp = await inspectManagedModel(modelId);
        setModelScanReport((prev) =>
          prev
            ? {
                ...prev,
                models: prev.models.map((m) =>
                  m.model_id === insp.model_id ? insp : m
                ),
              }
            : prev
        );
        showToast(`Verified '${insp.model_id}': ${insp.install_state}`);
      } catch (err) {
        const msg = formatIpcError(err);
        setModelErrorBanner(msg);
        showToast(msg, true);
      }
    },
    [showToast]
  );

  const handleDownloadManagedModel = useCallback(
    async (modelId: string, replaceExistingConfirmed: boolean) => {
      const opId = buildNextModelOperationId(modelOpSeqRef.current++);
      setModelErrorBanner(null);
      setActiveModelOperations((prev) => [
        ...prev.filter((o) => o.operation_id !== opId),
        {
          operation_id: opId,
          model_id: modelId,
          found: true,
          active: true,
          cancelled: false,
          stage: "Queued",
          pct: 0,
          got_bytes: null,
          total_bytes: null,
          done: false,
        },
      ]);

      try {
        const res = await downloadManagedModel(
          modelId,
          opId,
          replaceExistingConfirmed
        );
        setLastModelOutcomes((prev) => ({
          ...prev,
          [modelId]: {
            operationId: res.operation_id,
            modelId,
            status: "completed",
            message: `Downloaded and verified (${formatModelBytes(res.download.total_bytes)}).`,
          },
        }));
        showToast(
          `Downloaded '${modelId}' (${formatModelBytes(res.download.total_bytes)})`
        );
      } catch (err) {
        const parsed = parsePythonCommandError(err);
        const msg = formatIpcError(err);
        const cancelled = parsed?.code === "operation_cancelled";
        setLastModelOutcomes((prev) => ({
          ...prev,
          [modelId]: {
            operationId: opId,
            modelId,
            status: cancelled ? "cancelled" : "failed",
            message: msg,
          },
        }));
        setModelErrorBanner(msg);
        showToast(msg, true);
      } finally {
        try {
          const [dir, scan, staging, ops] = await Promise.all([
            getManagedModelsDirInfo(),
            scanManagedModels(),
            inspectModelInterruptedStaging(),
            listActiveModelOperations(),
          ]);
          setModelDirInfo(dir);
          setModelScanReport(scan);
          setModelInterruptedStaging(staging);
          setActiveModelOperations(ops);
        } catch {
          setActiveModelOperations((prev) =>
            prev.filter((o) => o.operation_id !== opId)
          );
        }
      }
    },
    [showToast]
  );

  const handleCancelModelOperation = useCallback(
    async (operationId: string) => {
      try {
        const res = await cancelModelOperation(operationId);
        showToast(res.message, !res.cancelled);
        const ops = await listActiveModelOperations();
        setActiveModelOperations(ops);
      } catch (err) {
        const msg = formatIpcError(err);
        showToast(msg, true);
      }
    },
    [showToast]
  );

  const handleRefreshModelOperationStatus = useCallback(
    async (operationId: string) => {
      try {
        const st = await getModelOperationStatus(operationId);
        setActiveModelOperations((prev) =>
          st.found
            ? prev.map((o) => (o.operation_id === st.operation_id ? st : o))
            : prev.filter((o) => o.operation_id !== operationId)
        );
      } catch (err) {
        const msg = formatIpcError(err);
        showToast(msg, true);
      }
    },
    [showToast]
  );

  const handleRequestDeleteManagedModel = useCallback(
    (entry: ModelCatalogEntry | null, inspection: ModelInspectionResult) => {
      if (!isTrustedManagedModelDeleteEligible(inspection)) {
        const msg =
          "Refusing deletion: only managed models with a valid app-owned receipt inside the managed models root can be deleted.";
        setModelErrorBanner(msg);
        showToast(msg, true);
        return;
      }
      const label = entry?.display_name ?? inspection.model_id;
      setModal({
        title: `Delete managed AI model '${label}'?`,
        detail: [
          `Model ID: ${inspection.model_id}`,
          `Managed directory: ${inspection.model_dir}`,
          `Freed space: ${
            inspection.actual_size_bytes !== null
              ? formatModelBytes(inspection.actual_size_bytes)
              : "Unknown"
          }`,
          "",
          "Only the managed model directory inside application-owned storage will be deleted. Legacy cache folders are never modified.",
        ].join("\n"),
        confirmLabel: "Confirm Model Deletion",
        onConfirm: () => {
          setModal(null);
          setModelErrorBanner(null);
          void deleteManagedModel(inspection.model_id, true)
            .then(async (res) => {
              showToast(res.message);
              await refreshModelManagement();
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              setModelErrorBanner(msg);
              showToast(msg, true);
            });
        },
      });
    },
    [refreshModelManagement, showToast]
  );

  const handleRequestCleanupModelStaging = useCallback(
    (entry: InterruptedStagingEntry) => {
      setModal({
        title: `Discard interrupted staging for '${entry.model_id}'?`,
        detail: [
          `Model ID: ${entry.model_id}`,
          `Staging folder: ${entry.staging_dir_name}`,
          `Partial bytes on disk: ${formatModelBytes(entry.partial_file_bytes)}`,
          "",
          "This removes only the interrupted partial download files inside .staging/ and does not affect any installed models.",
        ].join("\n"),
        confirmLabel: "Confirm Staging Cleanup",
        onConfirm: () => {
          setModal(null);
          setModelErrorBanner(null);
          void cleanupInterruptedModelStaging(entry.model_id, true)
            .then(async (res) => {
              showToast(res.message);
              await refreshModelManagement();
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              setModelErrorBanner(msg);
              showToast(msg, true);
            });
        },
      });
    },
    [refreshModelManagement, showToast]
  );

  const handleResetSettings = useCallback(() => {
    setModal({
      title: "Reset local settings.json to defaults?",
      detail:
        "This resets all local application settings (models directory, active Python selection, UI state) to factory defaults.",
      confirmLabel: "Reset Settings",
      onConfirm: () => {
        setModal(null);
        setSettingsError(null);
        void resetPersistedSettings()
          .then((info) => {
            setSettings(info.settings);
            setSettingsPath(info.settings_path);
            setPersistedOnDisk(info.persisted_on_disk);
            showToast("Local settings JSON reset to defaults");
          })
          .catch((err) => {
            const msg = formatIpcError(err);
            setSettingsError(msg);
            showToast(msg, true);
          });
      },
    });
  }, [showToast]);

  const handleExportBackup = useCallback(async () => {
    setSettingsError(null);
    try {
      const entry = await exportConfigBackup();
      const updated = await listConfigBackups();
      setConfigBackups(updated);
      showToast(`Exported backup: ${entry.filename}`);
    } catch (err) {
      const msg = formatIpcError(err);
      setSettingsError(msg);
      showToast(msg, true);
    }
  }, [showToast]);

  const handleRequestRestoreBackup = useCallback(
    (backupPath: string) => {
      setModal({
        title: "Restore configuration from backup?",
        detail: [
          `Backup file: ${backupPath}`,
          "An automatic pre-restore backup of your current settings and catalog will be created first before overwriting settings.json and catalog.json.",
        ].join("\n\n"),
        confirmLabel: "Restore Backup",
        onConfirm: () => {
          setModal(null);
          void restoreConfigBackup(backupPath, true)
            .then(async (info) => {
              setSettings(info.settings);
              setSettingsPath(info.settings_path);
              setPersistedOnDisk(info.persisted_on_disk);
              const [cat, backups, inv] = await Promise.all([
                getCatalogSnapshot(),
                listConfigBackups(),
                scanAddonsInventory(),
              ]);
              setCatalogSnapshot(cat);
              setConfigBackups(backups);
              setAddonsInventory(inv);
              showToast("Configuration restored (pre-restore snapshot saved)");
            })
            .catch((err) => {
              const msg = err instanceof Error ? err.message : String(err);
              showToast(msg, true);
            });
        },
      });
    },
    [showToast]
  );

  const handleRestoreFromFilePicker = useCallback(async () => {
    try {
      const picked = await pickBackupJsonFile();
      if (picked) {
        handleRequestRestoreBackup(picked);
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      showToast(msg, true);
    }
  }, [handleRequestRestoreBackup, showToast]);

  const refreshLicenseMap = useCallback(async () => {
    try {
      const list = await getLicenseStates();
      const map: Record<string, LeaseVerificationView> = {};
      for (const l of list) map[l.product_id] = l;
      setLicenseStates(map);
    } catch {
      // keep previous license map
    }
  }, []);

  const refreshHomeAndPanels = useCallback(async () => {
    setPanelsError(null);
    setBusyJob({ id: "scan", stage: "Scanning local catalog & CEP folders...", pct: 50 });
    try {
      const [cat, panels] = await Promise.all([
        getCatalogSnapshot(),
        scanPanels(),
      ]);
      setCatalogSnapshot(cat);
      setPanelsScan(panels);
      await refreshLicenseMap();
      showToast(
        `Scanned ${cat.products.length} catalog item(s) and ${panels.panels.length} CEP extension(s)`
      );
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setPanelsError(msg);
      showToast(msg, true);
      pushLog("error", msg);
    } finally {
      setBusyJob(null);
    }
  }, [pushLog, refreshLicenseMap, showToast]);

  const handleSaveCatalogProduct = useCallback(
    async (product: CatalogProduct) => {
      try {
        const snap = await upsertCatalogProduct(product);
        setCatalogSnapshot(snap);
        showToast(`Saved catalog entry '${product.name}'`);
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        showToast(msg, true);
      }
    },
    [showToast]
  );

  const handleRequestRemoveCatalogProduct = useCallback(
    (productId: string) => {
      setModal({
        title: `Remove '${productId}' from catalog.json?`,
        detail:
          "This removes the metadata entry from local catalog.json. No Adobe CEP files are deleted.",
        confirmLabel: "Remove Entry",
        onConfirm: () => {
          setModal(null);
          void removeCatalogProduct(productId)
            .then((snap) => {
              setCatalogSnapshot(snap);
              showToast(`Removed '${productId}' from local catalog`);
            })
            .catch((err) => {
              const msg = err instanceof Error ? err.message : String(err);
              showToast(msg, true);
            });
        },
      });
    },
    [showToast]
  );

  const handleCheckRemoteSync = useCallback(async () => {
    try {
      const snap = await syncRemoteCatalog();
      setCatalogSnapshot(snap);
      const panels = await scanPanels();
      setPanelsScan(panels);
      await refreshLicenseMap();
      showToast(`Synchronized ${snap.products.length} catalog product(s)`);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      handleShowNotice("Catalog API Service", msg);
    }
  }, [handleShowNotice, refreshLicenseMap, showToast]);

  const handleSaveCatalogServerConfig = useCallback(
    async (
      serverUrl: string | null,
      sessionToken: string | null,
      trustedPublicKeyB64: string | null
    ) => {
      try {
        const info = await setCatalogServerConfig(
          serverUrl,
          sessionToken,
          trustedPublicKeyB64
        );
        setSettings(info.settings);
        setSettingsPath(info.settings_path);
        setPersistedOnDisk(info.persisted_on_disk);
        await refreshHomeAndPanels();
        showToast("Saved Catalog API configuration (session token kept in memory only)");
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        showToast(msg, true);
      }
    },
    [refreshHomeAndPanels, showToast]
  );

  const handleActivateLicense = useCallback(
    async (productId: string, licenseKey: string) => {
      try {
        const view = await activateProductLicense(productId, licenseKey);
        setLicenseStates((prev) => ({ ...prev, [view.product_id]: view }));
        showToast(`Activated '${productId}' (${view.license_key_masked ?? "active"})`);
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        showToast(msg, true);
      }
    },
    [showToast]
  );

  const handleRefreshLease = useCallback(
    async (productId: string, licenseKey: string) => {
      try {
        const view = await refreshProductLease(productId, licenseKey);
        setLicenseStates((prev) => ({ ...prev, [view.product_id]: view }));
        showToast(`Refreshed signed offline lease for '${productId}'`);
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        await refreshLicenseMap();
        showToast(msg, true);
      }
    },
    [refreshLicenseMap, showToast]
  );

  const handleRequestDeactivateLicense = useCallback(
    (productId: string, productName: string, licenseKey?: string) => {
      setModal({
        title: `Deactivate license for '${productName}'?`,
        detail: [
          `Product ID: ${productId}`,
          "This removes the local offline lease.json and, if a license key and server connection are provided, releases this device activation slot on the API server.",
        ].join("\n\n"),
        confirmLabel: "Deactivate License",
        onConfirm: () => {
          setModal(null);
          void deactivateProductLicense(productId, licenseKey ?? null, true)
            .then(async (res) => {
              await refreshLicenseMap();
              showToast(res.message);
            })
            .catch((err) => {
              const msg = err instanceof Error ? err.message : String(err);
              showToast(msg, true);
            });
        },
      });
    },
    [refreshLicenseMap, showToast]
  );

  const handleDeployFromLocalZip = useCallback(
    async (scope: "user" | "shared") => {
      if (deployingLocalZipRef.current) {
        showToast("A local CEP .zip deployment is already in progress.", true);
        return;
      }
      deployingLocalZipRef.current = true;
      setDeployingLocalZip(true);
      let awaitingConfirm = false;
      try {
        const picked = await pickZipFile();
        if (!picked) {
          return;
        }
        const lower = picked.trim().toLowerCase();
        if (lower.endsWith(".flexbundle")) {
          showToast(
            ".flexbundle (FXB2) archives are unsupported. Select a clean-room .zip or .fpmpkg.zip CEP package.",
            true
          );
          return;
        }
        if (!lower.endsWith(".zip")) {
          showToast(
            "Unsupported file extension. Select a clean-room .zip or .fpmpkg.zip CEP package.",
            true
          );
          return;
        }
        const val = await validatePackageZip(picked);
        if (!val.valid || !val.manifest) {
          showToast(val.error || "CEP .zip package validation failed.", true);
          return;
        }
        if (val.manifest.kind !== "cep-panel") {
          showToast(
            `Package kind '${val.manifest.kind}' is not a clean-room CEP panel ('cep-panel' required).`,
            true
          );
          return;
        }

        const bundleId = val.manifest.id;
        const existingPanel = (panelsScan?.panels ?? []).find(
          (p) =>
            !p.is_backup &&
            p.scope === scope &&
            (p.bundle_id.toLowerCase() === bundleId.toLowerCase() ||
              p.folder_name.toLowerCase() === bundleId.toLowerCase())
        );

        const targetDesc =
          scope === "shared"
            ? "Shared CEP folder (Program Files (x86)\\Common Files\\Adobe\\CEP\\extensions — requires prior user write access)"
            : "User CEP folder (%APPDATA%\\Adobe\\CEP\\extensions — recommended default)";

        awaitingConfirm = true;
        setModal({
          title: existingPanel
            ? `Replace existing CEP extension '${val.manifest.name}'?`
            : `Deploy local CEP package '${val.manifest.name}'?`,
          detail: [
            `Package ID: ${val.manifest.id}`,
            `Version: v${val.manifest.version}`,
            `Scope: ${targetDesc}`,
            `Archive: ${picked}`,
            `SHA-256: ${val.sha256}`,
            `Contents: ${val.entry_count} entries (${val.total_uncompressed_bytes} bytes uncompressed)`,
            existingPanel
              ? `WARNING — Destructive Replacement: Existing folder '${existingPanel.folder_name}' (v${existingPanel.version}) at ${existingPanel.install_path} will be snapshotted for rollback and replaced.`
              : "No existing panel will be overwritten in the selected scope.",
            "",
            "Deployment verifies CSXS/manifest.xml inside cep_deploy.rs and stamps .fpm_receipt.json.",
          ].join("\n"),
          confirmLabel: existingPanel
            ? `Replace & Deploy to ${scope === "shared" ? "Shared" : "User"} CEP`
            : `Deploy to ${scope === "shared" ? "Shared" : "User"} CEP`,
          onCancel: () => {
            deployingLocalZipRef.current = false;
            setDeployingLocalZip(false);
          },
          onConfirm: () => {
            setModal(null);
            deployingLocalZipRef.current = true;
            setDeployingLocalZip(true);
            void deployCepProduct({
              productId: val.manifest!.id,
              version: val.manifest!.version,
              localZipPath: picked,
              scope,
              allowSharedScope: scope === "shared",
              confirmed: true,
            })
              .then(async (res) => {
                await Promise.all([
                  refreshHomeAndPanels(),
                  runSystemDiagnostics().then(setDiagnosticsSnapshot).catch(() => {}),
                ]);
                showToast(
                  `Deployed '${res.product_id}' v${res.version} (${res.receipt_status})`
                );
              })
              .catch((err) => {
                const msg = formatIpcError(err);
                pushLog("error", `Local CEP .zip deploy failed: ${msg}`);
                showToast(msg, true);
              })
              .finally(() => {
                deployingLocalZipRef.current = false;
                setDeployingLocalZip(false);
              });
          },
        });
      } catch (err) {
        const msg = formatIpcError(err);
        pushLog("error", `Local CEP .zip selection/validation failed: ${msg}`);
        showToast(msg, true);
      } finally {
        if (!awaitingConfirm) {
          deployingLocalZipRef.current = false;
          setDeployingLocalZip(false);
        }
      }
    },
    [panelsScan, pushLog, refreshHomeAndPanels, showToast]
  );

  const handleRequestDeployCep = useCallback(
    (params: {
      productId: string;
      productName: string;
      version?: string;
      scope: "user" | "shared";
      localZipPath?: string;
    }) => {
      const targetDesc =
        params.scope === "shared"
          ? "Shared CEP folder (Program Files (x86)\\Common Files\\Adobe\\CEP\\extensions — requires prior user write access)"
          : "User CEP folder (%APPDATA%\\Adobe\\CEP\\extensions — recommended default)";
      setModal({
        title: `Deploy clean-room CEP package '${params.productName}'?`,
        detail: [
          `Product ID: ${params.productId}`,
          `Version: ${params.version ?? "from archive"}`,
          `Scope: ${targetDesc}`,
          params.localZipPath
            ? `Source archive: ${params.localZipPath}`
            : "Source: Configured Catalog API (.fpmpkg.zip + SHA-256 + ECDSA P-256 signature verification)",
          "",
          "Any previous installation is snapshotted before replacement and a .fpm_receipt.json integrity receipt will be written.",
        ].join("\n"),
        confirmLabel: `Deploy to ${params.scope === "shared" ? "Shared" : "User"} CEP`,
        onConfirm: () => {
          setModal(null);
          void deployCepProduct({
            productId: params.productId,
            version: params.version,
            localZipPath: params.localZipPath,
            scope: params.scope,
            allowSharedScope: params.scope === "shared",
            confirmed: true,
          })
            .then(async (res) => {
              await refreshHomeAndPanels();
              showToast(
                `Deployed '${res.product_id}' v${res.version} (${res.receipt_status})`
              );
            })
            .catch((err) => {
              const msg = err instanceof Error ? err.message : String(err);
              showToast(msg, true);
            });
        },
      });
    },
    [refreshHomeAndPanels, showToast]
  );

  const handleRequestRollbackCep = useCallback(
    (params: {
      productId: string;
      productName: string;
      installDirName: string;
      scope: "user" | "shared";
      currentVersion?: string;
      bundleId?: string;
    }) => {
      setPanelsError(null);
      setModal({
        title: `Roll back '${params.productName}' to previous CEP version?`,
        detail: [
          `Product ID: ${params.productId}`,
          params.bundleId ? `Bundle ID: ${params.bundleId}` : "",
          params.currentVersion ? `Current Version: v${params.currentVersion}` : "",
          `CEP folder: ${params.installDirName} (${params.scope})`,
          "",
          "The current .fpm_receipt.json integrity receipt will be verified before restoring the previous snapshot.",
        ]
          .filter((line) => line !== "")
          .join("\n"),
        confirmLabel: "Confirm Rollback",
        onConfirm: () => {
          setModal(null);
          setPanelsError(null);
          void rollbackCepProduct({
            productId: params.productId,
            installDirName: params.installDirName,
            scope: params.scope,
            allowSharedScope: params.scope === "shared",
            confirmed: true,
          })
            .then(async (res) => {
              await refreshHomeAndPanels();
              try {
                const diag = await runSystemDiagnostics();
                setDiagnosticsSnapshot(diag);
                const resolved = !diag.checks.some(
                  (c) =>
                    c.kind === "issue" &&
                    (c.id === "cep_integrity" || c.id === "cep_receipts")
                );
                setLastFixVerificationNotice({
                  action: "rollback_managed_cep",
                  target: res.install_path,
                  verifiedResolved: resolved,
                  detail: resolved
                    ? `Rolled back '${res.product_id}' to v${res.version}; post-scan verified receipts and bundle integrity.`
                    : `Rolled back '${res.product_id}' to v${res.version}, but post-scan still reports CEP integrity/receipt issues.`,
                });
              } catch {
                // keep existing diagnostics if re-scan fails
              }
              showToast(`Rolled back '${res.product_id}' to v${res.version}`);
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              setPanelsError(msg);
              showToast(msg, true);
            });
        },
      });
    },
    [refreshHomeAndPanels, showToast]
  );

  const handleRequestUninstallCepPanel = useCallback(
    (name: string, targetPath: string) => {
      setModal({
        title: `Uninstall managed CEP extension '${name}'?`,
        detail: [
          `Folder: ${targetPath}`,
          "",
          "Uninstall verifies .fpm_receipt.json inside the folder and refuses to delete unmanaged third-party Adobe extensions or paths outside CEP roots.",
        ].join("\n"),
        confirmLabel: "Uninstall CEP Panel",
        onConfirm: () => {
          setModal(null);
          void uninstallCepPanel(targetPath, true)
            .then(async (res) => {
              await refreshHomeAndPanels();
              const diag = await runSystemDiagnostics();
              setDiagnosticsSnapshot(diag);
              showToast(res.message);
            })
            .catch((err) => {
              const msg = err instanceof Error ? err.message : String(err);
              showToast(msg, true);
            });
        },
      });
    },
    [refreshHomeAndPanels, showToast]
  );

  const handleRequestEnableCsxsFromFix = useCallback(() => {
    setModal({
      title: "Enable Adobe CSXS PlayerDebugMode in HKCU Registry?",
      detail: [
        "Exact change:",
        "Registry keys: HKCU\\Software\\Adobe\\CSXS.9 through CSXS.14",
        'Value: PlayerDebugMode = "1" (REG_SZ)',
        "",
        "Only current-user HKCU registry keys will be updated, followed by automatic post-repair verification.",
      ].join("\n"),
      confirmLabel: "Enable Debug Mode",
      onConfirm: () => {
        setModal(null);
        void enableCsxsDebugFromFix(true)
          .then(async (diagSnap) => {
            setDiagnosticsSnapshot(diagSnap);
            const verified = diagSnap.csxs_keys.some((k) => k.enabled);
            setLastFixVerificationNotice({
              action: "enable_csxs_debug",
              target: "HKCU\\Software\\Adobe\\CSXS.9..14",
              verifiedResolved: verified,
              detail: verified
                ? "Post-remediation registry re-scan verified PlayerDebugMode=1."
                : "Command completed, but post-remediation re-scan did not observe PlayerDebugMode=1.",
            });
            const [storageRes, panelsRes, permRes] = await Promise.all([
              loadPersistedSettings(),
              scanPanels(),
              inspectPermissions(),
            ]);
            setSettings(storageRes.settings);
            setPanelsScan(panelsRes);
            setPermissionsSnapshot(permRes);
            showToast(
              verified
                ? "CSXS PlayerDebugMode enabled and verified"
                : "CSXS PlayerDebugMode update did not verify on re-scan",
              !verified
            );
          })
          .catch((err) => {
            const msg = err instanceof Error ? err.message : String(err);
            showToast(msg, true);
          });
      },
    });
  }, [showToast]);

  const handleRequestQuarantineDuplicate = useCallback(
    (bundleId: string, copy: DuplicateCopyInfo) => {
      if (!copy.writable || copy.is_reparse_point) {
        showToast(
          copy.is_reparse_point
            ? "Refusing quarantine on a Windows reparse point/junction."
            : "Selected folder is read-only; review Permissions UAC ACL first.",
          true
        );
        return;
      }
      setModal({
        title: `Quarantine duplicate copy of '${bundleId}'?`,
        detail: [
          `Selected folder: ${copy.install_path}`,
          `Scope: ${copy.scope} · Version: v${copy.version} · Receipt: ${copy.receipt_status}`,
          "",
          "All files will be copied & SHA-256 verified inside app_local_data_dir/cep-quarantine before removing the selected duplicate. Unmanaged extensions remain recoverable via Restore.",
        ].join("\n"),
        confirmLabel: "Move Copy to Quarantine",
        onConfirm: () => {
          setModal(null);
          void quarantineDuplicateCep(copy.install_path, true)
            .then(async (res) => {
              const [diag, panels, cat] = await Promise.all([
                runSystemDiagnostics(),
                scanPanels(),
                getCatalogSnapshot(),
              ]);
              setDiagnosticsSnapshot(diag);
              setPanelsScan(panels);
              setCatalogSnapshot(cat);
              const resolved = !diag.duplicate_groups.some(
                (g) => g.bundle_id.toLowerCase() === bundleId.toLowerCase()
              );
              setLastFixVerificationNotice({
                action: "quarantine_duplicate",
                target: copy.install_path,
                verifiedResolved: resolved,
                detail: resolved
                  ? `Quarantined ${res.file_count} file(s); post-scan confirmed no remaining duplicate copies for '${bundleId}'.`
                  : `Quarantined ${res.file_count} file(s); additional duplicate copies of '${bundleId}' still remain.`,
              });
              showToast(`Quarantined duplicate copy (${res.file_count} file(s) backed up)`);
            })
            .catch((err) => {
              const msg = err instanceof Error ? err.message : String(err);
              showToast(msg, true);
            });
        },
      });
    },
    [showToast]
  );

  const handleRequestRestoreQuarantinedCep = useCallback(
    (entry: QuarantineEntrySummary) => {
      setModal({
        title: `Restore quarantined extension '${entry.name}'?`,
        detail: [
          `Quarantine ID: ${entry.quarantine_id}`,
          `Restore destination: ${entry.original_path} (${entry.original_scope})`,
          `Files: ${entry.file_count} · Integrity: ${entry.integrity_ok ? "Verified" : "Failed"}`,
          "",
          "Restore refuses to overwrite occupied destinations and verifies all SHA-256 hashes before and after commit.",
        ].join("\n"),
        confirmLabel: "Confirm Restore",
        onConfirm: () => {
          setModal(null);
          void restoreQuarantinedCep(entry.quarantine_id, true)
            .then(async (res) => {
              const [diag, panels, cat] = await Promise.all([
                runSystemDiagnostics(),
                scanPanels(),
                getCatalogSnapshot(),
              ]);
              setDiagnosticsSnapshot(diag);
              setPanelsScan(panels);
              setCatalogSnapshot(cat);
              const resolved = !diag.quarantined_ceps.some(
                (q) => q.quarantine_id === entry.quarantine_id
              );
              setLastFixVerificationNotice({
                action: "restore_quarantined_cep",
                target: res.restored_path,
                verifiedResolved: resolved,
                detail: resolved
                  ? `${res.message} Post-scan verified restoration.`
                  : "Restore command finished, but entry still appears in quarantine scan.",
              });
              showToast(res.message);
            })
            .catch((err) => {
              const msg = err instanceof Error ? err.message : String(err);
              showToast(msg, true);
            });
        },
      });
    },
    [showToast]
  );

  const handleRequestApplyBatchRemediation = useCallback(
    (
      requests: RemediationActionRequest[],
      previewLines: string[]
    ) => {
      if (requests.length === 0) {
        showToast("No executable CEP remediation steps selected.", true);
        return;
      }
      setModal({
        title: "Preview & Apply Safe CEP Fixes?",
        detail: [
          "The following explicit steps will run in order and be re-verified afterwards:",
          "",
          ...previewLines,
          "",
          "Any duplicate resolution without an explicit copy selection is skipped; post-repair scans verify whether each step resolved its target issue.",
        ].join("\n"),
        confirmLabel: "Apply Confirmed Fixes",
        onConfirm: () => {
          setModal(null);
          void applyCepRemediationPlan(requests, true)
            .then(async (res) => {
              setBatchResult(res);
              const [diag, panels, cat, storageRes, permRes] = await Promise.all([
                runSystemDiagnostics(),
                scanPanels(),
                getCatalogSnapshot(),
                loadPersistedSettings(),
                inspectPermissions(),
              ]);
              setDiagnosticsSnapshot(diag);
              setPanelsScan(panels);
              setCatalogSnapshot(cat);
              setSettings(storageRes.settings);
              setPermissionsSnapshot(permRes);
              const failCount = res.steps.filter((s) => s.status === "failed").length;
              const okCount = res.steps.filter((s) => s.status === "succeeded").length;
              showToast(
                `Remediation finished: ${okCount} succeeded, ${failCount} failed`,
                failCount > 0
              );
            })
            .catch((err) => {
              const msg = err instanceof Error ? err.message : String(err);
              showToast(msg, true);
            });
        },
      });
    },
    [showToast]
  );

  const handleRequestOpenPythonDownload = useCallback(() => {
    setModal({
      title: "Open official Python.org download page?",
      detail: [
        "Destination (allowlisted): https://www.python.org/downloads/windows/",
        "",
        "Opens the official Python for Windows download page in your default browser. No installer is downloaded or executed automatically.",
      ].join("\n"),
      confirmLabel: "Open Official Python Download",
      onConfirm: () => {
        setModal(null);
        void openPythonDownload(true)
          .then((url) => {
            showToast(`Opened ${url}`);
          })
          .catch((err) => {
            const msg = formatIpcError(err);
            showToast(msg, true);
          });
      },
    });
  }, [showToast]);

  const handleRequestExportDesktopReport = useCallback(() => {
    setModal({
      title: "Save sanitized diagnostic report to Desktop?",
      detail: [
        "Writes a new collision-safe .txt report (%USERPROFILE%\\Desktop\\Flex_Support_Report_<timestamp>.txt) without overwriting existing files.",
        "",
        "Raw MachineGuid, license keys, bearer tokens, and private keys are never included.",
      ].join("\n"),
      confirmLabel: "Save to Desktop",
      onConfirm: () => {
        setModal(null);
        void exportReportToDesktop(true)
          .then((res) => {
            showToast(`Saved Desktop report (${res.size_bytes} bytes)`);
          })
          .catch((err) => {
            const msg = err instanceof Error ? err.message : String(err);
            showToast(msg, true);
          });
      },
    });
  }, [showToast]);

  const refreshAddonsInventory = useCallback(async () => {
    setBusyJob({ id: "addons", stage: "Scanning local packages & caches...", pct: 55 });
    void refreshNativePlugins();
    void refreshCompanionApps();
    void refreshHelperBinaries();
    void refreshSttEngines();
    void refreshSttProvisioning();
    try {
      const [inv, cat] = await Promise.all([
        scanAddonsInventory(),
        getCatalogSnapshot(),
      ]);
      setAddonsInventory(inv);
      setCatalogSnapshot(cat);
      showToast(
        `Scanned ${inv.packages.length} local package(s) and ${inv.caches.length} cache path(s)`
      );
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      showToast(msg, true);
      pushLog("error", msg);
    } finally {
      setBusyJob(null);
    }
  }, [
    pushLog,
    refreshCompanionApps,
    refreshHelperBinaries,
    refreshNativePlugins,
    refreshSttEngines,
    refreshSttProvisioning,
    refreshMediaReadiness,
    showToast,
  ]);

  const handleInspectSttEngineStatus = useCallback(
    async (engineId: string) => {
      try {
        const st = await inspectSttEngineStatus(engineId);
        setSttProvisioningState((prev) => {
          if (!prev.report) return prev;
          return {
            ...prev,
            report: {
              ...prev.report,
              engines: prev.report.engines.map((e) =>
                e.engine_id === st.engine_id ? st : e
              ),
            },
          };
        });
        showToast(
          `${st.display_name}: env=${st.environment_integrity}, deps=${st.dependency_verification}, ready=${st.engine_ready ? "yes" : "no"}`
        );
      } catch (err) {
        const msg = formatIpcError(err);
        pushLog("warn", `STT inspection failed for '${engineId}': ${msg}`);
        showToast(msg, true);
      }
    },
    [pushLog, showToast]
  );

  const handleProvisionSttEngine = useCallback(
    async (engineId: string) => {
      const opId = buildNextSttOperationId("stt-prov", sttOpSeqRef.current++);
      setActiveSttOperations((prev) => ({
        ...prev,
        [opId]: {
          operation_id: opId,
          engine_id: engineId,
          operation_kind: "provision",
          found: true,
          active: true,
          cancelled: false,
          stage: "Queued STT provisioning...",
          pct: 0,
          got_bytes: null,
          total_bytes: null,
          done: false,
          error: null,
        },
      }));
      try {
        const res = await provisionSttEngine(engineId, opId);
        const mappedStatus: SttOutcomeRecord["status"] =
          res.outcome === "completed"
            ? "completed"
            : res.outcome === "cancelled"
            ? "cancelled"
            : res.outcome === "blocked_dependency_unverified" ||
              res.outcome === "blocked_gated_access" ||
              res.outcome === "blocked_metadata_pending"
            ? "blocked"
            : "failed";
        setLastSttOutcomes((prev) => ({
          ...prev,
          [engineId]: {
            operationId: res.operation_id,
            engineId,
            status: mappedStatus,
            message: res.message,
          },
        }));
        showToast(res.message, mappedStatus === "failed");
      } catch (err) {
        const parsed = parsePythonCommandError(err);
        const msg = formatIpcError(err);
        const cancelled = parsed?.code === "operation_cancelled";
        setLastSttOutcomes((prev) => ({
          ...prev,
          [engineId]: {
            operationId: opId,
            engineId,
            status: cancelled ? "cancelled" : "failed",
            message: msg,
          },
        }));
        pushLog("warn", `STT provision '${engineId}': ${msg}`);
        showToast(msg, true);
      } finally {
        setActiveSttOperations((prev) => {
          const next = { ...prev };
          delete next[opId];
          return next;
        });
        void refreshSttProvisioning();
        void refreshSttEngines();
        void listManagedPythonEnvironments()
          .then(setPythonEnvironments)
          .catch(() => {});
      }
    },
    [pushLog, refreshSttEngines, refreshSttProvisioning, showToast]
  );

  const handlePrefetchSttEngine = useCallback(
    async (engineId: string) => {
      const opId = buildNextSttOperationId("stt-pre", sttOpSeqRef.current++);
      setActiveSttOperations((prev) => ({
        ...prev,
        [opId]: {
          operation_id: opId,
          engine_id: engineId,
          operation_kind: "prefetch",
          found: true,
          active: true,
          cancelled: false,
          stage: "Queued model weight prefetch...",
          pct: 0,
          got_bytes: null,
          total_bytes: null,
          done: false,
          error: null,
        },
      }));
      try {
        const res = await prefetchSttEngineWeights(engineId, opId);
        const mappedStatus: SttOutcomeRecord["status"] =
          res.outcome === "completed"
            ? "completed"
            : res.outcome === "cancelled"
            ? "cancelled"
            : res.outcome === "blocked_dependency_unverified" ||
              res.outcome === "blocked_gated_access" ||
              res.outcome === "blocked_metadata_pending"
            ? "blocked"
            : "failed";
        setLastSttOutcomes((prev) => ({
          ...prev,
          [engineId]: {
            operationId: res.operation_id,
            engineId,
            status: mappedStatus,
            message: res.message,
          },
        }));
        showToast(res.message, mappedStatus === "failed");
      } catch (err) {
        const parsed = parsePythonCommandError(err);
        const msg = formatIpcError(err);
        const cancelled = parsed?.code === "operation_cancelled";
        setLastSttOutcomes((prev) => ({
          ...prev,
          [engineId]: {
            operationId: opId,
            engineId,
            status: cancelled ? "cancelled" : "failed",
            message: msg,
          },
        }));
        pushLog("warn", `STT prefetch '${engineId}': ${msg}`);
        showToast(msg, true);
      } finally {
        setActiveSttOperations((prev) => {
          const next = { ...prev };
          delete next[opId];
          return next;
        });
        void refreshSttProvisioning();
        void refreshSttEngines();
      }
    },
    [pushLog, refreshSttEngines, refreshSttProvisioning, showToast]
  );

  const handleRequestRepairSttEngine = useCallback(
    (engine: SttEngineProvisioningStatus) => {
      setModal({
        title: `Repair STT environment '${engine.environment_id}'?`,
        detail: [
          `Engine: ${engine.display_name} (${engine.engine_id})`,
          `Environment ID: ${engine.environment_id}`,
          `Current environment state: ${engine.environment_integrity}`,
          engine.environment_path ? `Path: ${engine.environment_path}` : null,
          "",
          "Staged repair validates a fresh replacement environment before swapping it into place.",
        ]
          .filter(Boolean)
          .join("\n"),
        confirmLabel: "Confirm Staged Repair",
        onConfirm: () => {
          setModal(null);
          const opId = buildNextSttOperationId("stt-rep", sttOpSeqRef.current++);
          setActiveSttOperations((prev) => ({
            ...prev,
            [opId]: {
              operation_id: opId,
              engine_id: engine.engine_id,
              operation_kind: "repair",
              found: true,
              active: true,
              cancelled: false,
              stage: "Repairing managed STT environment...",
              pct: 25,
              got_bytes: null,
              total_bytes: null,
              done: false,
              error: null,
            },
          }));
          void repairSttEngineEnvironment(engine.engine_id, true, null, opId)
            .then((res) => {
              setLastSttOutcomes((prev) => ({
                ...prev,
                [engine.engine_id]: {
                  operationId: opId,
                  engineId: engine.engine_id,
                  status: "completed",
                  message: res.message,
                },
              }));
              showToast(res.message);
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              setLastSttOutcomes((prev) => ({
                ...prev,
                [engine.engine_id]: {
                  operationId: opId,
                  engineId: engine.engine_id,
                  status: "failed",
                  message: msg,
                },
              }));
              pushLog("warn", `STT repair '${engine.engine_id}': ${msg}`);
              showToast(msg, true);
            })
            .finally(() => {
              setActiveSttOperations((prev) => {
                const next = { ...prev };
                delete next[opId];
                return next;
              });
              void refreshSttProvisioning();
              void refreshSttEngines();
              void listManagedPythonEnvironments()
                .then(setPythonEnvironments)
                .catch(() => {});
            });
        },
      });
    },
    [pushLog, refreshSttEngines, refreshSttProvisioning, showToast]
  );

  const handleRequestRemoveSttEngine = useCallback(
    (engine: SttEngineProvisioningStatus) => {
      setModal({
        title: `Remove STT environment and caches for '${engine.display_name}'?`,
        detail: [
          `Engine ID: ${engine.engine_id}`,
          `Managed Environment ID: ${engine.environment_id}`,
          `Model Directory: ${engine.model_dir}`,
          "",
          "Confirmed removal deletes the isolated STT virtual environment and managed STT model files under this application's root. Your general-purpose Python environments are not affected.",
        ].join("\n"),
        confirmLabel: "Confirm Removal",
        onConfirm: () => {
          setModal(null);
          const opId = buildNextSttOperationId("stt-rem", sttOpSeqRef.current++);
          setActiveSttOperations((prev) => ({
            ...prev,
            [opId]: {
              operation_id: opId,
              engine_id: engine.engine_id,
              operation_kind: "remove",
              found: true,
              active: true,
              cancelled: false,
              stage: "Removing STT environment and model cache...",
              pct: 50,
              got_bytes: null,
              total_bytes: null,
              done: false,
              error: null,
            },
          }));
          void removeSttEngineEnvironment(engine.engine_id, true, opId)
            .then((res) => {
              setLastSttOutcomes((prev) => ({
                ...prev,
                [engine.engine_id]: {
                  operationId: opId,
                  engineId: engine.engine_id,
                  status: "completed",
                  message: res.message,
                },
              }));
              showToast(res.message);
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              setLastSttOutcomes((prev) => ({
                ...prev,
                [engine.engine_id]: {
                  operationId: opId,
                  engineId: engine.engine_id,
                  status: "failed",
                  message: msg,
                },
              }));
              pushLog("warn", `STT removal '${engine.engine_id}': ${msg}`);
              showToast(msg, true);
            })
            .finally(() => {
              setActiveSttOperations((prev) => {
                const next = { ...prev };
                delete next[opId];
                return next;
              });
              void refreshSttProvisioning();
              void refreshSttEngines();
              void listManagedPythonEnvironments()
                .then(setPythonEnvironments)
                .catch(() => {});
            });
        },
      });
    },
    [pushLog, refreshSttEngines, refreshSttProvisioning, showToast]
  );

  const handleCancelSttOperation = useCallback(
    async (operationId: string) => {
      try {
        const res = await cancelSttOperation(operationId);
        showToast(res.message, !res.cancelled);
        setActiveSttOperations((prev) => {
          const existing = prev[operationId];
          if (!existing) return prev;
          return {
            ...prev,
            [operationId]: {
              ...existing,
              cancelled: res.cancelled || existing.cancelled,
              stage: res.cancelled
                ? "Cancellation requested..."
                : existing.stage,
            },
          };
        });
      } catch (err) {
        const msg = formatIpcError(err);
        showToast(msg, true);
      }
    },
    [showToast]
  );

  const handlePickVideoFile = useCallback(async (): Promise<string | null> => {
    try {
      return await pickVideoFile();
    } catch (err) {
      showToast(formatIpcError(err), true);
      return null;
    }
  }, [showToast]);

  const handleInspectVideoFile = useCallback(
    async (videoPath: string): Promise<VideoInputInspection | null> => {
      try {
        const res = await inspectVideoInputFile(videoPath);
        showToast(`Validated ${res.filename} (${res.format_label})`);
        return res;
      } catch (err) {
        showToast(formatIpcError(err), true);
        return null;
      }
    },
    [showToast]
  );

  const handlePickMediaOutputDir = useCallback(
    async (initialDir?: string): Promise<string | null> => {
      try {
        return await pickDirectory(initialDir);
      } catch (err) {
        showToast(formatIpcError(err), true);
        return null;
      }
    },
    [showToast]
  );

  const handleExtractAudioFromVideo = useCallback(
    async (
      videoPath: string,
      outputDir: string | null,
      operationId: string
    ): Promise<ExtractedAudioInfo | null> => {
      setActiveMediaExtractOpId(operationId);
      try {
        const res = await extractAudioFromVideo(videoPath, outputDir, operationId);
        pushLog("info", res.message);
        showToast("Audio extraction completed");
        return res.audio;
      } catch (err) {
        const msg = formatIpcError(err);
        pushLog("warn", `Audio extraction failed: ${msg}`);
        showToast(msg, true);
        throw new Error(msg);
      } finally {
        setActiveMediaExtractOpId((cur) => (cur === operationId ? null : cur));
      }
    },
    [pushLog, showToast]
  );

  const handleCancelMediaOperation = useCallback(
    async (operationId: string) => {
      try {
        const res = await cancelMediaOperation(operationId);
        showToast(res.message, !res.cancelled);
      } catch (err) {
        showToast(formatIpcError(err), true);
      }
    },
    [showToast]
  );

  const handleTranscribeExtractedAudio = useCallback(
    async (
      audioPath: string,
      language: TranscriptionLanguage,
      engineId: string | null,
      operationId: string
    ): Promise<SubtitleSegment[] | null> => {
      try {
        const res = await transcribeAudioToSubtitles(
          audioPath,
          language,
          engineId,
          operationId
        );
        pushLog("info", res.message);
        showToast(`Generated ${res.segments.length} subtitle segment(s)`);
        return res.segments;
      } catch (err) {
        const msg = formatIpcError(err);
        pushLog("warn", `Transcription unavailable/failed: ${msg}`);
        showToast(msg, true);
        throw new Error(msg);
      }
    },
    [pushLog, showToast]
  );

  const handleExportSubtitlesFile = useCallback(
    async (
      outputDir: string | null,
      baseName: string,
      format: SubtitleFormat,
      segments: SubtitleSegment[]
    ): Promise<ExportedSubtitlesResult | null> => {
      try {
        const res = await validateAndExportSubtitles(
          outputDir,
          baseName,
          format,
          segments
        );
        pushLog("info", res.message);
        showToast(`Exported ${format.toUpperCase()} subtitles`);
        return res;
      } catch (err) {
        const msg = formatIpcError(err);
        showToast(msg, true);
        return null;
      }
    },
    [pushLog, showToast]
  );

  const handleInstallOrUpdateHelper = useCallback(
    async (helperId: string) => {
      if (inFlightHelperOpsRef.current.has(helperId)) {
        showToast(`Operation already running for '${helperId}'.`, true);
        return;
      }
      inFlightHelperOpsRef.current.add(helperId);
      const opId = `helper-${Date.now()}`;
      setActiveHelperOperations((prev) => ({ ...prev, [helperId]: opId }));
      try {
        const res = await installOrUpdateHelperBinary(helperId, "{}", opId);
        pushLog("info", res.message);
        showToast(res.message);
        setLastHelperOutcomes((prev) => ({
          ...prev,
          [helperId]: {
            operationId: opId,
            helperId,
            status: "completed",
            message: res.message,
          },
        }));
        await Promise.all([refreshHelperBinaries(), refreshMediaReadiness()]);
      } catch (err) {
        const parsed = parsePythonCommandError(err);
        const msg = formatIpcError(err);
        const outcomeStatus: HelperOutcomeRecord["status"] =
          parsed?.code === "operation_cancelled"
            ? "cancelled"
            : parsed?.code === "download_unavailable"
            ? "blocked"
            : "failed";
        pushLog("warn", `Helper '${helperId}' operation blocked/failed: ${msg}`);
        showToast(msg, outcomeStatus !== "cancelled");
        setLastHelperOutcomes((prev) => ({
          ...prev,
          [helperId]: {
            operationId: opId,
            helperId,
            status: outcomeStatus,
            message: msg,
          },
        }));
        await Promise.all([refreshHelperBinaries(), refreshMediaReadiness()]);
      } finally {
        inFlightHelperOpsRef.current.delete(helperId);
        setActiveHelperOperations((prev) => {
          const next = { ...prev };
          delete next[helperId];
          return next;
        });
      }
    },
    [pushLog, refreshHelperBinaries, refreshMediaReadiness, showToast]
  );

  const handleImportLocalHelperPackage = useCallback(
    async (helper: HelperBinaryDiscoveryStatus) => {
      if (inFlightHelperOpsRef.current.has(helper.helper_id)) {
        showToast(`Operation already running for '${helper.display_name}'.`, true);
        return;
      }
      try {
        const picked = await pickLocalHelperPackage();
        if (!picked) {
          return;
        }
        inFlightHelperOpsRef.current.add(helper.helper_id);
        const opId = `helper-imp-${Date.now()}`;
        setActiveHelperOperations((prev) => ({ ...prev, [helper.helper_id]: opId }));
        try {
          const res = await importLocalHelperPackage(helper.helper_id, picked, "{}", opId);
          pushLog("info", res.message);
          showToast(res.message);
          setLastHelperOutcomes((prev) => ({
            ...prev,
            [helper.helper_id]: {
              operationId: opId,
              helperId: helper.helper_id,
              status: "completed",
              message: res.message,
            },
          }));
          await Promise.all([refreshHelperBinaries(), refreshMediaReadiness()]);
        } catch (err) {
          const parsed = parsePythonCommandError(err);
          const msg = formatIpcError(err);
          const outcomeStatus: HelperOutcomeRecord["status"] =
            parsed?.code === "operation_cancelled"
              ? "cancelled"
              : parsed?.code === "download_unavailable"
              ? "blocked"
              : "failed";
          pushLog("warn", `Helper '${helper.helper_id}' local import blocked/failed: ${msg}`);
          showToast(msg, outcomeStatus !== "cancelled");
          setLastHelperOutcomes((prev) => ({
            ...prev,
            [helper.helper_id]: {
              operationId: opId,
              helperId: helper.helper_id,
              status: outcomeStatus,
              message: msg,
            },
          }));
          await Promise.all([refreshHelperBinaries(), refreshMediaReadiness()]);
        } finally {
          inFlightHelperOpsRef.current.delete(helper.helper_id);
          setActiveHelperOperations((prev) => {
            const next = { ...prev };
            delete next[helper.helper_id];
            return next;
          });
        }
      } catch (err) {
        showToast(formatIpcError(err), true);
      }
    },
    [pushLog, refreshHelperBinaries, refreshMediaReadiness, showToast]
  );

  const handleRequestRemoveHelper = useCallback(
    (helper: HelperBinaryDiscoveryStatus) => {
      if (inFlightHelperOpsRef.current.has(helper.helper_id)) {
        showToast(`Operation already running for '${helper.display_name}'.`, true);
        return;
      }
      setModal({
        title: `Remove managed ${helper.display_name}?`,
        detail: [
          `Binary ID: ${helper.helper_id} (${helper.executable_name})`,
          helper.install_path ? `Installed path: ${helper.install_path}` : "",
          "",
          "This removes only the managed installation and rollback snapshot inside the application tools directory.",
        ]
          .filter(Boolean)
          .join("\n"),
        confirmLabel: "Remove Helper Binary",
        onConfirm: () => {
          setModal(null);
          if (inFlightHelperOpsRef.current.has(helper.helper_id)) return;
          inFlightHelperOpsRef.current.add(helper.helper_id);
          const opId = `helper-rm-${Date.now()}`;
          setActiveHelperOperations((prev) => ({
            ...prev,
            [helper.helper_id]: opId,
          }));
          void removeHelperBinary(helper.helper_id, true, opId)
            .then(async (res) => {
              pushLog("info", res.message);
              showToast(res.message);
              setLastHelperOutcomes((prev) => ({
                ...prev,
                [helper.helper_id]: {
                  operationId: opId,
                  helperId: helper.helper_id,
                  status: "completed",
                  message: res.message,
                },
              }));
              await Promise.all([refreshHelperBinaries(), refreshMediaReadiness()]);
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              showToast(msg, true);
              setLastHelperOutcomes((prev) => ({
                ...prev,
                [helper.helper_id]: {
                  operationId: opId,
                  helperId: helper.helper_id,
                  status: "failed",
                  message: msg,
                },
              }));
            })
            .finally(() => {
              inFlightHelperOpsRef.current.delete(helper.helper_id);
              setActiveHelperOperations((prev) => {
                const next = { ...prev };
                delete next[helper.helper_id];
                return next;
              });
            });
        },
      });
    },
    [pushLog, refreshHelperBinaries, refreshMediaReadiness, showToast]
  );

  const handleRequestRollbackHelper = useCallback(
    (helper: HelperBinaryDiscoveryStatus) => {
      if (inFlightHelperOpsRef.current.has(helper.helper_id)) return;
      setModal({
        title: `Rollback ${helper.display_name} to previous verified snapshot?`,
        detail: `Restores the previous verified binary for '${helper.helper_id}' inside the managed tools directory.`,
        confirmLabel: "Rollback Helper Binary",
        onConfirm: () => {
          setModal(null);
          if (inFlightHelperOpsRef.current.has(helper.helper_id)) return;
          inFlightHelperOpsRef.current.add(helper.helper_id);
          const opId = `helper-rb-${Date.now()}`;
          setActiveHelperOperations((prev) => ({
            ...prev,
            [helper.helper_id]: opId,
          }));
          void rollbackHelperBinary(helper.helper_id, true, opId)
            .then(async (res) => {
              pushLog("info", res.message);
              showToast(res.message);
              setLastHelperOutcomes((prev) => ({
                ...prev,
                [helper.helper_id]: {
                  operationId: opId,
                  helperId: helper.helper_id,
                  status: "completed",
                  message: res.message,
                },
              }));
              await Promise.all([refreshHelperBinaries(), refreshMediaReadiness()]);
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              showToast(msg, true);
              setLastHelperOutcomes((prev) => ({
                ...prev,
                [helper.helper_id]: {
                  operationId: opId,
                  helperId: helper.helper_id,
                  status: "failed",
                  message: msg,
                },
              }));
            })
            .finally(() => {
              inFlightHelperOpsRef.current.delete(helper.helper_id);
              setActiveHelperOperations((prev) => {
                const next = { ...prev };
                delete next[helper.helper_id];
                return next;
              });
            });
        },
      });
    },
    [pushLog, refreshHelperBinaries, refreshMediaReadiness, showToast]
  );

  const handleCancelHelperOperation = useCallback(
    async (operationId: string) => {
      try {
        const res = await cancelHelperOperation(operationId);
        showToast(res.message, !res.cancelled);
      } catch (err) {
        showToast(formatIpcError(err), true);
      }
    },
    [showToast]
  );

  const handleInstallOrUpdatePlugin = useCallback(
    async (pluginId: string) => {
      if (inFlightPluginOpsRef.current.has(pluginId)) {
        showToast(`Operation already running for '${pluginId}'.`, true);
        return;
      }
      inFlightPluginOpsRef.current.add(pluginId);
      const opId = `plug-${Date.now()}`;
      setActivePluginOperations((prev) => ({ ...prev, [pluginId]: opId }));
      try {
        const res = await installOrUpdateNativePlugin(pluginId, "{}", opId);
        pushLog("info", res.message);
        showToast(res.message);
        setLastPluginOutcomes((prev) => ({
          ...prev,
          [pluginId]: {
            operationId: opId,
            pluginId,
            action: res.action,
            status: "completed",
            message: res.message,
          },
        }));
        await refreshNativePlugins();
      } catch (err) {
        const parsed = parsePythonCommandError(err);
        const msg = formatIpcError(err);
        const outcomeStatus: NativePluginOutcomeRecord["status"] =
          parsed?.code === "cancelled" || parsed?.code === "operation_cancelled"
            ? "cancelled"
            : "failed";
        pushLog("warn", `Native plug-in '${pluginId}' operation blocked/failed: ${msg}`);
        showToast(msg, outcomeStatus !== "cancelled");
        setLastPluginOutcomes((prev) => ({
          ...prev,
          [pluginId]: {
            operationId: opId,
            pluginId,
            action: "install",
            status: outcomeStatus,
            message: msg,
          },
        }));
        await refreshNativePlugins();
      } finally {
        inFlightPluginOpsRef.current.delete(pluginId);
        setActivePluginOperations((prev) => {
          const next = { ...prev };
          delete next[pluginId];
          return next;
        });
      }
    },
    [pushLog, refreshNativePlugins, showToast]
  );

  const handleRequestRemovePlugin = useCallback(
    (plugin: NativePluginDiscoveryStatus) => {
      if (inFlightPluginOpsRef.current.has(plugin.plugin_id)) {
        showToast(`Operation already running for '${plugin.display_name}'.`, true);
        return;
      }
      setModal({
        title: `Remove managed ${plugin.display_name}?`,
        detail: [
          `Plug-in ID: ${plugin.plugin_id}${plugin.aex_filename ? ` (${plugin.aex_filename})` : ""}`,
          plugin.install_path ? `MediaCore path: ${plugin.install_path}` : "",
          "",
          "Removes only the receipt-verified Flex PM plug-in inside MediaCore Flex Plugins; user-placed plug-ins and third-party files remain untouched.",
        ]
          .filter(Boolean)
          .join("\n"),
        confirmLabel: "Remove Native Plug-in",
        onConfirm: () => {
          setModal(null);
          if (inFlightPluginOpsRef.current.has(plugin.plugin_id)) return;
          inFlightPluginOpsRef.current.add(plugin.plugin_id);
          const opId = `plug-rm-${Date.now()}`;
          setActivePluginOperations((prev) => ({
            ...prev,
            [plugin.plugin_id]: opId,
          }));
          void removeNativePlugin(plugin.plugin_id, true, opId)
            .then(async (res) => {
              pushLog("info", res.message);
              showToast(res.message);
              setLastPluginOutcomes((prev) => ({
                ...prev,
                [plugin.plugin_id]: {
                  operationId: opId,
                  pluginId: plugin.plugin_id,
                  action: "remove",
                  status: "completed",
                  message: res.message,
                },
              }));
              await refreshNativePlugins();
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              showToast(msg, true);
              setLastPluginOutcomes((prev) => ({
                ...prev,
                [plugin.plugin_id]: {
                  operationId: opId,
                  pluginId: plugin.plugin_id,
                  action: "remove",
                  status: "failed",
                  message: msg,
                },
              }));
            })
            .finally(() => {
              inFlightPluginOpsRef.current.delete(plugin.plugin_id);
              setActivePluginOperations((prev) => {
                const next = { ...prev };
                delete next[plugin.plugin_id];
                return next;
              });
            });
        },
      });
    },
    [pushLog, refreshNativePlugins, showToast]
  );

  const handleRequestRollbackPlugin = useCallback(
    (plugin: NativePluginDiscoveryStatus) => {
      if (inFlightPluginOpsRef.current.has(plugin.plugin_id)) return;
      setModal({
        title: `Rollback ${plugin.display_name} in MediaCore?`,
        detail: `Restores the verified previous snapshot for '${plugin.plugin_id}' into Adobe MediaCore Flex Plugins.`,
        confirmLabel: "Rollback Native Plug-in",
        onConfirm: () => {
          setModal(null);
          if (inFlightPluginOpsRef.current.has(plugin.plugin_id)) return;
          inFlightPluginOpsRef.current.add(plugin.plugin_id);
          const opId = `plug-rb-${Date.now()}`;
          setActivePluginOperations((prev) => ({
            ...prev,
            [plugin.plugin_id]: opId,
          }));
          void rollbackNativePlugin(plugin.plugin_id, true, opId)
            .then(async (res) => {
              pushLog("info", res.message);
              showToast(res.message);
              setLastPluginOutcomes((prev) => ({
                ...prev,
                [plugin.plugin_id]: {
                  operationId: opId,
                  pluginId: plugin.plugin_id,
                  action: "rollback",
                  status: "completed",
                  message: res.message,
                },
              }));
              await refreshNativePlugins();
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              showToast(msg, true);
              setLastPluginOutcomes((prev) => ({
                ...prev,
                [plugin.plugin_id]: {
                  operationId: opId,
                  pluginId: plugin.plugin_id,
                  action: "rollback",
                  status: "failed",
                  message: msg,
                },
              }));
            })
            .finally(() => {
              inFlightPluginOpsRef.current.delete(plugin.plugin_id);
              setActivePluginOperations((prev) => {
                const next = { ...prev };
                delete next[plugin.plugin_id];
                return next;
              });
            });
        },
      });
    },
    [pushLog, refreshNativePlugins, showToast]
  );

  const handleCancelPluginOperation = useCallback(
    async (operationId: string) => {
      try {
        const res = await cancelNativePluginOperation(operationId);
        showToast(res.message, !res.cancelled);
      } catch (err) {
        showToast(formatIpcError(err), true);
      }
    },
    [showToast]
  );

  const handleCleanupPluginStaging = useCallback(async () => {
    try {
      const res = await cleanupNativePluginStaging();
      pushLog("info", res.message);
      showToast(res.message);
      await refreshNativePlugins();
    } catch (err) {
      showToast(formatIpcError(err), true);
    }
  }, [pushLog, refreshNativePlugins, showToast]);

  const handleInstallOrUpdateApp = useCallback(
    async (appId: string) => {
      if (inFlightAppOpsRef.current.has(appId)) {
        showToast(`Operation already running for '${appId}'.`, true);
        return;
      }
      inFlightAppOpsRef.current.add(appId);
      const opId = `app-${Date.now()}`;
      setActiveAppOperations((prev) => ({ ...prev, [appId]: opId }));
      try {
        const res = await installOrUpdateCompanionApp(appId, "{}", opId);
        pushLog("info", res.message);
        showToast(res.message);
        setLastAppOutcomes((prev) => ({
          ...prev,
          [appId]: {
            operationId: opId,
            appId,
            action: res.action,
            status: "completed",
            message: res.message,
          },
        }));
        await refreshCompanionApps();
      } catch (err) {
        const parsed = parsePythonCommandError(err);
        const msg = formatIpcError(err);
        const outcomeStatus: CompanionAppOutcomeRecord["status"] =
          parsed?.code === "cancelled" || parsed?.code === "operation_cancelled"
            ? "cancelled"
            : "failed";
        pushLog("warn", `Companion app '${appId}' operation blocked/failed: ${msg}`);
        showToast(msg, outcomeStatus !== "cancelled");
        setLastAppOutcomes((prev) => ({
          ...prev,
          [appId]: {
            operationId: opId,
            appId,
            action: "install",
            status: outcomeStatus,
            message: msg,
          },
        }));
        await refreshCompanionApps();
      } finally {
        inFlightAppOpsRef.current.delete(appId);
        setActiveAppOperations((prev) => {
          const next = { ...prev };
          delete next[appId];
          return next;
        });
      }
    },
    [pushLog, refreshCompanionApps, showToast]
  );

  const handleLaunchApp = useCallback(
    async (app: CompanionAppDiscoveryStatus) => {
      if (inFlightAppOpsRef.current.has(app.app_id)) {
        showToast(`Operation already running for '${app.display_name}'.`, true);
        return;
      }
      inFlightAppOpsRef.current.add(app.app_id);
      const opId = `app-open-${Date.now()}`;
      setActiveAppOperations((prev) => ({ ...prev, [app.app_id]: opId }));
      try {
        const res = await launchCompanionApp(app.app_id, opId);
        pushLog("info", res.message);
        showToast(res.message);
        setLastAppOutcomes((prev) => ({
          ...prev,
          [app.app_id]: {
            operationId: opId,
            appId: app.app_id,
            action: "launch",
            status: "completed",
            message: res.message,
          },
        }));
      } catch (err) {
        const msg = formatIpcError(err);
        pushLog("warn", `Companion app '${app.app_id}' launch failed: ${msg}`);
        showToast(msg, true);
        setLastAppOutcomes((prev) => ({
          ...prev,
          [app.app_id]: {
            operationId: opId,
            appId: app.app_id,
            action: "launch",
            status: "failed",
            message: msg,
          },
        }));
      } finally {
        inFlightAppOpsRef.current.delete(app.app_id);
        setActiveAppOperations((prev) => {
          const next = { ...prev };
          delete next[app.app_id];
          return next;
        });
      }
    },
    [pushLog, showToast]
  );

  const handleRequestRemoveApp = useCallback(
    (app: CompanionAppDiscoveryStatus) => {
      if (inFlightAppOpsRef.current.has(app.app_id)) {
        showToast(`Operation already running for '${app.display_name}'.`, true);
        return;
      }
      setModal({
        title: `Remove managed ${app.display_name}?`,
        detail: [
          `App ID: ${app.app_id}${app.expected_windows_executable ? ` (${app.expected_windows_executable})` : ""}`,
          app.install_path ? `Installed path: ${app.install_path}` : "",
          "",
          "Removes only the receipt-verified Flex PM-managed copy inside application storage; user-installed programs remain untouched.",
        ]
          .filter(Boolean)
          .join("\n"),
        confirmLabel: "Remove Companion App",
        onConfirm: () => {
          setModal(null);
          if (inFlightAppOpsRef.current.has(app.app_id)) return;
          inFlightAppOpsRef.current.add(app.app_id);
          const opId = `app-rm-${Date.now()}`;
          setActiveAppOperations((prev) => ({ ...prev, [app.app_id]: opId }));
          void removeCompanionApp(app.app_id, true, opId)
            .then(async (res) => {
              pushLog("info", res.message);
              showToast(res.message);
              setLastAppOutcomes((prev) => ({
                ...prev,
                [app.app_id]: {
                  operationId: opId,
                  appId: app.app_id,
                  action: "remove",
                  status: "completed",
                  message: res.message,
                },
              }));
              await refreshCompanionApps();
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              showToast(msg, true);
              setLastAppOutcomes((prev) => ({
                ...prev,
                [app.app_id]: {
                  operationId: opId,
                  appId: app.app_id,
                  action: "remove",
                  status: "failed",
                  message: msg,
                },
              }));
            })
            .finally(() => {
              inFlightAppOpsRef.current.delete(app.app_id);
              setActiveAppOperations((prev) => {
                const next = { ...prev };
                delete next[app.app_id];
                return next;
              });
            });
        },
      });
    },
    [pushLog, refreshCompanionApps, showToast]
  );

  const handleRequestRollbackApp = useCallback(
    (app: CompanionAppDiscoveryStatus) => {
      if (inFlightAppOpsRef.current.has(app.app_id)) return;
      setModal({
        title: `Rollback ${app.display_name} to previous verified snapshot?`,
        detail: `Restores the verified previous version for '${app.app_id}' inside managed companion app storage.`,
        confirmLabel: "Rollback Companion App",
        onConfirm: () => {
          setModal(null);
          if (inFlightAppOpsRef.current.has(app.app_id)) return;
          inFlightAppOpsRef.current.add(app.app_id);
          const opId = `app-rb-${Date.now()}`;
          setActiveAppOperations((prev) => ({ ...prev, [app.app_id]: opId }));
          void rollbackCompanionApp(app.app_id, true, opId)
            .then(async (res) => {
              pushLog("info", res.message);
              showToast(res.message);
              setLastAppOutcomes((prev) => ({
                ...prev,
                [app.app_id]: {
                  operationId: opId,
                  appId: app.app_id,
                  action: "rollback",
                  status: "completed",
                  message: res.message,
                },
              }));
              await refreshCompanionApps();
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              showToast(msg, true);
              setLastAppOutcomes((prev) => ({
                ...prev,
                [app.app_id]: {
                  operationId: opId,
                  appId: app.app_id,
                  action: "rollback",
                  status: "failed",
                  message: msg,
                },
              }));
            })
            .finally(() => {
              inFlightAppOpsRef.current.delete(app.app_id);
              setActiveAppOperations((prev) => {
                const next = { ...prev };
                delete next[app.app_id];
                return next;
              });
            });
        },
      });
    },
    [pushLog, refreshCompanionApps, showToast]
  );

  const handleCancelAppOperation = useCallback(
    async (operationId: string) => {
      try {
        const res = await cancelCompanionAppOperation(operationId);
        showToast(res.message, !res.cancelled);
      } catch (err) {
        showToast(formatIpcError(err), true);
      }
    },
    [showToast]
  );

  const handleCleanupAppStaging = useCallback(async () => {
    try {
      const res = await cleanupCompanionAppStaging();
      pushLog("info", res.message);
      showToast(res.message);
      await refreshCompanionApps();
    } catch (err) {
      showToast(formatIpcError(err), true);
    }
  }, [pushLog, refreshCompanionApps, showToast]);

  const handlePickZip = useCallback(async (): Promise<string | null> => {
    try {
      return await pickZipFile();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      showToast(msg, true);
      return null;
    }
  }, [showToast]);

  const handleCreateSampleZip = useCallback(async (): Promise<PackageValidationResult | null> => {
    try {
      const res = await createSamplePackageZip();
      showToast("Generated sample local package archive (.zip)");
      return res;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      showToast(msg, true);
      return null;
    }
  }, [showToast]);

  const handleValidateZip = useCallback(
    async (
      zipPath: string,
      expectedSha256?: string
    ): Promise<PackageValidationResult | null> => {
      try {
        const res = await validatePackageZip(zipPath, expectedSha256);
        showToast(res.valid ? "Package validation passed" : "Package rejected", !res.valid);
        return res;
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        showToast(msg, true);
        return null;
      }
    },
    [showToast]
  );

  const handleInstallZip = useCallback(
    async (zipPath: string, expectedSha256?: string) => {
      try {
        const installed = await installPackageZip(zipPath, expectedSha256);
        const [inv, cat] = await Promise.all([
          scanAddonsInventory(),
          getCatalogSnapshot(),
        ]);
        setAddonsInventory(inv);
        setCatalogSnapshot(cat);
        showToast(`Installed '${installed.name}' v${installed.version}`);
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        showToast(msg, true);
      }
    },
    [showToast]
  );

  const handleRequestRemovePackage = useCallback(
    (packageId: string, name: string) => {
      setModal({
        title: `Remove installed package '${name}'?`,
        detail: `This will permanently delete the managed local package directory for '${packageId}' under app_local_data_dir/packages.`,
        confirmLabel: "Remove Package",
        onConfirm: () => {
          setModal(null);
          void removePackage(packageId)
            .then(async (inv) => {
              setAddonsInventory(inv);
              const cat = await getCatalogSnapshot();
              setCatalogSnapshot(cat);
              showToast(`Removed local package '${name}'`);
            })
            .catch((err) => {
              const msg = err instanceof Error ? err.message : String(err);
              showToast(msg, true);
            });
        },
      });
    },
    [showToast]
  );

  const handleEnsureCacheFolder = useCallback(
    async (cacheId: string) => {
      try {
        const inv = await ensureCacheFolder(cacheId);
        setAddonsInventory(inv);
        showToast("Created cache directory");
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        showToast(msg, true);
      }
    },
    [showToast]
  );

  const handleOpenFolder = useCallback(
    async (path: string) => {
      setSettingsError(null);
      setHelpError(null);
      try {
        await openExistingFolder(path);
      } catch (err) {
        const msg = formatIpcError(err);
        if (settings.last_page === "settings") setSettingsError(msg);
        if (settings.last_page === "help") setHelpError(msg);
        pushLog("error", `Open folder failed for '${path}': ${msg}`);
        showToast(msg, true);
      }
    },
    [pushLog, settings.last_page, showToast]
  );

  const handleRefreshDeviceIdentity = useCallback(async () => {
    setSettingsError(null);
    try {
      const identity = await getDeviceIdentity();
      setDeviceIdentity(identity);
      showToast("Hardware device identity refreshed");
    } catch (err) {
      const msg = formatIpcError(err);
      setSettingsError(msg);
      showToast(msg, true);
    }
  }, [showToast]);

  const refreshPermissions = useCallback(async () => {
    setPermissionsError(null);
    setBusyJob({ id: "perm", stage: "Inspecting Windows permissions...", pct: 55 });
    try {
      const snap = await inspectPermissions();
      setPermissionsSnapshot(snap);
      showToast("Permissions inspection updated");
    } catch (err) {
      const msg = formatIpcError(err);
      setPermissionsError(msg);
      showToast(msg, true);
    } finally {
      setBusyJob(null);
    }
  }, [showToast]);

  const handleConfirmToolPermission = useCallback(
    async (toolId: string, confirmed: boolean) => {
      setPermissionsError(null);
      try {
        const info = await confirmToolPermissionSetting(toolId, confirmed);
        setSettings(info.settings);
        setSettingsPath(info.settings_path);
        setPersistedOnDisk(info.persisted_on_disk);
        showToast(
          confirmed
            ? `Confirmed tool permission for '${toolId}'`
            : `Cleared confirmation for '${toolId}'`
        );
      } catch (err) {
        const msg = formatIpcError(err);
        setPermissionsError(msg);
        showToast(msg, true);
      }
    },
    [showToast]
  );

  const handleRequestToggleCsxsRegistry = useCallback(
    (enable: boolean) => {
      setModal({
        title: `${enable ? "Enable" : "Disable"} Adobe CSXS PlayerDebugMode in Windows Registry?`,
        detail: [
          "Exact change:",
          `Registry root: HKCU\\Software\\Adobe\\CSXS.9 through CSXS.14`,
          `Value: PlayerDebugMode = "${enable ? "1" : "0"}" (REG_SZ)`,
          "",
          "This only modifies current-user HKCU registry keys after your explicit confirmation.",
        ].join("\n"),
        confirmLabel: enable ? "Confirm Enable" : "Confirm Disable",
        onConfirm: () => {
          setModal(null);
          setPanelsError(null);
          setPermissionsError(null);
          setPanelsDebugBusy(true);
          void applyCsxsDebugRegistry(enable, true)
            .then(async (permSnap) => {
              setPermissionsSnapshot(permSnap);
              const [storageRes, panelsRes, diagRes] = await Promise.all([
                loadPersistedSettings(),
                scanPanels(),
                runSystemDiagnostics(),
              ]);
              setSettings(storageRes.settings);
              setPanelsScan(panelsRes);
              setDiagnosticsSnapshot(diagRes);
              showToast(`CSXS PlayerDebugMode set to ${enable ? "1" : "0"}`);
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              setPanelsError(msg);
              setPermissionsError(msg);
              showToast(msg, true);
            })
            .finally(() => {
              setPanelsDebugBusy(false);
            });
        },
      });
    },
    [showToast]
  );

  const handleRequestSharedFolderAcl = useCallback(
    (targetId: string, label: string, folderPath: string) => {
      setModal({
        title: `Request Administrator permission for ${label}?`,
        detail: [
          `Target folder: ${folderPath}`,
          `Command (runs via UAC prompt): icacls "${folderPath}" /grant *S-1-5-32-545:(OI)(CI)M /T /C`,
          "",
          "Windows will display a UAC consent dialog before any ACL is changed.",
        ].join("\n"),
        confirmLabel: "Launch UAC Prompt",
        onConfirm: () => {
          setModal(null);
          setPermissionsError(null);
          void requestSharedFolderPermission(targetId, true)
            .then((snap) => {
              setPermissionsSnapshot(snap);
              const targetFolder = snap.folders.find((f) => f.id === targetId);
              if (targetFolder?.writable) {
                showToast(`Verified writable permissions for ${label}`);
              } else {
                const verifyMsg = `${label} still reports read-only after UAC prompt (cancelled or denied).`;
                setPermissionsError(verifyMsg);
                showToast(verifyMsg, true);
              }
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              setPermissionsError(msg);
              showToast(msg, true);
            });
        },
      });
    },
    [showToast]
  );

  const handleRequestOpenPrivacySettings = useCallback(
    (capability: string, label: string, uri: string) => {
      setModal({
        title: `Open ${label} in Windows Settings?`,
        detail: `This will open "${uri}" in Windows Settings so you can review or change access yourself.`,
        confirmLabel: "Open Windows Settings",
        onConfirm: () => {
          setModal(null);
          setPermissionsError(null);
          void openWindowsPrivacy(capability, true)
            .then((launched) => {
              showToast(`Opened ${launched}`);
            })
            .catch((err) => {
              const msg = formatIpcError(err);
              setPermissionsError(msg);
              showToast(msg, true);
            });
        },
      });
    },
    [showToast]
  );

  const handleRefreshEnv = useCallback(async () => {
    setHelpError(null);
    try {
      const info = await getEnvironmentInfo();
      setEnvironmentInfo(info);
      showToast("Environment info refreshed");
    } catch (err) {
      const msg = formatIpcError(err);
      setHelpError(msg);
      showToast(msg, true);
    }
  }, [showToast]);

  const handleGenerateReport = useCallback(
    async (writeFile: boolean): Promise<DiagnosticReportResult | null> => {
      setHelpError(null);
      try {
        const res = await exportDiagnosticReport(writeFile);
        if (writeFile) {
          showToast(`Saved diagnostic report (${res.size_bytes} bytes)`);
        } else {
          showToast("Generated diagnostic report preview");
        }
        return res;
      } catch (err) {
        const msg = formatIpcError(err);
        setHelpError(msg);
        showToast(msg, true);
        return null;
      }
    },
    [showToast]
  );

  const badges = useMemo(
    () =>
      computeShellBadges(
        catalogSnapshot,
        diagnosticsSnapshot,
        permissionsSnapshot,
        {
          nativePlugins: nativePluginsState.report,
          companionApps: companionAppsState.report,
          helperBinaries: helperBinariesState.report,
          modelScanReport,
          pythonEnvironments,
          pythonPackagesOverview,
        }
      ),
    [
      catalogSnapshot,
      companionAppsState.report,
      diagnosticsSnapshot,
      helperBinariesState.report,
      modelScanReport,
      nativePluginsState.report,
      permissionsSnapshot,
      pythonEnvironments,
      pythonPackagesOverview,
    ]
  );

  if (loginPreviewOpen) {
    return (
      <>
        <LoginPreviewScreen
          appVersion={runtimeEnv.app_version}
          onContinueMock={() => setLoginPreviewOpen(false)}
          onShowAuthStub={handleShowNotice}
        />
        <Modal
          open={modal !== null}
          title={modal?.title ?? ""}
          body={modal?.detail ?? ""}
          onClose={() => setModal(null)}
        />
      </>
    );
  }

  return (
    <div className="app-shell">
      <Sidebar
        activePage={settings.last_page}
        onSelectPage={(pg) => handleNavigate(pg)}
        badges={badges}
        appVersion={runtimeEnv.app_version}
        runtimeMode={runtimeEnv.mode}
      />

      <main className="workspace">
        {settings.last_page === "home" && (
          <HomeScreen
            snapshot={catalogSnapshot}
            licenseStates={licenseStates}
            cepPanels={panelsScan?.panels ?? []}
            cepPanelCount={panelsScan?.panels.length ?? 0}
            cepDebugEnabled={panelsScan?.cep_debug_enabled ?? false}
            settings={settings}
            rowJobs={rowJobs}
            pythonDiscovery={pythonDiscovery}
            pythonEnvironments={pythonEnvironments}
            permissionsSnapshot={permissionsSnapshot}
            modelCatalog={modelCatalog}
            modelScanReport={modelScanReport}
            deployingLocalZip={deployingLocalZip}
            onDeployFromLocalZip={handleDeployFromLocalZip}
            onNavigate={handleNavigate}
            onRefresh={() => void refreshHomeAndPanels()}
            onSaveProduct={handleSaveCatalogProduct}
            onRemoveProduct={handleRequestRemoveCatalogProduct}
            onCheckRemoteSync={handleCheckRemoteSync}
            onActivateLicense={handleActivateLicense}
            onRefreshLease={handleRefreshLease}
            onDeactivateLicense={handleRequestDeactivateLicense}
            onRequestDeployCep={handleRequestDeployCep}
            onRequestRollbackCep={handleRequestRollbackCep}
            onRequestUninstallCep={handleRequestUninstallCepPanel}
            onToast={showToast}
          />
        )}

        {settings.last_page === "panels" && (
          <PanelsScreen
            scanResult={panelsScan}
            rowJobs={rowJobs}
            panelsError={panelsError}
            debugBusy={panelsDebugBusy}
            onRefresh={() => void refreshHomeAndPanels()}
            onShowPanelDetail={(title, detail) =>
              setModal({ title, detail })
            }
            onRequestRollbackPanel={handleRequestRollbackCep}
            onRequestToggleCsxsDebug={handleRequestToggleCsxsRegistry}
            onRequestUninstallPanel={handleRequestUninstallCepPanel}
          />
        )}

        {settings.last_page === "addons" && (
          <AddonsScreen
            filter={addonFilter}
            onChangeFilter={setAddonFilter}
            inventory={addonsInventory}
            rowJobs={rowJobs}
            onRefresh={() => void refreshAddonsInventory()}
            onPickZip={handlePickZip}
            onCreateSampleZip={handleCreateSampleZip}
            onValidateZip={handleValidateZip}
            onInstallZip={handleInstallZip}
            onRequestRemovePackage={handleRequestRemovePackage}
            onEnsureCacheFolder={handleEnsureCacheFolder}
            onOpenFolder={handleOpenFolder}
            onNavigate={(pg) => handleNavigate(pg)}
            onToast={showToast}
            pythonDiscovery={pythonDiscovery}
            pythonEnvironments={pythonEnvironments}
            selectedPythonEnvId={selectedPythonEnvId}
            pythonPackagesOverview={pythonPackagesOverview}
            lastPackageResult={lastPackageResult}
            loadingPythonDiscovery={loadingPythonDiscovery}
            loadingPythonEnvironments={loadingPythonEnvironments}
            loadingPythonPackages={loadingPythonPackages}
            activePythonOperationId={activePythonOperationId}
            activePythonOperationEnvId={activePythonOperationEnvId}
            busyPythonEnvironmentAction={busyPythonEnvironmentAction}
            pythonErrorBanner={pythonErrorBanner}
            onRefreshPythonInterpreters={handleRefreshPythonInterpreters}
            onSelectPythonInterpreter={(exe) => handleSelectPython(exe)}
            onClearSelectedPythonInterpreter={() => handleSelectPython(null)}
            onInspectPythonInterpreterDetails={handleInspectInterpreterDetails}
            onRefreshPythonEnvironments={handleRefreshPythonEnvironments}
            onSelectPythonEnv={handleSelectPythonEnv}
            onCreatePythonEnvironment={handleCreatePythonEnvironment}
            onInspectPythonEnvironment={handleInspectPythonEnvironment}
            onVerifyPythonPackages={handleVerifyPythonPackages}
            onRequestRepairPythonEnvironment={handleRequestRepairPythonEnvironment}
            onRequestRemovePythonEnvironment={handleRequestRemovePythonEnvironment}
            onInstallPythonModule={handleInstallPythonModule}
            onUninstallPythonModule={handleUninstallPythonModule}
            onInstallPythonGroup={handleInstallPythonGroup}
            onCancelPythonPackageOperation={handleCancelPythonPackageOperation}
            modelCatalog={modelCatalog}
            modelDirInfo={modelDirInfo}
            modelScanReport={modelScanReport}
            modelInterruptedStaging={modelInterruptedStaging}
            activeModelOperations={activeModelOperations}
            lastModelOutcomes={lastModelOutcomes}
            loadingModelCatalog={loadingModelCatalog}
            loadingModelScan={loadingModelScan}
            modelErrorBanner={modelErrorBanner}
            onRefreshModels={refreshModelManagement}
            onInspectModel={handleInspectManagedModel}
            onDownloadModel={handleDownloadManagedModel}
            onCancelModelOperation={handleCancelModelOperation}
            onRefreshModelOperationStatus={handleRefreshModelOperationStatus}
            onRequestDeleteModel={handleRequestDeleteManagedModel}
            onRequestCleanupModelStaging={handleRequestCleanupModelStaging}
            nativePluginsState={nativePluginsState}
            companionAppsState={companionAppsState}
            helperBinariesState={helperBinariesState}
            sttEnginesState={sttEnginesState}
            sttProvisioningState={sttProvisioningState}
            activeSttOperations={activeSttOperations}
            lastSttOutcomes={lastSttOutcomes}
            onRefreshNativePlugins={refreshNativePlugins}
            onRefreshCompanionApps={refreshCompanionApps}
            onRefreshHelperBinaries={refreshHelperBinaries}
            onRefreshSttEngines={refreshSttEngines}
            onRefreshSttProvisioning={refreshSttProvisioning}
            onInspectSttEngineStatus={handleInspectSttEngineStatus}
            onProvisionSttEngine={handleProvisionSttEngine}
            onPrefetchSttEngine={handlePrefetchSttEngine}
            onRequestRepairSttEngine={handleRequestRepairSttEngine}
            onRequestRemoveSttEngine={handleRequestRemoveSttEngine}
            onCancelSttOperation={handleCancelSttOperation}
            mediaReadinessState={mediaReadinessState}
            activeMediaExtractOperationId={activeMediaExtractOpId}
            onRefreshMediaReadiness={refreshMediaReadiness}
            onPickVideoFile={handlePickVideoFile}
            onInspectVideoFile={handleInspectVideoFile}
            onPickMediaOutputDir={handlePickMediaOutputDir}
            onExtractAudioFromVideo={handleExtractAudioFromVideo}
            onCancelMediaOperation={handleCancelMediaOperation}
            onTranscribeExtractedAudio={handleTranscribeExtractedAudio}
            onExportSubtitlesFile={handleExportSubtitlesFile}
            activeHelperOperations={activeHelperOperations}
            lastHelperOutcomes={lastHelperOutcomes}
            onInstallHelper={handleInstallOrUpdateHelper}
            onImportLocalHelper={handleImportLocalHelperPackage}
            onUpdateHelper={handleInstallOrUpdateHelper}
            onRequestRollbackHelper={handleRequestRollbackHelper}
            onRequestRemoveHelper={handleRequestRemoveHelper}
            onCancelHelperOperation={handleCancelHelperOperation}
            activePluginOperations={activePluginOperations}
            lastPluginOutcomes={lastPluginOutcomes}
            onInstallPlugin={handleInstallOrUpdatePlugin}
            onUpdatePlugin={handleInstallOrUpdatePlugin}
            onRequestRollbackPlugin={handleRequestRollbackPlugin}
            onRequestRemovePlugin={handleRequestRemovePlugin}
            onCancelPluginOperation={handleCancelPluginOperation}
            onCleanupPluginStaging={handleCleanupPluginStaging}
            activeAppOperations={activeAppOperations}
            lastAppOutcomes={lastAppOutcomes}
            onInstallApp={handleInstallOrUpdateApp}
            onUpdateApp={handleInstallOrUpdateApp}
            onLaunchApp={handleLaunchApp}
            onRequestRollbackApp={handleRequestRollbackApp}
            onRequestRemoveApp={handleRequestRemoveApp}
            onCancelAppOperation={handleCancelAppOperation}
            onCleanupAppStaging={handleCleanupAppStaging}
          />
        )}

        {settings.last_page === "fix" && (
          <FixScreen
            snapshot={diagnosticsSnapshot}
            cepPanels={panelsScan?.panels ?? []}
            activePythonPath={settings.active_python_path}
            pythonDiscovery={pythonDiscovery}
            pythonEnvironments={pythonEnvironments}
            pythonPackagesOverview={pythonPackagesOverview}
            rowJobs={rowJobs}
            batchResult={batchResult}
            diagnosticsError={diagnosticsError}
            lastVerificationNotice={lastFixVerificationNotice}
            onSelectPython={(exe) => void handleSelectPython(exe)}
            onResetPythonDefault={() => void handleSelectPython(null)}
            onOpenPythonRuntimes={() => handleNavigate("addons", "runtimes")}
            onVerifyPythonPackages={(envId) => void handleVerifyPythonPackages(envId)}
            onRequestOpenPythonDownload={handleRequestOpenPythonDownload}
            onNavigate={(pg) => handleNavigate(pg)}
            onRecheck={() => void refreshDiagnostics()}
            onOpenFolder={(p) => void handleOpenFolder(p)}
            onRequestEnableCsxsDebug={handleRequestEnableCsxsFromFix}
            onRequestQuarantineDuplicate={handleRequestQuarantineDuplicate}
            onRequestRestoreQuarantinedCep={handleRequestRestoreQuarantinedCep}
            onRequestRollbackCep={handleRequestRollbackCep}
            onRequestApplyBatchRemediation={handleRequestApplyBatchRemediation}
            onRequestExportDesktopReport={handleRequestExportDesktopReport}
          />
        )}

        {settings.last_page === "permissions" && (
          <PermissionsScreen
            snapshot={permissionsSnapshot}
            confirmedPermissions={settings.confirmed_permissions}
            rowJobs={rowJobs}
            permissionsError={permissionsError}
            onRefresh={() => void refreshPermissions()}
            onRequestToggleCsxsRegistry={handleRequestToggleCsxsRegistry}
            onRequestSharedFolderAcl={handleRequestSharedFolderAcl}
            onRequestOpenPrivacySettings={handleRequestOpenPrivacySettings}
            onConfirmToolPermission={handleConfirmToolPermission}
          />
        )}

        {settings.last_page === "settings" && (
          <SettingsScreen
            settings={settings}
            settingsPath={settingsPath}
            persistedOnDisk={persistedOnDisk}
            runtimeEnv={runtimeEnv}
            backups={configBackups}
            deviceIdentity={deviceIdentity}
            pythonDiscovery={pythonDiscovery}
            cacheDirs={addonsInventory?.caches ?? []}
            settingsError={settingsError}
            onRefreshDeviceIdentity={() => void handleRefreshDeviceIdentity()}
            onClearSelectedPython={() => void handleSelectPython(null)}
            onOpenPythonRuntimes={() => handleNavigate("addons", "runtimes")}
            onSaveServerConfig={handleSaveCatalogServerConfig}
            onSyncCatalog={() => void handleCheckRemoteSync()}
            onToggleCepDebug={(val) => void handleToggleCepDebug(val)}
            onValidateDir={validateDirectoryPath}
            onPickDirectory={pickDirectory}
            onSaveSttDir={(dir) => handleSaveSttDir(dir)}
            onExportBackup={handleExportBackup}
            onRestoreBackup={handleRequestRestoreBackup}
            onRestoreFromFilePicker={handleRestoreFromFilePicker}
            onResetSettings={handleResetSettings}
            onPreviewLoginGate={() => setLoginPreviewOpen(true)}
            onNavigate={(pg) => handleNavigate(pg)}
            onOpenFolder={(p) => void handleOpenFolder(p)}
          />
        )}

        {settings.last_page === "help" && (
          <HelpScreen
            envInfo={environmentInfo}
            helpError={helpError}
            onRefreshEnv={handleRefreshEnv}
            onGenerateReport={handleGenerateReport}
            onOpenFolder={(p) => void handleOpenFolder(p)}
            onToast={showToast}
          />
        )}

        <LogDrawer
          open={settings.technical_drawer_open}
          logs={logs}
          onCopy={() => {
            const text = formatLogsForClipboard(logs);
            void copyTextSafely(text).then((ok) => {
              showToast(
                ok
                  ? "Technical log copied"
                  : "Clipboard API unavailable — copy manually from drawer",
                !ok
              );
            });
          }}
          onClear={() => setLogs([])}
          onHide={() =>
            void persistFullSettings({ ...settings, technical_drawer_open: false })
          }
        />

        <StatusBar
          activeJob={busyJob}
          drawerOpen={settings.technical_drawer_open}
          onToggleDrawer={() =>
            void persistFullSettings({
              ...settings,
              technical_drawer_open: !settings.technical_drawer_open,
            })
          }
          runtimeModeLabel={runtimeEnv.mode}
        />
      </main>

      <Toast message={toast?.msg ?? null} isError={toast?.err} />
      <Modal
        open={modal !== null}
        title={modal?.title ?? ""}
        body={modal?.detail ?? ""}
        confirmLabel={modal?.confirmLabel}
        onConfirm={modal?.onConfirm}
        onClose={() => {
          modal?.onCancel?.();
          setModal(null);
        }}
      />
    </div>
  );
};

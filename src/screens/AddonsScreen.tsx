import React, { useState } from "react";
import {
  CompanionAppsSection,
  HelperBinariesSection,
  NativePluginsSection,
  SttEnginesSection,
  type Milestone6SubsystemState,
  type SttOutcomeRecord,
} from "../components/Milestone6DiscoverySections";
import { ItemRow } from "../components/ItemRow";
import { MediaSubtitleWorkflowSection } from "../components/MediaSubtitleWorkflowSection";
import { ModelManagementSection } from "../components/ModelManagementSection";
import { ProgressBar } from "../components/ProgressBar";
import { PythonRuntimesSection } from "../components/PythonRuntimesSection";
import { SegmentedControl } from "../components/SegmentedControl";
import { StatusPill, TagBadge } from "../components/StatusPill";
import type {
  AddonFilter,
  AddonsInventory,
  BusyJob,
  CompanionAppDiscoveryStatus,
  CompanionAppOutcomeRecord,
  CompanionAppsScanReport,
  EnvironmentPackagesOverview,
  HelperBinariesScanReport,
  HelperBinaryDiscoveryStatus,
  HelperOutcomeRecord,
  InterruptedModelStagingView,
  InterruptedStagingEntry,
  ManagedModelsDirInfo,
  ManagedModelsScanReport,
  ManagedPythonEnvironmentSummary,
  ManagedPythonInterpreter,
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
  PythonInterpreterDiscoveryView,
  VideoInputInspection,
  ExtractedAudioInfo,
  MediaSubtitleReadinessSnapshot,
  ExportedSubtitlesResult,
  SubtitleFormat,
  SubtitleSegment,
  TranscriptionLanguage,
  SttDiscoveryReport,
  SttEngineProvisioningStatus,
  SttOperationStatusView,
  SttProvisioningInventoryReport,
} from "../types/app";

interface AddonsScreenProps {
  filter: AddonFilter;
  onChangeFilter: (next: AddonFilter) => void;
  inventory: AddonsInventory | null;
  rowJobs: Record<string, BusyJob>;
  onRefresh: () => void;
  onPickZip: () => Promise<string | null>;
  onCreateSampleZip: () => Promise<PackageValidationResult | null>;
  onValidateZip: (
    zipPath: string,
    expectedSha256?: string
  ) => Promise<PackageValidationResult | null>;
  onInstallZip: (zipPath: string, expectedSha256?: string) => Promise<void>;
  onRequestRemovePackage: (packageId: string, name: string) => void;
  onEnsureCacheFolder: (cacheId: string) => Promise<void>;
  onOpenFolder: (path: string) => Promise<void>;
  onNavigate: (page: PageId) => void;
  onToast: (msg: string, err?: boolean) => void;
  pythonDiscovery: PythonInterpreterDiscoveryView | null;
  pythonEnvironments: ManagedPythonEnvironmentSummary[];
  selectedPythonEnvId: string | null;
  pythonPackagesOverview: EnvironmentPackagesOverview | null;
  lastPackageResult: PackageOperationResult | null;
  loadingPythonDiscovery: boolean;
  loadingPythonEnvironments: boolean;
  loadingPythonPackages: boolean;
  activePythonOperationId: string | null;
  activePythonOperationEnvId: string | null;
  busyPythonEnvironmentAction: boolean;
  pythonErrorBanner: string | null;
  onRefreshPythonInterpreters: () => Promise<void>;
  onSelectPythonInterpreter: (executable: string) => Promise<void>;
  onClearSelectedPythonInterpreter: () => Promise<void>;
  onInspectPythonInterpreterDetails: (
    executable: string
  ) => Promise<ManagedPythonInterpreter | null>;
  onRefreshPythonEnvironments: () => Promise<void>;
  onSelectPythonEnv: (envId: string) => void;
  onCreatePythonEnvironment: (
    baseInterpreterPath: string,
    purposeLabel: string | null
  ) => Promise<void>;
  onInspectPythonEnvironment: (envId: string) => Promise<void>;
  onVerifyPythonPackages: (envId: string) => Promise<void>;
  onRequestRepairPythonEnvironment: (env: ManagedPythonEnvironmentSummary) => void;
  onRequestRemovePythonEnvironment: (env: ManagedPythonEnvironmentSummary) => void;
  onInstallPythonModule: (envId: string, moduleId: string) => Promise<void>;
  onUninstallPythonModule: (envId: string, moduleId: string) => Promise<void>;
  onInstallPythonGroup: (envId: string, groupId: string) => Promise<void>;
  onCancelPythonPackageOperation: (operationId: string) => Promise<void>;
  modelCatalog?: ModelCatalogEntry[];
  modelDirInfo?: ManagedModelsDirInfo | null;
  modelScanReport?: ManagedModelsScanReport | null;
  modelInterruptedStaging?: InterruptedModelStagingView | null;
  activeModelOperations?: ModelOperationStatusView[];
  lastModelOutcomes?: Record<string, ModelOperationOutcomeRecord>;
  loadingModelCatalog?: boolean;
  loadingModelScan?: boolean;
  modelErrorBanner?: string | null;
  onRefreshModels?: () => Promise<void>;
  onInspectModel?: (modelId: string) => Promise<void>;
  onDownloadModel?: (
    modelId: string,
    replaceExistingConfirmed: boolean
  ) => Promise<void>;
  onCancelModelOperation?: (operationId: string) => Promise<void>;
  onRefreshModelOperationStatus?: (operationId: string) => Promise<void>;
  onRequestDeleteModel?: (
    entry: ModelCatalogEntry | null,
    inspection: ModelInspectionResult
  ) => void;
  onRequestCleanupModelStaging?: (entry: InterruptedStagingEntry) => void;
  nativePluginsState?: Milestone6SubsystemState<NativePluginsScanReport>;
  companionAppsState?: Milestone6SubsystemState<CompanionAppsScanReport>;
  helperBinariesState?: Milestone6SubsystemState<HelperBinariesScanReport>;
  sttEnginesState?: Milestone6SubsystemState<SttDiscoveryReport>;
  sttProvisioningState?: Milestone6SubsystemState<SttProvisioningInventoryReport>;
  activeSttOperations?: Record<string, SttOperationStatusView>;
  lastSttOutcomes?: Record<string, SttOutcomeRecord>;
  onRefreshNativePlugins?: () => Promise<void>;
  onRefreshCompanionApps?: () => Promise<void>;
  onRefreshHelperBinaries?: () => Promise<void>;
  onRefreshSttEngines?: () => Promise<void>;
  onRefreshSttProvisioning?: () => Promise<void>;
  onInspectSttEngineStatus?: (engineId: string) => Promise<void>;
  onProvisionSttEngine?: (engineId: string) => Promise<void>;
  onPrefetchSttEngine?: (engineId: string) => Promise<void>;
  onRequestRepairSttEngine?: (engine: SttEngineProvisioningStatus) => void;
  onRequestRemoveSttEngine?: (engine: SttEngineProvisioningStatus) => void;
  onCancelSttOperation?: (operationId: string) => Promise<void>;
  mediaReadinessState?: Milestone6SubsystemState<MediaSubtitleReadinessSnapshot>;
  activeMediaExtractOperationId?: string | null;
  onRefreshMediaReadiness?: () => Promise<void>;
  onPickVideoFile?: () => Promise<string | null>;
  onInspectVideoFile?: (videoPath: string) => Promise<VideoInputInspection | null>;
  onPickMediaOutputDir?: (initialDir?: string) => Promise<string | null>;
  onExtractAudioFromVideo?: (
    videoPath: string,
    outputDir: string | null,
    operationId: string
  ) => Promise<ExtractedAudioInfo | null>;
  onCancelMediaOperation?: (operationId: string) => Promise<void>;
  onTranscribeExtractedAudio?: (
    audioPath: string,
    language: TranscriptionLanguage,
    engineId: string | null,
    operationId: string
  ) => Promise<SubtitleSegment[] | null>;
  onExportSubtitlesFile?: (
    outputDir: string | null,
    baseName: string,
    format: SubtitleFormat,
    segments: SubtitleSegment[]
  ) => Promise<ExportedSubtitlesResult | null>;
  activeHelperOperations?: Record<string, string>;
  lastHelperOutcomes?: Record<string, HelperOutcomeRecord>;
  onInstallHelper?: (helperId: string) => Promise<void>;
  onImportLocalHelper?: (helper: HelperBinaryDiscoveryStatus) => Promise<void>;
  onUpdateHelper?: (helperId: string) => Promise<void>;
  onRequestRollbackHelper?: (helper: HelperBinaryDiscoveryStatus) => void;
  onRequestRemoveHelper?: (helper: HelperBinaryDiscoveryStatus) => void;
  onCancelHelperOperation?: (operationId: string) => Promise<void>;
  activePluginOperations?: Record<string, string>;
  lastPluginOutcomes?: Record<string, NativePluginOutcomeRecord>;
  onInstallPlugin?: (pluginId: string) => Promise<void>;
  onUpdatePlugin?: (pluginId: string) => Promise<void>;
  onRequestRollbackPlugin?: (plugin: NativePluginDiscoveryStatus) => void;
  onRequestRemovePlugin?: (plugin: NativePluginDiscoveryStatus) => void;
  onCancelPluginOperation?: (operationId: string) => Promise<void>;
  onCleanupPluginStaging?: () => Promise<void>;
  activeAppOperations?: Record<string, string>;
  lastAppOutcomes?: Record<string, CompanionAppOutcomeRecord>;
  onInstallApp?: (appId: string) => Promise<void>;
  onUpdateApp?: (appId: string) => Promise<void>;
  onLaunchApp?: (app: CompanionAppDiscoveryStatus) => Promise<void>;
  onRequestRollbackApp?: (app: CompanionAppDiscoveryStatus) => void;
  onRequestRemoveApp?: (app: CompanionAppDiscoveryStatus) => void;
  onCancelAppOperation?: (operationId: string) => Promise<void>;
  onCleanupAppStaging?: () => Promise<void>;
}

const EMPTY_SUBSYSTEM_STATE = {
  report: null,
  loading: false,
  error: null,
};

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024)
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export const AddonsScreen: React.FC<AddonsScreenProps> = ({
  filter,
  onChangeFilter,
  inventory,
  rowJobs,
  onRefresh,
  onPickZip,
  onCreateSampleZip,
  onValidateZip,
  onInstallZip,
  onRequestRemovePackage,
  onEnsureCacheFolder,
  onOpenFolder,
  onNavigate,
  onToast,
  pythonDiscovery,
  pythonEnvironments,
  selectedPythonEnvId,
  pythonPackagesOverview,
  lastPackageResult,
  loadingPythonDiscovery,
  loadingPythonEnvironments,
  loadingPythonPackages,
  activePythonOperationId,
  activePythonOperationEnvId,
  busyPythonEnvironmentAction,
  pythonErrorBanner,
  onRefreshPythonInterpreters,
  onSelectPythonInterpreter,
  onClearSelectedPythonInterpreter,
  onInspectPythonInterpreterDetails,
  onRefreshPythonEnvironments,
  onSelectPythonEnv,
  onCreatePythonEnvironment,
  onInspectPythonEnvironment,
  onVerifyPythonPackages,
  onRequestRepairPythonEnvironment,
  onRequestRemovePythonEnvironment,
  onInstallPythonModule,
  onUninstallPythonModule,
  onInstallPythonGroup,
  onCancelPythonPackageOperation,
  modelCatalog = [],
  modelDirInfo = null,
  modelScanReport = null,
  modelInterruptedStaging = null,
  activeModelOperations = [],
  lastModelOutcomes = {},
  loadingModelCatalog = false,
  loadingModelScan = false,
  modelErrorBanner = null,
  onRefreshModels = async () => {},
  onInspectModel = async () => {},
  onDownloadModel = async () => {},
  onCancelModelOperation = async () => {},
  onRefreshModelOperationStatus = async () => {},
  onRequestDeleteModel = () => {},
  onRequestCleanupModelStaging = () => {},
  nativePluginsState = EMPTY_SUBSYSTEM_STATE,
  companionAppsState = EMPTY_SUBSYSTEM_STATE,
  helperBinariesState = EMPTY_SUBSYSTEM_STATE,
  sttEnginesState = EMPTY_SUBSYSTEM_STATE,
  sttProvisioningState,
  activeSttOperations = {},
  lastSttOutcomes = {},
  onRefreshNativePlugins = async () => {},
  onRefreshCompanionApps = async () => {},
  onRefreshHelperBinaries = async () => {},
  onRefreshSttEngines = async () => {},
  onRefreshSttProvisioning,
  onInspectSttEngineStatus,
  onProvisionSttEngine,
  onPrefetchSttEngine,
  onRequestRepairSttEngine,
  onRequestRemoveSttEngine,
  onCancelSttOperation,
  mediaReadinessState,
  activeMediaExtractOperationId = null,
  onRefreshMediaReadiness = async () => {},
  onPickVideoFile = async () => null,
  onInspectVideoFile = async () => null,
  onPickMediaOutputDir = async () => null,
  onExtractAudioFromVideo = async () => null,
  onCancelMediaOperation = async () => {},
  onTranscribeExtractedAudio = async () => null,
  onExportSubtitlesFile = async () => null,
  activeHelperOperations,
  lastHelperOutcomes,
  onInstallHelper,
  onImportLocalHelper,
  onUpdateHelper,
  onRequestRollbackHelper,
  onRequestRemoveHelper,
  onCancelHelperOperation,
  activePluginOperations,
  lastPluginOutcomes,
  onInstallPlugin,
  onUpdatePlugin,
  onRequestRollbackPlugin,
  onRequestRemovePlugin,
  onCancelPluginOperation,
  onCleanupPluginStaging,
  activeAppOperations,
  lastAppOutcomes,
  onInstallApp,
  onUpdateApp,
  onLaunchApp,
  onRequestRollbackApp,
  onRequestRemoveApp,
  onCancelAppOperation,
  onCleanupAppStaging,
}) => {
  const [zipPath, setZipPath] = useState("");
  const [expectedSha, setExpectedSha] = useState("");
  const [validation, setValidation] = useState<PackageValidationResult | null>(
    null
  );
  const [busyAction, setBusyAction] = useState(false);

  const packages = inventory?.packages ?? [];
  const caches = inventory?.caches ?? [];
  const zipJob = rowJobs["zip-runner"];
  const inventoryJob = rowJobs["addons-inventory"];

  const selectedPythonEnv =
    pythonEnvironments.find((e) => e.env_id === selectedPythonEnvId) ?? null;

  const showPackages =
    filter === "all" || filter === "plugins" || filter === "apps";
  const showNativePlugins = filter === "all" || filter === "plugins";
  const showCompanionApps = filter === "all" || filter === "apps";
  const showModels = filter === "all" || filter === "models";
  const showCaches = filter === "all" || filter === "models";
  const showHelperBinaries =
    filter === "all" || filter === "models" || filter === "runtimes";
  const showSttEngines =
    filter === "all" || filter === "models" || filter === "runtimes";
  const showRuntimes = filter === "all" || filter === "runtimes";

  const handleBrowseZip = async () => {
    const picked = await onPickZip();
    if (picked) {
      setZipPath(picked);
      const res = await onValidateZip(picked, expectedSha);
      if (res) setValidation(res);
    }
  };

  const handleGenerateSampleZip = async () => {
    setBusyAction(true);
    try {
      const res = await onCreateSampleZip();
      if (res) {
        setZipPath(res.zip_path);
        setExpectedSha(res.sha256);
        setValidation(res);
      }
    } finally {
      setBusyAction(false);
    }
  };

  const handleValidate = async () => {
    if (!zipPath.trim()) {
      onToast("Select or enter a local .zip package path first.", true);
      return;
    }
    setBusyAction(true);
    try {
      const res = await onValidateZip(zipPath.trim(), expectedSha);
      if (res) setValidation(res);
    } finally {
      setBusyAction(false);
    }
  };

  const handleInstall = async () => {
    if (!zipPath.trim()) {
      onToast("Select or enter a local .zip package path first.", true);
      return;
    }
    setBusyAction(true);
    try {
      await onInstallZip(zipPath.trim(), expectedSha);
      const refreshed = await onValidateZip(zipPath.trim(), expectedSha);
      if (refreshed) setValidation(refreshed);
    } finally {
      setBusyAction(false);
    }
  };

  return (
    <section className="page">
      <div className="page-head">
        <div>
          <h1>Add-ons</h1>
          <p className="sub">
            Local package inventory, SHA-256 &amp; zip-slip validation, and cache folder management.
          </p>
        </div>
        <div className="grow" />
        <button type="button" onClick={onRefresh}>
          Refresh Inventory
        </button>
      </div>

      <SegmentedControl
        value={filter}
        onChange={onChangeFilter}
        options={[
          { value: "all", label: "All" },
          { value: "plugins", label: `Local Packages · ${packages.length}` },
          { value: "models", label: `Local Models · ${modelCatalog.length}` },
          { value: "apps", label: "External Downloads" },
          { value: "runtimes", label: "Python & Runtimes" },
        ]}
      />

      <div className="scroll">
        {showPackages && (
          <>
            <div className="sect-head">
              <h2>Install &amp; Validate Local Package (.zip)</h2>
              <div className="right">
                <TagBadge>app_local_data_dir/packages</TagBadge>
              </div>
            </div>

            <div className="card">
              <div className="inline-bar" style={{ marginTop: 0 }}>
                <input
                  type="text"
                  placeholder="Path to local package archive (.zip containing manifest.json)"
                  value={zipPath}
                  onChange={(e) => setZipPath(e.target.value)}
                />
                <button
                  type="button"
                  className="sm"
                  disabled={busyAction}
                  onClick={() => void handleBrowseZip()}
                >
                  Browse .zip
                </button>
                <button
                  type="button"
                  className="sm"
                  disabled={busyAction}
                  onClick={() => void handleGenerateSampleZip()}
                >
                  Generate Demo .zip
                </button>
              </div>
              <div className="inline-bar" style={{ marginTop: 8 }}>
                <input
                  type="text"
                  placeholder="Optional expected SHA-256 (64 hex chars)"
                  value={expectedSha}
                  onChange={(e) => setExpectedSha(e.target.value)}
                />
                <button
                  type="button"
                  className="sm"
                  disabled={busyAction}
                  onClick={() => void handleValidate()}
                >
                  Validate archive
                </button>
                <button
                  type="button"
                  className="primary sm"
                  disabled={busyAction}
                  onClick={() => void handleInstall()}
                >
                  Install package
                </button>
              </div>

              {zipJob && (
                <div style={{ marginTop: 10 }}>
                  <ProgressBar job={zipJob} />
                </div>
              )}

              {validation && (
                <div
                  className="callout"
                  style={{ marginTop: 12, marginBottom: 0 }}
                >
                  <strong>
                    Validation: {validation.valid ? "PASSED" : "REJECTED"}
                  </strong>
                  {validation.sha256 && (
                    <div>
                      SHA-256: <code>{validation.sha256}</code>
                    </div>
                  )}
                  {validation.manifest && (
                    <div>
                      Manifest: <code>{validation.manifest.id}</code> v
                      {validation.manifest.version} ({validation.manifest.kind}) ·{" "}
                      {validation.entry_count} entry/entries (
                      {formatBytes(validation.total_uncompressed_bytes)})
                    </div>
                  )}
                  {validation.error && (
                    <div style={{ color: "#ff7a7a", marginTop: 4 }}>
                      {validation.error}
                    </div>
                  )}
                </div>
              )}
            </div>

            <div className="sect-head">
              <h2>Installed Local Packages</h2>
              <div className="right">
                <TagBadge>{packages.length} installed</TagBadge>
              </div>
            </div>

            {inventoryJob && (
              <div className="card">
                <ProgressBar job={inventoryJob} />
              </div>
            )}

            <div className="card flush">
              {packages.length === 0 ? (
                <div className="empty">
                  No local packages installed in{" "}
                  <code>{inventory?.packages_dir ?? "packages directory"}</code>.
                </div>
              ) : (
                packages.map((pkg) => {
                  const initials =
                    pkg.name
                      .split(/\s+/)
                      .map((w) => w[0] || "")
                      .join("")
                      .slice(0, 2)
                      .toUpperCase() || "PK";
                  return (
                    <ItemRow
                      key={pkg.id}
                      mark={initials}
                      markTone="flex"
                      title={
                        <>
                          {pkg.name}
                          <TagBadge>{pkg.kind}</TagBadge>
                        </>
                      }
                      meta={`ID ${pkg.id} · v${pkg.version} · ${pkg.file_count} file(s) · ${formatBytes(pkg.total_bytes)}`}
                      note={
                        pkg.sha256
                          ? `SHA-256: ${pkg.sha256.slice(0, 16)}… · Path: ${pkg.install_path}`
                          : `Path: ${pkg.install_path}`
                      }
                      noteTone="ok"
                      job={rowJobs[pkg.id]}
                      actions={
                        <>
                          <StatusPill tone="ok">Installed</StatusPill>
                          <button
                            type="button"
                            className="sm"
                            onClick={() => void onOpenFolder(pkg.install_path)}
                          >
                            Open folder
                          </button>
                          <button
                            type="button"
                            className="sm danger"
                            onClick={() =>
                              onRequestRemovePackage(pkg.id, pkg.name)
                            }
                          >
                            Remove
                          </button>
                        </>
                      }
                    />
                  );
                })
              )}
            </div>
          </>
        )}

        {showNativePlugins && (
          <NativePluginsSection
            state={nativePluginsState}
            onRefresh={onRefreshNativePlugins}
            activePluginOperations={activePluginOperations}
            lastPluginOutcomes={lastPluginOutcomes}
            rowJobs={rowJobs}
            onInstallPlugin={onInstallPlugin}
            onUpdatePlugin={onUpdatePlugin}
            onRequestRollbackPlugin={onRequestRollbackPlugin}
            onRequestRemovePlugin={onRequestRemovePlugin}
            onCancelPluginOperation={onCancelPluginOperation}
            onCleanupStaging={onCleanupPluginStaging}
          />
        )}

        {showModels && (
          <ModelManagementSection
            catalog={modelCatalog}
            dirInfo={modelDirInfo}
            scanReport={modelScanReport}
            interruptedStaging={modelInterruptedStaging}
            activeOperations={activeModelOperations}
            lastOutcomes={lastModelOutcomes}
            rowJobs={rowJobs}
            loadingCatalog={loadingModelCatalog}
            loadingScan={loadingModelScan}
            errorBanner={modelErrorBanner}
            selectedPythonEnv={selectedPythonEnv}
            pythonPackagesOverview={pythonPackagesOverview}
            onRefreshModels={onRefreshModels}
            onInspectModel={onInspectModel}
            onDownloadModel={onDownloadModel}
            onCancelModelOperation={onCancelModelOperation}
            onRefreshOperationStatus={onRefreshModelOperationStatus}
            onRequestDeleteModel={onRequestDeleteModel}
            onRequestCleanupStaging={onRequestCleanupModelStaging}
            onOpenFolder={onOpenFolder}
          />
        )}

        {showCaches && (
          <>
            <div className="sect-head">
              <h2>Cache &amp; Model Directories</h2>
              <div className="right">
                <button
                  type="button"
                  className="link-btn"
                  onClick={() => onNavigate("settings")}
                >
                  Change STT models folder
                </button>
              </div>
            </div>

            <div className="card flush">
              {caches.length === 0 ? (
                <div className="empty">No cache directories inspected yet.</div>
              ) : (
                caches.map((cache) => (
                  <ItemRow
                    key={cache.id}
                    mark={cache.id.slice(0, 2).toUpperCase()}
                    title={cache.label}
                    meta={cache.path}
                    note={
                      cache.exists
                        ? `${cache.file_count}${cache.truncated ? "+" : ""} file(s) · ${formatBytes(cache.total_bytes)}${
                            cache.sample_files.length > 0
                              ? ` · e.g. ${cache.sample_files.join(", ")}`
                              : ""
                          }`
                        : "Directory does not exist on disk yet."
                    }
                    noteTone={cache.exists ? "ok" : "default"}
                    actions={
                      <>
                        <StatusPill tone={cache.exists ? "ok" : "neutral"}>
                          {cache.exists ? "Present" : "Not created"}
                        </StatusPill>
                        {!cache.exists && cache.creatable && (
                          <button
                            type="button"
                            className="sm"
                            onClick={() => void onEnsureCacheFolder(cache.id)}
                          >
                            Create folder
                          </button>
                        )}
                        {cache.exists && (
                          <button
                            type="button"
                            className="sm"
                            onClick={() => void onOpenFolder(cache.path)}
                          >
                            Open folder
                          </button>
                        )}
                      </>
                    }
                  />
                ))
              )}
            </div>

            {filter === "models" ? (
              <div className="callout">
                Legacy cache directories above are inspected read-only and are
                never automatically migrated, moved, or deleted. Managed local AI
                models live exclusively inside application-owned{" "}
                <code>%LOCALAPPDATA%\com.independent.flexproductmanager\models</code>.
              </div>
            ) : null}
          </>
        )}

        {showCompanionApps && (
          <CompanionAppsSection
            state={companionAppsState}
            onRefresh={onRefreshCompanionApps}
            activeAppOperations={activeAppOperations}
            lastAppOutcomes={lastAppOutcomes}
            rowJobs={rowJobs}
            onInstallApp={onInstallApp}
            onUpdateApp={onUpdateApp}
            onLaunchApp={onLaunchApp}
            onRequestRollbackApp={onRequestRollbackApp}
            onRequestRemoveApp={onRequestRemoveApp}
            onCancelAppOperation={onCancelAppOperation}
            onCleanupStaging={onCleanupAppStaging}
          />
        )}

        {filter === "apps" && (
          <div className="callout">
            External companion application downloads are not configured in this
            clean-room local build. Use Local Packages to manage self-hosted <code>.zip</code>{" "}
            bundles.
          </div>
        )}

        {showHelperBinaries && (
          <HelperBinariesSection
            state={helperBinariesState}
            onRefresh={onRefreshHelperBinaries}
            activeHelperOperations={activeHelperOperations}
            lastHelperOutcomes={lastHelperOutcomes}
            rowJobs={rowJobs}
            onInstallHelper={onInstallHelper}
            onImportLocalHelper={onImportLocalHelper}
            onUpdateHelper={onUpdateHelper}
            onRequestRollbackHelper={onRequestRollbackHelper}
            onRequestRemoveHelper={onRequestRemoveHelper}
            onCancelHelperOperation={onCancelHelperOperation}
          />
        )}

        {showSttEngines && mediaReadinessState && (
          <MediaSubtitleWorkflowSection
            readiness={mediaReadinessState.report}
            loadingReadiness={mediaReadinessState.loading}
            readinessError={mediaReadinessState.error}
            extractionJob={
              activeMediaExtractOperationId
                ? rowJobs[activeMediaExtractOperationId] ?? rowJobs["media-extract"]
                : rowJobs["media-extract"]
            }
            activeExtractOperationId={activeMediaExtractOperationId}
            onRefreshReadiness={onRefreshMediaReadiness}
            onPickVideoFile={onPickVideoFile}
            onInspectVideoFile={onInspectVideoFile}
            onPickOutputDir={onPickMediaOutputDir}
            onExtractAudio={onExtractAudioFromVideo}
            onCancelExtraction={onCancelMediaOperation}
            onTranscribeAudio={onTranscribeExtractedAudio}
            onExportSubtitles={onExportSubtitlesFile}
            onOpenFolder={onOpenFolder}
            onToast={onToast}
          />
        )}

        {showSttEngines && (
          <SttEnginesSection
            state={sttEnginesState}
            onRefresh={onRefreshSttEngines}
            provisioningState={sttProvisioningState}
            activeSttOperations={activeSttOperations}
            lastSttOutcomes={lastSttOutcomes}
            rowJobs={rowJobs}
            onRefreshProvisioning={onRefreshSttProvisioning}
            onInspectEngineStatus={onInspectSttEngineStatus}
            onProvisionEngine={onProvisionSttEngine}
            onPrefetchEngine={onPrefetchSttEngine}
            onRequestRepairEngine={onRequestRepairSttEngine}
            onRequestRemoveEngine={onRequestRemoveSttEngine}
            onCancelSttOperation={onCancelSttOperation}
          />
        )}

        {showRuntimes && (
          <>
            <div className="sect-head">
              <h2>Python &amp; Companion Runtimes</h2>
              <div className="right">
                <button
                  type="button"
                  className="link-btn"
                  onClick={() => onNavigate("fix")}
                >
                  Open Fix Diagnostics →
                </button>
              </div>
            </div>
            <PythonRuntimesSection
              discovery={pythonDiscovery}
              environments={pythonEnvironments}
              selectedEnvId={selectedPythonEnvId}
              packagesOverview={pythonPackagesOverview}
              lastPackageResult={lastPackageResult}
              loadingDiscovery={loadingPythonDiscovery}
              loadingEnvironments={loadingPythonEnvironments}
              loadingPackages={loadingPythonPackages}
              activeOperationId={activePythonOperationId}
              activeOperationEnvId={activePythonOperationEnvId}
              busyEnvironmentAction={busyPythonEnvironmentAction}
              errorBanner={pythonErrorBanner}
              rowJobs={rowJobs}
              onRefreshInterpreters={onRefreshPythonInterpreters}
              onSelectInterpreter={onSelectPythonInterpreter}
              onClearSelectedInterpreter={onClearSelectedPythonInterpreter}
              onInspectInterpreterDetails={onInspectPythonInterpreterDetails}
              onRefreshEnvironments={onRefreshPythonEnvironments}
              onSelectEnvironment={onSelectPythonEnv}
              onCreateEnvironment={onCreatePythonEnvironment}
              onInspectEnvironment={onInspectPythonEnvironment}
              onVerifyPackages={onVerifyPythonPackages}
              onRequestRepairEnvironment={onRequestRepairPythonEnvironment}
              onRequestRemoveEnvironment={onRequestRemovePythonEnvironment}
              onInstallModule={onInstallPythonModule}
              onUninstallModule={onUninstallPythonModule}
              onInstallGroup={onInstallPythonGroup}
              onCancelPackageOperation={onCancelPythonPackageOperation}
            />
          </>
        )}
      </div>
    </section>
  );
};

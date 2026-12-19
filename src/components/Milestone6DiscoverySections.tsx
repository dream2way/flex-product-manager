import React from "react";
import { ItemRow } from "./ItemRow";
import { ProgressBar } from "./ProgressBar";
import { StatusPill, TagBadge } from "./StatusPill";
import type {
  BusyJob,
  CompanionAppDiscoveryStatus,
  CompanionAppOutcomeRecord,
  CompanionAppsScanReport,
  HelperBinariesScanReport,
  HelperBinaryDiscoveryStatus,
  HelperOutcomeRecord,
  NativePluginDiscoveryStatus,
  NativePluginOutcomeRecord,
  NativePluginsScanReport,
  SttDiscoveryReport,
  SttEngineProvisioningStatus,
  SttOperationStatusView,
  SttProvisioningInventoryReport,
} from "../types/app";
import {
  authenticityStatusLabel,
  companionAppStateBadge,
  formatDiscoveryBytes,
  helperBinaryStateBadge,
  isBrowserPreviewPath,
  nativePluginStateBadge,
  provenanceLabel,
  SCAN_FAILED_LABEL,
  sttDepVerificationBadge,
  sttEngineStateBadge,
  sttEnvIntegrityBadge,
  sttGatedAccessBadge,
  sttModelDownloadBadge,
  sttModelIntegrityBadge,
  sttPackageInstallBadge,
} from "../utils/milestone6Ui";

export interface Milestone6SubsystemState<T> {
  report: T | null;
  loading: boolean;
  error: string | null;
}

interface SectionHeaderProps {
  title: string;
  countLabel: string;
  loading: boolean;
  error: string | null;
  isBrowserPreview: boolean;
  onRefresh: () => void;
}

const DiscoverySectionHeader: React.FC<SectionHeaderProps> = ({
  title,
  countLabel,
  loading,
  error,
  isBrowserPreview,
  onRefresh,
}) => {
  const buttonText = loading ? "Scanning…" : error ? "Retry Scan" : "Refresh";
  return (
    <div className="sect-head">
      <h2>{title}</h2>
      <div className="right" style={{ display: "flex", gap: 8, alignItems: "center" }}>
        <TagBadge>{countLabel}</TagBadge>
        {isBrowserPreview && <TagBadge tone="evidence">Browser Preview</TagBadge>}
        {error && <StatusPill tone="bad">{SCAN_FAILED_LABEL}</StatusPill>}
        {loading && <StatusPill tone="accent">Scanning…</StatusPill>}
        <button
          type="button"
          className="sm"
          disabled={loading}
          aria-label={`${buttonText} ${title}`}
          onClick={onRefresh}
        >
          {buttonText}
        </button>
      </div>
    </div>
  );
};

const ScanErrorCallout: React.FC<{
  sectionTitle: string;
  error: string;
  loading: boolean;
  onRetry: () => void;
}> = ({ sectionTitle, error, loading, onRetry }) => (
  <div
    className="callout"
    role="alert"
    style={{
      borderColor: "color-mix(in srgb, var(--bad) 55%, var(--line))",
      color: "var(--bad)",
      marginBottom: 10,
      display: "flex",
      justifyContent: "space-between",
      alignItems: "center",
      gap: 12,
    }}
  >
    <div>
      <strong>{SCAN_FAILED_LABEL}:</strong> {error}
    </div>
    <button
      type="button"
      className="sm"
      disabled={loading}
      aria-label={`Retry ${sectionTitle} scan`}
      onClick={onRetry}
    >
      {loading ? "Scanning…" : "Retry"}
    </button>
  </div>
);

const ScanWarningsCallout: React.FC<{ warnings: string[] }> = ({ warnings }) => {
  if (warnings.length === 0) return null;
  return (
    <div className="callout" style={{ marginBottom: 10 }}>
      <strong>Scanner Notices:</strong>
      {warnings.map((w, idx) => (
        <div key={`${idx}-${w.slice(0, 24)}`}>{w}</div>
      ))}
    </div>
  );
};

interface NativePluginsSectionProps {
  state: Milestone6SubsystemState<NativePluginsScanReport>;
  onRefresh: () => Promise<void>;
  activePluginOperations?: Record<string, string>;
  lastPluginOutcomes?: Record<string, NativePluginOutcomeRecord>;
  rowJobs?: Record<string, BusyJob>;
  onInstallPlugin?: (pluginId: string) => Promise<void>;
  onUpdatePlugin?: (pluginId: string) => Promise<void>;
  onRequestRollbackPlugin?: (plugin: NativePluginDiscoveryStatus) => void;
  onRequestRemovePlugin?: (plugin: NativePluginDiscoveryStatus) => void;
  onCancelPluginOperation?: (operationId: string) => Promise<void>;
  onCleanupStaging?: () => Promise<void>;
}

export const NativePluginsSection: React.FC<NativePluginsSectionProps> = ({
  state,
  onRefresh,
  activePluginOperations,
  lastPluginOutcomes = {},
  rowJobs = {},
  onInstallPlugin,
  onUpdatePlugin,
  onRequestRollbackPlugin,
  onRequestRemovePlugin,
  onCancelPluginOperation,
  onCleanupStaging,
}) => {
  const { report, loading, error } = state;
  const entries = report?.catalog_entries ?? [];
  const preview = isBrowserPreviewPath(report?.target_dir);
  const managementEnabled = Boolean(
    activePluginOperations ||
      onInstallPlugin ||
      onUpdatePlugin ||
      onRequestRollbackPlugin ||
      onRequestRemovePlugin ||
      onCancelPluginOperation ||
      onCleanupStaging
  );
  const policy = report?.acquisition_policy;

  return (
    <div data-testid="m6-native-plugins-section">
      <DiscoverySectionHeader
        title="Adobe Native Plug-ins"
        countLabel={`${entries.length} catalog`}
        loading={loading}
        error={error}
        isBrowserPreview={preview}
        onRefresh={() => void onRefresh()}
      />

      {error && (
        <ScanErrorCallout
          sectionTitle="Adobe Native Plug-ins"
          error={error}
          loading={loading}
          onRetry={() => void onRefresh()}
        />
      )}

      {report && <ScanWarningsCallout warnings={report.scan_warnings} />}

      {report && (
        <div className="callout" style={{ marginBottom: 10 }}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
            <div>
              Target directory: <code>{report.target_dir}</code> ·{" "}
              {report.directory_exists
                ? `Directory present (${report.entries_examined} entries examined${
                    report.truncated ? ", truncated at safety bound" : ""
                  }${
                    report.skipped_reparse_entries > 0
                      ? `, ${report.skipped_reparse_entries} reparse skipped`
                      : ""
                  })`
                : "MediaCore directory not present on disk (read-only check; not created)"}
              {managementEnabled && report.target_writable !== undefined && (
                <> · {report.target_writable ? "Writable" : "Read-only (grant access in Permissions)"}</>
              )}
            </div>
            {managementEnabled && onCleanupStaging && (
              <button
                type="button"
                className="sm"
                disabled={preview || loading || Object.keys(activePluginOperations ?? {}).length > 0}
                aria-label="Clean Native Plug-in Staging"
                onClick={() => void onCleanupStaging()}
              >
                Clean Staging
              </button>
            )}
          </div>
          {managementEnabled && policy && !policy.production_downloads_enabled && (
            <div style={{ marginTop: 4, color: "var(--warn)" }}>
              <strong>Downloads Blocked:</strong> {policy.reason}
            </div>
          )}
        </div>
      )}

      {report && report.unmanaged_aex_artifacts.length > 0 && (
        <div className="callout" style={{ marginBottom: 10 }}>
          <strong>
            Unmanaged .aex Files Detected ({report.unmanaged_aex_artifacts.length}):
          </strong>{" "}
          {report.unmanaged_aex_artifacts
            .map(
              (art) =>
                `${art.filename} (${formatDiscoveryBytes(art.size_bytes)}, ${authenticityStatusLabel(
                  art.authenticity_status,
                  false
                )})`
            )
            .join("; ")}
        </div>
      )}

      <div className="card flush">
        {loading && !report ? (
          <div className="empty">Scanning Adobe MediaCore Flex Plugins…</div>
        ) : entries.length === 0 ? (
          <div className="empty">
            No Adobe Native Plug-in catalog entries loaded yet.
          </div>
        ) : (
          entries.map((entry) => {
            const badge = nativePluginStateBadge(entry.install_state);
            const authLabel = authenticityStatusLabel(
              entry.authenticity_status,
              entry.publisher_authenticity_verified
            );
            const activeOpId = activePluginOperations?.[entry.plugin_id] ?? null;
            const liveJob = activeOpId
              ? rowJobs[activeOpId] ?? rowJobs[entry.plugin_id]
              : rowJobs[entry.plugin_id];
            const lastOutcome = lastPluginOutcomes[entry.plugin_id];
            const installedVer = entry.installed_version ?? entry.detected_version;
            const installedVerLabel = installedVer
              ? `Installed: v${installedVer}`
              : entry.installed
              ? "Installed: version unknown"
              : "Installed: none";
            const latestVerLabel = entry.latest_verified_version
              ? `Latest verified: v${entry.latest_verified_version}`
              : "Latest verified: Pending signed manifest";

            const metaParts = [
              `ID: ${entry.plugin_id}`,
              entry.aex_filename ? `File: ${entry.aex_filename}` : "Suite entry",
              managementEnabled
                ? installedVerLabel
                : entry.detected_version
                ? `v${entry.detected_version}`
                : "Version unknown",
              managementEnabled ? latestVerLabel : null,
              entry.size_bytes !== null
                ? formatDiscoveryBytes(entry.size_bytes)
                : null,
            ].filter(Boolean);

            const noteParts = [
              authLabel,
              provenanceLabel(entry.provenance),
              entry.install_path ? `Path: ${entry.install_path}` : null,
              entry.sha256 ? `SHA-256: ${entry.sha256.slice(0, 16)}…` : null,
              entry.diagnostic_note,
              managementEnabled && lastOutcome
                ? `Last run (${lastOutcome.status}): ${lastOutcome.message}`
                : null,
            ].filter(Boolean);

            const installAllowed =
              entry.install_allowed ??
              Boolean(
                policy?.production_downloads_enabled &&
                  report?.target_writable !== false &&
                  entry.aex_filename !== null
              );
            const updateAllowed =
              entry.update_allowed ??
              Boolean(
                entry.update_available &&
                  policy?.production_downloads_enabled &&
                  report?.target_writable !== false
              );
            const removeAllowed = entry.remove_allowed ?? false;
            const isBusy = Boolean(activeOpId);

            return (
              <div
                key={entry.plugin_id}
                data-testid={`plugin-card-${entry.plugin_id}`}
              >
                <ItemRow
                  mark="AE"
                  markTone={entry.installed ? "flex" : "default"}
                  title={
                    <>
                      {entry.display_name}
                      <TagBadge>{entry.install_kind}</TagBadge>
                      {entry.requires_license_key && (
                        <TagBadge tone="accent">Requires key</TagBadge>
                      )}
                      {entry.install_state === "rejected_reparse_point" && (
                        <TagBadge tone="evidence">Reparse Point Rejected</TagBadge>
                      )}
                      {managementEnabled && entry.update_available && (
                        <StatusPill tone="accent">Update Available</StatusPill>
                      )}
                      {managementEnabled &&
                        !entry.installed &&
                        !installAllowed &&
                        entry.blocked_reason && (
                          <StatusPill tone="warn">Blocked</StatusPill>
                        )}
                    </>
                  }
                  meta={metaParts.join(" · ")}
                  note={
                    managementEnabled && liveJob && !liveJob.done ? (
                      <>
                        <div>{noteParts.join(" · ")}</div>
                        <div style={{ marginTop: 6 }} role="status" aria-live="polite">
                          <ProgressBar job={liveJob} />
                        </div>
                      </>
                    ) : (
                      noteParts.join(" · ")
                    )
                  }
                  noteTone={
                    entry.install_state === "installed_invalid_binary" ||
                    entry.install_state === "rejected_reparse_point"
                      ? "bad"
                      : entry.install_state === "installed_verified"
                      ? "ok"
                      : entry.installed
                      ? "warn"
                      : "default"
                  }
                  actions={
                    managementEnabled ? (
                      <div style={{ display: "flex", flexWrap: "wrap", gap: 6, alignItems: "center" }}>
                        <StatusPill tone={badge.tone}>{badge.label}</StatusPill>
                        {!entry.installed && onInstallPlugin && (
                          <button
                            type="button"
                            className="sm primary"
                            disabled={preview || isBusy || !installAllowed}
                            title={
                              !installAllowed
                                ? entry.blocked_reason ??
                                  "Blocked: signed release manifests or MediaCore permissions pending."
                                : `Install ${entry.display_name}`
                            }
                            aria-label={`Install ${entry.display_name}`}
                            onClick={() => void onInstallPlugin(entry.plugin_id)}
                          >
                            Install
                          </button>
                        )}
                        {entry.installed &&
                          entry.update_available &&
                          onUpdatePlugin && (
                            <button
                              type="button"
                              className="sm primary"
                              disabled={preview || isBusy || !updateAllowed}
                              title={
                                !updateAllowed
                                  ? entry.blocked_reason ??
                                    "Update blocked pending verified release."
                                  : `Update ${entry.display_name}`
                              }
                              aria-label={`Update ${entry.display_name}`}
                              onClick={() => void onUpdatePlugin(entry.plugin_id)}
                            >
                              Update
                            </button>
                          )}
                        {entry.rollback_available && onRequestRollbackPlugin && (
                          <button
                            type="button"
                            className="sm"
                            disabled={preview || isBusy || report?.target_writable === false}
                            aria-label={`Rollback ${entry.display_name}`}
                            onClick={() => onRequestRollbackPlugin(entry)}
                          >
                            Rollback
                          </button>
                        )}
                        {removeAllowed && onRequestRemovePlugin && (
                          <button
                            type="button"
                            className="sm danger"
                            disabled={preview || isBusy}
                            aria-label={`Remove ${entry.display_name}`}
                            onClick={() => onRequestRemovePlugin(entry)}
                          >
                            Remove
                          </button>
                        )}
                        {activeOpId && onCancelPluginOperation && (
                          <button
                            type="button"
                            className="sm"
                            aria-label={`Cancel ${entry.display_name}`}
                            onClick={() => void onCancelPluginOperation(activeOpId)}
                          >
                            Cancel
                          </button>
                        )}
                      </div>
                    ) : (
                      <>
                        <StatusPill tone={badge.tone}>{badge.label}</StatusPill>
                      </>
                    )
                  }
                />
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};

interface CompanionAppsSectionProps {
  state: Milestone6SubsystemState<CompanionAppsScanReport>;
  onRefresh: () => Promise<void>;
  activeAppOperations?: Record<string, string>;
  lastAppOutcomes?: Record<string, CompanionAppOutcomeRecord>;
  rowJobs?: Record<string, BusyJob>;
  onInstallApp?: (appId: string) => Promise<void>;
  onUpdateApp?: (appId: string) => Promise<void>;
  onLaunchApp?: (app: CompanionAppDiscoveryStatus) => Promise<void>;
  onRequestRollbackApp?: (app: CompanionAppDiscoveryStatus) => void;
  onRequestRemoveApp?: (app: CompanionAppDiscoveryStatus) => void;
  onCancelAppOperation?: (operationId: string) => Promise<void>;
  onCleanupStaging?: () => Promise<void>;
}

export const CompanionAppsSection: React.FC<CompanionAppsSectionProps> = ({
  state,
  onRefresh,
  activeAppOperations,
  lastAppOutcomes = {},
  rowJobs = {},
  onInstallApp,
  onUpdateApp,
  onLaunchApp,
  onRequestRollbackApp,
  onRequestRemoveApp,
  onCancelAppOperation,
  onCleanupStaging,
}) => {
  const { report, loading, error } = state;
  const apps = report?.apps ?? [];
  const preview = isBrowserPreviewPath(report?.scanned_roots?.[0]);
  const managementEnabled = Boolean(
    activeAppOperations ||
      onInstallApp ||
      onUpdateApp ||
      onLaunchApp ||
      onRequestRollbackApp ||
      onRequestRemoveApp ||
      onCancelAppOperation ||
      onCleanupStaging
  );
  const policy = report?.acquisition_policy;

  return (
    <div data-testid="m6-companion-apps-section">
      <DiscoverySectionHeader
        title="Companion Flex Apps"
        countLabel={`${apps.length} catalog`}
        loading={loading}
        error={error}
        isBrowserPreview={preview}
        onRefresh={() => void onRefresh()}
      />

      {error && (
        <ScanErrorCallout
          sectionTitle="Companion Flex Apps"
          error={error}
          loading={loading}
          onRetry={() => void onRefresh()}
        />
      )}

      {report && <ScanWarningsCallout warnings={report.scan_warnings} />}

      {report && (
        <div className="callout" style={{ marginBottom: 10 }}>
          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
            <div>
              Scanned roots:{" "}
              <code>
                {report.scanned_roots.length > 0
                  ? report.scanned_roots.join("; ")
                  : "None configured"}
              </code>{" "}
              · {report.entries_examined} entries examined
              {report.truncated ? " (bounded limit reached)" : ""}
              {managementEnabled && report.managed_apps_root ? (
                <> · Managed root: <code>{report.managed_apps_root}</code></>
              ) : null}
            </div>
            {managementEnabled && onCleanupStaging && (
              <button
                type="button"
                className="sm"
                disabled={preview || loading || Object.keys(activeAppOperations ?? {}).length > 0}
                aria-label="Clean Companion App Staging"
                onClick={() => void onCleanupStaging()}
              >
                Clean Staging
              </button>
            )}
          </div>
          {managementEnabled && policy && !policy.production_downloads_enabled && (
            <div style={{ marginTop: 4, color: "var(--warn)" }}>
              <strong>Downloads Blocked:</strong> {policy.reason}
            </div>
          )}
        </div>
      )}

      <div className="card flush">
        {loading && !report ? (
          <div className="empty">Scanning Companion Flex Apps…</div>
        ) : apps.length === 0 ? (
          <div className="empty">
            No Companion Flex App catalog entries loaded yet.
          </div>
        ) : (
          apps.map((app) => {
            const badge = companionAppStateBadge(app.install_state);
            const authLabel = app.macos_only
              ? "macOS only (not installable on Windows)"
              : authenticityStatusLabel(
                  app.authenticity_status,
                  app.publisher_authenticity_verified
                );
            const activeOpId = activeAppOperations?.[app.app_id] ?? null;
            const liveJob = activeOpId
              ? rowJobs[activeOpId] ?? rowJobs[app.app_id]
              : rowJobs[app.app_id];
            const lastOutcome = lastAppOutcomes[app.app_id];
            const installedVer = app.installed_version ?? app.detected_version;
            const installedVerLabel = installedVer
              ? `Installed: v${installedVer}`
              : app.installed
              ? "Installed: version unknown"
              : "Installed: none";
            const latestVerLabel = app.macos_only
              ? "macOS only"
              : app.latest_verified_version
              ? `Latest verified: v${app.latest_verified_version}`
              : "Latest verified: Pending signed manifest";

            const metaParts = [
              `ID: ${app.app_id}`,
              app.expected_windows_executable
                ? `Exe: ${app.expected_windows_executable}`
                : "No Windows executable",
              managementEnabled
                ? app.macos_only
                  ? "Platform: macOS only"
                  : installedVerLabel
                : app.detected_version
                ? `v${app.detected_version}`
                : null,
              managementEnabled && !app.macos_only ? latestVerLabel : null,
              app.size_bytes !== null
                ? formatDiscoveryBytes(app.size_bytes)
                : null,
            ].filter(Boolean);

            const noteParts = [
              authLabel,
              provenanceLabel(app.provenance),
              app.install_path ? `Path: ${app.install_path}` : null,
              app.sha256 ? `SHA-256: ${app.sha256.slice(0, 16)}…` : null,
              app.diagnostic_note,
              managementEnabled && lastOutcome
                ? `Last run (${lastOutcome.status}): ${lastOutcome.message}`
                : null,
            ].filter(Boolean);

            const installAllowed =
              app.install_allowed ??
              Boolean(!app.macos_only && policy?.production_downloads_enabled);
            const updateAllowed =
              app.update_allowed ??
              Boolean(
                !app.macos_only &&
                  app.update_available &&
                  policy?.production_downloads_enabled
              );
            const launchAllowed = app.launch_allowed ?? false;
            const removeAllowed = app.remove_allowed ?? false;
            const isBusy = Boolean(activeOpId);

            return (
              <div
                key={app.app_id}
                data-testid={`companion-app-card-${app.app_id}`}
              >
                <ItemRow
                  mark="FX"
                  markTone={app.installed ? "flex" : "default"}
                  title={
                    <>
                      {app.display_name}
                      {app.macos_only && (
                        <TagBadge tone="evidence">macOS Only</TagBadge>
                      )}
                      {managementEnabled && app.update_available && (
                        <StatusPill tone="accent">Update Available</StatusPill>
                      )}
                      {managementEnabled &&
                        !app.macos_only &&
                        !app.installed &&
                        !installAllowed &&
                        app.blocked_reason && (
                          <StatusPill tone="warn">Blocked</StatusPill>
                        )}
                    </>
                  }
                  meta={metaParts.join(" · ")}
                  note={
                    managementEnabled && liveJob && !liveJob.done ? (
                      <>
                        <div>{noteParts.join(" · ")}</div>
                        <div style={{ marginTop: 6 }} role="status" aria-live="polite">
                          <ProgressBar job={liveJob} />
                        </div>
                      </>
                    ) : (
                      noteParts.join(" · ")
                    )
                  }
                  noteTone={
                    app.install_state === "installed_invalid_binary"
                      ? "bad"
                      : app.install_state === "installed_verified"
                      ? "ok"
                      : app.installed
                      ? "warn"
                      : "default"
                  }
                  actions={
                    managementEnabled ? (
                      <div style={{ display: "flex", flexWrap: "wrap", gap: 6, alignItems: "center" }}>
                        <StatusPill tone={badge.tone}>{badge.label}</StatusPill>
                        {!app.macos_only && launchAllowed && onLaunchApp && (
                          <button
                            type="button"
                            className="sm"
                            disabled={preview || isBusy}
                            aria-label={`Launch ${app.display_name}`}
                            onClick={() => void onLaunchApp(app)}
                          >
                            Launch
                          </button>
                        )}
                        {!app.macos_only && !app.installed && onInstallApp && (
                          <button
                            type="button"
                            className="sm primary"
                            disabled={preview || isBusy || !installAllowed}
                            title={
                              !installAllowed
                                ? app.blocked_reason ??
                                  "Blocked: signed release manifests not configured."
                                : `Install ${app.display_name}`
                            }
                            aria-label={`Install ${app.display_name}`}
                            onClick={() => void onInstallApp(app.app_id)}
                          >
                            Install
                          </button>
                        )}
                        {!app.macos_only &&
                          app.installed &&
                          app.update_available &&
                          onUpdateApp && (
                            <button
                              type="button"
                              className="sm primary"
                              disabled={preview || isBusy || !updateAllowed}
                              title={
                                !updateAllowed
                                  ? app.blocked_reason ??
                                    "Update blocked pending verified release."
                                  : `Update ${app.display_name}`
                              }
                              aria-label={`Update ${app.display_name}`}
                              onClick={() => void onUpdateApp(app.app_id)}
                            >
                              Update
                            </button>
                          )}
                        {!app.macos_only &&
                          app.rollback_available &&
                          onRequestRollbackApp && (
                            <button
                              type="button"
                              className="sm"
                              disabled={preview || isBusy}
                              aria-label={`Rollback ${app.display_name}`}
                              onClick={() => onRequestRollbackApp(app)}
                            >
                              Rollback
                            </button>
                          )}
                        {!app.macos_only && removeAllowed && onRequestRemoveApp && (
                          <button
                            type="button"
                            className="sm danger"
                            disabled={preview || isBusy}
                            aria-label={`Remove ${app.display_name}`}
                            onClick={() => onRequestRemoveApp(app)}
                          >
                            Remove
                          </button>
                        )}
                        {activeOpId && onCancelAppOperation && (
                          <button
                            type="button"
                            className="sm"
                            aria-label={`Cancel ${app.display_name}`}
                            onClick={() => void onCancelAppOperation(activeOpId)}
                          >
                            Cancel
                          </button>
                        )}
                      </div>
                    ) : (
                      <StatusPill tone={badge.tone}>{badge.label}</StatusPill>
                    )
                  }
                />
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};

interface HelperBinariesSectionProps {
  state: Milestone6SubsystemState<HelperBinariesScanReport>;
  onRefresh: () => Promise<void>;
  activeHelperOperations?: Record<string, string>;
  lastHelperOutcomes?: Record<string, HelperOutcomeRecord>;
  rowJobs?: Record<string, BusyJob>;
  onInstallHelper?: (helperId: string) => Promise<void>;
  onImportLocalHelper?: (helper: HelperBinaryDiscoveryStatus) => Promise<void>;
  onUpdateHelper?: (helperId: string) => Promise<void>;
  onRequestRollbackHelper?: (helper: HelperBinaryDiscoveryStatus) => void;
  onRequestRemoveHelper?: (helper: HelperBinaryDiscoveryStatus) => void;
  onCancelHelperOperation?: (operationId: string) => Promise<void>;
}

export const HelperBinariesSection: React.FC<HelperBinariesSectionProps> = ({
  state,
  onRefresh,
  activeHelperOperations,
  lastHelperOutcomes = {},
  rowJobs = {},
  onInstallHelper,
  onImportLocalHelper,
  onUpdateHelper,
  onRequestRollbackHelper,
  onRequestRemoveHelper,
  onCancelHelperOperation,
}) => {
  const { report, loading, error } = state;
  const helpers = report?.helpers ?? [];
  const preview = isBrowserPreviewPath(report?.tools_root);
  const managementEnabled = Boolean(
    activeHelperOperations ||
      onInstallHelper ||
      onImportLocalHelper ||
      onUpdateHelper ||
      onRequestRollbackHelper ||
      onRequestRemoveHelper ||
      onCancelHelperOperation
  );
  const policy = report?.acquisition_policy;

  return (
    <div data-testid="m6-helper-binaries-section">
      <DiscoverySectionHeader
        title="Helper Binaries"
        countLabel={`${helpers.length} catalog`}
        loading={loading}
        error={error}
        isBrowserPreview={preview}
        onRefresh={() => void onRefresh()}
      />

      {error && (
        <ScanErrorCallout
          sectionTitle="Helper Binaries"
          error={error}
          loading={loading}
          onRetry={() => void onRefresh()}
        />
      )}

      {report && <ScanWarningsCallout warnings={report.scan_warnings} />}

      {report && (
        <div className="callout" style={{ marginBottom: 10 }}>
          Managed tools root: <code>{report.tools_root}</code> ·{" "}
          {report.root_exists
            ? `Directory present (probe timeout ${report.probe_timeout_ms} ms)`
            : "Tools directory not present on disk (read-only check; not created)"}
          {managementEnabled && policy && !policy.production_downloads_enabled && (
            <div style={{ marginTop: 4, color: "var(--warn)" }}>
              <strong>Downloads Blocked:</strong> {policy.reason}
            </div>
          )}
        </div>
      )}

      <div className="card flush">
        {loading && !report ? (
          <div className="empty">Probing managed Helper Binaries…</div>
        ) : helpers.length === 0 ? (
          <div className="empty">No Helper Binary catalog entries loaded yet.</div>
        ) : (
          helpers.map((helper) => {
            const badge = helperBinaryStateBadge(helper.install_state);
            const authLabel = authenticityStatusLabel(
              helper.authenticity_status,
              helper.publisher_authenticity_verified
            );
            const activeOpId = activeHelperOperations?.[helper.helper_id] ?? null;
            const liveJob = activeOpId
              ? rowJobs[activeOpId] ?? rowJobs[helper.helper_id]
              : rowJobs[helper.helper_id];
            const lastOutcome = lastHelperOutcomes[helper.helper_id];
            const installedVerLabel = helper.installed_version
              ? `Installed: v${helper.installed_version}`
              : helper.installed
              ? "Installed: version unknown"
              : "Installed: none";
            const latestVerLabel = helper.latest_verified_version
              ? `Latest verified: v${helper.latest_verified_version}`
              : "Latest verified: Pending signed manifest";

            const metaParts = [
              `ID: ${helper.helper_id}`,
              `Exe: ${helper.executable_name}`,
              managementEnabled ? installedVerLabel : null,
              managementEnabled ? latestVerLabel : null,
              helper.detected_version_output
                ? `Probe: ${helper.detected_version_output}`
                : helper.probe_timed_out
                ? "Probe timed out"
                : null,
              helper.size_bytes !== null
                ? formatDiscoveryBytes(helper.size_bytes)
                : null,
            ].filter(Boolean);

            const noteParts = [
              authLabel,
              provenanceLabel(helper.provenance),
              helper.install_path ? `Path: ${helper.install_path}` : null,
              helper.sha256 ? `SHA-256: ${helper.sha256.slice(0, 16)}…` : null,
              helper.diagnostic_note,
              managementEnabled && lastOutcome
                ? `Last run (${lastOutcome.status}): ${lastOutcome.message}`
                : null,
            ].filter(Boolean);

            const installAllowed =
              helper.install_allowed ??
              Boolean(policy?.production_downloads_enabled);
            const updateAllowed =
              helper.update_allowed ??
              Boolean(helper.update_available && policy?.production_downloads_enabled);
            const removeAllowed = helper.remove_allowed ?? helper.installed;
            const isBusy = Boolean(activeOpId);

            return (
              <div
                key={helper.helper_id}
                data-testid={`helper-card-${helper.helper_id}`}
              >
                <ItemRow
                  mark="CLI"
                  markTone={helper.installed ? "flex" : "default"}
                  title={
                    <>
                      {helper.display_name}
                      <TagBadge>{helper.feature_relationship}</TagBadge>
                      {managementEnabled && helper.update_available && (
                        <StatusPill tone="accent">Update Available</StatusPill>
                      )}
                      {managementEnabled &&
                        !helper.installed &&
                        !installAllowed &&
                        helper.blocked_reason && (
                          <StatusPill tone="warn">Blocked</StatusPill>
                        )}
                    </>
                  }
                  meta={metaParts.join(" · ")}
                  note={
                    managementEnabled && liveJob && !liveJob.done ? (
                      <>
                        <div>{noteParts.join(" · ")}</div>
                        <div style={{ marginTop: 6 }} role="status" aria-live="polite">
                          <ProgressBar job={liveJob} />
                        </div>
                      </>
                    ) : (
                      noteParts.join(" · ")
                    )
                  }
                  noteTone={
                    helper.install_state === "installed_invalid_binary" ||
                    helper.install_state === "probe_timed_out"
                      ? "bad"
                      : helper.install_state === "installed_verified"
                      ? "ok"
                      : helper.installed
                      ? "warn"
                      : "default"
                  }
                  actions={
                    managementEnabled ? (
                      <div style={{ display: "flex", flexWrap: "wrap", gap: 6, alignItems: "center" }}>
                        <StatusPill tone={badge.tone}>{badge.label}</StatusPill>
                        {!helper.installed && onInstallHelper && (
                          <button
                            type="button"
                            className="sm primary"
                            disabled={preview || isBusy || !installAllowed}
                            title={
                              !installAllowed
                                ? helper.blocked_reason ??
                                  "Blocked: signed release manifests not configured."
                                : `Install ${helper.display_name}`
                            }
                            aria-label={`Install ${helper.display_name}`}
                            onClick={() => void onInstallHelper(helper.helper_id)}
                          >
                            Install
                          </button>
                        )}
                        {!helper.installed && onImportLocalHelper && (
                          <button
                            type="button"
                            className="sm"
                            disabled={preview || isBusy}
                            title={
                              policy && !policy.trusted_manifest_public_key_configured
                                ? "Verified import requires signed FPM-MANIFEST-V1 manifest and trusted ECDSA P-256 verification key"
                                : `Import verified local package for ${helper.display_name}`
                            }
                            aria-label={`Import Signed Package ${helper.display_name}`}
                            onClick={() => void onImportLocalHelper(helper)}
                          >
                            Import Signed Package…
                          </button>
                        )}
                        {helper.installed &&
                          helper.update_available &&
                          onUpdateHelper && (
                            <button
                              type="button"
                              className="sm primary"
                              disabled={preview || isBusy || !updateAllowed}
                              title={
                                !updateAllowed
                                  ? helper.blocked_reason ??
                                    "Update blocked pending verified release."
                                  : `Update ${helper.display_name}`
                              }
                              aria-label={`Update ${helper.display_name}`}
                              onClick={() => void onUpdateHelper(helper.helper_id)}
                            >
                              Update
                            </button>
                          )}
                        {helper.rollback_available && onRequestRollbackHelper && (
                          <button
                            type="button"
                            className="sm"
                            disabled={preview || isBusy}
                            aria-label={`Rollback ${helper.display_name}`}
                            onClick={() => onRequestRollbackHelper(helper)}
                          >
                            Rollback
                          </button>
                        )}
                        {removeAllowed && onRequestRemoveHelper && (
                          <button
                            type="button"
                            className="sm danger"
                            disabled={preview || isBusy}
                            aria-label={`Remove ${helper.display_name}`}
                            onClick={() => onRequestRemoveHelper(helper)}
                          >
                            Remove
                          </button>
                        )}
                        {activeOpId && onCancelHelperOperation && (
                          <button
                            type="button"
                            className="sm"
                            aria-label={`Cancel ${helper.display_name} operation`}
                            onClick={() => void onCancelHelperOperation(activeOpId)}
                          >
                            Cancel
                          </button>
                        )}
                      </div>
                    ) : (
                      <StatusPill tone={badge.tone}>{badge.label}</StatusPill>
                    )
                  }
                />
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};

export interface SttOutcomeRecord {
  operationId: string;
  engineId: string;
  status: "completed" | "blocked" | "cancelled" | "failed";
  message: string;
}

interface SttEnginesSectionProps {
  state: Milestone6SubsystemState<SttDiscoveryReport>;
  onRefresh: () => Promise<void>;
  provisioningState?: Milestone6SubsystemState<SttProvisioningInventoryReport>;
  activeSttOperations?: Record<string, SttOperationStatusView>;
  lastSttOutcomes?: Record<string, SttOutcomeRecord>;
  rowJobs?: Record<string, BusyJob>;
  onRefreshProvisioning?: () => Promise<void>;
  onInspectEngineStatus?: (engineId: string) => Promise<void>;
  onProvisionEngine?: (engineId: string) => Promise<void>;
  onPrefetchEngine?: (engineId: string) => Promise<void>;
  onRequestRepairEngine?: (engine: SttEngineProvisioningStatus) => void;
  onRequestRemoveEngine?: (engine: SttEngineProvisioningStatus) => void;
  onCancelSttOperation?: (operationId: string) => Promise<void>;
}

export const SttEnginesSection: React.FC<SttEnginesSectionProps> = ({
  state,
  onRefresh,
  provisioningState,
  activeSttOperations = {},
  lastSttOutcomes = {},
  rowJobs = {},
  onRefreshProvisioning,
  onInspectEngineStatus,
  onProvisionEngine,
  onPrefetchEngine,
  onRequestRepairEngine,
  onRequestRemoveEngine,
  onCancelSttOperation,
}) => {
  const { report, loading, error } = state;
  const engines = report?.engines ?? [];
  const provReport = provisioningState?.report ?? null;
  const provEngines = provReport?.engines ?? [];
  const provLoading = provisioningState?.loading ?? false;
  const provError = provisioningState?.error ?? null;
  const combinedLoading = loading || provLoading;
  const combinedError = provError ?? error;
  const preview =
    isBrowserPreviewPath(report?.stt_models_dir) ||
    isBrowserPreviewPath(provReport?.managed_stt_root);

  const handleRefreshAll = () => {
    void onRefresh();
    if (onRefreshProvisioning) {
      void onRefreshProvisioning();
    }
  };

  // Preserve exact Step 2 read-only view when Step 4C provisioningState is omitted.
  if (!provisioningState) {
    return (
      <div data-testid="m6-stt-engines-section">
        <DiscoverySectionHeader
          title="STT Engines"
          countLabel={`${engines.length} catalog`}
          loading={loading}
          error={error}
          isBrowserPreview={preview}
          onRefresh={() => void onRefresh()}
        />

        {error && (
          <ScanErrorCallout
            sectionTitle="STT Engines"
            error={error}
            loading={loading}
            onRetry={() => void onRefresh()}
          />
        )}

        {report && <ScanWarningsCallout warnings={report.scan_warnings} />}

        {report && (
          <div className="callout" style={{ marginBottom: 10 }}>
            STT models folder: <code>{report.stt_models_dir}</code> (
            {report.stt_models_dir_exists ? "exists" : "not present"}) · Managed
            Python environments: {report.valid_managed_env_count} valid
          </div>
        )}

        <div className="card flush">
          {loading && !report ? (
            <div className="empty">Inspecting STT Engine discovery state…</div>
          ) : engines.length === 0 ? (
            <div className="empty">No STT Engine catalog entries loaded yet.</div>
          ) : (
            engines.map((engine) => {
              const badge = sttEngineStateBadge(engine.discovery_state);
              const metaParts = [
                `ID: ${engine.engine_id}`,
                `Provider: ${engine.provider}`,
                engine.huggingface_repos.length > 0
                  ? `Repos: ${engine.huggingface_repos.join(", ")}`
                  : "No HF repo metadata",
                engine.cache_dir_exists
                  ? `${engine.detected_cache_file_count} cached file(s)`
                  : "Cache not present",
              ];

              const noteParts = [
                provenanceLabel(engine.provenance),
                engine.gated ? "Gated Hugging Face access required" : null,
                engine.gated && engine.terms_url ? `Terms: ${engine.terms_url}` : null,
                !engine.provisioning_enabled ? "Provisioning disabled" : null,
                !engine.ready_for_inference ? "Not ready for inference" : null,
                engine.cache_dir_exists ? `Cache: ${engine.expected_cache_dir}` : null,
                engine.diagnostic_note,
              ].filter(Boolean);

              return (
                <ItemRow
                  key={engine.engine_id}
                  mark="STT"
                  markTone="default"
                  title={
                    <>
                      {engine.display_name}
                      {engine.gated && (
                        <TagBadge tone="accent">Gated</TagBadge>
                      )}
                      {!engine.provisioning_enabled && (
                        <TagBadge>Provisioning Disabled</TagBadge>
                      )}
                    </>
                  }
                  meta={metaParts.join(" · ")}
                  note={noteParts.join(" · ")}
                  noteTone={engine.gated ? "warn" : "default"}
                  actions={<StatusPill tone={badge.tone}>{badge.label}</StatusPill>}
                />
              );
            })
          )}
        </div>
      </div>
    );
  }

  const discoveryById = new Map(engines.map((e) => [e.engine_id, e]));
  const totalCount = provEngines.length > 0 ? provEngines.length : engines.length;

  return (
    <div data-testid="m6-stt-engines-section">
      <DiscoverySectionHeader
        title="STT Engines"
        countLabel={`${totalCount} catalog`}
        loading={combinedLoading}
        error={combinedError}
        isBrowserPreview={preview}
        onRefresh={handleRefreshAll}
      />

      {combinedError && (
        <ScanErrorCallout
          sectionTitle="STT Engines"
          error={combinedError}
          loading={combinedLoading}
          onRetry={handleRefreshAll}
        />
      )}

      {report && <ScanWarningsCallout warnings={report.scan_warnings} />}
      {provReport && <ScanWarningsCallout warnings={provReport.warnings} />}

      {(report || provReport) && (
        <div className="callout" style={{ marginBottom: 10 }}>
          {provReport && (
            <>
              Managed STT root: <code>{provReport.managed_stt_root}</code> (
              {provReport.managed_stt_root_exists ? "exists" : "not present"}) ·
              Base Python:{" "}
              {provReport.active_python_ready && provReport.active_python_path
                ? <code>{provReport.active_python_path}</code>
                : "not selected"}{" "}
              ·{" "}
            </>
          )}
          {report && (
            <>
              STT models folder: <code>{report.stt_models_dir}</code> (
              {report.stt_models_dir_exists ? "exists" : "not present"}) ·
              Managed Python environments: {report.valid_managed_env_count} valid
            </>
          )}
        </div>
      )}

      <div className="card flush">
        {combinedLoading && provEngines.length === 0 && engines.length === 0 ? (
          <div className="empty">Inspecting STT Engine provisioning state…</div>
        ) : provEngines.length === 0 ? (
          <div className="empty">No STT Engine catalog entries loaded yet.</div>
        ) : (
          provEngines.map((engine) => {
            const disc = discoveryById.get(engine.engine_id);
            const envBadge = sttEnvIntegrityBadge(engine.environment_integrity);
            const depBadge = sttDepVerificationBadge(engine.dependency_verification);
            const pkgBadge = sttPackageInstallBadge(engine.package_installation);
            const dlBadge = sttModelDownloadBadge(engine.model_download);
            const integrityBadge = sttModelIntegrityBadge(engine.model_integrity);
            const gatedBadge = sttGatedAccessBadge(engine.gated_access);

            const activeOp = Object.values(activeSttOperations).find(
              (op) => op.engine_id === engine.engine_id && op.active && !op.done
            );
            const liveJob = activeOp
              ? rowJobs[activeOp.operation_id]
              : rowJobs[engine.engine_id];
            const lastOutcome = lastSttOutcomes[engine.engine_id];

            const pinnedSummary =
              engine.verified_pinned_packages.length > 0
                ? `Pinned: ${engine.verified_pinned_packages
                    .map((p) => `${p.pip_name}==${p.version}`)
                    .join(", ")}`
                : "Pinned: none";
            const unresolvedSummary =
              engine.unresolved_packages.length > 0
                ? `Unresolved pins: ${engine.unresolved_packages.join(", ")}`
                : "All pins verified";

            const metaParts = [
              `ID: ${engine.engine_id}`,
              `Env: ${engine.environment_id}`,
              `Provider: ${engine.provider}`,
              `Torch: CPU-only baseline`,
              engine.huggingface_repos.length > 0
                ? `Repos: ${engine.huggingface_repos.join(", ")}`
                : "No HF repo metadata",
              disc?.cache_dir_exists
                ? `${disc.detected_cache_file_count} legacy cache file(s)`
                : null,
            ].filter(Boolean);

            const noteParts = [
              pinnedSummary,
              unresolvedSummary,
              engine.gated && engine.terms_url ? `Terms: ${engine.terms_url}` : null,
              engine.issues.length > 0 ? engine.issues.join(" · ") : null,
              engine.recovery_hint,
              lastOutcome ? `Last run: ${lastOutcome.message}` : null,
            ].filter(Boolean);

            return (
              <div key={engine.engine_id} data-testid={`stt-engine-card-${engine.engine_id}`}>
                <ItemRow
                  mark="STT"
                  markTone={engine.engine_ready ? "flex" : "default"}
                  title={
                    <>
                      {engine.display_name}
                      <TagBadge>{engine.stack}</TagBadge>
                      {engine.gated && <TagBadge tone="accent">Gated</TagBadge>}
                      <StatusPill tone={engine.engine_ready ? "ok" : "neutral"}>
                        {engine.engine_ready ? "Ready" : "Not Ready"}
                      </StatusPill>
                    </>
                  }
                  meta={metaParts.join(" · ")}
                  note={
                    <>
                      <div style={{ display: "flex", flexWrap: "wrap", gap: 6, marginBottom: 4 }}>
                        <StatusPill tone={envBadge.tone}>{envBadge.label}</StatusPill>
                        <StatusPill tone={depBadge.tone}>{depBadge.label}</StatusPill>
                        <StatusPill tone={pkgBadge.tone}>{pkgBadge.label}</StatusPill>
                        <StatusPill tone={dlBadge.tone}>{dlBadge.label}</StatusPill>
                        <StatusPill tone={integrityBadge.tone}>{integrityBadge.label}</StatusPill>
                        <StatusPill tone={gatedBadge.tone}>{gatedBadge.label}</StatusPill>
                      </div>
                      <div>{noteParts.join(" · ")}</div>
                      {(activeOp || (liveJob && !liveJob.done)) && (
                        <div style={{ marginTop: 6 }} role="status" aria-live="polite">
                          <ProgressBar
                            job={
                              liveJob ?? {
                                id: activeOp?.operation_id ?? engine.engine_id,
                                targetId: engine.engine_id,
                                stage: activeOp?.stage ?? "Running STT operation…",
                                pct: activeOp?.pct ?? 0,
                                gotBytes: activeOp?.got_bytes ?? undefined,
                                totalBytes: activeOp?.total_bytes ?? undefined,
                                done: activeOp?.done,
                              }
                            }
                          />
                        </div>
                      )}
                    </>
                  }
                  noteTone={
                    engine.model_integrity === "corrupt" ||
                    engine.model_integrity === "invalid" ||
                    engine.environment_integrity === "damaged" ||
                    engine.environment_integrity === "untrusted"
                      ? "bad"
                      : engine.gated ||
                        engine.dependency_verification === "dependency_unverified"
                      ? "warn"
                      : "default"
                  }
                  actions={
                    <div style={{ display: "flex", flexWrap: "wrap", gap: 6 }}>
                      {onInspectEngineStatus && (
                        <button
                          type="button"
                          className="sm"
                          disabled={Boolean(activeOp)}
                          aria-label={`Check status for ${engine.display_name}`}
                          onClick={() => void onInspectEngineStatus(engine.engine_id)}
                        >
                          Check Status
                        </button>
                      )}
                      {engine.package_install_allowed && onProvisionEngine && (
                        <button
                          type="button"
                          className="sm primary"
                          disabled={Boolean(activeOp) || preview}
                          aria-label={`Provision ${engine.display_name}`}
                          onClick={() => void onProvisionEngine(engine.engine_id)}
                        >
                          Provision
                        </button>
                      )}
                      {engine.prefetch_allowed && onPrefetchEngine && (
                        <button
                          type="button"
                          className="sm primary"
                          disabled={Boolean(activeOp) || preview}
                          aria-label={`Prefetch weights for ${engine.display_name}`}
                          onClick={() => void onPrefetchEngine(engine.engine_id)}
                        >
                          Prefetch Weights
                        </button>
                      )}
                      {engine.repair_allowed && onRequestRepairEngine && (
                        <button
                          type="button"
                          className="sm"
                          disabled={Boolean(activeOp) || preview}
                          aria-label={`Repair environment for ${engine.display_name}`}
                          onClick={() => onRequestRepairEngine(engine)}
                        >
                          Repair Env
                        </button>
                      )}
                      {engine.remove_allowed && onRequestRemoveEngine && (
                        <button
                          type="button"
                          className="sm"
                          disabled={Boolean(activeOp) || preview}
                          aria-label={`Remove environment and models for ${engine.display_name}`}
                          onClick={() => onRequestRemoveEngine(engine)}
                        >
                          Remove
                        </button>
                      )}
                      {activeOp && onCancelSttOperation && (
                        <button
                          type="button"
                          className="sm"
                          aria-label={`Cancel operation for ${engine.display_name}`}
                          onClick={() => void onCancelSttOperation(activeOp.operation_id)}
                        >
                          Cancel
                        </button>
                      )}
                    </div>
                  }
                />
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};

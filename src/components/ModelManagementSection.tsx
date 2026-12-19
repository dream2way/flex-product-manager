import React, { useMemo, useState } from "react";
import { ItemRow } from "./ItemRow";
import { SegmentedControl } from "./SegmentedControl";
import { StatusPill, TagBadge } from "./StatusPill";
import type {
  BusyJob,
  EnvironmentPackagesOverview,
  InterruptedModelStagingView,
  InterruptedStagingEntry,
  ManagedModelsDirInfo,
  ManagedModelsScanReport,
  ManagedPythonEnvironmentSummary,
  ModelCatalogEntry,
  ModelCategory,
  ModelInspectionResult,
  ModelOperationOutcomeRecord,
  ModelOperationStatusView,
} from "../types/app";
import {
  canDownloadCatalogModel,
  evaluateModelReadinessDimensions,
  formatModelBytes,
  groupCatalogByCategory,
  isInstalledManagedModel,
  isTrustedManagedModelDeleteEligible,
  modelAvailabilityBadge,
  modelCategoryLabel,
  modelFormatLabel,
  modelInstallStateBadge,
  modelIntegrityBadge,
} from "../utils/modelUi";

export type ModelCategoryFilter = "all" | ModelCategory;

interface ModelManagementSectionProps {
  catalog: ModelCatalogEntry[];
  dirInfo: ManagedModelsDirInfo | null;
  scanReport: ManagedModelsScanReport | null;
  interruptedStaging: InterruptedModelStagingView | null;
  activeOperations: ModelOperationStatusView[];
  lastOutcomes: Record<string, ModelOperationOutcomeRecord>;
  rowJobs: Record<string, BusyJob>;
  loadingCatalog: boolean;
  loadingScan: boolean;
  errorBanner: string | null;
  selectedPythonEnv: ManagedPythonEnvironmentSummary | null;
  pythonPackagesOverview: EnvironmentPackagesOverview | null;
  onRefreshModels: () => Promise<void>;
  onInspectModel: (modelId: string) => Promise<void>;
  onDownloadModel: (
    modelId: string,
    replaceExistingConfirmed: boolean
  ) => Promise<void>;
  onCancelModelOperation: (operationId: string) => Promise<void>;
  onRefreshOperationStatus: (operationId: string) => Promise<void>;
  onRequestDeleteModel: (
    entry: ModelCatalogEntry | null,
    inspection: ModelInspectionResult
  ) => void;
  onRequestCleanupStaging: (entry: InterruptedStagingEntry) => void;
  onOpenFolder: (path: string) => Promise<void>;
}

const CATEGORY_ORDER: ModelCategory[] = [
  "whisper",
  "rembg",
  "image_diffusion",
];

function outcomeTone(
  status: ModelOperationOutcomeRecord["status"]
): "ok" | "warn" | "bad" {
  switch (status) {
    case "completed":
      return "ok";
    case "cancelled":
      return "warn";
    case "failed":
      return "bad";
  }
}

function outcomeLabel(
  status: ModelOperationOutcomeRecord["status"]
): string {
  switch (status) {
    case "completed":
      return "Last Run: Completed";
    case "cancelled":
      return "Last Run: Cancelled";
    case "failed":
      return "Last Run: Failed";
  }
}

export const ModelManagementSection: React.FC<ModelManagementSectionProps> = ({
  catalog,
  dirInfo,
  scanReport,
  interruptedStaging,
  activeOperations,
  lastOutcomes,
  rowJobs,
  loadingCatalog,
  loadingScan,
  errorBanner,
  selectedPythonEnv,
  pythonPackagesOverview,
  onRefreshModels,
  onInspectModel,
  onDownloadModel,
  onCancelModelOperation,
  onRefreshOperationStatus,
  onRequestDeleteModel,
  onRequestCleanupStaging,
  onOpenFolder,
}) => {
  const [categoryFilter, setCategoryFilter] =
    useState<ModelCategoryFilter>("all");
  const [inspectingModelId, setInspectingModelId] = useState<string | null>(
    null
  );

  const grouped = useMemo(() => groupCatalogByCategory(catalog), [catalog]);

  const inspectionById = useMemo(() => {
    const map = new Map<string, ModelInspectionResult>();
    for (const item of scanReport?.models ?? []) {
      map.set(item.model_id, item);
    }
    return map;
  }, [scanReport]);

  const catalogById = useMemo(() => {
    const map = new Map<string, ModelCatalogEntry>();
    for (const item of catalog) {
      map.set(item.id, item);
    }
    return map;
  }, [catalog]);

  const installedModels = useMemo(
    () => (scanReport?.models ?? []).filter(isInstalledManagedModel),
    [scanReport]
  );

  const stagingEntries = interruptedStaging?.entries ?? [];
  const visibleCategories: ModelCategory[] =
    categoryFilter === "all" ? CATEGORY_ORDER : [categoryFilter];

  const handleInspectClick = async (modelId: string) => {
    setInspectingModelId(modelId);
    try {
      await onInspectModel(modelId);
    } finally {
      setInspectingModelId(null);
    }
  };

  return (
    <>
      {errorBanner && (
        <div
          className="callout"
          role="alert"
          style={{
            borderColor: "color-mix(in srgb, var(--bad) 55%, var(--line))",
            color: "var(--bad)",
            marginBottom: 14,
          }}
        >
          {errorBanner}
        </div>
      )}

      {/* A. Managed Model Storage Summary */}
      <div className="sect-head">
        <h2>Managed Local AI Models Storage</h2>
        <div className="right" style={{ display: "flex", gap: 8 }}>
          {dirInfo?.root_exists && (
            <button
              type="button"
              className="xs ghost"
              onClick={() => void onOpenFolder(dirInfo.managed_root)}
            >
              Open Managed Folder
            </button>
          )}
          <button
            type="button"
            className="xs ghost"
            disabled={loadingScan || loadingCatalog}
            onClick={() => void onRefreshModels()}
          >
            {loadingScan || loadingCatalog ? "Scanning..." : "Refresh Scan"}
          </button>
        </div>
      </div>

      <div className="card">
        <div className="pref" style={{ marginTop: 0 }}>
          <div className="txt">
            <b>Application-Managed Models Root</b>
            <span className="mono" style={{ wordBreak: "break-all" }}>
              {dirInfo?.managed_root ??
                scanReport?.managed_root ??
                "Desktop Tauri runtime required"}
            </span>
          </div>
          <StatusPill tone={dirInfo?.root_exists ? "ok" : "neutral"}>
            {dirInfo?.root_exists ? "Root Present" : "Not Created Yet"}
          </StatusPill>
        </div>

        <div className="pref">
          <div className="txt">
            <b>Installed Storage &amp; Available Disk Space</b>
            <span>
              Installed: {formatModelBytes(scanReport?.total_installed_bytes ?? 0)}{" "}
              · Free disk:{" "}
              {formatModelBytes(
                dirInfo?.available_disk_bytes ??
                  scanReport?.available_disk_bytes ??
                  0
              )}
            </span>
          </div>
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            <TagBadge>{installedModels.length} installed</TagBadge>
            <TagBadge>{stagingEntries.length} partial staging</TagBadge>
            <TagBadge>{catalog.length} catalog entries</TagBadge>
          </div>
        </div>

        {(scanReport?.orphaned_install_dirs.length ?? 0) > 0 && (
          <div className="callout" style={{ marginTop: 10, marginBottom: 0 }}>
            <strong>Unmanaged Install Directories Detected:</strong>{" "}
            {scanReport?.orphaned_install_dirs.length} directory(s) inside{" "}
            <code>installed/</code> do not match catalog entries and are left
            untouched.
          </div>
        )}
      </div>

      {/* B. Active Model Operations */}
      {activeOperations.length > 0 && (
        <>
          <div className="sect-head">
            <h2>Active Model Operations ({activeOperations.length})</h2>
          </div>
          <div className="card flush">
            {activeOperations.map((op) => {
              const rowJob = rowJobs[op.model_id];
              const progressJob: BusyJob = rowJob ?? {
                id: op.operation_id,
                targetId: op.model_id,
                stage: op.stage ?? "Active",
                pct: op.pct ?? 0,
                gotBytes: op.got_bytes ?? undefined,
                totalBytes: op.total_bytes ?? undefined,
                done: op.done,
                cancellable: true,
              };
              return (
                <ItemRow
                  key={op.operation_id}
                  mark="DL"
                  markTone="flex"
                  title={
                    <>
                      <span>{op.model_id}</span>
                      <TagBadge>{op.operation_id}</TagBadge>
                      <StatusPill tone={op.cancelled ? "warn" : "accent"}>
                        {op.cancelled ? "Cancelling..." : "Active"}
                      </StatusPill>
                    </>
                  }
                  meta={op.stage ?? "In progress"}
                  job={progressJob}
                  actions={
                    <>
                      <button
                        type="button"
                        className="sm ghost"
                        onClick={() =>
                          void onRefreshOperationStatus(op.operation_id)
                        }
                      >
                        Status
                      </button>
                      <button
                        type="button"
                        className="sm danger"
                        disabled={op.cancelled}
                        onClick={() =>
                          void onCancelModelOperation(op.operation_id)
                        }
                      >
                        {op.cancelled ? "Cancelling..." : "Cancel"}
                      </button>
                    </>
                  }
                />
              );
            })}
          </div>
        </>
      )}

      {/* C. Installed Managed Models (strictly separate from catalog entries) */}
      <div className="sect-head">
        <h2>Installed Managed Models ({installedModels.length})</h2>
        <div className="right">
          <TagBadge>Receipt &amp; SHA-256 Inspected</TagBadge>
        </div>
      </div>

      <div className="card flush">
        {loadingScan && !scanReport ? (
          <div className="empty">
            Scanning managed models and verifying receipts...
          </div>
        ) : installedModels.length === 0 ? (
          <div className="empty">
            No managed AI models are installed in application-managed storage
            yet.
          </div>
        ) : (
          installedModels.map((insp) => {
            const catEntry = catalogById.get(insp.model_id) ?? null;
            const installBadge = modelInstallStateBadge(insp);
            const integrityBadge = catEntry
              ? modelIntegrityBadge(catEntry, insp)
              : {
                  label: insp.trusted_provenance
                    ? "Trusted Provenance Verified"
                    : insp.local_digest_valid
                      ? "Verified Local Artifact (Source Unverified)"
                      : "Invalid or Corrupted Receipt",
                  tone: (insp.trusted_provenance
                    ? "ok"
                    : insp.local_digest_valid
                      ? "warn"
                      : "bad") as "ok" | "warn" | "bad",
                };
            const deleteAllowed = isTrustedManagedModelDeleteEligible(insp);
            const isInspecting = inspectingModelId === insp.model_id;

            return (
              <ItemRow
                key={insp.model_id}
                mark={insp.category.slice(0, 2).toUpperCase()}
                markTone={insp.trusted_provenance ? "flex" : "default"}
                title={
                  <>
                    <span>{catEntry?.display_name ?? insp.model_id}</span>
                    <TagBadge>{insp.model_id}</TagBadge>
                    <StatusPill tone={installBadge.tone}>
                      {installBadge.label}
                    </StatusPill>
                    <StatusPill tone={integrityBadge.tone}>
                      {integrityBadge.label}
                    </StatusPill>
                  </>
                }
                meta={
                  <>
                    {modelCategoryLabel(insp.category)} ·{" "}
                    {insp.actual_size_bytes !== null
                      ? formatModelBytes(insp.actual_size_bytes)
                      : "Size unavailable"}{" "}
                    ·{" "}
                    <span className="mono">
                      {insp.actual_sha256
                        ? `SHA-256: ${insp.actual_sha256.slice(0, 16)}…`
                        : "SHA-256 unavailable"}
                    </span>
                  </>
                }
                note={
                  insp.issues.length > 0
                    ? insp.issues.join(" ")
                    : insp.notes[0] ?? `Path: ${insp.model_dir}`
                }
                noteTone={
                  insp.issues.length > 0 ||
                  insp.install_state === "corrupt" ||
                  insp.install_state === "untrusted"
                    ? "bad"
                    : insp.trusted_provenance
                      ? "ok"
                      : "warn"
                }
                actions={
                  <>
                    <button
                      type="button"
                      className="sm"
                      disabled={isInspecting}
                      onClick={() => void handleInspectClick(insp.model_id)}
                    >
                      {isInspecting ? "Verifying..." : "Verify Receipt"}
                    </button>
                    {deleteAllowed ? (
                      <button
                        type="button"
                        className="sm danger"
                        onClick={() => onRequestDeleteModel(catEntry, insp)}
                      >
                        Delete…
                      </button>
                    ) : (
                      <TagBadge tone="evidence">
                        Delete Blocked (Untrusted)
                      </TagBadge>
                    )}
                  </>
                }
              />
            );
          })
        )}
      </div>

      {/* D. Interrupted / Partial Staging Inspection & Confirmed Cleanup */}
      <div className="sect-head">
        <h2>Interrupted &amp; Partial Staging ({stagingEntries.length})</h2>
        <div className="right">
          <TagBadge>Never Promoted as Installed</TagBadge>
        </div>
      </div>

      <div className="card flush">
        {stagingEntries.length === 0 ? (
          <div className="empty">
            No partial or interrupted model downloads in managed staging.
          </div>
        ) : (
          stagingEntries.map((st) => (
            <ItemRow
              key={`${st.model_id}-${st.staging_dir_name}`}
              mark="ST"
              title={
                <>
                  <span>{st.model_id}</span>
                  <TagBadge>{st.staging_dir_name}</TagBadge>
                  <StatusPill tone="warn">
                    {st.resumable ? "Partial (Resumable)" : "Interrupted Staging"}
                  </StatusPill>
                </>
              }
              meta={`Operation: ${st.operation} · Partial on disk: ${formatModelBytes(st.partial_file_bytes)}${
                st.expected_size_bytes !== null
                  ? ` / ${formatModelBytes(st.expected_size_bytes)}`
                  : ""
              }`}
              note="Partial staging files are isolated in .staging/ and are never reported as installed models."
              noteTone="warn"
              actions={
                <button
                  type="button"
                  className="sm danger"
                  onClick={() => onRequestCleanupStaging(st)}
                >
                  Discard Partial…
                </button>
              }
            />
          ))
        )}
        {(interruptedStaging?.issues.length ?? 0) > 0 && (
          <div className="callout" style={{ margin: 12 }}>
            {interruptedStaging?.issues.join(" ")}
          </div>
        )}
      </div>

      {/* E. Model Catalog (3 Categories, 16 Allowlisted Entries) */}
      <div className="sect-head">
        <h2>Model Catalog ({catalog.length})</h2>
        <div className="right">
          <TagBadge>Metadata &amp; Provenance Honest</TagBadge>
        </div>
      </div>

      <div style={{ marginBottom: 12 }}>
        <SegmentedControl
          value={categoryFilter}
          onChange={setCategoryFilter}
          options={[
            { value: "all", label: `All (${catalog.length})` },
            { value: "whisper", label: `Whisper STT (${grouped.whisper.length})` },
            { value: "rembg", label: `Rembg (${grouped.rembg.length})` },
            {
              value: "image_diffusion",
              label: `Image Diffusion (${grouped.image_diffusion.length})`,
            },
          ]}
        />
      </div>

      {loadingCatalog && catalog.length === 0 ? (
        <div className="card">
          <div className="empty">Loading model catalog...</div>
        </div>
      ) : catalog.length === 0 ? (
        <div className="card">
          <div className="empty">
            No model catalog entries returned by backend.
          </div>
        </div>
      ) : (
        visibleCategories.map((cat) => {
          const entries = grouped[cat];
          return (
            <React.Fragment key={cat}>
              <div className="sect-head">
                <h2>
                  {modelCategoryLabel(cat)} Models ({entries.length})
                </h2>
                <div className="right">
                  <TagBadge>
                    {cat === "whisper"
                      ? "Feature: captions"
                      : cat === "rembg"
                        ? "Feature: bgremove"
                        : "Feature: imagen"}
                  </TagBadge>
                </div>
              </div>

              <div className="card flush">
                {entries.length === 0 ? (
                  <div className="empty">
                    No entries in {modelCategoryLabel(cat)}.
                  </div>
                ) : (
                  entries.map((entry) => {
                    const insp = inspectionById.get(entry.id) ?? null;
                    const availBadge = modelAvailabilityBadge(entry);
                    const installBadge = modelInstallStateBadge(insp);
                    const integrityBadge = modelIntegrityBadge(entry, insp);
                    const downloadable = canDownloadCatalogModel(entry);
                    const activeJob = rowJobs[entry.id];
                    const lastOutcome = lastOutcomes[entry.id];
                    const readiness = evaluateModelReadinessDimensions(
                      entry,
                      insp,
                      selectedPythonEnv,
                      pythonPackagesOverview
                    );

                    return (
                      <ItemRow
                        key={entry.id}
                        mark={
                          entry.category === "whisper"
                            ? "WH"
                            : entry.category === "rembg"
                              ? "BG"
                              : "SD"
                        }
                        markTone={insp?.trusted_provenance ? "flex" : "default"}
                        title={
                          <>
                            <span>{entry.display_name}</span>
                            <TagBadge>{entry.id}</TagBadge>
                            <TagBadge>{modelFormatLabel(entry.file_format)}</TagBadge>
                            <TagBadge>
                              Feature: {entry.associated_feature_id}
                            </TagBadge>
                            <StatusPill tone={availBadge.tone}>
                              {availBadge.label}
                            </StatusPill>
                            <StatusPill tone={integrityBadge.tone}>
                              {integrityBadge.label}
                            </StatusPill>
                            <StatusPill tone={installBadge.tone}>
                              {installBadge.label}
                            </StatusPill>
                            {lastOutcome && !activeJob && (
                              <StatusPill tone={outcomeTone(lastOutcome.status)}>
                                {outcomeLabel(lastOutcome.status)}
                              </StatusPill>
                            )}
                          </>
                        }
                        meta={
                          <>
                            <span>
                              {entry.provider} ·{" "}
                              {entry.expected_size_bytes !== null
                                ? `Expected size: ${formatModelBytes(entry.expected_size_bytes)}`
                                : "Expected size: Unresolved"}{" "}
                              ·{" "}
                              {entry.expected_sha256
                                ? `SHA-256: ${entry.expected_sha256.slice(0, 12)}…`
                                : "SHA-256: Unresolved"}
                            </span>
                            <div
                              style={{
                                display: "flex",
                                flexWrap: "wrap",
                                gap: 6,
                                marginTop: 6,
                              }}
                            >
                              {readiness.dimensions.map((dim) => (
                                <StatusPill key={dim.key} tone={dim.tone}>
                                  {dim.label}: {dim.statusLabel}
                                </StatusPill>
                              ))}
                              <StatusPill
                                tone={readiness.featureReady ? "ok" : "neutral"}
                              >
                                {readiness.featureReady
                                  ? `Feature Ready (${entry.associated_feature_id})`
                                  : `Feature Not Ready (${entry.associated_feature_id})`}
                              </StatusPill>
                            </div>
                          </>
                        }
                        note={
                          entry.warnings[0]
                            ? `${entry.warnings[0]} ${readiness.summaryNote}`
                            : readiness.summaryNote
                        }
                        noteTone={
                          insp?.install_state === "corrupt" ||
                          insp?.install_state === "untrusted"
                            ? "bad"
                            : entry.metadata_verified
                              ? "ok"
                              : "default"
                        }
                        job={activeJob}
                        actions={
                          activeJob ? (
                            <button
                              type="button"
                              className="sm danger"
                              disabled={!activeJob.cancellable}
                              onClick={() =>
                                void onCancelModelOperation(activeJob.id)
                              }
                            >
                              Cancel Download
                            </button>
                          ) : downloadable ? (
                            <button
                              type="button"
                              className="sm primary"
                              onClick={() =>
                                void onDownloadModel(
                                  entry.id,
                                  Boolean(insp?.artifact_present)
                                )
                              }
                            >
                              {insp?.install_state === "partial_resumable"
                                ? "Resume Download"
                                : insp?.artifact_present
                                  ? "Re-download"
                                  : "Download"}
                            </button>
                          ) : (
                            <button
                              type="button"
                              className="sm"
                              disabled
                              title="Remote download is disabled until verified source URL, expected size, and SHA-256 checksum are resolved."
                            >
                              Download Unavailable
                            </button>
                          )
                        }
                      />
                    );
                  })
                )}
              </div>
            </React.Fragment>
          );
        })
      )}
    </>
  );
};

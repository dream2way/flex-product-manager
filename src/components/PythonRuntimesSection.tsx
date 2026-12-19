import React, { useState } from "react";
import { ItemRow } from "./ItemRow";
import { ProgressBar } from "./ProgressBar";
import { StatusPill, TagBadge } from "./StatusPill";
import type {
  BusyJob,
  EnvironmentPackagesOverview,
  ManagedPythonEnvironmentSummary,
  ManagedPythonInterpreter,
  PackageOperationResult,
  PythonInterpreterDiscoveryView,
} from "../types/app";
import {
  environmentStatusLabel,
  environmentStatusTone,
  formatEnvironmentOptionLabel,
  interpreterCompatibilityLabel,
  interpreterCompatibilityTone,
  moduleStateLabel,
  moduleStateTone,
  packageHealthLabel,
  packageHealthTone,
  sanitizePurposeLabelInput,
} from "../utils/pythonUi";

interface PythonRuntimesSectionProps {
  discovery: PythonInterpreterDiscoveryView | null;
  environments: ManagedPythonEnvironmentSummary[];
  selectedEnvId: string | null;
  packagesOverview: EnvironmentPackagesOverview | null;
  lastPackageResult: PackageOperationResult | null;
  loadingDiscovery: boolean;
  loadingEnvironments: boolean;
  loadingPackages: boolean;
  activeOperationId: string | null;
  activeOperationEnvId: string | null;
  busyEnvironmentAction: boolean;
  errorBanner: string | null;
  rowJobs: Record<string, BusyJob>;
  onRefreshInterpreters: () => Promise<void>;
  onSelectInterpreter: (executable: string) => Promise<void>;
  onClearSelectedInterpreter: () => Promise<void>;
  onInspectInterpreterDetails: (
    executable: string
  ) => Promise<ManagedPythonInterpreter | null>;
  onRefreshEnvironments: () => Promise<void>;
  onSelectEnvironment: (envId: string) => void;
  onCreateEnvironment: (
    baseInterpreterPath: string,
    purposeLabel: string | null
  ) => Promise<void>;
  onInspectEnvironment: (envId: string) => Promise<void>;
  onVerifyPackages: (envId: string) => Promise<void>;
  onRequestRepairEnvironment: (env: ManagedPythonEnvironmentSummary) => void;
  onRequestRemoveEnvironment: (env: ManagedPythonEnvironmentSummary) => void;
  onInstallModule: (envId: string, moduleId: string) => Promise<void>;
  onUninstallModule: (envId: string, moduleId: string) => Promise<void>;
  onInstallGroup: (envId: string, groupId: string) => Promise<void>;
  onCancelPackageOperation: (operationId: string) => Promise<void>;
}

export const PythonRuntimesSection: React.FC<PythonRuntimesSectionProps> = ({
  discovery,
  environments,
  selectedEnvId,
  packagesOverview,
  lastPackageResult,
  loadingDiscovery,
  loadingEnvironments,
  loadingPackages,
  activeOperationId,
  activeOperationEnvId,
  busyEnvironmentAction,
  errorBanner,
  rowJobs,
  onRefreshInterpreters,
  onSelectInterpreter,
  onClearSelectedInterpreter,
  onInspectInterpreterDetails,
  onRefreshEnvironments,
  onSelectEnvironment,
  onCreateEnvironment,
  onInspectEnvironment,
  onVerifyPackages,
  onRequestRepairEnvironment,
  onRequestRemoveEnvironment,
  onInstallModule,
  onUninstallModule,
  onInstallGroup,
  onCancelPackageOperation,
}) => {
  const [purposeInput, setPurposeInput] = useState<string>("default");
  const [inspectedInterpreter, setInspectedInterpreter] =
    useState<ManagedPythonInterpreter | null>(null);
  const [inspectingExe, setInspectingExe] = useState<string | null>(null);
  const [showRejected, setShowRejected] = useState<boolean>(false);

  const selectedExe = discovery?.selected_executable ?? null;
  const interpreters = discovery?.interpreters ?? [];
  const rejected = discovery?.rejected_candidates ?? [];

  const matchedSelectedInterpreter = interpreters.find(
    (i) =>
      selectedExe !== null &&
      i.executable.toLowerCase() === selectedExe.toLowerCase()
  );
  const canCreateWithSelected =
    Boolean(selectedExe) &&
    discovery?.selected_interpreter_valid !== false &&
    (!matchedSelectedInterpreter ||
      (matchedSelectedInterpreter.supported_python &&
        !matchedSelectedInterpreter.is_embedded_pth &&
        !matchedSelectedInterpreter.is_venv));

  const selectedEnv =
    environments.find((e) => e.env_id === selectedEnvId) ?? null;

  const anyOperationActive =
    busyEnvironmentAction || activeOperationId !== null;

  const selectedEnvJob =
    selectedEnvId !== null ? rowJobs[selectedEnvId] : undefined;
  const createJob = rowJobs["python-env"];

  const handleViewDetails = async (executable: string) => {
    if (
      inspectedInterpreter &&
      inspectedInterpreter.executable.toLowerCase() === executable.toLowerCase()
    ) {
      setInspectedInterpreter(null);
      return;
    }
    setInspectingExe(executable);
    try {
      const details = await onInspectInterpreterDetails(executable);
      if (details) {
        setInspectedInterpreter(details);
      }
    } finally {
      setInspectingExe(null);
    }
  };

  const handleCreateClick = async () => {
    if (!selectedExe || !canCreateWithSelected || anyOperationActive) return;
    const sanitized = sanitizePurposeLabelInput(purposeInput);
    await onCreateEnvironment(selectedExe, sanitized);
  };

  return (
    <>
      {errorBanner && (
        <div
          className="callout"
          style={{
            borderColor: "color-mix(in srgb, var(--bad) 55%, var(--line))",
            color: "var(--bad)",
            marginBottom: 14,
          }}
        >
          {errorBanner}
        </div>
      )}

      {/* A. Python Interpreter Management */}
      <div className="sect-head">
        <h2>Python Interpreters ({interpreters.length})</h2>
        <div className="right">
          {selectedExe && (
            <button
              type="button"
              className="xs ghost"
              disabled={anyOperationActive || loadingDiscovery}
              onClick={() => void onClearSelectedInterpreter()}
            >
              Clear Selected
            </button>
          )}
          <button
            type="button"
            className="xs ghost"
            disabled={loadingDiscovery}
            onClick={() => void onRefreshInterpreters()}
          >
            {loadingDiscovery ? "Scanning..." : "Refresh Discovery"}
          </button>
        </div>
      </div>

      {discovery?.selected_interpreter_valid === false &&
        discovery.selected_interpreter_error && (
          <div
            className="callout"
            style={{
              borderColor: "color-mix(in srgb, var(--warn) 55%, var(--line))",
              color: "var(--warn)",
              marginBottom: 12,
            }}
          >
            Selected interpreter could not be validated:{" "}
            {discovery.selected_interpreter_error}
          </div>
        )}

      <div className="card flush">
        {loadingDiscovery && interpreters.length === 0 ? (
          <div className="empty">Scanning system Python 3 installations...</div>
        ) : interpreters.length === 0 ? (
          <div className="empty">
            No valid Python 3 interpreter found in PATH, Windows Launcher
            (py.exe), or %LOCALAPPDATA%\Programs\Python. Install standard
            64-bit Python 3.9+ and refresh discovery.
          </div>
        ) : (
          interpreters.map((py) => {
            const isSelected =
              selectedExe !== null &&
              selectedExe.toLowerCase() === py.executable.toLowerCase();
            const isInspected =
              inspectedInterpreter?.executable.toLowerCase() ===
              py.executable.toLowerCase();
            const compatTone = interpreterCompatibilityTone(
              py.compatibility_status
            );
            const compatLabel = interpreterCompatibilityLabel(
              py.compatibility_status
            );

            return (
              <React.Fragment key={py.executable}>
                <ItemRow
                  mark={`Py${py.major}.${py.minor}`}
                  markTone={isSelected ? "flex" : "default"}
                  title={
                    <>
                      <span>
                        Python {py.version} ({py.arch_bits}-bit)
                      </span>
                      {isSelected && <StatusPill tone="ok">Selected</StatusPill>}
                      <StatusPill tone={compatTone}>{compatLabel}</StatusPill>
                      {py.on_path && <TagBadge>PATH</TagBadge>}
                      {py.is_venv && <TagBadge>venv</TagBadge>}
                      {py.is_embedded_pth && (
                        <TagBadge tone="evidence">Embedded ._pth</TagBadge>
                      )}
                    </>
                  }
                  meta={
                    <>
                      <span
                        className="mono"
                        style={{ userSelect: "text", wordBreak: "break-all" }}
                      >
                        {py.executable}
                      </span>
                      {" · "}
                      {py.has_pip
                        ? `pip ${py.pip_version ?? "ready"}`
                        : "pip missing"}
                      {" · "}
                      {py.has_venv ? "venv ready" : "venv missing"}
                      {" · "}
                      {py.ssl_ready
                        ? `SSL (${py.ssl_ca_count} CAs)`
                        : py.has_ssl
                        ? `SSL limited (${py.ssl_ca_count} CAs)`
                        : "SSL missing"}
                    </>
                  }
                  note={
                    py.compatibility_notes.length > 0
                      ? py.compatibility_notes.join(" ")
                      : undefined
                  }
                  noteTone={
                    compatTone === "bad"
                      ? "bad"
                      : compatTone === "warn"
                      ? "warn"
                      : "default"
                  }
                  actions={
                    <>
                      <button
                        type="button"
                        className="xs ghost"
                        disabled={inspectingExe === py.executable}
                        onClick={() => void handleViewDetails(py.executable)}
                      >
                        {inspectingExe === py.executable
                          ? "Probing..."
                          : isInspected
                          ? "Hide Details"
                          : "Details"}
                      </button>
                      {isSelected ? (
                        <button
                          type="button"
                          className="xs ghost"
                          disabled={anyOperationActive}
                          onClick={() => void onClearSelectedInterpreter()}
                        >
                          Clear
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="xs"
                          disabled={
                            anyOperationActive ||
                            !py.supported_python ||
                            py.is_embedded_pth ||
                            py.is_venv
                          }
                          onClick={() => void onSelectInterpreter(py.executable)}
                        >
                          Select
                        </button>
                      )}
                    </>
                  }
                />
                {isInspected && inspectedInterpreter && (
                  <div
                    style={{
                      padding: "10px 16px 14px",
                      background: "var(--panel2)",
                      borderTop: "1px solid var(--line)",
                      fontSize: 12,
                      color: "var(--dim)",
                    }}
                  >
                    <div>
                      <strong>Executable:</strong>{" "}
                      <span className="mono" style={{ userSelect: "text" }}>
                        {inspectedInterpreter.executable}
                      </span>
                    </div>
                    {inspectedInterpreter.base_prefix && (
                      <div style={{ marginTop: 4 }}>
                        <strong>Base Prefix:</strong>{" "}
                        <span className="mono" style={{ userSelect: "text" }}>
                          {inspectedInterpreter.base_prefix}
                        </span>
                      </div>
                    )}
                    <div style={{ marginTop: 4 }}>
                      <strong>Machine:</strong> {inspectedInterpreter.machine} (
                      {inspectedInterpreter.arch_bits}-bit) ·{" "}
                      <strong>ensurepip:</strong>{" "}
                      {inspectedInterpreter.has_ensurepip ? "yes" : "no"} ·{" "}
                      <strong>ML Compatible:</strong>{" "}
                      {inspectedInterpreter.ml_compatible ? "yes" : "no"}
                    </div>
                    <div style={{ marginTop: 4 }}>
                      <strong>OpenSSL:</strong>{" "}
                      {inspectedInterpreter.ssl_version ?? "unavailable"} ·{" "}
                      <strong>CA Roots:</strong>{" "}
                      {inspectedInterpreter.ssl_ca_count} ·{" "}
                      <strong>Sources:</strong>{" "}
                      {inspectedInterpreter.sources.join(", ") || "direct probe"}
                    </div>
                  </div>
                )}
              </React.Fragment>
            );
          })
        )}
      </div>

      {rejected.length > 0 && (
        <div style={{ marginBottom: 14 }}>
          <button
            type="button"
            className="link-btn"
            onClick={() => setShowRejected((v) => !v)}
          >
            {showRejected
              ? `Hide rejected candidates (${rejected.length})`
              : `Show rejected candidates (${rejected.length})`}
          </button>
          {showRejected && (
            <div className="card flush" style={{ marginTop: 6 }}>
              {rejected.map((cand, idx) => (
                <div className="item-row" key={`${cand.raw_path}-${idx}`}>
                  <div className="item-txt">
                    <b>
                      <span className="mono" style={{ userSelect: "text" }}>
                        {cand.raw_path}
                      </span>
                      {cand.is_store_stub && (
                        <TagBadge tone="evidence">Store Stub</TagBadge>
                      )}
                      <TagBadge>{cand.source}</TagBadge>
                    </b>
                    <span className="note bad">{cand.reason}</span>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {/* B. Managed Python Environments */}
      <div className="sect-head">
        <h2>Managed Python Environments ({environments.length})</h2>
        <div className="right">
          <button
            type="button"
            className="xs ghost"
            disabled={loadingEnvironments || anyOperationActive}
            onClick={() => void onRefreshEnvironments()}
          >
            {loadingEnvironments ? "Refreshing..." : "Refresh"}
          </button>
        </div>
      </div>

      <div className="card">
        <div
          style={{
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 10,
            flexWrap: "wrap",
          }}
        >
          <div style={{ flex: 1, minWidth: 220 }}>
            <div style={{ fontSize: 13, fontWeight: 600 }}>
              Create Isolated Environment
            </div>
            <div className="note" style={{ marginTop: 3 }}>
              {selectedExe && canCreateWithSelected ? (
                <>
                  Uses selected interpreter:{" "}
                  <span className="mono" style={{ userSelect: "text" }}>
                    {selectedExe}
                  </span>
                </>
              ) : (
                "Select a compatible standard Python 3.9+ interpreter above before creating a managed environment."
              )}
            </div>
          </div>
          <div className="item-acts">
            <input
              type="text"
              value={purposeInput}
              onChange={(e) => setPurposeInput(e.target.value)}
              placeholder="Label (e.g. default)"
              aria-label="Environment purpose label"
              disabled={anyOperationActive}
              style={{ width: 140 }}
            />
            <button
              type="button"
              className="sm primary"
              disabled={!canCreateWithSelected || anyOperationActive}
              onClick={() => void handleCreateClick()}
            >
              {createJob ? "Creating..." : "Create Environment"}
            </button>
          </div>
        </div>
        {createJob && (
          <div className="row-prog" style={{ marginTop: 10 }}>
            <ProgressBar job={createJob} />
          </div>
        )}
      </div>

      <div className="card flush">
        {loadingEnvironments && environments.length === 0 ? (
          <div className="empty">Inspecting managed environments...</div>
        ) : environments.length === 0 ? (
          <div className="empty">
            No managed Python virtual environments exist under application storage
            yet. Create one above to manage feature modules safely without
            touching global Python.
          </div>
        ) : (
          environments.map((env) => {
            const isSelectedEnv = env.env_id === selectedEnvId;
            const envStatusToneVal = environmentStatusTone(
              env.environment_status
            );
            const envJob = rowJobs[env.env_id];
            const isEnvActiveOp =
              activeOperationEnvId === env.env_id && activeOperationId !== null;
            const showLoadedPackageHealth =
              isSelectedEnv && packagesOverview?.env_id === env.env_id;

            return (
              <ItemRow
                key={env.env_id}
                mark={env.env_id.slice(0, 6).toUpperCase()}
                markTone={isSelectedEnv ? "flex" : "default"}
                title={
                  <>
                    <span className="mono" style={{ userSelect: "text" }}>
                      {env.env_id}
                    </span>
                    <StatusPill tone={envStatusToneVal}>
                      {environmentStatusLabel(env.environment_status)}
                    </StatusPill>
                    {showLoadedPackageHealth && packagesOverview && (
                      <StatusPill
                        tone={packageHealthTone(packagesOverview.package_health)}
                      >
                        {packageHealthLabel(packagesOverview.package_health)}
                      </StatusPill>
                    )}
                    {isSelectedEnv && <TagBadge tone="accent">Active</TagBadge>}
                    {!env.receipt_present && (
                      <TagBadge tone="evidence">No Receipt</TagBadge>
                    )}
                  </>
                }
                meta={
                  <>
                    Python{" "}
                    {env.probed_version || env.base_python_version || "unknown"}{" "}
                    ({env.probed_arch_bits || env.base_arch_bits || "?"}-bit)
                    {env.base_interpreter_path && (
                      <>
                        {" · Base: "}
                        <span
                          className="mono"
                          style={{ userSelect: "text", wordBreak: "break-all" }}
                        >
                          {env.base_interpreter_path}
                        </span>
                      </>
                    )}
                    <br />
                    <span
                      className="mono"
                      style={{ userSelect: "text", wordBreak: "break-all" }}
                    >
                      {env.environment_path}
                    </span>
                  </>
                }
                note={
                  env.issues.length > 0
                    ? `Issues: ${env.issues.join(" ")}`
                    : env.notes.length > 0
                    ? env.notes.join(" ")
                    : undefined
                }
                noteTone={
                  env.issues.length > 0
                    ? env.environment_status === "incomplete"
                      ? "warn"
                      : "bad"
                    : "default"
                }
                actions={
                  <>
                    <button
                      type="button"
                      className={`xs ${isSelectedEnv ? "primary" : "ghost"}`}
                      disabled={anyOperationActive}
                      onClick={() => onSelectEnvironment(env.env_id)}
                    >
                      {isSelectedEnv ? "Managing" : "Manage Packages"}
                    </button>
                    <button
                      type="button"
                      className="xs ghost"
                      disabled={anyOperationActive}
                      onClick={() => void onInspectEnvironment(env.env_id)}
                    >
                      Inspect
                    </button>
                    <button
                      type="button"
                      className="xs ghost"
                      disabled={anyOperationActive}
                      onClick={() => void onVerifyPackages(env.env_id)}
                    >
                      Verify
                    </button>
                    <button
                      type="button"
                      className="xs ghost"
                      disabled={anyOperationActive || !env.can_repair}
                      onClick={() => onRequestRepairEnvironment(env)}
                    >
                      Repair...
                    </button>
                    <button
                      type="button"
                      className="xs danger"
                      disabled={anyOperationActive || !env.can_remove}
                      onClick={() => onRequestRemoveEnvironment(env)}
                    >
                      Remove...
                    </button>
                  </>
                }
                extra={
                  envJob || isEnvActiveOp ? (
                    <div
                      className="row-prog"
                      style={{
                        display: "flex",
                        flexDirection: "row",
                        alignItems: "center",
                        gap: 10,
                      }}
                    >
                      <div style={{ flex: 1 }}>
                        <ProgressBar
                          job={
                            envJob ?? {
                              id: activeOperationId ?? "py-op",
                              stage: "Running Python operation...",
                              pct: 10,
                            }
                          }
                        />
                      </div>
                      {activeOperationId && (isEnvActiveOp || envJob?.cancellable) && (
                        <button
                          type="button"
                          className="xs danger"
                          onClick={() =>
                            void onCancelPackageOperation(
                              envJob?.cancellable
                                ? envJob.id
                                : activeOperationId
                            )
                          }
                        >
                          Cancel
                        </button>
                      )}
                    </div>
                  ) : undefined
                }
              />
            );
          })
        )}
      </div>

      {activeOperationId && !selectedEnvJob && activeOperationEnvId && (
        <div className="card" style={{ marginBottom: 14 }}>
          <div
            style={{
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              gap: 10,
            }}
          >
            <div style={{ fontSize: 12.5 }}>
              Active package operation{" "}
              <span className="mono">{activeOperationId}</span> for{" "}
              <span className="mono">{activeOperationEnvId}</span>
            </div>
            <button
              type="button"
              className="xs danger"
              onClick={() => void onCancelPackageOperation(activeOperationId)}
            >
              Cancel Operation
            </button>
          </div>
        </div>
      )}

      {/* Package Management for Selected Managed Environment */}
      <div className="sect-head">
        <h2>
          Feature Groups &amp; Modules
          {selectedEnv ? ` — ${selectedEnv.env_id}` : ""}
        </h2>
        <div className="right">
          {selectedEnv && (
            <>
              <select
                aria-label="Active managed environment"
                value={selectedEnv.env_id}
                disabled={anyOperationActive}
                onChange={(e) => onSelectEnvironment(e.target.value)}
              >
                {environments.map((env) => (
                  <option key={env.env_id} value={env.env_id}>
                    {formatEnvironmentOptionLabel(env)}
                  </option>
                ))}
              </select>
              <button
                type="button"
                className="xs ghost"
                disabled={anyOperationActive || loadingPackages}
                onClick={() => void onVerifyPackages(selectedEnv.env_id)}
              >
                {loadingPackages ? "Verifying..." : "Verify Packages"}
              </button>
            </>
          )}
        </div>
      </div>

      {!selectedEnv ? (
        <div className="card">
          <div className="empty">
            Select or create a managed Python environment above to inspect and
            install feature groups and modules.
          </div>
        </div>
      ) : loadingPackages && !packagesOverview ? (
        <div className="card">
          <div className="empty">
            Probing environment integrity and module import status for{" "}
            <span className="mono">{selectedEnv.env_id}</span>...
          </div>
        </div>
      ) : !packagesOverview ? (
        <div className="card">
          <div className="empty">
            Package overview could not be loaded for{" "}
            <span className="mono">{selectedEnv.env_id}</span>. Click{" "}
            <strong>Verify Packages</strong> to re-probe.
          </div>
        </div>
      ) : (
        <>
          {/* Health & Verification Summary */}
          <div className="card">
            <div
              style={{
                display: "flex",
                alignItems: "center",
                gap: 8,
                flexWrap: "wrap",
                marginBottom: 8,
              }}
            >
              <StatusPill
                tone={environmentStatusTone(packagesOverview.environment_status)}
              >
                {environmentStatusLabel(packagesOverview.environment_status)}
              </StatusPill>
              <StatusPill
                tone={packageHealthTone(packagesOverview.package_health)}
              >
                {packageHealthLabel(packagesOverview.package_health)}
              </StatusPill>
              <TagBadge>
                {packagesOverview.environment_healthy
                  ? "Env Healthy"
                  : "Env Action Needed"}
              </TagBadge>
              {packagesOverview.requires_verification && (
                <TagBadge tone="evidence">Requires Verification</TagBadge>
              )}
              {packagesOverview.package_operation_incomplete && (
                <TagBadge tone="evidence">Operation Incomplete</TagBadge>
              )}
            </div>
            <div className="note" style={{ marginTop: 2 }}>
              Environment integrity and optional package availability are
              tracked separately: a clean newly created environment is
              environment-healthy with optional modules marked{" "}
              <strong>Missing</strong> until installed and verified.
            </div>
            {(packagesOverview.requires_verification ||
              packagesOverview.package_operation_incomplete) && (
              <div
                className="callout"
                style={{
                  marginTop: 10,
                  borderColor:
                    "color-mix(in srgb, var(--warn) 50%, var(--line))",
                  color: "var(--warn)",
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  gap: 10,
                  flexWrap: "wrap",
                }}
              >
                <span>
                  A previous package operation did not finish cleanly (
                  {packagesOverview.last_operation_status}). Run package
                  verification to confirm installed module state.
                </span>
                <button
                  type="button"
                  className="xs"
                  disabled={anyOperationActive}
                  onClick={() =>
                    void onVerifyPackages(packagesOverview.env_id)
                  }
                >
                  Verify Packages Now
                </button>
              </div>
            )}
            {packagesOverview.failed_modules.length > 0 && (
              <div style={{ marginTop: 8, fontSize: 12, color: "var(--bad)" }}>
                Failed modules:{" "}
                {packagesOverview.failed_modules
                  .map((f) => `${f.module_id} (${f.pip_name}): ${f.reason}`)
                  .join("; ")}
              </div>
            )}
            {packagesOverview.issues.length > 0 && (
              <div style={{ marginTop: 8, fontSize: 12, color: "var(--bad)" }}>
                {packagesOverview.issues.join(" ")}
              </div>
            )}
          </div>

          {lastPackageResult &&
            lastPackageResult.env_id === packagesOverview.env_id && (
              <div className="card" style={{ marginBottom: 14 }}>
                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: 8,
                    flexWrap: "wrap",
                    marginBottom: 6,
                  }}
                >
                  <strong style={{ fontSize: 13 }}>
                    Last Package Operation: {lastPackageResult.operation}
                  </strong>
                  <StatusPill
                    tone={
                      lastPackageResult.outcome === "succeeded"
                        ? "ok"
                        : lastPackageResult.outcome === "partial_failure" ||
                          lastPackageResult.outcome === "cancelled" ||
                          lastPackageResult.outcome === "timed_out"
                        ? "warn"
                        : "bad"
                    }
                  >
                    {lastPackageResult.outcome.replace(/_/g, " ")}
                  </StatusPill>
                  {lastPackageResult.requires_verification && (
                    <TagBadge tone="evidence">Requires Verification</TagBadge>
                  )}
                </div>
                <div style={{ fontSize: 12, color: "var(--dim)" }}>
                  Completed:{" "}
                  {lastPackageResult.completed_modules.join(", ") || "none"} ·
                  Failed:{" "}
                  {lastPackageResult.failed_modules
                    .map((f) => `${f.module_id} (${f.reason})`)
                    .join("; ") || "none"}
                </div>
                {lastPackageResult.error && (
                  <div
                    style={{
                      fontSize: 12,
                      color: "var(--bad)",
                      marginTop: 4,
                    }}
                  >
                    {lastPackageResult.error}
                  </div>
                )}
              </div>
            )}

          {/* D. Four Feature Groups */}
          <div className="sect-head">
            <h2>Feature Groups ({packagesOverview.groups.length})</h2>
            <div className="right">
              <span>Unverified against reference Flex binary</span>
            </div>
          </div>
          <div className="card flush">
            {packagesOverview.groups.map((grp) => (
              <ItemRow
                key={grp.id}
                mark={grp.id.slice(0, 4).toUpperCase()}
                title={
                  <>
                    <span>{grp.label}</span>
                    <StatusPill tone={grp.functional ? "ok" : "neutral"}>
                      {grp.functional ? "Functional" : "Not Ready"}
                    </StatusPill>
                    {!grp.package_mappings_verified && (
                      <TagBadge tone="evidence">Mapping Unverified</TagBadge>
                    )}
                    {grp.requires_64bit && <TagBadge>64-bit</TagBadge>}
                  </>
                }
                meta={
                  <>
                    {grp.description}
                    <div
                      style={{
                        display: "flex",
                        gap: 6,
                        flexWrap: "wrap",
                        marginTop: 6,
                      }}
                    >
                      {grp.modules.map((gm) => (
                        <StatusPill key={gm.id} tone={moduleStateTone(gm.state)}>
                          {`${gm.import_name}: ${moduleStateLabel(gm.state)}`}
                        </StatusPill>
                      ))}
                    </div>
                  </>
                }
                note={grp.verification_note}
                noteTone="warn"
                actions={
                  <button
                    type="button"
                    className="xs primary"
                    disabled={
                      anyOperationActive || !packagesOverview.environment_healthy
                    }
                    onClick={() =>
                      void onInstallGroup(packagesOverview.env_id, grp.id)
                    }
                  >
                    Install Group
                  </button>
                }
              />
            ))}
          </div>

          {/* C. Eleven Feature Modules */}
          <div className="sect-head">
            <h2>Feature Modules ({packagesOverview.modules.length})</h2>
            <div className="right">
              <span>Allowlisted isolated pip operations</span>
            </div>
          </div>
          <div className="card flush">
            {packagesOverview.modules.map((mod) => (
              <ItemRow
                key={mod.id}
                mark={mod.import_name.slice(0, 3).toUpperCase()}
                title={
                  <>
                    <span>{mod.display_name}</span>
                    <StatusPill tone={moduleStateTone(mod.state)}>
                      {moduleStateLabel(mod.state)}
                    </StatusPill>
                    {mod.installed_version && (
                      <TagBadge>{`v${mod.installed_version}`}</TagBadge>
                    )}
                    <TagBadge tone={mod.import_ok ? "accent" : "neutral"}>
                      {mod.import_ok ? "Import Verified" : "Not Verified"}
                    </TagBadge>
                    {mod.requires_64bit && <TagBadge>64-bit</TagBadge>}
                  </>
                }
                meta={
                  <>
                    Import:{" "}
                    <span className="mono" style={{ userSelect: "text" }}>
                      {mod.import_name}
                    </span>
                    {" · Package: "}
                    <span className="mono" style={{ userSelect: "text" }}>
                      {mod.pip_name}
                    </span>
                  </>
                }
                note={
                  mod.error
                    ? mod.error
                    : mod.conflict_note || mod.heavy_download_note
                    ? [mod.conflict_note, mod.heavy_download_note]
                        .filter(Boolean)
                        .join(" ")
                    : undefined
                }
                noteTone={
                  mod.error ? "bad" : mod.conflict_note ? "warn" : "default"
                }
                actions={
                  <>
                    <button
                      type="button"
                      className="xs"
                      disabled={
                        anyOperationActive || !packagesOverview.environment_healthy
                      }
                      onClick={() =>
                        void onInstallModule(packagesOverview.env_id, mod.id)
                      }
                    >
                      {mod.installed ? "Reinstall" : "Install"}
                    </button>
                    {mod.installed && (
                      <button
                        type="button"
                        className="xs danger"
                        disabled={
                          anyOperationActive ||
                          !packagesOverview.environment_healthy
                        }
                        onClick={() =>
                          void onUninstallModule(packagesOverview.env_id, mod.id)
                        }
                      >
                        Uninstall
                      </button>
                    )}
                  </>
                }
              />
            ))}
          </div>
        </>
      )}
    </>
  );
};

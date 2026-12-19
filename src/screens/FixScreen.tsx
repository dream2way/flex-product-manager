import React from "react";
import { HeroBanner } from "../components/HeroBanner";
import { ItemRow } from "../components/ItemRow";
import { ProgressBar } from "../components/ProgressBar";
import { StatusPill, TagBadge } from "../components/StatusPill";
import type {
  BusyJob,
  CepExtensionInfo,
  DiagnosticItem,
  DiagnosticsSnapshot,
  DuplicateCopyInfo,
  EnvironmentPackagesOverview,
  FixVerificationNotice,
  ManagedPythonEnvironmentSummary,
  PageId,
  PillTone,
  PythonFeatureReadinessReport,
  PythonFeatureReadinessState,
  PythonInterpreterDiscoveryView,
  QuarantineEntrySummary,
  RemediationActionRequest,
  RemediationBatchResult,
} from "../types/app";
import {
  environmentStatusLabel,
  environmentStatusTone,
  interpreterCompatibilityLabel,
  interpreterCompatibilityTone,
  packageHealthLabel,
  packageHealthTone,
} from "../utils/pythonUi";

function featureReadinessLabel(state: PythonFeatureReadinessState): string {
  switch (state) {
    case "ready":
      return "Ready";
    case "missing":
      return "Missing";
    case "version_mismatch":
      return "VersionMismatch";
    case "environment_unavailable":
      return "EnvironmentUnavailable";
    case "mapping_unverified":
      return "MappingUnverified";
    case "inspection_failed":
      return "InspectionFailed";
  }
}

function featureReadinessTone(state: PythonFeatureReadinessState): PillTone {
  switch (state) {
    case "ready":
      return "ok";
    case "missing":
      return "neutral";
    case "mapping_unverified":
    case "environment_unavailable":
      return "warn";
    case "version_mismatch":
    case "inspection_failed":
      return "bad";
  }
}

function explainBlockedReason(
  c: DiagnosticItem,
  pythonMissing: boolean
): string | null {
  if (c.fixable) return null;
  switch (c.id) {
    case "cep_reparse_points":
      return "Blocked: automated remediation refuses Windows reparse points/junctions; remove or replace manually.";
    case "cep_roots":
      return c.kind === "issue"
        ? "Blocked from auto-fix: root anomaly or user permission requires manual review or Permissions UAC ACL."
        : "Blocked without UAC: Shared CEP folder is read-only; grant ACL in Permissions or use User CEP scope.";
    case "cep_receipts":
      return "Blocked: no verified rollback snapshot exists for this extension.";
    case "cep_integrity":
      return "Blocked: no verified rollback snapshot is available to restore automatically.";
    case "python_runtime":
      return pythonMissing
        ? "Blocked from auto-fix: no local Python 3 detected; use Open Python Download to install 64-bit Python 3.9+ manually."
        : "Blocked from auto-fix: select a verified 64-bit Python 3.9+ interpreter below or clear invalid selection.";
    case "python_feature_modules":
      return "Blocked from auto-fix: diagnostics scans never auto-install packages; manage environments & modules in Add-ons → Python & Runtimes.";
    default:
      return c.recommended_action
        ? `Manual action only: ${c.recommended_action}`
        : "Informational / manual remediation only.";
  }
}

interface FixScreenProps {
  snapshot: DiagnosticsSnapshot | null;
  cepPanels: CepExtensionInfo[];
  activePythonPath: string | null;
  pythonDiscovery: PythonInterpreterDiscoveryView | null;
  pythonEnvironments: ManagedPythonEnvironmentSummary[];
  pythonPackagesOverview: EnvironmentPackagesOverview | null;
  rowJobs: Record<string, BusyJob>;
  batchResult: RemediationBatchResult | null;
  diagnosticsError?: string | null;
  lastVerificationNotice?: FixVerificationNotice | null;
  onSelectPython: (executable: string) => void;
  onResetPythonDefault: () => void;
  onOpenPythonRuntimes: () => void;
  onVerifyPythonPackages: (envId: string) => void;
  onRequestOpenPythonDownload?: () => void;
  onNavigate: (page: PageId) => void;
  onRecheck: () => void;
  onOpenFolder: (path: string) => void;
  onRequestEnableCsxsDebug: () => void;
  onRequestQuarantineDuplicate: (bundleId: string, copy: DuplicateCopyInfo) => void;
  onRequestRestoreQuarantinedCep: (entry: QuarantineEntrySummary) => void;
  onRequestRollbackCep: (params: {
    productId: string;
    productName: string;
    installDirName: string;
    scope: "user" | "shared";
  }) => void;
  onRequestApplyBatchRemediation: (
    requests: RemediationActionRequest[],
    previewLines: string[]
  ) => void;
  onRequestExportDesktopReport: () => void;
}

export const FixScreen: React.FC<FixScreenProps> = ({
  snapshot,
  cepPanels,
  activePythonPath,
  pythonDiscovery,
  pythonEnvironments,
  pythonPackagesOverview,
  rowJobs,
  batchResult,
  diagnosticsError = null,
  lastVerificationNotice = null,
  onSelectPython,
  onResetPythonDefault,
  onOpenPythonRuntimes,
  onVerifyPythonPackages,
  onRequestOpenPythonDownload,
  onNavigate,
  onRecheck,
  onOpenFolder,
  onRequestEnableCsxsDebug,
  onRequestQuarantineDuplicate,
  onRequestRestoreQuarantinedCep,
  onRequestRollbackCep,
  onRequestApplyBatchRemediation,
  onRequestExportDesktopReport,
}) => {
  const checks = snapshot?.checks ?? [];
  const issues = checks.filter((c) => c.kind === "issue");
  const recommendations = checks.filter((c) => c.kind === "recommendation");
  const healthy = checks.filter((c) => c.kind === "ok");
  const interpreters = snapshot?.interpreters ?? [];
  const csxsKeys = snapshot?.csxs_keys ?? [];
  const duplicateGroups = snapshot?.duplicate_groups ?? [];
  const quarantined = snapshot?.quarantined_ceps ?? [];
  const logsInsp = snapshot?.cep_logs_inspection;
  const plan = snapshot?.remediation_plan;
  const featureReadiness: PythonFeatureReadinessReport | null =
    snapshot?.python_feature_readiness ?? null;

  const pythonKnown = snapshot !== null || pythonDiscovery !== null;
  const pythonMissing =
    pythonKnown &&
    (pythonDiscovery
      ? pythonDiscovery.interpreters.length === 0
      : interpreters.length === 0);

  const issueCount = snapshot?.issue_count ?? 0;
  const recCount = snapshot?.recommendation_count ?? 0;

  const brokenRollbackPanel = cepPanels.find(
    (p) =>
      !p.is_backup &&
      !p.is_reparse_point &&
      p.rollback_available &&
      p.receipt_product_id &&
      (p.receipt_status === "tampered" || p.manifest_error !== null || !p.has_client_index)
  );

  const handleOpenBatchPreview = () => {
    const reqs: RemediationActionRequest[] = [];
    const lines: string[] = [];

    if (!csxsKeys.some((k) => k.enabled)) {
      reqs.push({ kind: "enable_csxs_debug" });
      lines.push("• Enable HKCU\\Software\\Adobe\\CSXS.9..14 PlayerDebugMode=1");
    }
    if (brokenRollbackPanel && brokenRollbackPanel.receipt_product_id) {
      reqs.push({
        kind: "rollback_managed_cep",
        product_id: brokenRollbackPanel.receipt_product_id,
        install_dir_name: brokenRollbackPanel.folder_name,
        scope: brokenRollbackPanel.scope,
      });
      lines.push(
        `• Roll back managed extension '${brokenRollbackPanel.name}' (${brokenRollbackPanel.install_path})`
      );
    }
    for (const grp of duplicateGroups) {
      reqs.push({
        kind: "quarantine_duplicate",
        bundle_id: grp.bundle_id,
        target_path: "",
      });
      lines.push(
        `• Duplicate '${grp.bundle_id}': skipped in batch until you select the exact copy below`
      );
    }
    onRequestApplyBatchRemediation(reqs, lines);
  };

  return (
    <section className="page">
      <div className="page-head">
        <div>
          <h1>Fix</h1>
          <p className="sub">
            Adobe CEP diagnostics, receipt verification, duplicate quarantine, and confirmed repairs.
          </p>
        </div>
        <div className="grow" />
        {(plan?.auto_fixable_count ?? 0) > 0 && (
          <button type="button" className="primary" onClick={handleOpenBatchPreview}>
            Preview &amp; Apply Safe Fixes…
          </button>
        )}
        <button type="button" onClick={onRecheck}>
          Run Read-only Check
        </button>
      </div>

      <div className="scroll">
        <HeroBanner
          tone={issueCount > 0 ? "warn" : "accent"}
          icon={
            <svg viewBox="0 0 24 24">
              {issueCount > 0 ? (
                <path d="M12 8v5m0 3.5h.01" />
              ) : (
                <path d="M5 13l4 4L19 7" />
              )}
            </svg>
          }
          title={
            issueCount > 0
              ? `${issueCount} detected issue(s) · ${recCount} recommendation(s)`
              : recCount > 0
              ? `0 detected issues · ${recCount} recommendation(s)`
              : "All inspected Adobe CEP & runtime checks passed"
          }
          subtitle={
            plan?.summary ??
            "Read-only inspection of HKCU CSXS.9–14 registry keys, CEP bundles, receipts, Python 3 interpreters, and Adobe CEP logs."
          }
          action={
            <button type="button" onClick={() => onNavigate("permissions")}>
              Review Permissions
            </button>
          }
        />

        {rowJobs["fix-scan"] && (
          <div className="card">
            <ProgressBar job={rowJobs["fix-scan"]} />
          </div>
        )}

        {diagnosticsError && (
          <div
            className="callout"
            style={{
              borderColor: "color-mix(in srgb, var(--bad) 55%, var(--line))",
              color: "var(--bad)",
              marginBottom: 12,
            }}
          >
            <strong>Diagnostics error:</strong> {diagnosticsError}
          </div>
        )}

        {lastVerificationNotice && (
          <div className="card">
            <div className="sect-head" style={{ marginTop: 0 }}>
              <h2>Last Single-Action Post-Remediation Check</h2>
              <div className="right">
                <StatusPill
                  tone={lastVerificationNotice.verifiedResolved ? "ok" : "warn"}
                >
                  {lastVerificationNotice.verifiedResolved
                    ? "Verified Resolved"
                    : "Not Resolved / Needs Review"}
                </StatusPill>
              </div>
            </div>
            <div className="pref">
              <div className="txt">
                <b>
                  {lastVerificationNotice.action} ({lastVerificationNotice.target})
                </b>
                <span>{lastVerificationNotice.detail}</span>
              </div>
            </div>
          </div>
        )}

        {batchResult && (
          <div className="card">
            <div className="sect-head" style={{ marginTop: 0 }}>
              <h2>Last Remediation Verification Result</h2>
              <div className="right">
                <StatusPill tone={batchResult.all_verified ? "ok" : "warn"}>
                  {batchResult.all_verified
                    ? "All Verified Resolved"
                    : "Unverified / Remaining Issues"}{" "}
                  · Issues: {batchResult.pre_issue_count} →{" "}
                  {batchResult.post_issue_count}
                </StatusPill>
              </div>
            </div>
            {batchResult.steps.map((st) => (
              <div className="pref" key={st.step_id}>
                <div className="txt">
                  <b>
                    {st.action} ({st.target})
                  </b>
                  <span>{st.detail}</span>
                </div>
                <StatusPill
                  tone={
                    st.status === "succeeded" && st.verified_resolved
                      ? "ok"
                      : st.status === "skipped" ||
                        (st.status === "succeeded" && !st.verified_resolved)
                      ? "warn"
                      : "bad"
                  }
                >
                  {st.status === "succeeded" && st.verified_resolved
                    ? "succeeded (verified)"
                    : st.status === "succeeded"
                    ? "succeeded (unverified after re-scan)"
                    : st.status}
                </StatusPill>
              </div>
            ))}
          </div>
        )}

        <div className="sect-head">
          <h2>Detected Issues ({issues.length})</h2>
          <div className="right">
            <TagBadge>Confirmed Defects</TagBadge>
          </div>
        </div>
        <div className="card flush">
          {!snapshot && !diagnosticsError ? (
            <div className="empty">
              Loading read-only system diagnostics… Click Run Read-only Check to scan.
            </div>
          ) : issues.length === 0 ? (
            <div className="empty">
              No broken CEP bundles, duplicate bundle IDs, receipt mismatches, or invalid Python paths detected.
            </div>
          ) : (
            issues.map((c) => {
              const blockedReason = explainBlockedReason(c, pythonMissing);
              const noteParts = [c.recommended_action, blockedReason].filter(
                Boolean
              );
              return (
                <ItemRow
                  key={c.id}
                  title={
                    <>
                      {c.title}
                      <TagBadge>{c.category}</TagBadge>
                      <TagBadge tone={c.fixable ? "accent" : "neutral"}>
                        {c.fixable ? "Fixable" : "Manual / Blocked"}
                      </TagBadge>
                    </>
                  }
                  meta={c.detail}
                  note={noteParts.join(" · ") || undefined}
                  noteTone="bad"
                  actions={
                    <>
                      <StatusPill tone="bad">Severity: High</StatusPill>
                      {c.fix_action === "rollback_managed_cep" &&
                        brokenRollbackPanel &&
                        brokenRollbackPanel.receipt_product_id && (
                          <button
                            type="button"
                            className="sm primary"
                            onClick={() =>
                              onRequestRollbackCep({
                                productId: brokenRollbackPanel.receipt_product_id!,
                                productName: brokenRollbackPanel.name,
                                installDirName: brokenRollbackPanel.folder_name,
                                scope:
                                  brokenRollbackPanel.scope === "shared"
                                    ? "shared"
                                    : "user",
                              })
                            }
                          >
                            Rollback Managed Copy…
                          </button>
                        )}
                      {c.fix_action === "resolve_duplicates" && (
                        <TagBadge tone="evidence">
                          Select Copy Below
                        </TagBadge>
                      )}
                      {c.id === "cep_receipts" && (
                        <button
                          type="button"
                          className="sm"
                          onClick={() => onNavigate("panels")}
                        >
                          Inspect Panels
                        </button>
                      )}
                      {c.id === "cep_roots" && (
                        <button
                          type="button"
                          className="sm"
                          onClick={() => onNavigate("permissions")}
                        >
                          Review in Permissions
                        </button>
                      )}
                      {c.id === "python_runtime" && activePythonPath && (
                        <button
                          type="button"
                          className="sm"
                          onClick={onResetPythonDefault}
                        >
                          Clear selection
                        </button>
                      )}
                      {c.id === "python_feature_modules" && (
                        <button
                          type="button"
                          className="sm"
                          onClick={onOpenPythonRuntimes}
                        >
                          Manage Runtimes →
                        </button>
                      )}
                    </>
                  }
                />
              );
            })
          )}
        </div>

        {duplicateGroups.length > 0 && (
          <>
            <div className="sect-head">
              <h2>Duplicate CEP Bundle IDs — Explicit Copy Selection ({duplicateGroups.length})</h2>
              <div className="right">
                <TagBadge>Recoverable Quarantine</TagBadge>
              </div>
            </div>
            {duplicateGroups.map((grp) => (
              <div className="card flush" key={grp.bundle_id}>
                {grp.copies.map((copy) => (
                  <ItemRow
                    key={copy.target_key}
                    mark={copy.scope === "shared" ? "SH" : "US"}
                    title={
                      <>
                        {copy.name}
                        <TagBadge>{copy.scope}</TagBadge>
                        <TagBadge>v{copy.version}</TagBadge>
                        <TagBadge>{copy.receipt_status}</TagBadge>
                      </>
                    }
                    meta={<span className="mono">{copy.install_path}</span>}
                    note={
                      copy.is_reparse_point
                        ? "Blocked: Windows reparse point/junction"
                        : copy.writable
                        ? "Writable — eligible for confirmed quarantine backup"
                        : "Read-only — grant write permission in Permissions first"
                    }
                    noteTone={copy.writable && !copy.is_reparse_point ? "default" : "warn"}
                    actions={
                      <button
                        type="button"
                        className="sm danger"
                        disabled={!copy.writable || copy.is_reparse_point}
                        onClick={() => onRequestQuarantineDuplicate(grp.bundle_id, copy)}
                      >
                        Quarantine This Copy…
                      </button>
                    }
                  />
                ))}
              </div>
            ))}
          </>
        )}

        {quarantined.length > 0 && (
          <>
            <div className="sect-head">
              <h2>Quarantined CEP Backups ({quarantined.length})</h2>
            </div>
            <div className="card flush">
              {quarantined.map((q) => (
                <ItemRow
                  key={q.quarantine_id}
                  mark={q.original_scope === "shared" ? "SH" : "US"}
                  title={
                    <>
                      {q.name}
                      <TagBadge>{q.bundle_id}</TagBadge>
                      <TagBadge>v{q.version}</TagBadge>
                      <TagBadge>{q.file_count} files</TagBadge>
                    </>
                  }
                  meta={<span className="mono">{q.original_path}</span>}
                  note={`Receipt state when quarantined: ${q.receipt_status}`}
                  actions={
                    <>
                      <StatusPill tone={q.integrity_ok ? "ok" : "bad"}>
                        {q.integrity_ok ? "Hashes verified" : "Backup tampered"}
                      </StatusPill>
                      <button
                        type="button"
                        className="sm"
                        disabled={!q.integrity_ok}
                        onClick={() => onRequestRestoreQuarantinedCep(q)}
                      >
                        Restore…
                      </button>
                    </>
                  }
                />
              ))}
            </div>
          </>
        )}

        <div className="sect-head">
          <h2>Recommendations ({recommendations.length})</h2>
          <div className="right">
            <TagBadge>Advisory</TagBadge>
          </div>
        </div>
        <div className="card flush">
          {recommendations.length === 0 ? (
            <div className="empty">No optional configuration recommendations right now.</div>
          ) : (
            recommendations.map((c) => {
              const blockedReason = explainBlockedReason(c, pythonMissing);
              const noteParts = [c.recommended_action, blockedReason].filter(
                Boolean
              );
              return (
                <ItemRow
                  key={c.id}
                  title={
                    <>
                      {c.title}
                      <TagBadge>{c.category}</TagBadge>
                      <TagBadge tone={c.fixable ? "accent" : "neutral"}>
                        {c.fixable ? "Fixable" : "Manual / Blocked"}
                      </TagBadge>
                    </>
                  }
                  meta={c.detail}
                  note={noteParts.join(" · ") || undefined}
                  noteTone="warn"
                  actions={
                    <>
                      <StatusPill tone="warn">Severity: Advisory</StatusPill>
                      {c.id === "cep_debug_registry" && (
                        <button
                          type="button"
                          className="sm primary"
                          onClick={onRequestEnableCsxsDebug}
                        >
                          Enable Debug Mode…
                        </button>
                      )}
                      {c.id === "cep_roots" && (
                        <button
                          type="button"
                          className="sm"
                          onClick={() => onNavigate("permissions")}
                        >
                          Review in Permissions
                        </button>
                      )}
                      {c.id === "models_dir_setting" && (
                        <button
                          type="button"
                          className="sm"
                          onClick={() => onNavigate("settings")}
                        >
                          Settings
                        </button>
                      )}
                      {c.id === "python_runtime" &&
                        pythonMissing &&
                        onRequestOpenPythonDownload && (
                          <button
                            type="button"
                            className="sm primary"
                            onClick={onRequestOpenPythonDownload}
                          >
                            Open Python Download
                          </button>
                        )}
                      {c.id === "python_feature_modules" && (
                        <button
                          type="button"
                          className="sm"
                          onClick={onOpenPythonRuntimes}
                        >
                          Manage Runtimes →
                        </button>
                      )}
                    </>
                  }
                />
              );
            })
          )}
        </div>

        <div className="sect-head">
          <h2>Adobe CEP Logs (Bounded Read-only Inspection)</h2>
          <div className="right">
            <TagBadge>{logsInsp?.total_files ?? 0} file(s)</TagBadge>
          </div>
        </div>
        <div className="card flush">
          {!logsInsp || !logsInsp.exists ? (
            <div className="empty">
              {logsInsp?.flex_log_note ??
                "No Adobe CEP logs directory detected under %LOCALAPPDATA%\\Adobe\\CEP\\logs."}
            </div>
          ) : logsInsp.inspected_files.length === 0 ? (
            <div className="empty">
              {logsInsp.flex_log_note} (0 log files inside directory).
            </div>
          ) : (
            logsInsp.inspected_files.slice(0, 6).map((lf) => (
              <ItemRow
                key={lf.filename}
                mark="LG"
                title={
                  <>
                    {lf.filename}
                    {lf.truncated && <TagBadge>tail 64 KB</TagBadge>}
                  </>
                }
                meta={`${lf.size_bytes} bytes · ${lf.error_lines.length} error/fail line(s)`}
                note={
                  lf.unreadable_reason ??
                  (lf.error_lines[0] || "No ERROR/FAIL lines in inspected tail.")
                }
                noteTone={lf.error_lines.length > 0 ? "warn" : "default"}
              />
            ))
          )}
        </div>

        <div className="sect-head">
          <h2>Healthy Checks ({healthy.length})</h2>
        </div>
        <div className="card flush">
          {healthy.length === 0 ? (
            <div className="empty">No healthy baseline checks recorded yet.</div>
          ) : (
            healthy.map((c) => (
              <ItemRow
                key={c.id}
                title={
                  <>
                    {c.title}
                    <TagBadge>{c.category}</TagBadge>
                  </>
                }
                meta={c.detail}
                actions={<StatusPill tone="ok">OK</StatusPill>}
              />
            ))
          )}
        </div>

        <div className="sect-head">
          <h2>
            Python 3 Interpreter Diagnostics (
            {pythonDiscovery?.interpreters.length ?? interpreters.length})
          </h2>
          <div className="right" style={{ display: "flex", gap: 10, alignItems: "center" }}>
            {pythonMissing && onRequestOpenPythonDownload && (
              <button
                type="button"
                className="sm primary"
                onClick={onRequestOpenPythonDownload}
              >
                Open Python Download
              </button>
            )}
            {activePythonPath && (
              <button
                type="button"
                className="link-btn"
                onClick={onResetPythonDefault}
              >
                Clear selection
              </button>
            )}
            <button
              type="button"
              className="link-btn"
              onClick={onOpenPythonRuntimes}
            >
              Manage Runtimes →
            </button>
          </div>
        </div>
        {pythonDiscovery?.selected_interpreter_valid === false &&
          pythonDiscovery.selected_interpreter_error && (
            <div
              className="callout"
              style={{
                borderColor: "color-mix(in srgb, var(--warn) 55%, var(--line))",
                color: "var(--warn)",
                marginBottom: 10,
              }}
            >
              Selected Python interpreter validation failed:{" "}
              {pythonDiscovery.selected_interpreter_error}. Select a validated
              64-bit Python 3.9+ interpreter below or clear selection.
            </div>
          )}
        <div className="card flush">
          {pythonDiscovery ? (
            pythonDiscovery.interpreters.length === 0 ? (
              <div className="empty">
                No valid Python 3 interpreter found in PATH, py.exe launcher, or
                %LOCALAPPDATA%\Programs\Python. Install standard 64-bit Python
                3.9+ and re-check diagnostics.
                {onRequestOpenPythonDownload && (
                  <div style={{ marginTop: 10 }}>
                    <button
                      type="button"
                      className="sm primary"
                      onClick={onRequestOpenPythonDownload}
                    >
                      Open Python Download
                    </button>
                  </div>
                )}
              </div>
            ) : (
              pythonDiscovery.interpreters.map((py) => {
                const isSelected =
                  activePythonPath !== null &&
                  activePythonPath.toLowerCase() === py.executable.toLowerCase();
                const compatTone = interpreterCompatibilityTone(
                  py.compatibility_status
                );
                return (
                  <ItemRow
                    key={py.executable}
                    mark="PY"
                    markTone={isSelected ? "flex" : "default"}
                    title={
                      <>
                        Python {py.version} ({py.arch_bits}-bit)
                        <StatusPill tone={compatTone}>
                          {interpreterCompatibilityLabel(
                            py.compatibility_status
                          )}
                        </StatusPill>
                        {py.on_path && <TagBadge>PATH</TagBadge>}
                        <TagBadge tone={py.has_pip ? "accent" : "evidence"}>
                          {py.has_pip
                            ? `pip ${py.pip_version ?? "ready"}`
                            : "pip missing"}
                        </TagBadge>
                        <TagBadge tone={py.has_venv ? "accent" : "evidence"}>
                          {py.has_venv ? "venv ready" : "venv missing"}
                        </TagBadge>
                        <TagBadge tone={py.ssl_ready ? "accent" : "evidence"}>
                          {py.ssl_ready
                            ? `SSL (${py.ssl_ca_count} CAs)`
                            : py.has_ssl
                            ? `SSL limited (${py.ssl_ca_count} CAs)`
                            : "SSL missing"}
                        </TagBadge>
                      </>
                    }
                    meta={
                      <span className="mono" style={{ userSelect: "text" }}>
                        {py.executable}
                      </span>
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
                      isSelected ? (
                        <StatusPill tone="ok">Selected</StatusPill>
                      ) : (
                        <button
                          type="button"
                          className="sm"
                          disabled={
                            !py.supported_python ||
                            py.is_embedded_pth ||
                            py.is_venv
                          }
                          onClick={() => onSelectPython(py.executable)}
                        >
                          Use this
                        </button>
                      )
                    }
                  />
                );
              })
            )
          ) : interpreters.length === 0 ? (
            <div className="empty">
              No Python 3 interpreter found in PATH, py.exe launcher, or %LOCALAPPDATA%\Programs\Python.
              {pythonKnown && onRequestOpenPythonDownload && (
                <div style={{ marginTop: 10 }}>
                  <button
                    type="button"
                    className="sm primary"
                    onClick={onRequestOpenPythonDownload}
                  >
                    Open Python Download
                  </button>
                </div>
              )}
            </div>
          ) : (
            interpreters.map((py) => {
              const isSelected =
                activePythonPath !== null &&
                activePythonPath.toLowerCase() === py.executable.toLowerCase();
              return (
                <ItemRow
                  key={py.executable}
                  mark="PY"
                  markTone={isSelected ? "flex" : "default"}
                  title={
                    <>
                      Python {py.version}
                      {py.on_path && <TagBadge>PATH</TagBadge>}
                      {py.has_pip && <TagBadge>pip</TagBadge>}
                      {py.has_ssl && <TagBadge>ssl</TagBadge>}
                    </>
                  }
                  meta={<span className="mono">{py.executable}</span>}
                  actions={
                    isSelected ? (
                      <StatusPill tone="ok">Selected</StatusPill>
                    ) : (
                      <button
                        type="button"
                        className="sm"
                        onClick={() => onSelectPython(py.executable)}
                      >
                        Use this
                      </button>
                    )
                  }
                />
              );
            })
          )}
        </div>

        <div className="sect-head">
          <h2>
            Managed Environment &amp; Package Health ({pythonEnvironments.length})
          </h2>
          <div className="right">
            <button
              type="button"
              className="link-btn"
              onClick={onOpenPythonRuntimes}
            >
              Open Python &amp; Runtimes →
            </button>
          </div>
        </div>
        <div className="card flush">
          {pythonEnvironments.length === 0 ? (
            <div className="empty">
              No managed Python virtual environments created yet. Open{" "}
              <strong>Add-ons → Python &amp; Runtimes</strong> to create one
              safely.
            </div>
          ) : (
            pythonEnvironments.map((env) => {
              const pkgMatchesEnv =
                pythonPackagesOverview?.env_id === env.env_id;
              const guidance: string[] = [];
              if (env.issues.length > 0) {
                guidance.push(env.issues.join(" "));
              }
              if (!env.environment_healthy) {
                guidance.push(
                  env.can_repair
                    ? "Recovery: Open Add-ons → Python & Runtimes to run a staged repair."
                    : "Recovery: Inspect or remove this environment in Add-ons → Python & Runtimes."
                );
              } else if (pkgMatchesEnv && pythonPackagesOverview?.requires_verification) {
                guidance.push(
                  "Recovery: Verify packages to confirm state after an incomplete package operation."
                );
              }
              return (
                <ItemRow
                  key={env.env_id}
                  mark="ENV"
                  markTone={env.environment_healthy ? "flex" : "default"}
                    title={
                      <>
                        <span className="mono">{env.env_id}</span>
                        <StatusPill
                          tone={environmentStatusTone(env.environment_status)}
                        >
                          {environmentStatusLabel(env.environment_status)}
                        </StatusPill>
                        {pkgMatchesEnv && pythonPackagesOverview && (
                          <StatusPill
                            tone={packageHealthTone(
                              pythonPackagesOverview.package_health
                            )}
                          >
                            {packageHealthLabel(
                              pythonPackagesOverview.package_health
                            )}
                          </StatusPill>
                        )}
                      </>
                    }
                    meta={
                      <>
                        Python{" "}
                        {env.probed_version || env.base_python_version || "?"} (
                        {env.probed_arch_bits || env.base_arch_bits || "?"}-bit)
                        {" · "}
                        {env.receipt_present
                          ? "Receipt verified"
                          : "Receipt missing/unverified"}
                        <br />
                        <span className="mono" style={{ userSelect: "text" }}>
                          {env.environment_path}
                        </span>
                      </>
                    }
                    note={
                      guidance.length > 0 ? guidance.join(" ") : undefined
                    }
                    noteTone={env.environment_healthy ? "warn" : "bad"}
                  actions={
                    <>
                      <button
                        type="button"
                        className="xs ghost"
                        onClick={() => onVerifyPythonPackages(env.env_id)}
                      >
                        Verify Packages
                      </button>
                      <button
                        type="button"
                        className="xs"
                        onClick={onOpenPythonRuntimes}
                      >
                        Manage
                      </button>
                    </>
                  }
                />
              );
            })
          )}
        </div>

        <div className="sect-head">
          <h2>
            Python Feature-Module Readiness (
            {featureReadiness?.modules.length ?? 0} Modules ·{" "}
            {featureReadiness?.groups.length ?? 0} Groups)
          </h2>
          <div className="right">
            {featureReadiness && (
              <StatusPill
                tone={featureReadinessTone(featureReadiness.env_readiness)}
              >
                {featureReadinessLabel(featureReadiness.env_readiness)}
              </StatusPill>
            )}
            <button
              type="button"
              className="link-btn"
              onClick={onOpenPythonRuntimes}
            >
              Manage Modules in Add-ons →
            </button>
          </div>
        </div>
        {featureReadiness ? (
          <div className="card flush" data-testid="fix-python-feature-readiness">
            <div className="pref">
              <div className="txt">
                <b>
                  {featureReadiness.env_id
                    ? `Managed Environment: ${featureReadiness.env_id}`
                    : "Managed Python Environment"}
                </b>
                <span>
                  {featureReadiness.summary}
                  {featureReadiness.inspection_error
                    ? ` (${featureReadiness.inspection_error})`
                    : ""}
                </span>
              </div>
              <StatusPill
                tone={featureReadinessTone(featureReadiness.env_readiness)}
              >
                {featureReadinessLabel(featureReadiness.env_readiness)}
              </StatusPill>
            </div>
            {featureReadiness.groups.map((grp) => (
              <ItemRow
                key={`grp-${grp.id}`}
                mark="GP"
                title={
                  <>
                    {grp.label}
                    <TagBadge>
                      {grp.ready_module_count}/{grp.total_module_count} clean-room modules
                    </TagBadge>
                    <TagBadge
                      tone={grp.package_mappings_verified ? "accent" : "evidence"}
                    >
                      {grp.package_mappings_verified
                        ? "Mappings Verified"
                        : "Mappings Unverified"}
                    </TagBadge>
                  </>
                }
                meta={`Modules: ${grp.module_ids.join(", ")}`}
                note={grp.verification_note}
                noteTone={grp.package_mappings_verified ? "default" : "warn"}
                actions={
                  <StatusPill tone={featureReadinessTone(grp.readiness)}>
                    {featureReadinessLabel(grp.readiness)}
                  </StatusPill>
                }
              />
            ))}
            {featureReadiness.modules.map((mod) => (
              <ItemRow
                key={`mod-${mod.id}`}
                mark="MD"
                markTone={mod.readiness === "ready" ? "flex" : "default"}
                title={
                  <>
                    {mod.display_name}
                    <TagBadge>{mod.import_name}</TagBadge>
                    <TagBadge>{mod.pip_name}</TagBadge>
                    {mod.requires_64bit && <TagBadge>64-bit</TagBadge>}
                  </>
                }
                meta={
                  mod.installed_version
                    ? `Detected version: ${mod.installed_version} (isolated -I import verified=${mod.import_ok})`
                    : `Isolated -I import verified: ${mod.import_ok ? "yes" : "no"}`
                }
                note={mod.note ?? undefined}
                noteTone={
                  mod.readiness === "inspection_failed" ||
                  mod.readiness === "version_mismatch"
                    ? "bad"
                    : "default"
                }
                actions={
                  <StatusPill tone={featureReadinessTone(mod.readiness)}>
                    {featureReadinessLabel(mod.readiness)}
                  </StatusPill>
                }
              />
            ))}
          </div>
        ) : (
          <div className="card flush">
            <div className="empty">
              Run Read-only Check to inspect isolated managed Python feature modules.
            </div>
          </div>
        )}

        <div className="sect-head">
          <h2>Adobe CSXS Registry State (HKCU)</h2>
        </div>
        <div className="card flush">
          {csxsKeys.length === 0 ? (
            <div className="empty">Registry keys not scanned yet.</div>
          ) : (
            csxsKeys.map((k) => (
              <ItemRow
                key={k.version}
                mark={`C${k.version}`}
                title={`CSXS.${k.version}`}
                meta={<span className="mono">{k.registry_path}</span>}
                note={`PlayerDebugMode = ${k.value ?? "(not set)"}`}
                actions={
                  <StatusPill tone={k.enabled ? "ok" : "neutral"}>
                    {k.enabled ? "Enabled (1)" : "Not enabled"}
                  </StatusPill>
                }
              />
            ))
          )}
        </div>

        <div style={{ display: "flex", gap: 16, flexWrap: "wrap", padding: "4px 2px" }}>
          <button
            type="button"
            className="link-btn"
            onClick={onRequestExportDesktopReport}
          >
            Save Diagnostic Report to Desktop…
          </button>
          <button
            type="button"
            className="link-btn"
            onClick={() => onNavigate("help")}
          >
            Preview Full Report in Help →
          </button>
          {snapshot?.cep_logs_dir && (
            <button
              type="button"
              className="link-btn"
              onClick={() => onOpenFolder(snapshot.cep_logs_dir!)}
            >
              Open Adobe CEP logs folder ({snapshot.cep_log_count} files)
            </button>
          )}
        </div>
      </div>
    </section>
  );
};

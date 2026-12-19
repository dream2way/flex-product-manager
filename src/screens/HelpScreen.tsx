import React, { useState } from "react";
import { HeroBanner } from "../components/HeroBanner";
import { ItemRow } from "../components/ItemRow";
import { StatusPill, TagBadge } from "../components/StatusPill";
import { copyTextSafely } from "../utils/shellUi";
import type { DiagnosticReportResult, EnvironmentInfo } from "../types/app";

interface HelpScreenProps {
  envInfo: EnvironmentInfo | null;
  helpError?: string | null;
  onRefreshEnv: () => Promise<void>;
  onGenerateReport: (writeFile: boolean) => Promise<DiagnosticReportResult | null>;
  onOpenFolder: (path: string) => void;
  onToast: (msg: string, err?: boolean) => void;
}

export const HelpScreen: React.FC<HelpScreenProps> = ({
  envInfo,
  helpError,
  onRefreshEnv,
  onGenerateReport,
  onOpenFolder,
  onToast,
}) => {
  const [report, setReport] = useState<DiagnosticReportResult | null>(null);
  const [busy, setBusy] = useState(false);

  const handlePreview = async () => {
    setBusy(true);
    try {
      const res = await onGenerateReport(false);
      if (res) setReport(res);
    } finally {
      setBusy(false);
    }
  };

  const handleExport = async () => {
    setBusy(true);
    try {
      const res = await onGenerateReport(true);
      if (res) setReport(res);
    } finally {
      setBusy(false);
    }
  };

  const copyReport = async () => {
    if (!report?.content) return;
    const copied = await copyTextSafely(report.content);
    if (copied) {
      onToast("Diagnostic report copied to clipboard");
    } else {
      onToast("Clipboard API unavailable — export the .txt file instead", true);
    }
  };

  return (
    <section className="page">
      <div className="page-head">
        <div>
          <h1>Help</h1>
          <p className="sub">
            Application workflow documentation, environment details, and diagnostic report export.
          </p>
        </div>
        <div className="grow" />
        <button type="button" onClick={() => void onRefreshEnv()}>
          Refresh Env Info
        </button>
      </div>

      <div className="scroll">
        {helpError && (
          <HeroBanner
            tone="warn"
            icon={
              <svg viewBox="0 0 24 24">
                <circle cx="12" cy="12" r="9" />
                <path d="M12 8v5M12 16h.01" />
              </svg>
            }
            title="Help diagnostics error"
            subtitle={helpError}
            action={<StatusPill tone="bad">Unavailable</StatusPill>}
          />
        )}

        <div className="card">
          <div className="sect-head" style={{ marginTop: 0 }}>
            <h2>Version &amp; Environment Information</h2>
            <div className="right">
              <TagBadge>{envInfo?.mode ?? "unavailable"}</TagBadge>
            </div>
          </div>

          <div className="card flush" style={{ marginBottom: 0 }}>
            <ItemRow
              title="Application Runtime"
              meta={
                envInfo
                  ? `${envInfo.app_name} v${envInfo.app_version} · ${envInfo.os} / ${envInfo.arch}`
                  : "Environment runtime details are unavailable or still loading."
              }
              actions={
                <StatusPill tone={envInfo ? "ok" : "neutral"}>
                  {envInfo ? "Running" : "Unavailable"}
                </StatusPill>
              }
            />
            <ItemRow
              title="Windows OS & Build"
              meta={
                envInfo
                  ? `${envInfo.windows_product_name} · Version ${envInfo.windows_display_version} · Build ${envInfo.windows_build}`
                  : "Windows build details unavailable."
              }
            />
            <ItemRow
              title="Detected Local Inventory Summary"
              meta={
                envInfo
                  ? `${envInfo.cep_panel_count} Adobe CEP extension(s) · ${envInfo.installed_package_count} local package(s) · ${envInfo.python_count} Python 3 interpreter(s)`
                  : "Inventory summary unavailable."
              }
            />
            <ItemRow
              title="Configuration & Packages Paths"
              meta={
                <span className="mono">
                  Config: {envInfo?.config_dir ?? "unavailable"} | Packages:{" "}
                  {envInfo?.packages_dir ?? "unavailable"}
                </span>
              }
              actions={
                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  <button
                    type="button"
                    className="sm"
                    disabled={!envInfo?.config_dir}
                    onClick={() => envInfo?.config_dir && onOpenFolder(envInfo.config_dir)}
                  >
                    Open Config Dir
                  </button>
                  <button
                    type="button"
                    className="sm"
                    disabled={!envInfo?.packages_dir}
                    onClick={() => envInfo?.packages_dir && onOpenFolder(envInfo.packages_dir)}
                  >
                    Open Packages Dir
                  </button>
                </div>
              }
            />
          </div>
        </div>

        <div className="card">
          <h2>Support &amp; Update Availability (Local-Only)</h2>
          <div className="card flush" style={{ marginBottom: 0 }}>
            <ItemRow
              title="Remote Support & Report Upload"
              meta="Reports are generated strictly on disk as redacted .txt files. No remote support email, ticket endpoint, or automatic telemetry transmission is configured."
              actions={<StatusPill tone="neutral">Local Only</StatusPill>}
            />
            <ItemRow
              title="Self-Updater / Online Release Feed"
              meta="No signed update feed is configured in this build. Update notifications remain disabled until a verified release contract is integrated."
              actions={<StatusPill tone="neutral">Unsupported</StatusPill>}
            />
          </div>
        </div>

        <div className="card">
          <div className="sect-head" style={{ marginTop: 0 }}>
            <h2>Diagnostic Report Export</h2>
            <div className="right" style={{ display: "flex", gap: 8 }}>
              <button
                type="button"
                className="sm"
                disabled={busy}
                onClick={() => void handlePreview()}
              >
                Preview Report
              </button>
              <button
                type="button"
                className="sm primary"
                disabled={busy}
                onClick={() => void handleExport()}
              >
                Export .txt Report
              </button>
            </div>
          </div>
          <p className="sub">
            Generates a structured system report (OS build, CEP inventory, registry
            CSXS state, Python paths, directory write probes, and local packages)
            saved under <code>config_dir/reports/</code> without tokens or secrets.
          </p>

          {report && (
            <div style={{ marginTop: 12 }}>
              <div
                style={{
                  display: "flex",
                  gap: 10,
                  alignItems: "center",
                  marginBottom: 8,
                  flexWrap: "wrap",
                }}
              >
                {report.path ? (
                  <span className="mono" style={{ fontSize: 12 }}>
                    Saved: {report.path} ({report.size_bytes} bytes)
                  </span>
                ) : (
                  <span className="sub">Preview ({report.size_bytes} bytes)</span>
                )}
                <div className="grow" />
                <button
                  type="button"
                  className="sm"
                  onClick={() => void copyReport()}
                >
                  Copy Report
                </button>
              </div>
              <pre
                className="mono"
                style={{
                  maxHeight: 220,
                  overflow: "auto",
                  padding: 10,
                  background: "rgba(0,0,0,0.35)",
                  border: "1px solid var(--border)",
                  borderRadius: 8,
                  fontSize: 11.5,
                  lineHeight: 1.45,
                  whiteSpace: "pre-wrap",
                }}
              >
                {report.content}
              </pre>
            </div>
          )}
        </div>

        <div className="card">
          <h2>Workflow Documentation</h2>
          <p className="sub" style={{ marginBottom: 8 }}>
            <b>Home:</b> Manages local product metadata &amp; SemVer targets in{" "}
            <code>catalog.json</code>, matches against detected CEP panels or
            local packages, and exposes the fail-closed{" "}
            <code>RemoteCatalogAdapter</code> seam for future server integration.
          </p>
          <p className="sub" style={{ marginBottom: 8 }}>
            <b>Panels:</b> Performs read-only scanning of user and shared Adobe CEP
            folders and parses <code>CSXS/manifest.xml</code> without modifying
            Adobe files.
          </p>
          <p className="sub" style={{ marginBottom: 8 }}>
            <b>Add-ons:</b> Validates local <code>.zip</code> packages (SHA-256,{" "}
            <code>manifest.json</code> schema, zip-slip traversal protection),
            installs/removes only managed packages under{" "}
            <code>app_local_data_dir/packages</code>, and inspects local cache paths.
          </p>
          <p className="sub" style={{ marginBottom: 8 }}>
            <b>Fix:</b> Runs read-only checks distinguishing confirmed{" "}
            <b>Issues</b> from advisory <b>Recommendations</b>, plus live Python 3
            discovery.
          </p>
          <p className="sub">
            <b>Permissions &amp; Settings:</b> Inspects directory writability and
            Windows Privacy ConsentStore, gates Windows Registry/UAC/Settings
            actions behind explicit confirmation prompts, validates configured
            folders, and supports schema-verified JSON backup &amp; restore with
            automatic pre-restore snapshots.
          </p>
        </div>
      </div>
    </section>
  );
};

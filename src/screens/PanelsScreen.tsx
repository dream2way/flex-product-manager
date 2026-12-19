import React, { useState } from "react";
import { ItemRow } from "../components/ItemRow";
import { ProgressBar } from "../components/ProgressBar";
import { SegmentedControl } from "../components/SegmentedControl";
import { StatusPill, TagBadge } from "../components/StatusPill";
import type { BusyJob, PanelsScanResult } from "../types/app";

type PanelsMakerTab = "flex" | "other";

interface PanelsScreenProps {
  scanResult: PanelsScanResult | null;
  rowJobs?: Record<string, BusyJob>;
  panelsError?: string | null;
  debugBusy?: boolean;
  onRefresh: () => void;
  onShowPanelDetail: (title: string, detail: string) => void;
  onRequestRollbackPanel?: (params: {
    productId: string;
    productName: string;
    installDirName: string;
    scope: "user" | "shared";
    currentVersion?: string;
    bundleId?: string;
  }) => void;
  onRequestToggleCsxsDebug?: (enable: boolean) => void;
  onRequestUninstallPanel: (name: string, targetPath: string) => void;
}

export const PanelsScreen: React.FC<PanelsScreenProps> = ({
  scanResult,
  rowJobs = {},
  panelsError = null,
  debugBusy = false,
  onRefresh,
  onShowPanelDetail,
  onRequestRollbackPanel,
  onRequestToggleCsxsDebug,
  onRequestUninstallPanel,
}) => {
  const [tab, setTab] = useState<PanelsMakerTab>("flex");

  const panels = scanResult?.panels ?? [];
  const flexPanels = panels.filter((p) => p.is_flex);
  const otherPanels = panels.filter((p) => !p.is_flex);
  const shown = tab === "flex" ? flexPanels : otherPanels;
  const debugUnknown = !scanResult || scanResult.cep_debug_keys.length === 0;
  const debugEnabled = !debugUnknown && Boolean(scanResult?.cep_debug_enabled);
  const activePanelsJob =
    rowJobs["panels-scan"] ??
    Object.values(rowJobs).find((j) => j.id === "cep-rollback");

  return (
    <section className="page">
      <div className="page-head">
        <div>
          <h1>Panels</h1>
          <p className="sub">
            Read-only discovery of Adobe CEP extension folders and CSXS/manifest.xml files.
          </p>
        </div>
        <div className="grow" />
        <button type="button" onClick={onRefresh}>
          Refresh
        </button>
      </div>

      <div className="scroll">
        <div
          style={{
            display: "flex",
            alignItems: "center",
            gap: 12,
            flexWrap: "wrap",
          }}
        >
          <SegmentedControl
            value={tab}
            onChange={setTab}
            options={[
              { value: "flex", label: `Flex · ${flexPanels.length}` },
              { value: "other", label: `Other makers · ${otherPanels.length}` },
            ]}
          />
          <div
            style={{
              marginLeft: "auto",
              marginBottom: 14,
              display: "flex",
              alignItems: "center",
              gap: 8,
              flexWrap: "wrap",
            }}
          >
            <StatusPill
              tone={debugUnknown ? "neutral" : debugEnabled ? "ok" : "warn"}
            >
              CEP Debug Mode:{" "}
              {debugUnknown ? "Unknown" : debugEnabled ? "Enabled" : "Disabled"}
            </StatusPill>
            {onRequestToggleCsxsDebug && (
              <button
                type="button"
                className="sm"
                disabled={debugUnknown || debugBusy}
                onClick={() => onRequestToggleCsxsDebug(!debugEnabled)}
              >
                {debugBusy
                  ? "Updating CSXS..."
                  : debugEnabled
                  ? "Disable Debug Mode…"
                  : "Enable Debug Mode…"}
              </button>
            )}
          </div>
        </div>

        {activePanelsJob && (
          <div className="card">
            <ProgressBar job={activePanelsJob} />
          </div>
        )}

        {panelsError && (
          <div
            className="callout"
            style={{
              borderColor: "color-mix(in srgb, var(--bad) 55%, var(--line))",
              color: "var(--bad)",
              marginBottom: 12,
            }}
          >
            <strong>Panels action error:</strong> {panelsError}
          </div>
        )}

        <div className="card flush">
          {!scanResult ? (
            <div className="empty">
              CEP panel discovery unavailable or pending. Click Refresh to scan User and Shared Adobe CEP folders.
            </div>
          ) : shown.length === 0 ? (
            <div className="empty">
              {tab === "flex"
                ? `No Flex CEP extension folders detected in user or shared CEP directories${
                    otherPanels.length > 0
                      ? ` (switch to "Other makers · ${otherPanels.length}" to view third-party Adobe CEP extensions).`
                      : "."
                  }`
                : "No third-party Adobe CEP extension folders detected in the scanned user or shared CEP directories."}
            </div>
          ) : (
            shown.map((p) => {
              const initials =
                p.name
                  .split(/\s+/)
                  .map((w) => w[0] || "")
                  .join("")
                  .slice(0, 2)
                  .toUpperCase() || "EX";

              const pill = p.is_reparse_point ? (
                <StatusPill tone="bad">Reparse / Junction</StatusPill>
              ) : p.is_backup ? (
                <StatusPill>Backup folder</StatusPill>
              ) : p.manifest_error ? (
                <StatusPill tone="bad">Manifest issue</StatusPill>
              ) : !p.has_manifest ? (
                <StatusPill tone="warn">No manifest.xml</StatusPill>
              ) : !p.has_client_index ? (
                <StatusPill tone="warn">Missing entry HTML</StatusPill>
              ) : (
                <StatusPill tone="ok">Manifest valid</StatusPill>
              );

              const receiptPill =
                p.receipt_status === "verified" ? (
                  <StatusPill tone="ok">Receipt verified</StatusPill>
                ) : p.receipt_status === "local_integrity_ok" ? (
                  <StatusPill tone="accent">Local receipt OK</StatusPill>
                ) : p.receipt_status === "tampered" ||
                  p.receipt_status === "untrusted_signature" ? (
                  <StatusPill tone="bad">Receipt tampered</StatusPill>
                ) : p.receipt_status === "wrong_device" ? (
                  <StatusPill tone="warn">Wrong device</StatusPill>
                ) : (
                  <StatusPill>Unmanaged</StatusPill>
                );

              const hostsLabel =
                p.hosts.length > 0 ? p.hosts.join(", ") : "Unspecified host";
              const note = p.manifest_error
                ? p.manifest_error
                : `Bundle ID: ${p.bundle_id} · ${p.receipt_note}`;
              const receiptVerifiedForRemoval =
                !p.is_backup &&
                !p.is_reparse_point &&
                (p.receipt_status === "verified" ||
                  p.receipt_status === "local_integrity_ok");
              const rollbackEligible =
                receiptVerifiedForRemoval &&
                p.rollback_available &&
                Boolean(p.receipt_product_id);
              const panelJob =
                (p.receipt_product_id ? rowJobs[p.receipt_product_id] : undefined) ??
                rowJobs[p.target_key];

              return (
                <ItemRow
                  key={p.target_key}
                  mark={initials}
                  markTone={!p.is_backup && p.has_manifest ? "flex" : "default"}
                  job={panelJob}
                  title={
                    <>
                      {p.name}
                      <TagBadge>{p.scope}</TagBadge>
                      {p.is_backup && <TagBadge>backup</TagBadge>}
                      {p.is_reparse_point && <TagBadge>reparse</TagBadge>}
                      {p.csxs_required_runtime && (
                        <TagBadge>CSXS {p.csxs_required_runtime}</TagBadge>
                      )}
                      {p.rollback_available && <TagBadge>rollback ready</TagBadge>}
                    </>
                  }
                  meta={`${hostsLabel} · v${p.version} · folder ${p.folder_name}`}
                  note={note}
                  noteTone={
                    p.manifest_error || p.receipt_status === "tampered"
                      ? "warn"
                      : "default"
                  }
                  actions={
                    <>
                      {pill}
                      {receiptPill}
                      <button
                        type="button"
                        className="sm"
                        onClick={() =>
                          onShowPanelDetail(
                            p.name,
                            [
                              `Bundle ID: ${p.bundle_id}`,
                              `Version: ${p.version}`,
                              `Hosts: ${hostsLabel}`,
                              `Scope: ${p.scope}`,
                              `Path: ${p.install_path}`,
                              `Reparse Point / Junction: ${p.is_reparse_point ? "YES (skipped)" : "No"}`,
                              `CSXS RequiredRuntime: ${p.csxs_required_runtime ?? "not declared"}`,
                              `Declared MainPath: ${p.main_path ?? "default (./client/index.html)"}`,
                              `CSXS/manifest.xml: ${p.has_manifest ? "present" : "missing"}`,
                              `Entry file present: ${p.has_client_index ? "present" : "missing"}`,
                              `Receipt Status: ${p.receipt_status} (${p.receipt_note})`,
                              p.manifest_error
                                ? `Manifest diagnostic: ${p.manifest_error}`
                                : "Managed uninstall requires valid .fpm_receipt.json + confirmation.",
                            ].join("\n")
                          )
                        }
                      >
                        Details
                      </button>
                      {rollbackEligible && onRequestRollbackPanel && p.receipt_product_id && (
                        <button
                          type="button"
                          className="sm"
                          disabled={Boolean(panelJob)}
                          onClick={() =>
                            onRequestRollbackPanel({
                              productId: p.receipt_product_id!,
                              productName: p.name,
                              installDirName: p.folder_name,
                              scope: p.scope === "shared" ? "shared" : "user",
                              currentVersion: p.version,
                              bundleId: p.bundle_id,
                            })
                          }
                        >
                          Rollback…
                        </button>
                      )}
                      {receiptVerifiedForRemoval && (
                        <button
                          type="button"
                          className="sm danger"
                          onClick={() =>
                            onRequestUninstallPanel(p.name, p.install_path)
                          }
                        >
                          Uninstall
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
          <h2>Scanned CEP Locations (Read-only)</h2>
        </div>
        <div className="card flush">
          {(scanResult?.scanned_roots ?? []).length === 0 ? (
            <div className="empty">No scanned roots reported yet.</div>
          ) : (
            scanResult!.scanned_roots.map((root) => (
              <ItemRow
                key={`${root.scope}-${root.path}`}
                mark={root.scope === "user" ? "US" : "SH"}
                title={`${root.scope === "user" ? "User" : "Shared"} CEP Extensions`}
                meta={root.path}
                actions={
                  root.exists ? (
                    <StatusPill tone="ok">{root.entry_count} folder(s)</StatusPill>
                  ) : (
                    <StatusPill>Directory absent</StatusPill>
                  )
                }
              />
            ))
          )}
        </div>
      </div>
    </section>
  );
};

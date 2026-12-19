import React, { useState } from "react";
import { HeroBanner } from "../components/HeroBanner";
import { ItemRow } from "../components/ItemRow";
import { ProgressBar } from "../components/ProgressBar";
import { StatusPill, TagBadge } from "../components/StatusPill";
import {
  classifyCsxsRegistryState,
  classifyFolderPermission,
} from "../utils/shellUi";
import type { BusyJob, PermissionsSnapshot } from "../types/app";

interface CompanionToolGuide {
  id: string;
  mark: string;
  name: string;
  platformTag?: string;
  needs: string[];
  summary: string;
  privacyCapabilities: { capability: "microphone" | "webcam"; label: string; uri: string }[];
  steps: string[];
}

const COMPANION_TOOL_GUIDES: CompanionToolGuide[] = [
  {
    id: "flex-wheel",
    mark: "FW",
    name: "Flex Wheel",
    needs: ["Global Hotkeys", "Window Focus"],
    summary:
      "Radial overlay & shortcut wheel requiring desktop focus and input access when used alongside Adobe host apps.",
    privacyCapabilities: [],
    steps: [
      "Launch Flex Wheel with the same Windows user privilege level as Adobe After Effects / Premiere Pro (avoid running one elevated and one standard).",
      "If Windows Defender / SmartScreen prompts on first run, review publisher/checksum before allowing execution.",
      "Click \"I switched it on\" below once you have verified the tool works with your host app.",
    ],
  },
  {
    id: "flexhelper",
    mark: "FH",
    name: "FlexHelper",
    needs: ["Background Helper", "Local IPC"],
    summary:
      "Background companion helper coordinating local automation and file-system handoffs for Flex workflows.",
    privacyCapabilities: [],
    steps: [
      "Ensure FlexHelper is permitted to run in the background under Windows Startup / Background Apps if used continuously.",
      "Verify your local user CEP & packages folders are writable (checked above).",
      "Click \"I switched it on\" below to record your confirmation in settings.json.",
    ],
  },
  {
    id: "flex-dial",
    mark: "FD",
    name: "Flex Dial",
    platformTag: "macOS only",
    needs: ["Input Monitoring", "Accessibility"],
    summary:
      "Companion rotary controller tool documented for macOS (requires Input Monitoring & Accessibility on macOS; not required on Windows).",
    privacyCapabilities: [],
    steps: [
      "On macOS: open System Settings -> Privacy & Security -> Accessibility and Input Monitoring and enable Flex Dial.",
      "On Windows x64: Flex Dial is macOS-only and does not require Windows OS permission changes.",
      "Optionally mark acknowledged below to track checklist status in settings.json.",
    ],
  },
  {
    id: "flex-notch",
    mark: "FN",
    name: "Flex Dynamic Notch",
    needs: ["Microphone / Audio", "Desktop Overlay"],
    summary:
      "Interactive audio & status notch overlay; audio-reactive or recording workflows require Windows Microphone access.",
    privacyCapabilities: [
      {
        capability: "microphone",
        label: "Windows Microphone Privacy",
        uri: "ms-settings:privacy-microphone",
      },
    ],
    steps: [
      "Use \"Open Microphone Settings…\" below (confirmation-gated) to verify \"Microphone access\" and \"Let desktop apps access your microphone\" are On.",
      "Confirm the Windows ConsentStore status above reads Allow.",
      "Click \"I switched it on\" below to save confirmation in settings.json.",
    ],
  },
  {
    id: "flex-ai",
    mark: "FA",
    name: "Flex AI",
    needs: ["Microphone", "Camera", "Local Models"],
    summary:
      "Local AI assistant & speech/vision workflows requiring Windows Microphone/Camera privacy consent when capturing live media.",
    privacyCapabilities: [
      {
        capability: "microphone",
        label: "Windows Microphone Privacy",
        uri: "ms-settings:privacy-microphone",
      },
      {
        capability: "webcam",
        label: "Windows Camera Privacy",
        uri: "ms-settings:privacy-webcam",
      },
    ],
    steps: [
      "Review Windows Microphone and Camera ConsentStore states above (both should show Allow for non-packaged desktop apps).",
      "If either is Denied, use the confirmation-gated Windows Settings links below to toggle access yourself.",
      "Click \"I switched it on\" below once OS privacy settings match your preference.",
    ],
  },
];

interface PermissionsScreenProps {
  snapshot: PermissionsSnapshot | null;
  confirmedPermissions: Record<string, boolean>;
  rowJobs: Record<string, BusyJob>;
  permissionsError?: string | null;
  onRefresh: () => void;
  onRequestToggleCsxsRegistry: (enable: boolean) => void;
  onRequestSharedFolderAcl: (targetId: string, label: string, path: string) => void;
  onRequestOpenPrivacySettings: (capability: string, label: string, uri: string) => void;
  onConfirmToolPermission: (toolId: string, confirmed: boolean) => Promise<void>;
}

export const PermissionsScreen: React.FC<PermissionsScreenProps> = ({
  snapshot,
  confirmedPermissions,
  rowJobs,
  permissionsError,
  onRefresh,
  onRequestToggleCsxsRegistry,
  onRequestSharedFolderAcl,
  onRequestOpenPrivacySettings,
  onConfirmToolPermission,
}) => {
  const [openGuideId, setOpenGuideId] = useState<string | null>(null);
  const folders = snapshot?.folders ?? [];
  const consentEntries = snapshot?.consent_entries ?? [];
  const csxsState = classifyCsxsRegistryState(snapshot);
  const blockedShared = folders.filter(
    (f) => f.exists && f.scope === "shared" && !f.writable
  );
  const permScanJob = rowJobs["perm-scan"];

  return (
    <section className="page">
      <div className="page-head">
        <div>
          <h1>Permissions</h1>
          <p className="sub">
            Live Windows filesystem, Privacy ConsentStore, and registry inspection. Changes require explicit confirmation.
          </p>
        </div>
        <div className="grow" />
        <button type="button" onClick={onRefresh}>
          Inspect Again
        </button>
      </div>

      <div className="scroll">
        {permissionsError && (
          <HeroBanner
            tone="warn"
            icon={
              <svg viewBox="0 0 24 24">
                <circle cx="12" cy="12" r="9" />
                <path d="M12 8v5M12 16h.01" />
              </svg>
            }
            title="Permissions operation failed or was cancelled"
            subtitle={permissionsError}
            action={<StatusPill tone="bad">Action Blocked</StatusPill>}
          />
        )}

        <HeroBanner
          tone={
            !snapshot ? "quiet" : blockedShared.length > 0 ? "warn" : "quiet"
          }
          icon={
            <svg viewBox="0 0 24 24">
              <path d="M12 3.5l7 2.6v5.2c0 4.3-2.9 7.6-7 9.2-4.1-1.6-7-4.9-7-9.2V6.1l7-2.6z" />
            </svg>
          }
          title={
            !snapshot
              ? "Permissions state has not been inspected yet"
              : blockedShared.length > 0
              ? `${blockedShared.length} shared Adobe folder(s) are read-only for current user`
              : "User permissions & directory probes inspected"
          }
          subtitle="All directory write probes run safely without leaving probe files behind. Registry, ACL, or Windows Settings changes are never executed without explicit confirmation."
          action={
            <StatusPill
              tone={
                !snapshot
                  ? "neutral"
                  : blockedShared.length > 0
                  ? "warn"
                  : "ok"
              }
            >
              {!snapshot
                ? "Unknown"
                : blockedShared.length > 0
                ? "Elevation optional"
                : "Inspected"}
            </StatusPill>
          }
        />

        {permScanJob && (
          <div className="card">
            <ProgressBar job={permScanJob} />
          </div>
        )}

        <div className="sect-head">
          <h2>Directory Writability Probes</h2>
          <div className="right">
            <TagBadge>{folders.length} locations</TagBadge>
          </div>
        </div>
        <div className="card flush">
          {folders.length === 0 ? (
            <div className="empty">No folder permissions inspected yet.</div>
          ) : (
            folders.map((f) => {
              const folderStatus = classifyFolderPermission(f);
              return (
                <ItemRow
                  key={f.id}
                  mark={f.scope === "shared" ? "SH" : "US"}
                  title={
                    <>
                      {f.label}
                      <TagBadge>{f.scope}</TagBadge>
                    </>
                  }
                  meta={<span className="mono">{f.path}</span>}
                  note={folderStatus.explanation}
                  noteTone={
                    folderStatus.tone === "bad"
                      ? "bad"
                      : folderStatus.tone === "warn"
                      ? "warn"
                      : "default"
                  }
                  actions={
                    <>
                      <StatusPill tone={folderStatus.tone}>
                        {folderStatus.label}
                      </StatusPill>
                      {f.exists && f.requires_elevation && (
                        <button
                          type="button"
                          className="sm"
                          onClick={() =>
                            onRequestSharedFolderAcl(f.id, f.label, f.path)
                          }
                        >
                          Grant ACL (UAC)…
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
          <h2>Adobe CSXS Registry Debug Permission (HKCU)</h2>
        </div>
        <div className="card flush">
          <ItemRow
            mark="RG"
            markTone={csxsState.enabled ? "flex" : "default"}
            title="HKCU\Software\Adobe\CSXS.9–14 PlayerDebugMode"
            meta="Allows Adobe host apps to load unsigned local CEP extension manifests in current user profile."
            note={`Current registry state: ${csxsState.summary}`}
            noteTone={
              csxsState.enabled
                ? "ok"
                : csxsState.known
                ? "warn"
                : "default"
            }
            actions={
              <>
                <StatusPill tone={csxsState.tone}>{csxsState.label}</StatusPill>
                <button
                  type="button"
                  className={csxsState.enabled ? "sm" : "primary sm"}
                  onClick={() =>
                    onRequestToggleCsxsRegistry(
                      csxsState.known ? !csxsState.enabled : true
                    )
                  }
                >
                  {csxsState.enabled
                    ? "Disable with confirmation…"
                    : "Enable with confirmation…"}
                </button>
              </>
            }
          />
        </div>

        <div className="sect-head">
          <h2>Windows Privacy Capabilities (ConsentStore Read-only)</h2>
        </div>
        <div className="card flush">
          {consentEntries.length === 0 ? (
            <div className="empty">No Windows ConsentStore entries inspected yet.</div>
          ) : (
            consentEntries.map((entry) => {
              const allowed = entry.state.toLowerCase() === "allow";
              return (
                <ItemRow
                  key={entry.capability}
                  mark={entry.capability.slice(0, 2).toUpperCase()}
                  title={entry.label}
                  meta={<span className="mono">{entry.registry_path}</span>}
                  note={`Capability Value: ${entry.state}${
                    entry.desktop_apps_allowed
                      ? ` · NonPackaged Desktop Apps: ${entry.desktop_apps_allowed}`
                      : ""
                  }`}
                  actions={
                    <>
                      <StatusPill tone={allowed ? "ok" : "warn"}>
                        {entry.state}
                      </StatusPill>
                      <button
                        type="button"
                        className="sm"
                        onClick={() =>
                          onRequestOpenPrivacySettings(
                            entry.capability,
                            entry.label,
                            entry.privacy_uri
                          )
                        }
                      >
                        Open Windows Settings…
                      </button>
                    </>
                  }
                />
              );
            })
          )}
        </div>

        <div className="sect-head">
          <h2>Your Flex Tools</h2>
          <div className="right">
            <TagBadge>
              {
                COMPANION_TOOL_GUIDES.filter(
                  (t) => Boolean(confirmedPermissions[t.id])
                ).length
              }
              /{COMPANION_TOOL_GUIDES.length} confirmed
            </TagBadge>
          </div>
        </div>
        <div className="card flush">
          {COMPANION_TOOL_GUIDES.map((tool) => {
            const confirmed = Boolean(confirmedPermissions[tool.id]);
            const guideOpen = openGuideId === tool.id;
            return (
              <ItemRow
                key={tool.id}
                mark={tool.mark}
                markTone={confirmed ? "flex" : "default"}
                title={
                  <>
                    {tool.name}
                    {tool.platformTag && <TagBadge>{tool.platformTag}</TagBadge>}
                    {tool.needs.map((n) => (
                      <TagBadge key={n}>{n}</TagBadge>
                    ))}
                  </>
                }
                meta={tool.summary}
                note={
                  confirmed
                    ? "Confirmed in settings.json"
                    : tool.platformTag === "macOS only"
                    ? "Not required on Windows x64"
                    : "Unconfirmed — review setup guide if you run this tool"
                }
                noteTone={confirmed ? "ok" : "default"}
                actions={
                  <>
                    <StatusPill tone={confirmed ? "ok" : "neutral"}>
                      {confirmed ? "Confirmed" : "Not checked"}
                    </StatusPill>
                    <button
                      type="button"
                      className="sm"
                      onClick={() =>
                        setOpenGuideId(guideOpen ? null : tool.id)
                      }
                    >
                      {guideOpen ? "Close guide" : "Grant access"}
                    </button>
                  </>
                }
                extra={
                  guideOpen ? (
                    <div className="guide">
                      <strong>Setup steps for {tool.name}</strong>
                      <ol>
                        {tool.steps.map((s) => (
                          <li key={s}>{s}</li>
                        ))}
                      </ol>
                      <div className="acts" style={{ flexWrap: "wrap" }}>
                        {tool.privacyCapabilities.map((cap) => (
                          <button
                            key={cap.capability}
                            type="button"
                            className="sm"
                            onClick={() =>
                              onRequestOpenPrivacySettings(
                                cap.capability,
                                cap.label,
                                cap.uri
                              )
                            }
                          >
                            Open {cap.label}…
                          </button>
                        ))}
                        <button
                          type="button"
                          className={confirmed ? "sm" : "primary sm"}
                          onClick={() =>
                            void onConfirmToolPermission(tool.id, !confirmed)
                          }
                        >
                          {confirmed ? "Mark unchecked" : "I switched it on"}
                        </button>
                      </div>
                    </div>
                  ) : undefined
                }
              />
            );
          })}
        </div>
      </div>
    </section>
  );
};

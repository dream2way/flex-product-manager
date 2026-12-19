import React from "react";
import type { BusyJob } from "../types/app";

interface StatusBarProps {
  activeJob: BusyJob | null;
  drawerOpen: boolean;
  onToggleDrawer: () => void;
  runtimeModeLabel: string;
}

function formatBytesCompact(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export const StatusBar: React.FC<StatusBarProps> = ({
  activeJob,
  drawerOpen,
  onToggleDrawer,
  runtimeModeLabel,
}) => {
  const safePct =
    activeJob && Number.isFinite(activeJob.pct)
      ? Math.max(0, Math.min(100, activeJob.pct))
      : 0;
  const pct = activeJob ? Math.max(4, safePct) : 0;
  const byteLabel =
    activeJob?.gotBytes !== undefined
      ? activeJob.totalBytes !== undefined && activeJob.totalBytes > 0
        ? `${formatBytesCompact(activeJob.gotBytes)} / ${formatBytesCompact(activeJob.totalBytes)}`
        : formatBytesCompact(activeJob.gotBytes)
      : null;

  return (
    <footer className="statusbar">
      <span className={`sdot${activeJob ? " busy" : ""}`} />
      <span className="stxt">
        {activeJob ? activeJob.stage : `Ready · ${runtimeModeLabel}`}
      </span>
      {activeJob && (
        <>
          <div className="sprog">
            <i style={{ width: `${pct}%` }} />
          </div>
          <span>
            {[byteLabel, safePct > 0 ? `${Math.round(safePct)}%` : ""]
              .filter(Boolean)
              .join(" · ")}
          </span>
        </>
      )}
      <div className="spacer" />
      <button type="button" className="link-btn" onClick={onToggleDrawer}>
        {drawerOpen ? "Hide technical details" : "Technical details"}
      </button>
    </footer>
  );
};

import React from "react";
import type { BusyJob } from "../types/app";

interface ProgressBarProps {
  job: BusyJob;
}

function formatByteCount(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export const ProgressBar: React.FC<ProgressBarProps> = ({ job }) => {
  const pct = Math.max(0, Math.min(100, job.pct));
  const indeterminate = pct <= 0;
  const byteLabel =
    job.gotBytes !== undefined
      ? job.totalBytes !== undefined && job.totalBytes > 0
        ? `${formatByteCount(job.gotBytes)} / ${formatByteCount(job.totalBytes)}`
        : formatByteCount(job.gotBytes)
      : null;

  return (
    <div className="row-prog">
      <div className={`pbar${indeterminate ? " ind" : ""}`}>
        <i style={{ width: `${pct}%` }} />
      </div>
      <div className="pmeta">
        <span>{job.stage}</span>
        <span>
          {[byteLabel, pct > 0 ? `${Math.round(pct)}%` : ""]
            .filter(Boolean)
            .join(" · ")}
        </span>
      </div>
    </div>
  );
};

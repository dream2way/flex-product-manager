import React, { useEffect, useRef } from "react";
import { sanitizeLogMessage } from "../utils/shellUi";
import type { LogEntry } from "../types/app";

interface LogDrawerProps {
  open: boolean;
  logs: LogEntry[];
  onCopy: () => void;
  onClear: () => void;
  onHide: () => void;
}

export const LogDrawer: React.FC<LogDrawerProps> = ({
  open,
  logs,
  onCopy,
  onClear,
  onHide,
}) => {
  const outRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (open && outRef.current) {
      outRef.current.scrollTop = outRef.current.scrollHeight;
    }
  }, [open, logs]);

  if (!open) return null;

  return (
    <section className="drawer" aria-label="Technical details log drawer">
      <div className="drawer-head">
        <b>Technical details</b>
        <span className="hint">({logs.length} entries)</span>
        <div className="spacer" />
        <button
          type="button"
          className="xs"
          disabled={logs.length === 0}
          onClick={onCopy}
        >
          Copy log
        </button>
        <button
          type="button"
          className="xs"
          disabled={logs.length === 0}
          onClick={onClear}
        >
          Clear
        </button>
        <button type="button" className="xs" onClick={onHide}>
          Hide
        </button>
      </div>
      <div className="drawer-out" ref={outRef}>
        {logs.length === 0
          ? "No log entries yet."
          : logs
              .map(
                (entry) =>
                  `[${entry.timestamp}] [${entry.level.toUpperCase()}] ${sanitizeLogMessage(entry.message)}`
              )
              .join("\n")}
      </div>
    </section>
  );
};

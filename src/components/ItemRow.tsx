import React from "react";
import type { BusyJob } from "../types/app";
import { ProgressBar } from "./ProgressBar";

interface ItemRowProps {
  mark?: string;
  markTone?: "default" | "flex" | "rank";
  title: React.ReactNode;
  meta?: React.ReactNode;
  note?: React.ReactNode;
  noteTone?: "default" | "ok" | "warn" | "bad";
  actions?: React.ReactNode;
  extra?: React.ReactNode;
  job?: BusyJob;
  highlight?: boolean;
}

export const ItemRow: React.FC<ItemRowProps> = ({
  mark,
  markTone = "default",
  title,
  meta,
  note,
  noteTone = "default",
  actions,
  extra,
  job,
  highlight = false,
}) => {
  const markCls =
    markTone === "flex"
      ? "mark-sq flex"
      : markTone === "rank"
        ? "mark-sq rank"
        : "mark-sq";
  const noteCls = noteTone === "default" ? "note" : `note ${noteTone}`;

  return (
    <div
      className="item-row"
      style={highlight ? { background: "rgba(255,255,255,0.02)" } : undefined}
    >
      {mark !== undefined && <div className={markCls}>{mark}</div>}
      <div className="item-txt">
        <b>{title}</b>
        {meta && <span className="meta">{meta}</span>}
        {note && <span className={noteCls}>{note}</span>}
      </div>
      {actions && <div className="item-acts">{actions}</div>}
      {extra}
      {job && <ProgressBar job={job} />}
    </div>
  );
};

import React from "react";
import type { PillTone } from "../types/app";

interface StatusPillProps {
  tone?: PillTone;
  children: React.ReactNode;
}

export const StatusPill: React.FC<StatusPillProps> = ({
  tone = "neutral",
  children,
}) => {
  const cls = tone === "neutral" ? "pill" : `pill ${tone}`;
  return <span className={cls}>{children}</span>;
};

interface TagBadgeProps {
  tone?: "neutral" | "evidence" | "accent";
  children: React.ReactNode;
}

export const TagBadge: React.FC<TagBadgeProps> = ({
  tone = "neutral",
  children,
}) => {
  const cls = tone === "neutral" ? "tag" : `tag ${tone}`;
  return <span className={cls}>{children}</span>;
};

import React from "react";
import type { PageId } from "../types/app";
import { StatusPill } from "./StatusPill";

export interface NavBadges {
  home: number;
  addons: number;
  fix: number;
  permissions: number;
  settings: number;
}

interface SidebarProps {
  activePage: PageId;
  onSelectPage: (page: PageId) => void;
  badges: NavBadges;
  appVersion: string;
  runtimeMode: string;
}

const NAV_ITEMS: {
  id: PageId;
  label: string;
  badgeKey?: keyof NavBadges;
  badgeTone?: "default" | "warn" | "bad";
  icon: React.ReactNode;
}[] = [
  {
    id: "home",
    label: "Home",
    badgeKey: "home",
    icon: (
      <svg viewBox="0 0 24 24">
        <path d="M4 11.5L12 4l8 7.5M6.5 10v9h11v-9" />
      </svg>
    ),
  },
  {
    id: "panels",
    label: "Panels",
    icon: (
      <svg viewBox="0 0 24 24">
        <rect x="4" y="4" width="7" height="7" rx="1.5" />
        <rect x="13" y="4" width="7" height="7" rx="1.5" />
        <rect x="4" y="13" width="7" height="7" rx="1.5" />
        <rect x="13" y="13" width="7" height="7" rx="1.5" />
      </svg>
    ),
  },
  {
    id: "addons",
    label: "Add-ons",
    badgeKey: "addons",
    icon: (
      <svg viewBox="0 0 24 24">
        <path d="M12 3v11m0 0l4-4m-4 4l-4-4M4 17v2a2 2 0 002 2h12a2 2 0 002-2v-2" />
      </svg>
    ),
  },
  {
    id: "fix",
    label: "Fix",
    badgeKey: "fix",
    badgeTone: "warn",
    icon: (
      <svg viewBox="0 0 24 24">
        <path d="M14.7 6.3a4 4 0 015.1 5.1l-8.6 8.6a2 2 0 01-1 .5l-3 .6.6-3a2 2 0 01.5-1z" />
      </svg>
    ),
  },
  {
    id: "permissions",
    label: "Permissions",
    badgeKey: "permissions",
    badgeTone: "bad",
    icon: (
      <svg viewBox="0 0 24 24">
        <path d="M12 3.5l7 2.6v5.2c0 4.3-2.9 7.6-7 9.2-4.1-1.6-7-4.9-7-9.2V6.1l7-2.6z" />
        <path d="M9.2 12.2l2 2 3.6-4" />
      </svg>
    ),
  },
  {
    id: "settings",
    label: "Settings",
    badgeKey: "settings",
    icon: (
      <svg viewBox="0 0 24 24">
        <circle cx="12" cy="12" r="3" />
        <path d="M19 12a7 7 0 00-.1-1.3l2-1.5-2-3.4-2.3 1a7 7 0 00-2.2-1.3L14 3h-4l-.4 2.5a7 7 0 00-2.2 1.3l-2.3-1-2 3.4 2 1.5A7 7 0 005 12c0 .4 0 .9.1 1.3l-2 1.5 2 3.4 2.3-1a7 7 0 002.2 1.3L10 21h4l.4-2.5a7 7 0 002.2-1.3l2.3 1 2-3.4-2-1.5c.1-.4.1-.9.1-1.3z" />
      </svg>
    ),
  },
  {
    id: "help",
    label: "Help",
    icon: (
      <svg viewBox="0 0 24 24">
        <circle cx="12" cy="12" r="9" />
        <path d="M9.5 9.5a2.5 2.5 0 114 2c-.9.6-1.5 1.1-1.5 2.2M12 17h.01" />
      </svg>
    ),
  },
];

export const Sidebar: React.FC<SidebarProps> = ({
  activePage,
  onSelectPage,
  badges,
  appVersion,
  runtimeMode,
}) => {
  return (
    <aside className="sidebar" aria-label="Main navigation">
      <div className="brand">
        <div className="brand-mark">F</div>
        <div>
          <b>Flex Product Manager</b>
          <span>v{appVersion} · {runtimeMode}</span>
        </div>
      </div>

      {NAV_ITEMS.map((item) => {
        const count = item.badgeKey ? badges[item.badgeKey] : 0;
        const badgeCls =
          item.badgeTone && item.badgeTone !== "default"
            ? `nav-badge ${item.badgeTone}`
            : "nav-badge";
        return (
          <button
            key={item.id}
            type="button"
            aria-current={activePage === item.id ? "page" : undefined}
            className={`nav-item${activePage === item.id ? " active" : ""}`}
            onClick={() => onSelectPage(item.id)}
          >
            {item.icon}
            <span>{item.label}</span>
            {count > 0 && <span className={badgeCls}>{count}</span>}
          </button>
        );
      })}

      <div className="spacer" />

      <button
        type="button"
        className="nav-account"
        onClick={() => onSelectPage("settings")}
        title="Open local settings & adapter status"
      >
        <StatusPill tone="neutral">Local mode</StatusPill>
        <small>Remote server unconfigured</small>
        <div className="credits">Clean-room desktop</div>
      </button>
    </aside>
  );
};

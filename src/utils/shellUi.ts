import type {
  BackendProgressEvent,
  BusyJob,
  CatalogSnapshot,
  CompanionAppsScanReport,
  DiagnosticsSnapshot,
  EnvironmentPackagesOverview,
  FolderPermissionStatus,
  HelperBinariesScanReport,
  ManagedModelsScanReport,
  ManagedPythonEnvironmentSummary,
  NativePluginsScanReport,
  PermissionsSnapshot,
  PillTone,
} from "../types/app";

export interface LogEntry {
  id: string;
  timestamp: string;
  level: "info" | "warn" | "error";
  message: string;
}

export const MAX_LOG_ENTRIES = 400;

export interface ShellBadges {
  home: number;
  addons: number;
  fix: number;
  permissions: number;
  settings: number;
}

export interface AddonBadgeInputs {
  nativePlugins?: NativePluginsScanReport | null;
  companionApps?: CompanionAppsScanReport | null;
  helperBinaries?: HelperBinariesScanReport | null;
  modelScanReport?: ManagedModelsScanReport | null;
  pythonEnvironments?: ManagedPythonEnvironmentSummary[] | null;
  pythonPackagesOverview?: EnvironmentPackagesOverview | null;
}

/**
 * Computes Sidebar notification counts strictly from verified backend state.
 * - `addons` counts only verified available updates or actionable corrupt/invalid/interrupted
 *   local artifacts; healthy installed items and not-installed blocked catalog items are 0.
 * - `settings` stays 0 because no verified self-updater or update feed exists.
 */
export function computeShellBadges(
  catalogSnapshot: CatalogSnapshot | null | undefined,
  diagnosticsSnapshot: DiagnosticsSnapshot | null | undefined,
  permissionsSnapshot: PermissionsSnapshot | null | undefined,
  addonsInputs?: AddonBadgeInputs
): ShellBadges {
  const prodUpdates = (catalogSnapshot?.products ?? []).filter(
    (p) => p.installed && p.update_available
  ).length;
  const fixIssues = diagnosticsSnapshot?.issue_count ?? 0;
  const blockedPerms = (permissionsSnapshot?.folders ?? []).filter(
    (f) => f.exists && (f.requires_elevation || !f.writable)
  ).length;

  let addonsActionable = 0;

  if (addonsInputs?.nativePlugins) {
    for (const item of addonsInputs.nativePlugins.catalog_entries ?? []) {
      if (
        (item.installed && item.update_available) ||
        item.install_state === "installed_invalid_binary" ||
        item.install_state === "rejected_reparse_point"
      ) {
        addonsActionable += 1;
      }
    }
  }

  if (addonsInputs?.companionApps) {
    for (const item of addonsInputs.companionApps.apps ?? []) {
      if (
        (item.installed && item.update_available) ||
        item.install_state === "installed_invalid_binary"
      ) {
        addonsActionable += 1;
      }
    }
  }

  if (addonsInputs?.helperBinaries) {
    for (const item of addonsInputs.helperBinaries.helpers ?? []) {
      if (
        (item.installed && item.update_available) ||
        item.install_state === "installed_invalid_binary" ||
        item.install_state === "probe_timed_out"
      ) {
        addonsActionable += 1;
      }
    }
  }

  if (addonsInputs?.modelScanReport) {
    const models = addonsInputs.modelScanReport.models ?? [];
    for (const model of models) {
      if (
        model.install_state === "corrupt" ||
        model.install_state === "untrusted" ||
        model.install_state === "incompatible" ||
        model.install_state === "partial_resumable" ||
        model.interrupted_staging_present
      ) {
        addonsActionable += 1;
      }
    }
    addonsActionable += addonsInputs.modelScanReport.interrupted_staging_dirs?.length ?? 0;
    addonsActionable += addonsInputs.modelScanReport.orphaned_install_dirs?.length ?? 0;
  }

  if (addonsInputs?.pythonEnvironments) {
    for (const env of addonsInputs.pythonEnvironments) {
      if (!env.environment_healthy || env.can_repair || env.environment_status !== "valid") {
        addonsActionable += 1;
      }
    }
  }

  if (addonsInputs?.pythonPackagesOverview) {
    for (const mod of addonsInputs.pythonPackagesOverview.modules ?? []) {
      if (mod.state === "import_failed" || mod.state === "incompatible") {
        addonsActionable += 1;
      }
    }
    if (
      (addonsInputs.pythonPackagesOverview.modules?.length ?? 0) === 0 &&
      (addonsInputs.pythonPackagesOverview.failed_modules?.length ?? 0) > 0
    ) {
      addonsActionable += addonsInputs.pythonPackagesOverview.failed_modules.length;
    }
  }

  return {
    home: prodUpdates,
    addons: addonsActionable,
    fix: fixIssues,
    permissions: blockedPerms,
    settings: 0,
  };
}

/**
 * Redacts accidental credential/token/license patterns before storing or copying logs.
 */
export function sanitizeLogMessage(message: string): string {
  return message
    .replace(/Bearer\s+[A-Za-z0-9._\-+/=]{8,}/gi, "Bearer [REDACTED]")
    .replace(
      /-----BEGIN [A-Z0-9 ]+-----[\s\S]*?-----END [A-Z0-9 ]+-----/g,
      "[REDACTED_PEM_BLOCK]"
    )
    .replace(
      /\b(FLEX-[A-Za-z0-9]{4})-[A-Za-z0-9-]{4,}\b/g,
      "$1-[REDACTED]"
    )
    .replace(
      /\b(password|token|secret|api[_-]?key|license[_-]?key)\s*[:=]\s*([^\s,;]+)/gi,
      "$1=[REDACTED]"
    );
}

export function appendLogEntry(
  prev: LogEntry[],
  level: "info" | "warn" | "error",
  message: string,
  timestamp: string,
  id?: string
): LogEntry[] {
  const sanitized = sanitizeLogMessage(message);
  const entry: LogEntry = {
    id: id ?? `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
    timestamp,
    level,
    message: sanitized,
  };
  const next = [...prev, entry];
  return next.length > MAX_LOG_ENTRIES
    ? next.slice(next.length - MAX_LOG_ENTRIES)
    : next;
}

export function formatLogsForClipboard(logs: LogEntry[]): string {
  return logs
    .map(
      (l) =>
        `[${l.timestamp}] [${l.level.toUpperCase()}] ${sanitizeLogMessage(l.message)}`
    )
    .join("\n");
}

/**
 * Updates StatusBar `BusyJob` monotonically within the same `job_id`,
 * clearing cleanly when `ev.done` is reported.
 */
export function applyMonotonicBusyJob(
  prev: BusyJob | null,
  ev: BackendProgressEvent
): BusyJob | null {
  if (ev.done) {
    return prev && prev.id === ev.job_id ? null : prev;
  }
  const rawPct = Number.isFinite(ev.pct) ? ev.pct : 0;
  const clampedPct = Math.max(0, Math.min(100, rawPct));
  const nextPct =
    prev && prev.id === ev.job_id ? Math.max(prev.pct, clampedPct) : clampedPct;
  return {
    id: ev.job_id,
    targetId: ev.target_id ?? undefined,
    stage: sanitizeLogMessage(ev.stage),
    pct: nextPct,
    gotBytes: ev.got_bytes ?? prev?.gotBytes ?? undefined,
    totalBytes: ev.total_bytes ?? prev?.totalBytes ?? undefined,
  };
}

export interface PermissionFolderBadge {
  label: string;
  tone: PillTone;
  explanation: string;
}

export function classifyFolderPermission(
  folder: FolderPermissionStatus
): PermissionFolderBadge {
  const noteLower = (folder.note || "").toLowerCase();
  if (
    noteLower.includes("reparse") ||
    noteLower.includes("symlink") ||
    noteLower.includes("junction")
  ) {
    return {
      label: "Blocked (Reparse)",
      tone: "bad",
      explanation:
        folder.note ||
        "Directory is a junction or symlink and is blocked by reparse-point protection.",
    };
  }
  if (!folder.exists) {
    return {
      label: "Unavailable",
      tone: "neutral",
      explanation:
        folder.note ||
        "Directory does not exist on disk yet and cannot be modified without parent setup.",
    };
  }
  if (folder.writable) {
    return {
      label: "Writable",
      tone: "ok",
      explanation:
        folder.note || "Read/write probe verified under the current user token.",
    };
  }
  if (folder.requires_elevation) {
    return {
      label: "Denied · UAC Required",
      tone: "bad",
      explanation:
        folder.note ||
        "Write access denied for standard user; explicit Windows UAC ACL grant is required.",
    };
  }
  return {
    label: "Read-Only / Denied",
    tone: "warn",
    explanation:
      folder.note ||
      "Directory exists but failed the non-destructive write probe.",
  };
}

export interface CsxsRegistryBadge {
  known: boolean;
  enabled: boolean;
  label: string;
  tone: PillTone;
  summary: string;
}

export function classifyCsxsRegistryState(
  snapshot: PermissionsSnapshot | null | undefined
): CsxsRegistryBadge {
  if (!snapshot || !snapshot.csxs_keys || snapshot.csxs_keys.length === 0) {
    return {
      known: false,
      enabled: false,
      label: "Unknown",
      tone: "neutral",
      summary:
        "Windows HKCU CSXS registry keys have not been inspected yet or returned no keys.",
    };
  }
  if (snapshot.csxs_debug_enabled) {
    const enabledCount = snapshot.csxs_keys.filter((k) => k.enabled).length;
    return {
      known: true,
      enabled: true,
      label: `Enabled (${enabledCount}/${snapshot.csxs_keys.length})`,
      tone: "ok",
      summary: `PlayerDebugMode = "1" is active in ${enabledCount} of ${snapshot.csxs_keys.length} HKCU CSXS keys.`,
    };
  }
  return {
    known: true,
    enabled: false,
    label: "Disabled",
    tone: "bad",
    summary:
      "PlayerDebugMode is not enabled across HKCU\\Software\\Adobe\\CSXS.9–CSXS.14.",
  };
}

export async function copyTextSafely(text: string): Promise<boolean> {
  if (
    typeof navigator === "undefined" ||
    !navigator.clipboard ||
    typeof navigator.clipboard.writeText !== "function"
  ) {
    return false;
  }
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

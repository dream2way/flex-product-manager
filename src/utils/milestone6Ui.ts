import type {
  BinaryAuthenticityStatus,
  CompanionAppInstallState,
  HelperBinaryInstallState,
  ModelProvenance,
  NativePluginInstallState,
  PillTone,
  SttDependencyVerificationState,
  SttEngineDiscoveryState,
  SttEnvironmentIntegrityState,
  SttGatedAccessState,
  SttModelDownloadState,
  SttModelIntegrityState,
  SttPackageInstallState,
} from "../types/app";

export interface DiscoveryBadge {
  label: string;
  tone: PillTone;
}

export const SCAN_FAILED_LABEL = "Scan Failed";

export function formatDiscoveryBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes)) {
    return "Unavailable";
  }
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function nativePluginStateBadge(
  state: NativePluginInstallState
): DiscoveryBadge {
  switch (state) {
    case "installed_verified":
      return { label: "Installed – Verified", tone: "ok" };
    case "installed_unverified":
      return { label: "Installed – Unverified", tone: "warn" };
    case "installed_invalid_binary":
      return { label: "Invalid Binary", tone: "bad" };
    case "rejected_reparse_point":
      return { label: "Invalid Binary", tone: "bad" };
    case "not_installed":
      return { label: "Not Installed", tone: "neutral" };
    default:
      return { label: "Unknown Status", tone: "neutral" };
  }
}

export function companionAppStateBadge(
  state: CompanionAppInstallState
): DiscoveryBadge {
  switch (state) {
    case "installed_verified":
      return { label: "Installed – Verified", tone: "ok" };
    case "installed_unverified":
      return { label: "Installed – Unverified", tone: "warn" };
    case "installed_invalid_binary":
      return { label: "Invalid Binary", tone: "bad" };
    case "unsupported_platform":
      return { label: "Unsupported Platform", tone: "neutral" };
    case "not_installed":
      return { label: "Not Installed", tone: "neutral" };
    default:
      return { label: "Unknown Status", tone: "neutral" };
  }
}

export function helperBinaryStateBadge(
  state: HelperBinaryInstallState
): DiscoveryBadge {
  switch (state) {
    case "installed_verified":
      return { label: "Installed – Verified", tone: "ok" };
    case "installed_unverified":
      return { label: "Installed – Unverified", tone: "warn" };
    case "installed_invalid_binary":
      return { label: "Invalid Binary", tone: "bad" };
    case "probe_timed_out":
      return { label: "Probe Timed Out", tone: "bad" };
    case "not_installed":
      return { label: "Not Installed", tone: "neutral" };
    default:
      return { label: "Unknown Status", tone: "neutral" };
  }
}

export function sttEngineStateBadge(
  state: SttEngineDiscoveryState
): DiscoveryBadge {
  switch (state) {
    case "gated_access_unavailable":
      return { label: "Gated – Unavailable", tone: "warn" };
    case "provisioning_not_implemented":
      return { label: "Provisioning Disabled", tone: "neutral" };
    case "existing_cache_detected_unverified":
      return { label: "Existing Cache – Unverified", tone: "warn" };
    default:
      return { label: "Unknown Status", tone: "neutral" };
  }
}

export function buildNextSttOperationId(
  prefix: "stt-prov" | "stt-pre" | "stt-rep" | "stt-rem",
  seq: number
): string {
  return `${prefix}-${Date.now().toString(36)}-${seq}`;
}

export function sttEnvIntegrityBadge(
  state: SttEnvironmentIntegrityState
): DiscoveryBadge {
  switch (state) {
    case "valid":
      return { label: "Env: Valid", tone: "ok" };
    case "incomplete":
      return { label: "Env: Incomplete", tone: "warn" };
    case "damaged":
      return { label: "Env: Damaged", tone: "bad" };
    case "untrusted":
      return { label: "Env: Untrusted", tone: "bad" };
    case "missing":
      return { label: "Env: Missing", tone: "neutral" };
    default:
      return { label: "Env: Unknown", tone: "neutral" };
  }
}

export function sttDepVerificationBadge(
  state: SttDependencyVerificationState
): DiscoveryBadge {
  switch (state) {
    case "verified_ready":
      return { label: "Pins: Verified", tone: "ok" };
    case "dependency_unverified":
      return { label: "Pins: Dependency Unverified", tone: "warn" };
    default:
      return { label: "Pins: Unknown", tone: "neutral" };
  }
}

export function sttPackageInstallBadge(
  state: SttPackageInstallState
): DiscoveryBadge {
  switch (state) {
    case "verified":
      return { label: "Packages: Verified", tone: "ok" };
    case "incomplete":
      return { label: "Packages: Incomplete", tone: "warn" };
    case "failed":
      return { label: "Packages: Failed", tone: "bad" };
    case "not_installed":
      return { label: "Packages: Not Installed", tone: "neutral" };
    default:
      return { label: "Packages: Unknown", tone: "neutral" };
  }
}

export function sttModelDownloadBadge(
  state: SttModelDownloadState
): DiscoveryBadge {
  switch (state) {
    case "downloaded":
      return { label: "Weights: Downloaded", tone: "ok" };
    case "interrupted":
      return { label: "Weights: Interrupted", tone: "warn" };
    case "metadata_pending":
      return { label: "Weights: Metadata Pending", tone: "neutral" };
    case "failed":
      return { label: "Weights: Failed", tone: "bad" };
    case "not_downloaded":
      return { label: "Weights: Not Downloaded", tone: "neutral" };
    default:
      return { label: "Weights: Unknown", tone: "neutral" };
  }
}

export function sttModelIntegrityBadge(
  state: SttModelIntegrityState
): DiscoveryBadge {
  switch (state) {
    case "verified":
      return { label: "Integrity: Verified", tone: "ok" };
    case "invalid":
      return { label: "Integrity: Invalid", tone: "bad" };
    case "corrupt":
      return { label: "Integrity: Corrupt", tone: "bad" };
    case "missing":
      return { label: "Integrity: Missing", tone: "neutral" };
    default:
      return { label: "Integrity: Unknown", tone: "neutral" };
  }
}

export function sttGatedAccessBadge(state: SttGatedAccessState): DiscoveryBadge {
  switch (state) {
    case "not_required":
      return { label: "Access: Open", tone: "neutral" };
    case "unavailable_gated":
      return { label: "Gated – Unavailable", tone: "warn" };
    default:
      return { label: "Access: Unknown", tone: "neutral" };
  }
}

export function authenticityStatusLabel(
  status: BinaryAuthenticityStatus | null,
  publisherVerified: boolean
): string {
  if (publisherVerified && status === "trusted_signed_provenance") {
    return "Signed Provenance Verified";
  }
  switch (status) {
    case "unverified_local_hash_only":
      return "Local SHA-256 Only (Publisher Unverified)";
    case "trusted_signed_provenance":
      return "Signed Provenance (Unconfirmed)";
    case "invalid_or_corrupt":
      return "Invalid / Corrupt Binary";
    case null:
      return "Integrity Unverified";
    default:
      return "Integrity Unverified";
  }
}

export function provenanceLabel(provenance: ModelProvenance): string {
  switch (provenance) {
    case "verified_trusted":
      return "Provenance Verified";
    case "metadata_unverified":
      return "Metadata Unverified";
    case "source_unverified":
      return "Source Unverified";
    case "checksum_unavailable":
      return "Checksum Unavailable";
    case "unresolved":
      return "Source Unresolved";
    default:
      return "Source Unresolved";
  }
}

export function isBrowserPreviewPath(value: string | null | undefined): boolean {
  return typeof value === "string" && value.startsWith("browser-preview");
}

export interface SubsystemScanSnapshot<T> {
  report: T | null;
  loading: boolean;
  error: string | null;
}

/**
 * Prevents duplicate simultaneous scans of the same subsystem while returning
 * the active promise if one is already running.
 */
export function runSingleFlightScan<T>(
  inFlightRef: { current: Promise<T> | null },
  run: () => Promise<T>
): Promise<T> {
  if (inFlightRef.current) {
    return inFlightRef.current;
  }
  const promise = run().finally(() => {
    if (inFlightRef.current === promise) {
      inFlightRef.current = null;
    }
  });
  inFlightRef.current = promise;
  return promise;
}

/**
 * Runs a single-flight read-only subsystem scan, updating loading, report, and error state
 * without blocking sibling subsystems.
 */
export function executeSubsystemScan<T>(
  inFlightRef: { current: Promise<void> | null },
  setState: (
    updater: (prev: SubsystemScanSnapshot<T>) => SubsystemScanSnapshot<T>
  ) => void,
  fetcher: () => Promise<T>,
  formatError: (err: unknown) => string,
  onError?: (message: string) => void
): Promise<void> {
  return runSingleFlightScan(inFlightRef, async () => {
    setState((prev) => ({ ...prev, loading: true, error: null }));
    try {
      const report = await fetcher();
      setState(() => ({ report, loading: false, error: null }));
    } catch (err) {
      const message = formatError(err);
      setState((prev) => ({ ...prev, loading: false, error: message }));
      onError?.(message);
    }
  });
}

import type {
  BusyJob,
  EnvironmentStatus,
  ManagedPythonEnvironmentSummary,
  ModuleInstallState,
  PackageHealthStatus,
  PackageOperationResult,
  PillTone,
} from "../types/app";

export type { PillTone };

export function interpreterCompatibilityTone(status: string): PillTone {
  switch (status) {
    case "ready":
      return "ok";
    case "limited":
      return "warn";
    default:
      return "bad";
  }
}

export function interpreterCompatibilityLabel(status: string): string {
  switch (status) {
    case "ready":
      return "Compatible";
    case "limited":
      return "Limited";
    case "unsupported":
      return "Unsupported";
    default:
      return status;
  }
}

export function environmentStatusTone(status: EnvironmentStatus): PillTone {
  switch (status) {
    case "valid":
      return "ok";
    case "incomplete":
      return "warn";
    case "damaged":
    case "untrusted":
      return "bad";
  }
}

export function environmentStatusLabel(status: EnvironmentStatus): string {
  switch (status) {
    case "valid":
      return "Integrity: Valid";
    case "incomplete":
      return "Integrity: Incomplete";
    case "damaged":
      return "Integrity: Damaged";
    case "untrusted":
      return "Integrity: Untrusted";
  }
}

export function packageHealthTone(status: PackageHealthStatus): PillTone {
  switch (status) {
    case "healthy":
      return "ok";
    case "verification_required":
    case "partial_failure":
      return "warn";
    case "environment_invalid":
      return "bad";
  }
}

export function packageHealthLabel(status: PackageHealthStatus): string {
  switch (status) {
    case "healthy":
      return "Packages Verified";
    case "verification_required":
      return "Verification Required";
    case "partial_failure":
      return "Partial Failure";
    case "environment_invalid":
      return "Environment Invalid";
  }
}

export function moduleStateTone(state: ModuleInstallState): PillTone {
  switch (state) {
    case "installed":
      return "ok";
    case "missing":
      return "neutral";
    case "import_failed":
    case "incompatible":
      return "bad";
  }
}

export function moduleStateLabel(state: ModuleInstallState): string {
  switch (state) {
    case "installed":
      return "Installed";
    case "missing":
      return "Missing";
    case "import_failed":
      return "Import Failed";
    case "incompatible":
      return "Incompatible";
  }
}

export function formatEnvironmentOptionLabel(
  env: ManagedPythonEnvironmentSummary
): string {
  const ver = env.probed_version || env.base_python_version || "Python ?";
  const arch = env.probed_arch_bits || env.base_arch_bits;
  const archSuffix = arch ? ` (${arch}-bit)` : "";
  return `${env.env_id} — Python ${ver}${archSuffix} [${env.environment_status}]`;
}

export function isCancellablePythonOperationId(jobId: string): boolean {
  return (
    jobId.startsWith("py-pkg-install") ||
    jobId.startsWith("py-grp-install") ||
    jobId.startsWith("py-pkg-uninstall") ||
    jobId.startsWith("pypkg-")
  );
}

export function isCancellableModelOperationId(jobId: string): boolean {
  return jobId.startsWith("mdl-dl-");
}

/**
 * Prevents a completion event from one operation ID from clearing a newer
 * or different operation currently tracked for the same target row key.
 */
export function applyProgressEventToRowJobs(
  prev: Record<string, BusyJob>,
  ev: {
    job_id: string;
    target_id: string | null;
    stage: string;
    pct: number;
    got_bytes: number | null;
    total_bytes: number | null;
    done: boolean;
  }
): Record<string, BusyJob> {
  const rowKey = ev.target_id || ev.job_id;
  if (ev.done) {
    const existing = prev[rowKey];
    if (!existing || existing.id !== ev.job_id) {
      return prev;
    }
    const next = { ...prev };
    delete next[rowKey];
    return next;
  }

  return {
    ...prev,
    [rowKey]: {
      id: ev.job_id,
      targetId: ev.target_id ?? undefined,
      stage: ev.stage,
      pct: ev.pct,
      gotBytes: ev.got_bytes ?? undefined,
      totalBytes: ev.total_bytes ?? undefined,
      done: false,
      cancellable:
        isCancellablePythonOperationId(ev.job_id) ||
        isCancellableModelOperationId(ev.job_id),
    },
  };
}

export function sanitizePurposeLabelInput(raw: string): string | null {
  const cleaned = raw
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_-]/g, "-")
    .replace(/^-+|-+$/g, "");
  return cleaned.length > 0 ? cleaned.slice(0, 24) : null;
}

export function buildNextPythonOperationId(
  prefix: "py-pkg-install" | "py-grp-install" | "py-pkg-uninstall",
  seq: number
): string {
  return `${prefix}-${Date.now().toString(36)}-${seq}`;
}

export function summarizePackageOperationOutcome(
  result: PackageOperationResult
): { text: string; isError: boolean } {
  const targetCount = result.completed_modules.length;
  const failedCount = result.failed_modules.length;

  switch (result.outcome) {
    case "succeeded":
      return {
        text: `${result.operation} succeeded (${targetCount} module(s) verified).`,
        isError: false,
      };
    case "partial_failure":
      return {
        text: `${result.operation} partially completed: ${targetCount} succeeded, ${failedCount} failed. Verification required.`,
        isError: true,
      };
    case "cancelled":
      return {
        text: `${result.operation} was cancelled before completion. Verify environment packages to inspect state.`,
        isError: true,
      };
    case "timed_out":
      return {
        text: `${result.operation} timed out. Verify environment packages to inspect partial state.`,
        isError: true,
      };
    case "failed":
    default:
      return {
        text: result.error
          ? `${result.operation} failed: ${result.error}`
          : `${result.operation} failed.`,
        isError: true,
      };
  }
}

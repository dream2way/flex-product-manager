import type {
  EnvironmentPackagesOverview,
  ManagedPythonEnvironmentSummary,
  ModelCatalogEntry,
  ModelCategory,
  ModelFileFormat,
  ModelInspectionResult,
  PillTone,
} from "../types/app";

export interface BadgeDisplay {
  label: string;
  tone: PillTone;
}

export interface ModelReadinessDimension {
  key:
    | "python_environment"
    | "python_modules"
    | "model_installation"
    | "model_integrity"
    | "compatibility";
  label: string;
  statusLabel: string;
  tone: PillTone;
  detail: string;
}

export interface ModelReadinessBreakdown {
  dimensions: ModelReadinessDimension[];
  featureReady: boolean;
  summaryNote: string;
}

export function buildNextModelOperationId(seq: number): string {
  return `mdl-dl-${Date.now().toString(36)}-${seq}`;
}

export function formatModelBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function modelCategoryLabel(category: ModelCategory): string {
  switch (category) {
    case "whisper":
      return "Whisper Speech-to-Text";
    case "rembg":
      return "Rembg Background Removal";
    case "image_diffusion":
      return "Image Diffusion";
  }
}

export function modelFormatLabel(format: ModelFileFormat): string {
  switch (format) {
    case "py_torch_pt":
      return "PyTorch (.pt)";
    case "onnx":
      return "ONNX (.onnx)";
    case "diffusers_bundle":
      return "Diffusers Bundle";
    case "unknown":
      return "Unknown Format";
  }
}

export function canDownloadCatalogModel(entry: ModelCatalogEntry): boolean {
  return (
    entry.metadata_verified &&
    entry.integrity_mode === "verified_sha256" &&
    entry.availability === "verified_source_ready" &&
    entry.source !== null &&
    entry.expected_size_bytes !== null &&
    entry.expected_size_bytes > 0 &&
    entry.expected_sha256 !== null &&
    entry.artifact_filename !== null
  );
}

export function modelAvailabilityBadge(entry: ModelCatalogEntry): BadgeDisplay {
  if (canDownloadCatalogModel(entry)) {
    return { label: "Verified Source Ready", tone: "ok" };
  }
  switch (entry.availability) {
    case "signed_manifest_pending":
      return { label: "Download Unavailable · Manifest Pending", tone: "neutral" };
    case "local_import_only":
      return { label: "Local Import Only", tone: "warn" };
    case "unavailable_unresolved_source":
    case "verified_source_ready":
    default:
      return { label: "Download Unavailable · Source Unresolved", tone: "neutral" };
  }
}

export function modelInstallStateBadge(
  insp: ModelInspectionResult | null
): BadgeDisplay {
  if (!insp) {
    return { label: "Not Installed", tone: "neutral" };
  }
  switch (insp.install_state) {
    case "not_installed":
      return { label: "Not Installed", tone: "neutral" };
    case "partial_resumable":
      return { label: "Partial / Interrupted Staging", tone: "warn" };
    case "installed_verified":
      return insp.trusted_provenance && insp.metadata_verified
        ? { label: "Installed (Trusted Provenance)", tone: "ok" }
        : { label: "Installed (Unverified)", tone: "warn" };
    case "installed_unverified_source":
      return { label: "Installed (Unverified Source)", tone: "warn" };
    case "corrupt":
      return { label: "Corrupt Artifact", tone: "bad" };
    case "untrusted":
      return { label: "Untrusted / Invalid Receipt", tone: "bad" };
    case "incompatible":
      return { label: "Incompatible", tone: "bad" };
  }
}

export function modelIntegrityBadge(
  entry: ModelCatalogEntry,
  insp: ModelInspectionResult | null
): BadgeDisplay {
  if (insp) {
    if (insp.install_state === "untrusted" || !insp.receipt_present && insp.artifact_present) {
      return { label: "Invalid or Missing Receipt", tone: "bad" };
    }
    if (insp.install_state === "corrupt") {
      return { label: "Corrupted / Digest Mismatch", tone: "bad" };
    }
    if (insp.install_state === "partial_resumable") {
      return { label: "Partial / Interrupted Staging", tone: "warn" };
    }
    if (insp.trusted_provenance && insp.metadata_verified && insp.local_digest_valid) {
      return { label: "Trusted Provenance Verified", tone: "ok" };
    }
    if (insp.install_state === "installed_unverified_source" && insp.local_digest_valid) {
      return { label: "Verified Local Artifact (Source Unverified)", tone: "warn" };
    }
    if (insp.receipt_present && !insp.local_digest_valid) {
      return { label: "Invalid or Corrupted Receipt", tone: "bad" };
    }
  }

  if (!entry.metadata_verified || entry.expected_sha256 === null) {
    return { label: "Source Metadata Unresolved", tone: "neutral" };
  }
  return { label: "Expected SHA-256 Pinned", tone: "accent" };
}

export function isTrustedManagedModelDeleteEligible(
  insp: ModelInspectionResult | null
): boolean {
  return (
    insp !== null &&
    insp.can_delete &&
    insp.receipt_present &&
    insp.install_state !== "untrusted" &&
    insp.install_state !== "not_installed" &&
    insp.install_state !== "partial_resumable"
  );
}

export function isInstalledManagedModel(insp: ModelInspectionResult): boolean {
  return (
    insp.install_state !== "not_installed" &&
    insp.install_state !== "partial_resumable"
  );
}

export function groupCatalogByCategory(
  entries: ModelCatalogEntry[]
): Record<ModelCategory, ModelCatalogEntry[]> {
  const groups: Record<ModelCategory, ModelCatalogEntry[]> = {
    whisper: [],
    rembg: [],
    image_diffusion: [],
  };
  for (const entry of entries) {
    groups[entry.category].push(entry);
  }
  return groups;
}

export function evaluateModelReadinessDimensions(
  entry: ModelCatalogEntry,
  insp: ModelInspectionResult | null,
  selectedEnv: ManagedPythonEnvironmentSummary | null,
  packagesOverview: EnvironmentPackagesOverview | null
): ModelReadinessBreakdown {
  // 1. Python Environment Health
  let pythonEnvDim: ModelReadinessDimension;
  if (!selectedEnv) {
    pythonEnvDim = {
      key: "python_environment",
      label: "Python Env",
      statusLabel: "No Environment",
      tone: "neutral",
      detail: "No managed Python virtual environment selected.",
    };
  } else if (selectedEnv.environment_healthy) {
    pythonEnvDim = {
      key: "python_environment",
      label: "Python Env",
      statusLabel: "Healthy",
      tone: "ok",
      detail: `${selectedEnv.env_id} (${selectedEnv.environment_status})`,
    };
  } else {
    pythonEnvDim = {
      key: "python_environment",
      label: "Python Env",
      statusLabel: `Env ${selectedEnv.environment_status}`,
      tone: "bad",
      detail: "Selected Python environment is not valid.",
    };
  }

  // 2. Required Python Modules
  let pythonModulesDim: ModelReadinessDimension;
  const reqMods = entry.required_python_modules;
  if (!selectedEnv || !packagesOverview || packagesOverview.env_id !== selectedEnv.env_id) {
    pythonModulesDim = {
      key: "python_modules",
      label: "Python Modules",
      statusLabel: "Not Inspected",
      tone: "neutral",
      detail: `Needs: ${reqMods.join(", ")}`,
    };
  } else {
    const modMap = new Map(packagesOverview.modules.map((m) => [m.id, m]));
    const missingOrFailed = reqMods.filter((id) => {
      const m = modMap.get(id);
      return !m || m.state !== "installed" || !m.import_ok;
    });
    if (missingOrFailed.length === 0 && !packagesOverview.requires_verification) {
      pythonModulesDim = {
        key: "python_modules",
        label: "Python Modules",
        statusLabel: "Modules Verified",
        tone: "ok",
        detail: `${reqMods.length}/${reqMods.length} required module(s) import OK`,
      };
    } else if (missingOrFailed.length === 0) {
      pythonModulesDim = {
        key: "python_modules",
        label: "Python Modules",
        statusLabel: "Verification Required",
        tone: "warn",
        detail: "Environment requires package re-verification.",
      };
    } else {
      pythonModulesDim = {
        key: "python_modules",
        label: "Python Modules",
        statusLabel: "Modules Missing",
        tone: "warn",
        detail: `Missing/failing: ${missingOrFailed.join(", ")}`,
      };
    }
  }

  // 3. Model Installation State
  const installBadge = modelInstallStateBadge(insp);
  const modelInstallDim: ModelReadinessDimension = {
    key: "model_installation",
    label: "Model Install",
    statusLabel: installBadge.label,
    tone: installBadge.tone,
    detail: insp?.artifact_present
      ? `Managed folder: ${insp.model_dir}`
      : "No installed model artifact in managed root.",
  };

  // 4. Model Integrity & Provenance
  const integrityBadge = modelIntegrityBadge(entry, insp);
  const modelIntegrityDim: ModelReadinessDimension = {
    key: "model_integrity",
    label: "Model Integrity",
    statusLabel: integrityBadge.label,
    tone: integrityBadge.tone,
    detail: insp?.trusted_provenance
      ? "Local SHA-256 matches trusted catalog checksum."
      : insp?.local_digest_valid
        ? "Local SHA-256 matches receipt only; upstream checksum/provenance is unverified."
        : entry.expected_sha256 === null
          ? "Expected SHA-256 and download URL remain unresolved."
          : "Awaiting verified artifact installation.",
  };

  // 5. Compatibility
  let compatTone: PillTone = entry.compatibility.verified ? "ok" : "neutral";
  let compatStatus = entry.compatibility.verified
    ? "Compatibility Verified"
    : "Requirements Unverified";
  const archMismatch =
    entry.compatibility.cpu_architecture === "x64_only" &&
    selectedEnv?.probed_arch_bits !== null &&
    selectedEnv?.probed_arch_bits !== undefined &&
    selectedEnv.probed_arch_bits !== 64;

  if (archMismatch) {
    compatTone = "bad";
    compatStatus = "64-bit Python Required";
  }

  const compatDim: ModelReadinessDimension = {
    key: "compatibility",
    label: "Compatibility",
    statusLabel: compatStatus,
    tone: compatTone,
    detail: `Arch: ${entry.compatibility.cpu_architecture} · GPU: ${entry.compatibility.gpu_requirement} · CUDA: ${entry.compatibility.cuda_requirement}`,
  };

  const featureReady =
    pythonEnvDim.tone === "ok" &&
    pythonModulesDim.tone === "ok" &&
    Boolean(insp?.trusted_provenance) &&
    Boolean(insp?.local_digest_valid) &&
    entry.compatibility.verified &&
    !archMismatch;

  const summaryNote = featureReady
    ? `All verified prerequisites satisfied for feature '${entry.associated_feature_id}'.`
    : insp?.artifact_present && !insp.trusted_provenance
      ? `Feature '${entry.associated_feature_id}' is NOT marked ready: upstream provenance, compatibility bounds, or Python module readiness remain unverified.`
      : `Feature '${entry.associated_feature_id}' requires verified Python environment, verified modules, verified model artifact, and verified compatibility.`;

  return {
    dimensions: [
      pythonEnvDim,
      pythonModulesDim,
      modelInstallDim,
      modelIntegrityDim,
      compatDim,
    ],
    featureReady,
    summaryNote,
  };
}

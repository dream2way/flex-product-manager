import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import ts from "typescript";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const projectRoot = path.resolve(__dirname, "..");
const require = createRequire(import.meta.url);

const moduleCache = new Map();
const recordedInvokes = [];

function resolveLocalModule(fromDir, specifier) {
  if (specifier === "@tauri-apps/api/core") return { stub: "tauri-core" };
  if (specifier === "@tauri-apps/api/event") return { stub: "tauri-event" };
  if (!specifier.startsWith(".")) return { nodePkg: specifier };

  const base = path.resolve(fromDir, specifier);
  const candidates = [
    base,
    `${base}.ts`,
    `${base}.tsx`,
    `${base}.js`,
    path.join(base, "index.ts"),
    path.join(base, "index.tsx"),
  ];
  for (const cand of candidates) {
    if (fs.existsSync(cand) && fs.statSync(cand).isFile()) {
      return { filePath: cand };
    }
  }
  throw new Error(`Cannot resolve module '${specifier}' from '${fromDir}'`);
}

function loadTsModule(filePath) {
  const normalized = path.resolve(filePath);
  if (moduleCache.has(normalized)) {
    return moduleCache.get(normalized).exports;
  }

  const mod = { exports: {} };
  moduleCache.set(normalized, mod);

  const source = fs.readFileSync(normalized, "utf8");
  const { outputText } = ts.transpileModule(source, {
    fileName: normalized,
    compilerOptions: {
      module: ts.ModuleKind.CommonJS,
      target: ts.ScriptTarget.ES2022,
      jsx: ts.JsxEmit.ReactJSX,
      esModuleInterop: true,
      allowSyntheticDefaultImports: true,
    },
  });

  const dir = path.dirname(normalized);
  const customRequire = (specifier) => {
    const resolved = resolveLocalModule(dir, specifier);
    if (resolved.stub === "tauri-core") {
      return {
        invoke: async (cmd, args) => {
          recordedInvokes.push({ cmd, args });
          return { ok: true, cmd, args };
        },
      };
    }
    if (resolved.stub === "tauri-event") {
      return { listen: async () => () => {} };
    }
    if (resolved.nodePkg) {
      return require(resolved.nodePkg);
    }
    return loadTsModule(resolved.filePath);
  };

  const wrapper = `(function(exports, require, module, __filename, __dirname) {\n${outputText}\n})`;
  const compiled = vm.runInThisContext(wrapper, { filename: normalized });
  compiled(mod.exports, customRequire, mod, normalized, dir);
  return mod.exports;
}

const ipcMod = loadTsModule(path.join(projectRoot, "src/services/ipc.ts"));
const pythonUi = loadTsModule(path.join(projectRoot, "src/utils/pythonUi.ts"));
const modelUi = loadTsModule(path.join(projectRoot, "src/utils/modelUi.ts"));
const { ModelManagementSection } = loadTsModule(
  path.join(projectRoot, "src/components/ModelManagementSection.tsx")
);
const { AddonsScreen } = loadTsModule(
  path.join(projectRoot, "src/screens/AddonsScreen.tsx")
);

function makeCatalogEntry(id, category, displayName, featureId, reqModules, overrides = {}) {
  return {
    id,
    reference_id: id,
    display_name: displayName,
    category,
    provider: "Clean-Room Entry",
    file_format:
      category === "whisper"
        ? "py_torch_pt"
        : category === "rembg"
          ? "onnx"
          : "diffusers_bundle",
    artifact_filename: null,
    associated_feature_id: featureId,
    feature_relationship_verified: false,
    required_python_modules: reqModules,
    compatibility: {
      python_min_version: null,
      python_max_version: null,
      required_python_modules: reqModules,
      optional_python_modules: [],
      cpu_architecture: "x64_only",
      gpu_requirement: "unknown",
      cuda_requirement: "unknown",
      min_ram_mb: null,
      min_storage_bytes: null,
      verified: false,
      notes: "Compatibility remains unverified.",
    },
    expected_size_bytes: null,
    expected_sha256: null,
    source: null,
    provenance: "source_unverified",
    integrity_mode: "signed_manifest_pending",
    metadata_status: "checksum_unavailable",
    metadata_verified: false,
    availability: "signed_manifest_pending",
    warnings: [
      "Download URL, byte size, and SHA-256 digest are unverified; remote download remains disabled until a verified source or signed manifest is configured.",
    ],
    notes: "Unresolved catalog entry.",
    ...overrides,
  };
}

function makeSixteenCatalogEntries() {
  const whisperIds = [
    ["whisper-turbo", "Whisper Large v3 Turbo"],
    ["whisper-large", "Whisper Large v3"],
    ["whisper-medium", "Whisper Medium"],
    ["whisper-medium-en", "Whisper Medium (English)"],
    ["whisper-small", "Whisper Small"],
    ["whisper-small-en", "Whisper Small (English)"],
    ["whisper-base", "Whisper Base"],
    ["whisper-base-en", "Whisper Base (English)"],
    ["whisper-tiny", "Whisper Tiny"],
    ["whisper-tiny-en", "Whisper Tiny (English)"],
  ];
  const rembgIds = [
    ["u2net", "U2-Net"],
    ["u2netp", "U2-Net Lite (u2netp)"],
    ["isnet-general-use", "IS-Net General"],
    ["silueta", "Silueta"],
  ];
  const diffIds = [
    ["hf-stabilityai-sd-turbo", "SD Turbo"],
    ["hf-runwayml-stable-diffusion-v1-5", "Stable Diffusion 1.5"],
  ];

  return [
    ...whisperIds.map(([id, name]) =>
      makeCatalogEntry(id, "whisper", name, "captions", ["whisper", "torch", "numpy"])
    ),
    ...rembgIds.map(([id, name]) =>
      makeCatalogEntry(id, "rembg", name, "bgremove", ["rembg", "onnxruntime", "pil", "numpy"])
    ),
    ...diffIds.map(([id, name]) =>
      makeCatalogEntry(id, "image_diffusion", name, "imagen", [
        "diffusers",
        "transformers",
        "accelerate",
        "torch",
        "pil",
        "numpy",
      ])
    ),
  ];
}

function makeInspection(modelId, category, overrides = {}) {
  return {
    model_id: modelId,
    category,
    managed_root: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\models",
    model_dir: `C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\models\\installed\\${modelId}`,
    install_state: "not_installed",
    receipt_present: false,
    receipt: null,
    local_digest_valid: false,
    trusted_provenance: false,
    metadata_verified: false,
    integrity_mode: "signed_manifest_pending",
    provenance: "source_unverified",
    metadata_status: "checksum_unavailable",
    artifact_present: false,
    actual_size_bytes: null,
    actual_sha256: null,
    interrupted_staging_present: false,
    interrupted_staging_dirs: [],
    can_delete: false,
    issues: [],
    notes: [],
    ...overrides,
  };
}

function baseModelSectionProps(overrides = {}) {
  const catalog = overrides.catalog ?? makeSixteenCatalogEntries();
  return {
    catalog,
    dirInfo: {
      managed_root: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\models",
      root_exists: true,
      installed_dir: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\models\\installed",
      staging_dir: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\models\\.staging",
      available_disk_bytes: 50 * 1024 * 1024 * 1024,
      total_disk_bytes: 256 * 1024 * 1024 * 1024,
      min_required_free_bytes: 16 * 1024 * 1024,
    },
    scanReport: {
      managed_root: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\models",
      root_exists: true,
      available_disk_bytes: 50 * 1024 * 1024 * 1024,
      total_installed_bytes: 0,
      models: catalog.map((c) => makeInspection(c.id, c.category)),
      orphaned_install_dirs: [],
      interrupted_staging_dirs: [],
      issues: [],
    },
    interruptedStaging: {
      managed_root: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\models",
      filter_model_id: null,
      entries: [],
      total_partial_bytes: 0,
      issues: [],
    },
    activeOperations: [],
    lastOutcomes: {},
    rowJobs: {},
    loadingCatalog: false,
    loadingScan: false,
    errorBanner: null,
    selectedPythonEnv: null,
    pythonPackagesOverview: null,
    onRefreshModels: async () => {},
    onInspectModel: async () => {},
    onDownloadModel: async () => {},
    onCancelModelOperation: async () => {},
    onRefreshOperationStatus: async () => {},
    onRequestDeleteModel: () => {},
    onRequestCleanupStaging: () => {},
    onOpenFolder: async () => {},
    ...overrides,
  };
}

test("1 & 2. Catalog renders all 16 entries across 3 groups with unresolved metadata disabled", () => {
  const catalog = makeSixteenCatalogEntries();
  const grouped = modelUi.groupCatalogByCategory(catalog);
  assert.equal(grouped.whisper.length, 10);
  assert.equal(grouped.rembg.length, 4);
  assert.equal(grouped.image_diffusion.length, 2);

  for (const entry of catalog) {
    assert.equal(modelUi.canDownloadCatalogModel(entry), false);
    assert.match(modelUi.modelAvailabilityBadge(entry).label, /Download Unavailable/);
    assert.equal(modelUi.modelIntegrityBadge(entry, null).label, "Source Metadata Unresolved");
  }

  const html = renderToStaticMarkup(
    React.createElement(ModelManagementSection, baseModelSectionProps({ catalog }))
  );

  assert.match(html, /Whisper Speech-to-Text Models \(10\)/);
  assert.match(html, /Rembg Background Removal Models \(4\)/);
  assert.match(html, /Image Diffusion Models \(2\)/);
  assert.match(html, /Whisper Large v3 Turbo/);
  assert.match(html, /U2-Net/);
  assert.match(html, /SD Turbo/);
  assert.match(html, /Download Unavailable/);
  assert.match(html, /Source Metadata Unresolved/);
  assert.match(html, /Expected size: Unresolved/);
  assert.match(html, /SHA-256: Unresolved/);
  assert.match(html, /No managed AI models are installed/);
});

test("3 & 4. Installed unverified, verified trusted, corrupt, and untrusted receipt states render distinctly and guard deletion", () => {
  const catalog = makeSixteenCatalogEntries();
  catalog[0] = makeCatalogEntry("whisper-turbo", "whisper", "Whisper Large v3 Turbo", "captions", ["whisper"], {
    metadata_verified: true,
    integrity_mode: "verified_sha256",
    availability: "verified_source_ready",
    expected_size_bytes: 1024,
    expected_sha256: "a".repeat(64),
    artifact_filename: "large-v3-turbo.pt",
    source: {
      host: "cdn.example.invalid",
      https_url: "https://cdn.example.invalid/large-v3-turbo.pt",
      supports_range: true,
      manifest_signed: false,
    },
  });

  const inspVerified = makeInspection("whisper-turbo", "whisper", {
    install_state: "installed_verified",
    receipt_present: true,
    local_digest_valid: true,
    trusted_provenance: true,
    metadata_verified: true,
    artifact_present: true,
    actual_size_bytes: 1024,
    actual_sha256: "a".repeat(64),
    can_delete: true,
  });
  const inspUnverified = makeInspection("u2net", "rembg", {
    install_state: "installed_unverified_source",
    receipt_present: true,
    local_digest_valid: true,
    trusted_provenance: false,
    artifact_present: true,
    actual_size_bytes: 2048,
    actual_sha256: "b".repeat(64),
    can_delete: true,
  });
  const inspCorrupt = makeInspection("silueta", "rembg", {
    install_state: "corrupt",
    receipt_present: true,
    local_digest_valid: false,
    artifact_present: true,
    actual_size_bytes: 999,
    can_delete: true,
    issues: ["Artifact SHA-256 mismatch against local receipt."],
  });
  const inspUntrusted = makeInspection("whisper-tiny", "whisper", {
    install_state: "untrusted",
    receipt_present: false,
    local_digest_valid: false,
    artifact_present: true,
    can_delete: false,
    issues: ["Missing or unreadable .fpm_model_receipt.json"],
  });

  assert.equal(modelUi.isTrustedManagedModelDeleteEligible(inspVerified), true);
  assert.equal(modelUi.isTrustedManagedModelDeleteEligible(inspUnverified), true);
  assert.equal(modelUi.isTrustedManagedModelDeleteEligible(inspCorrupt), true);
  assert.equal(modelUi.isTrustedManagedModelDeleteEligible(inspUntrusted), false);

  const html = renderToStaticMarkup(
    React.createElement(
      ModelManagementSection,
      baseModelSectionProps({
        catalog,
        scanReport: {
          managed_root: "C:\\models",
          root_exists: true,
          available_disk_bytes: 1000000,
          total_installed_bytes: 4071,
          models: [inspVerified, inspUnverified, inspCorrupt, inspUntrusted],
          orphaned_install_dirs: [],
          interrupted_staging_dirs: [],
          issues: [],
        },
      })
    )
  );

  assert.match(html, /Installed \(Trusted Provenance\)/);
  assert.match(html, /Trusted Provenance Verified/);
  assert.match(html, /Installed \(Unverified Source\)/);
  assert.match(html, /Verified Local Artifact \(Source Unverified\)/);
  assert.match(html, /Corrupt Artifact/);
  assert.match(html, /Corrupted \/ Digest Mismatch/);
  assert.match(html, /Untrusted \/ Invalid Receipt/);
  assert.match(html, /Delete Blocked \(Untrusted\)/);
});

test("5 & 6. Progress event isolation, byte display, and per-operation cancellation states", () => {
  let jobs = {};
  jobs = pythonUi.applyProgressEventToRowJobs(jobs, {
    job_id: "mdl-dl-1",
    target_id: "whisper-tiny",
    stage: "Downloading model artifact",
    pct: 50,
    got_bytes: 131072,
    total_bytes: 262144,
    done: false,
  });
  jobs = pythonUi.applyProgressEventToRowJobs(jobs, {
    job_id: "mdl-dl-2",
    target_id: "u2net",
    stage: "Downloading model artifact",
    pct: 25,
    got_bytes: 65536,
    total_bytes: 262144,
    done: false,
  });

  assert.equal(jobs["whisper-tiny"].cancellable, true);
  assert.equal(jobs["whisper-tiny"].gotBytes, 131072);
  assert.equal(jobs["u2net"].id, "mdl-dl-2");

  // Stale completion for mdl-dl-old must NOT clear active mdl-dl-1
  jobs = pythonUi.applyProgressEventToRowJobs(jobs, {
    job_id: "mdl-dl-old",
    target_id: "whisper-tiny",
    stage: "Download cancelled",
    pct: 100,
    got_bytes: null,
    total_bytes: null,
    done: true,
  });
  assert.equal(jobs["whisper-tiny"].id, "mdl-dl-1");

  // Matching completion clears ONLY u2net
  jobs = pythonUi.applyProgressEventToRowJobs(jobs, {
    job_id: "mdl-dl-2",
    target_id: "u2net",
    stage: "Download complete",
    pct: 100,
    got_bytes: 262144,
    total_bytes: 262144,
    done: true,
  });
  assert.equal(jobs["u2net"], undefined);
  assert.equal(jobs["whisper-tiny"].id, "mdl-dl-1");

  const html = renderToStaticMarkup(
    React.createElement(
      ModelManagementSection,
      baseModelSectionProps({
        rowJobs: jobs,
        activeOperations: [
          {
            operation_id: "mdl-dl-1",
            model_id: "whisper-tiny",
            found: true,
            active: true,
            cancelled: false,
            stage: "Downloading model artifact",
            pct: 50,
            got_bytes: 131072,
            total_bytes: 262144,
            done: false,
          },
        ],
        lastOutcomes: {
          u2net: {
            operationId: "mdl-dl-2",
            modelId: "u2net",
            status: "completed",
            message: "Downloaded",
          },
          silueta: {
            operationId: "mdl-dl-3",
            modelId: "silueta",
            status: "cancelled",
            message: "Cancelled",
          },
          u2netp: {
            operationId: "mdl-dl-4",
            modelId: "u2netp",
            status: "failed",
            message: "Failed",
          },
        },
      })
    )
  );

  assert.match(html, /128\.0 KB \/ 256\.0 KB/);
  assert.match(html, /50%/);
  assert.match(html, /Cancel Download/);
  assert.match(html, /Last Run: Completed/);
  assert.match(html, /Last Run: Cancelled/);
  assert.match(html, /Last Run: Failed/);
});

test("7, 8 & 9. Error handling, interrupted staging display, and destructive confirmation enforcement across all 11 IPC wrappers", async () => {
  const html = renderToStaticMarkup(
    React.createElement(
      ModelManagementSection,
      baseModelSectionProps({
        errorBanner: "Remote download disabled: unresolved metadata.",
        interruptedStaging: {
          managed_root: "C:\\models",
          filter_model_id: null,
          entries: [
            {
              model_id: "whisper-base",
              staging_dir_name: "whisper-base.1234.1",
              operation: "download_cancelled",
              pid: 1234,
              bytes_written: 65536,
              partial_file_bytes: 65536,
              expected_size_bytes: 131072,
              resumable: true,
              created_at_unix: 1700000000,
            },
          ],
          total_partial_bytes: 65536,
          issues: [],
        },
      })
    )
  );

  assert.match(html, /Remote download disabled: unresolved metadata\./);
  assert.match(html, /Interrupted &amp; Partial Staging \(1\)/);
  assert.match(html, /whisper-base\.1234\.1/);
  assert.match(html, /Partial \(Resumable\)/);
  assert.match(html, /Discard Partial…/);

  // Guard destructive wrappers when confirmed=false even before runtime check
  await assert.rejects(
    () => ipcMod.deleteManagedModel("whisper-base", false),
    /Explicit confirmation is required/
  );
  await assert.rejects(
    () => ipcMod.cleanupInterruptedModelStaging("whisper-base", false),
    /Explicit confirmation is required/
  );

  // Verify exact Rust Tauri command names & argument payloads under simulated Tauri runtime
  globalThis.window = { __TAURI_INTERNALS__: {} };
  recordedInvokes.length = 0;
  try {
    await ipcMod.listModelCatalog("whisper", "captions");
    await ipcMod.getManagedModelsDirInfo();
    await ipcMod.scanManagedModels();
    await ipcMod.inspectManagedModel("whisper-tiny");
    await ipcMod.downloadManagedModel("whisper-tiny", "mdl-dl-9", false);
    await ipcMod.getModelOperationStatus("mdl-dl-9");
    await ipcMod.listActiveModelOperations();
    await ipcMod.cancelModelOperation("mdl-dl-9");
    await ipcMod.deleteManagedModel("whisper-tiny", true);
    await ipcMod.inspectModelInterruptedStaging("whisper-tiny");
    await ipcMod.cleanupInterruptedModelStaging("whisper-tiny", true);

    assert.deepEqual(
      recordedInvokes.map((c) => c.cmd),
      [
        "list_model_catalog",
        "get_managed_models_dir_info",
        "scan_managed_models",
        "inspect_managed_model",
        "download_managed_model",
        "get_model_operation_status",
        "list_active_model_operations",
        "cancel_model_operation",
        "delete_managed_model",
        "inspect_model_interrupted_staging",
        "cleanup_interrupted_model_staging",
      ]
    );
    assert.deepEqual(recordedInvokes[8].args, {
      modelId: "whisper-tiny",
      confirmed: true,
    });
    assert.deepEqual(recordedInvokes[10].args, {
      modelId: "whisper-tiny",
      confirmed: true,
    });
  } finally {
    delete globalThis.window;
  }
});

test("10. Feature readiness strictly separates Python env, modules, install, integrity, and compatibility", () => {
  const entry = makeCatalogEntry(
    "whisper-turbo",
    "whisper",
    "Whisper Large v3 Turbo",
    "captions",
    ["whisper", "torch", "numpy"]
  );
  const installedUnverified = makeInspection("whisper-turbo", "whisper", {
    install_state: "installed_unverified_source",
    receipt_present: true,
    local_digest_valid: true,
    trusted_provenance: false,
    artifact_present: true,
    actual_size_bytes: 12345,
  });
  const healthyEnv = {
    env_id: "env-captions-1",
    environment_path: "C:\\envs\\env-captions-1",
    environment_status: "valid",
    environment_healthy: true,
    receipt_present: true,
    base_interpreter_path: "C:\\Python312\\python.exe",
    base_python_version: "3.12.7",
    base_arch_bits: 64,
    probed_version: "3.12.7",
    probed_arch_bits: 64,
    can_repair: true,
    can_remove: true,
    issues: [],
    notes: [],
  };
  const verifiedModulesOverview = {
    env_id: "env-captions-1",
    environment_path: "C:\\envs\\env-captions-1",
    environment_status: "valid",
    environment_healthy: true,
    package_health: "healthy",
    package_operation_incomplete: false,
    environment_ready: true,
    requires_verification: false,
    operation_in_progress: false,
    last_operation_status: "idle",
    last_verified_unix: 1700000000,
    requested_modules: [],
    completed_modules: ["whisper", "torch", "numpy"],
    failed_modules: [],
    modules: [
      { id: "whisper", state: "installed", import_ok: true },
      { id: "torch", state: "installed", import_ok: true },
      { id: "numpy", state: "installed", import_ok: true },
    ],
    groups: [],
    issues: [],
  };

  const readiness = modelUi.evaluateModelReadinessDimensions(
    entry,
    installedUnverified,
    healthyEnv,
    verifiedModulesOverview
  );

  assert.equal(readiness.featureReady, false);
  assert.equal(readiness.dimensions.length, 5);
  assert.equal(readiness.dimensions[0].statusLabel, "Healthy");
  assert.equal(readiness.dimensions[1].statusLabel, "Modules Verified");
  assert.equal(readiness.dimensions[2].statusLabel, "Installed (Unverified Source)");
  assert.equal(readiness.dimensions[3].statusLabel, "Verified Local Artifact (Source Unverified)");
  assert.equal(readiness.dimensions[4].statusLabel, "Requirements Unverified");

  // Also verify AddonsScreen renders Local Models tab cleanly with no legacy auto-migration
  const addonsHtml = renderToStaticMarkup(
    React.createElement(AddonsScreen, {
      filter: "models",
      onChangeFilter: () => {},
      inventory: null,
      rowJobs: {},
      onRefresh: () => {},
      onPickZip: async () => null,
      onCreateSampleZip: async () => null,
      onValidateZip: async () => null,
      onInstallZip: async () => {},
      onRequestRemovePackage: () => {},
      onEnsureCacheFolder: async () => {},
      onOpenFolder: async () => {},
      onNavigate: () => {},
      onToast: () => {},
      pythonDiscovery: null,
      pythonEnvironments: [healthyEnv],
      selectedPythonEnvId: "env-captions-1",
      pythonPackagesOverview: verifiedModulesOverview,
      lastPackageResult: null,
      loadingPythonDiscovery: false,
      loadingPythonEnvironments: false,
      loadingPythonPackages: false,
      activePythonOperationId: null,
      activePythonOperationEnvId: null,
      busyPythonEnvironmentAction: false,
      pythonErrorBanner: null,
      onRefreshPythonInterpreters: async () => {},
      onSelectPythonInterpreter: async () => {},
      onClearSelectedPythonInterpreter: async () => {},
      onInspectPythonInterpreterDetails: async () => null,
      onRefreshPythonEnvironments: async () => {},
      onSelectPythonEnv: () => {},
      onCreatePythonEnvironment: async () => {},
      onInspectPythonEnvironment: async () => {},
      onVerifyPythonPackages: async () => {},
      onRequestRepairPythonEnvironment: () => {},
      onRequestRemovePythonEnvironment: () => {},
      onInstallPythonModule: async () => {},
      onUninstallPythonModule: async () => {},
      onInstallPythonGroup: async () => {},
      onCancelPythonPackageOperation: async () => {},
      modelCatalog: makeSixteenCatalogEntries(),
      modelDirInfo: baseModelSectionProps().dirInfo,
      modelScanReport: {
        ...baseModelSectionProps().scanReport,
        models: [installedUnverified],
      },
      modelInterruptedStaging: baseModelSectionProps().interruptedStaging,
    })
  );

  assert.match(addonsHtml, /Local Models · 16/);
  assert.match(addonsHtml, /Feature Not Ready \(captions\)/);
  assert.match(addonsHtml, /never automatically migrated, moved, or deleted/);
});

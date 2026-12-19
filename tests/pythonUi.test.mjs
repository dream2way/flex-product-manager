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

// Lightweight in-memory CommonJS TypeScript/TSX loader backed by installed TypeScript compiler
const moduleCache = new Map();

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
      return { invoke: async () => { throw new Error("Not in Tauri runtime"); } };
    }
    if (resolved.stub === "tauri-event") {
      return { listen: async () => () => {} };
    }
    if (resolved.nodePkg) {
      return require(resolved.nodePkg);
    }
    return loadTsModule(resolved.filePath);
  };

  const fn = new vm.Script(outputText, { filename: normalized });
  const wrapper = `(function(exports, require, module, __filename, __dirname) {\n${outputText}\n})`;
  const compiled = vm.runInThisContext(wrapper, { filename: normalized });
  void fn;
  compiled(mod.exports, customRequire, mod, normalized, dir);
  return mod.exports;
}

const ipcMod = loadTsModule(path.join(projectRoot, "src/services/ipc.ts"));
const uiUtils = loadTsModule(path.join(projectRoot, "src/utils/pythonUi.ts"));
const { PythonRuntimesSection } = loadTsModule(
  path.join(projectRoot, "src/components/PythonRuntimesSection.tsx")
);
const { FixScreen } = loadTsModule(
  path.join(projectRoot, "src/screens/FixScreen.tsx")
);
const { SettingsScreen } = loadTsModule(
  path.join(projectRoot, "src/screens/SettingsScreen.tsx")
);
const { AddonsScreen } = loadTsModule(
  path.join(projectRoot, "src/screens/AddonsScreen.tsx")
);

function makeSampleInterpreter(overrides = {}) {
  return {
    version: "3.12.7",
    major: 3,
    minor: 12,
    patch: 7,
    arch_bits: 64,
    machine: "AMD64",
    executable: "C:\\Python312\\python.exe",
    base_prefix: "C:\\Python312",
    is_venv: false,
    on_path: true,
    sources: ["py_launcher"],
    has_pip: true,
    pip_version: "24.2",
    has_venv: true,
    has_ensurepip: true,
    has_ssl: true,
    ssl_version: "OpenSSL 3.0.15",
    ssl_ca_count: 142,
    ssl_ready: true,
    is_embedded_pth: false,
    supported_python: true,
    ml_compatible: true,
    compatibility_status: "ready",
    compatibility_notes: [],
    ...overrides,
  };
}

function makeSampleEnv(overrides = {}) {
  return {
    env_id: "default-312-abcd",
    environment_path:
      "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\python_envs\\default-312-abcd",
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
    ...overrides,
  };
}

function makeSampleModules() {
  const specs = [
    ["whisper", "whisper", "openai-whisper", "OpenAI Whisper", true],
    ["torch", "torch", "torch", "PyTorch", true],
    ["moviepy", "moviepy", "moviepy", "MoviePy", false],
    ["rembg", "rembg", "rembg", "Rembg", true],
    ["pil", "PIL", "pillow", "Pillow (PIL)", false],
    ["onnxruntime", "onnxruntime", "onnxruntime", "ONNX Runtime", true],
    ["diffusers", "diffusers", "diffusers", "Hugging Face Diffusers", true],
    ["transformers", "transformers", "transformers", "Hugging Face Transformers", true],
    ["accelerate", "accelerate", "accelerate", "Hugging Face Accelerate", true],
    ["numpy", "numpy", "numpy", "NumPy", false],
    ["cv2", "cv2", "opencv-python", "OpenCV (cv2)", true],
  ];
  return specs.map(([id, import_name, pip_name, display_name, requires_64bit]) => ({
    id,
    import_name,
    pip_name,
    display_name,
    requires_64bit,
    state: "missing",
    installed: false,
    import_ok: false,
    installed_version: null,
    error: null,
    heavy_download_note: null,
    conflict_note: null,
  }));
}

function makeSampleOverview(overrides = {}) {
  const modules = overrides.modules ?? makeSampleModules();
  const byId = Object.fromEntries(modules.map((m) => [m.id, m]));
  const groups = [
    {
      id: "captions",
      label: "Captions",
      description: "Clean-room speech transcription modules.",
      requires_64bit: true,
      package_mappings_verified: false,
      verification_note: "Clean-room package grouping; exact reference pins are unverified.",
      functional: false,
      modules: [byId.whisper, byId.torch, byId.moviepy, byId.numpy],
    },
    {
      id: "bgremove",
      label: "Background Removal",
      description: "Clean-room segmentation modules.",
      requires_64bit: true,
      package_mappings_verified: false,
      verification_note: "Clean-room package grouping; exact reference pins are unverified.",
      functional: false,
      modules: [byId.rembg, byId.onnxruntime, byId.pil, byId.numpy],
    },
    {
      id: "imagen",
      label: "Image Generation",
      description: "Clean-room diffusion runtime modules.",
      requires_64bit: true,
      package_mappings_verified: false,
      verification_note: "Clean-room package grouping; exact reference pins are unverified.",
      functional: false,
      modules: [byId.diffusers, byId.transformers, byId.accelerate, byId.torch],
    },
    {
      id: "colour",
      label: "Colour Tools",
      description: "Clean-room image processing modules.",
      requires_64bit: true,
      package_mappings_verified: false,
      verification_note: "Clean-room package grouping; exact reference pins are unverified.",
      functional: false,
      modules: [byId.cv2, byId.numpy, byId.pil],
    },
  ];

  return {
    env_id: "default-312-abcd",
    environment_path:
      "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\python_envs\\default-312-abcd",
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
    completed_modules: [],
    failed_modules: [],
    modules,
    groups,
    issues: [],
    ...overrides,
  };
}

function baseRuntimesProps(overrides = {}) {
  return {
    discovery: null,
    environments: [],
    selectedEnvId: null,
    packagesOverview: null,
    lastPackageResult: null,
    loadingDiscovery: false,
    loadingEnvironments: false,
    loadingPackages: false,
    activeOperationId: null,
    activeOperationEnvId: null,
    busyEnvironmentAction: false,
    errorBanner: null,
    rowJobs: {},
    onRefreshInterpreters: async () => {},
    onSelectInterpreter: async () => {},
    onClearSelectedInterpreter: async () => {},
    onInspectInterpreterDetails: async () => null,
    onRefreshEnvironments: async () => {},
    onSelectEnvironment: () => {},
    onCreateEnvironment: async () => {},
    onInspectEnvironment: async () => {},
    onVerifyPackages: async () => {},
    onRequestRepairEnvironment: () => {},
    onRequestRemoveEnvironment: () => {},
    onInstallModule: async () => {},
    onUninstallModule: async () => {},
    onInstallGroup: async () => {},
    onCancelPackageOperation: async () => {},
    ...overrides,
  };
}

test("formatIpcError and parsePythonCommandError handle structured PythonCommandError payloads", () => {
  const errObj = {
    code: "confirmation_required",
    message: "Explicit confirmation is required before removing a managed Python environment.",
    recoverable: true,
    recovery_hint: "Confirm removal first.",
  };
  const parsed = ipcMod.parsePythonCommandError(errObj);
  assert.equal(parsed?.code, "confirmation_required");
  assert.equal(
    ipcMod.formatIpcError(errObj),
    "Explicit confirmation is required before removing a managed Python environment. (Confirm removal first.)"
  );
  assert.equal(
    ipcMod.formatIpcError(JSON.stringify(errObj)),
    "Explicit confirmation is required before removing a managed Python environment. (Confirm removal first.)"
  );
  assert.equal(ipcMod.formatIpcError(new Error("Plain failure")), "Plain failure");
});

test("applyProgressEventToRowJobs isolates operation IDs and prevents cross-operation completion bleed", () => {
  let map = {};
  map = uiUtils.applyProgressEventToRowJobs(map, {
    job_id: "py-pkg-install-op2",
    target_id: "default-312-abcd",
    stage: "Installing numpy...",
    pct: 40,
    got_bytes: null,
    total_bytes: null,
    done: false,
  });
  assert.equal(map["default-312-abcd"].id, "py-pkg-install-op2");
  assert.equal(map["default-312-abcd"].cancellable, true);

  // Stale completion from an earlier operation targeting the same env_id must NOT clear op2
  map = uiUtils.applyProgressEventToRowJobs(map, {
    job_id: "py-pkg-install-op1",
    target_id: "default-312-abcd",
    stage: "Done",
    pct: 100,
    got_bytes: null,
    total_bytes: null,
    done: true,
  });
  assert.equal(map["default-312-abcd"].id, "py-pkg-install-op2");

  // Completion matching op2 clears the row job
  map = uiUtils.applyProgressEventToRowJobs(map, {
    job_id: "py-pkg-install-op2",
    target_id: "default-312-abcd",
    stage: "Finished",
    pct: 100,
    got_bytes: null,
    total_bytes: null,
    done: true,
  });
  assert.equal("default-312-abcd" in map, false);
});

test("PythonRuntimesSection renders loading and empty states cleanly", () => {
  const loadingHtml = renderToStaticMarkup(
    React.createElement(
      PythonRuntimesSection,
      baseRuntimesProps({
        loadingDiscovery: true,
        loadingEnvironments: true,
      })
    )
  );
  assert.match(loadingHtml, /Scanning system Python 3 installations\.\.\./);
  assert.match(loadingHtml, /Inspecting managed environments\.\.\./);

  const emptyHtml = renderToStaticMarkup(
    React.createElement(
      PythonRuntimesSection,
      baseRuntimesProps({
        discovery: {
          selected_executable: null,
          selected_interpreter_valid: null,
          selected_interpreter_error: null,
          interpreters: [],
          rejected_candidates: [],
        },
        environments: [],
      })
    )
  );
  assert.match(emptyHtml, /No valid Python 3 interpreter found/);
  assert.match(emptyHtml, /No managed Python virtual environments exist/);
});

test("PythonRuntimesSection renders error banner, untrusted warning, cancellation button, and unverified group notice", () => {
  const overview = makeSampleOverview({
    requires_verification: true,
    package_operation_incomplete: true,
    package_health: "verification_required",
    modules: makeSampleModules().map((m) =>
      m.id === "numpy"
        ? { ...m, state: "installed", installed: true, import_ok: true, installed_version: "2.1.0" }
        : m.id === "cv2"
        ? { ...m, state: "import_failed", installed: true, import_ok: false, error: "DLL load failed" }
        : m
    ),
  });

  const html = renderToStaticMarkup(
    React.createElement(
      PythonRuntimesSection,
      baseRuntimesProps({
        discovery: {
          selected_executable: "C:\\Python312\\python.exe",
          selected_interpreter_valid: true,
          selected_interpreter_error: null,
          interpreters: [makeSampleInterpreter()],
          rejected_candidates: [],
        },
        environments: [
          makeSampleEnv(),
          makeSampleEnv({
            env_id: "broken-env",
            environment_status: "untrusted",
            environment_healthy: false,
            receipt_present: false,
            can_remove: false,
            issues: ["Receipt missing or tampered."],
          }),
        ],
        selectedEnvId: "default-312-abcd",
        packagesOverview: overview,
        activeOperationId: "py-pkg-install-abc-1",
        activeOperationEnvId: "default-312-abcd",
        rowJobs: {
          "default-312-abcd": {
            id: "py-pkg-install-abc-1",
            targetId: "default-312-abcd",
            stage: "Installing torch wheel...",
            pct: 55,
            cancellable: true,
          },
        },
        errorBanner: "Simulated recoverable IPC error",
      })
    )
  );

  assert.match(html, /Simulated recoverable IPC error/);
  assert.match(html, /Integrity: Valid/);
  assert.match(html, /Integrity: Untrusted/);
  assert.match(html, /Verification Required/);
  assert.match(html, /Verify Packages Now/);
  assert.match(html, /Installing torch wheel\.\.\./);
  assert.match(html, />Cancel</);
  assert.match(html, /Mapping Unverified/);
  assert.match(html, /exact reference pins are unverified/);
  assert.match(html, /DLL load failed/);
  assert.match(html, /Feature Groups \(4\)/);
  assert.match(html, /Feature Modules \(11\)/);
});

test("FixScreen highlights only explicit selection and shows managed environment health", () => {
  const html = renderToStaticMarkup(
    React.createElement(FixScreen, {
      snapshot: null,
      cepPanels: [],
      activePythonPath: null,
      pythonDiscovery: {
        selected_executable: null,
        selected_interpreter_valid: null,
        selected_interpreter_error: null,
        interpreters: [makeSampleInterpreter()],
        rejected_candidates: [],
      },
      pythonEnvironments: [makeSampleEnv()],
      pythonPackagesOverview: makeSampleOverview(),
      rowJobs: {},
      batchResult: null,
      onSelectPython: () => {},
      onResetPythonDefault: () => {},
      onOpenPythonRuntimes: () => {},
      onVerifyPythonPackages: () => {},
      onNavigate: () => {},
      onRecheck: () => {},
      onOpenFolder: () => {},
      onRequestEnableCsxsDebug: () => {},
      onRequestQuarantineDuplicate: () => {},
      onRequestRestoreQuarantinedCep: () => {},
      onRequestRollbackCep: () => {},
      onRequestApplyBatchRemediation: () => {},
      onRequestExportDesktopReport: () => {},
    })
  );

  assert.doesNotMatch(html, />Selected</);
  assert.match(html, />Use this</);
  assert.match(html, /Integrity: Valid/);
  assert.match(html, /Packages Verified/);
  assert.match(html, /SSL \(142 CAs\)/);
});

test("SettingsScreen renders selected Python interpreter and clear button without PATH mutations", () => {
  const html = renderToStaticMarkup(
    React.createElement(SettingsScreen, {
      settings: ipcMod.DEFAULT_SETTINGS,
      settingsPath: "C:\\settings.json",
      persistedOnDisk: true,
      runtimeEnv: { os: "windows", arch: "x86_64", app_version: "0.1.0", mode: "test" },
      backups: [],
      deviceIdentity: null,
      pythonDiscovery: null,
      onRefreshDeviceIdentity: () => {},
      onClearSelectedPython: () => {},
      onOpenPythonRuntimes: () => {},
      onSaveServerConfig: async () => {},
      onSyncCatalog: () => {},
      onToggleCepDebug: () => {},
      onValidateDir: async () => ({
        raw_path: "",
        normalized_path: null,
        valid: false,
        exists: false,
        writable: false,
        note: "",
      }),
      onPickDirectory: async () => null,
      onSaveSttDir: async () => {},
      onExportBackup: async () => {},
      onRestoreBackup: () => {},
      onRestoreFromFilePicker: async () => {},
      onResetSettings: () => {},
      onPreviewLoginGate: () => {},
      onNavigate: () => {},
      onOpenFolder: () => {},
    })
  );

  assert.match(html, /Selected Python Base Interpreter/);
  assert.match(html, /None Selected/);
  assert.match(html, /never modifies global PATH/);

  const selectedHtml = renderToStaticMarkup(
    React.createElement(SettingsScreen, {
      settings: {
        ...ipcMod.DEFAULT_SETTINGS,
        active_python_path: "C:\\Python312\\python.exe",
      },
      settingsPath: "C:\\settings.json",
      persistedOnDisk: true,
      runtimeEnv: { os: "windows", arch: "x86_64", app_version: "0.1.0", mode: "test" },
      backups: [],
      deviceIdentity: null,
      pythonDiscovery: {
        selected_executable: "C:\\Python312\\python.exe",
        selected_interpreter_valid: true,
        selected_interpreter_error: null,
        interpreters: [makeSampleInterpreter()],
        rejected_candidates: [],
      },
      onRefreshDeviceIdentity: () => {},
      onClearSelectedPython: () => {},
      onOpenPythonRuntimes: () => {},
      onSaveServerConfig: async () => {},
      onSyncCatalog: () => {},
      onToggleCepDebug: () => {},
      onValidateDir: async () => ({
        raw_path: "",
        normalized_path: null,
        valid: false,
        exists: false,
        writable: false,
        note: "",
      }),
      onPickDirectory: async () => null,
      onSaveSttDir: async () => {},
      onExportBackup: async () => {},
      onRestoreBackup: () => {},
      onRestoreFromFilePicker: async () => {},
      onResetSettings: () => {},
      onPreviewLoginGate: () => {},
      onNavigate: () => {},
      onOpenFolder: () => {},
    })
  );

  assert.match(selectedHtml, /Clear Selection/);
  assert.match(selectedHtml, /C:\\Python312\\python\.exe/);
});

test("AddonsScreen renders PythonRuntimesSection for runtimes filter without placeholder text and shows valid empty environment state", () => {
  const html = renderToStaticMarkup(
    React.createElement(AddonsScreen, {
      filter: "runtimes",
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
      pythonDiscovery: {
        selected_executable: "C:\\Python312\\python.exe",
        selected_interpreter_valid: true,
        selected_interpreter_error: null,
        interpreters: [makeSampleInterpreter()],
        rejected_candidates: [],
      },
      pythonEnvironments: [makeSampleEnv()],
      selectedPythonEnvId: "default-312-abcd",
      pythonPackagesOverview: makeSampleOverview(),
      lastPackageResult: null,
      loadingPythonDiscovery: false,
      loadingPythonEnvironments: false,
      loadingPythonPackages: false,
      activePythonOperationId: null,
      activeOperationEnvId: null,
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
    })
  );

  assert.doesNotMatch(html, /without fake status badges/);
  assert.match(html, /Env Healthy/);
  assert.match(html, /Packages Verified/);
  assert.match(html, /openai-whisper/);
  assert.match(html, /opencv-python/);
  assert.match(html, /Captions/);
  assert.match(html, /Background Removal/);
  assert.match(html, /Image Generation/);
  assert.match(html, /Colour Tools/);
});

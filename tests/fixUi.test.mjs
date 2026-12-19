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
let mockInTauri = true;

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
          if (!mockInTauri) throw new Error("Not in Tauri");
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

const ipc = loadTsModule(path.join(projectRoot, "src/services/ipc.ts"));
const { FixScreen } = loadTsModule(
  path.join(projectRoot, "src/screens/FixScreen.tsx")
);

function makeFeatureReadiness(overrides = {}) {
  return {
    env_id: "default",
    environment_path: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\python_envs\\default",
    environment_status: "valid",
    env_readiness: "inspection_failed",
    package_health: "partial_failure",
    requires_verification: false,
    any_mappings_verified: false,
    summary: "Managed env 'default': 1/11 feature modules imported; 0/4 group mappings verified.",
    inspection_error: null,
    modules: [
      {
        id: "whisper",
        import_name: "whisper",
        pip_name: "openai-whisper",
        display_name: "OpenAI Whisper",
        requires_64bit: true,
        readiness: "ready",
        installed: true,
        import_ok: true,
        installed_version: "20240930",
        note: null,
      },
      {
        id: "torch",
        import_name: "torch",
        pip_name: "torch",
        display_name: "PyTorch",
        requires_64bit: true,
        readiness: "version_mismatch",
        installed: true,
        import_ok: false,
        installed_version: "2.5.0",
        note: "Requires 64-bit Python runtime.",
      },
      {
        id: "cv2",
        import_name: "cv2",
        pip_name: "opencv-python",
        display_name: "OpenCV (cv2)",
        requires_64bit: true,
        readiness: "inspection_failed",
        installed: true,
        import_ok: false,
        installed_version: "4.10.0",
        note: "ImportError: DLL load failed.",
      },
      {
        id: "rembg",
        import_name: "rembg",
        pip_name: "rembg",
        display_name: "Rembg",
        requires_64bit: true,
        readiness: "missing",
        installed: false,
        import_ok: false,
        installed_version: null,
        note: null,
      },
    ],
    groups: [
      {
        id: "captions",
        label: "Captions",
        description: "Clean-room speech transcription modules.",
        package_mappings_verified: false,
        verification_note: "Clean-room package grouping; exact reference PyPI pins are unverified.",
        readiness: "mapping_unverified",
        functional: false,
        ready_module_count: 1,
        total_module_count: 4,
        module_ids: ["whisper", "torch", "moviepy", "numpy"],
      },
    ],
    ...overrides,
  };
}

function makeSnapshot(overrides = {}) {
  return {
    checks: [
      {
        id: "cep_reparse_points",
        title: "Reparse-Point CEP Folders",
        kind: "issue",
        category: "adobe-cep",
        detail: "Skipped junction folder.",
        recommended_action: "Remove directory junction manually.",
        fixable: false,
        fix_action: null,
      },
      {
        id: "cep_debug_registry",
        title: "Adobe CSXS PlayerDebugMode Registry",
        kind: "recommendation",
        category: "adobe-cep",
        detail: "No PlayerDebugMode=1 value detected.",
        recommended_action: "Enable HKCU CSXS.9-14 PlayerDebugMode.",
        fixable: true,
        fix_action: "enable_csxs_debug",
      },
      {
        id: "python_runtime",
        title: "Python 3 Runtime",
        kind: "recommendation",
        category: "python",
        detail: "No local Python 3 interpreter detected.",
        recommended_action: "Install Python 3.",
        fixable: false,
        fix_action: null,
      },
    ],
    interpreters: [],
    csxs_keys: [],
    cep_logs_dir: null,
    cep_log_count: 0,
    adobe_cep_present: true,
    issue_count: 1,
    recommendation_count: 2,
    scanned_roots: [],
    duplicate_groups: [],
    quarantined_ceps: [],
    cep_logs_inspection: {
      logs_dir: null,
      exists: false,
      is_reparse_point: false,
      total_files: 0,
      inspected_files: [],
      total_error_lines: 0,
      flex_log_note: "Unverified proprietary signatures.",
    },
    remediation_plan: {
      steps: [
        {
          step_id: "step_enable_csxs_debug",
          action: "enable_csxs_debug",
          title: "Enable HKCU CSXS.9-14 PlayerDebugMode=1",
          target: "HKCU\\Software\\Adobe\\CSXS.9..14",
          detail: "Sets PlayerDebugMode=1",
          requires_manual_selection: false,
        },
      ],
      auto_fixable_count: 1,
      manual_choice_count: 0,
      summary: "1 automated step.",
    },
    python_feature_readiness: makeFeatureReadiness(),
    ...overrides,
  };
}

function makeBaseFixProps(overrides = {}) {
  return {
    snapshot: makeSnapshot(),
    cepPanels: [],
    activePythonPath: null,
    pythonDiscovery: {
      selected_executable: null,
      selected_interpreter_valid: null,
      selected_interpreter_error: null,
      interpreters: [],
      rejected_candidates: [],
    },
    pythonEnvironments: [],
    pythonPackagesOverview: null,
    rowJobs: {},
    batchResult: null,
    diagnosticsError: null,
    lastVerificationNotice: null,
    onSelectPython: () => {},
    onResetPythonDefault: () => {},
    onOpenPythonRuntimes: () => {},
    onVerifyPythonPackages: () => {},
    onRequestOpenPythonDownload: () => {},
    onNavigate: () => {},
    onRecheck: () => {},
    onOpenFolder: () => {},
    onRequestEnableCsxsDebug: () => {},
    onRequestQuarantineDuplicate: () => {},
    onRequestRestoreQuarantinedCep: () => {},
    onRequestRollbackCep: () => {},
    onRequestApplyBatchRemediation: () => {},
    onRequestExportDesktopReport: () => {},
    ...overrides,
  };
}

test("FixScreen renders Open Python Download ONLY when Python 3 is missing", () => {
  const missingHtml = renderToStaticMarkup(
    React.createElement(FixScreen, makeBaseFixProps())
  );
  assert.match(missingHtml, />Open Python Download</);

  const presentHtml = renderToStaticMarkup(
    React.createElement(
      FixScreen,
      makeBaseFixProps({
        pythonDiscovery: {
          selected_executable: "C:\\Python312\\python.exe",
          selected_interpreter_valid: true,
          selected_interpreter_error: null,
          interpreters: [
            {
              version: "3.12.10",
              major: 3,
              minor: 12,
              patch: 10,
              arch_bits: 64,
              machine: "AMD64",
              executable: "C:\\Python312\\python.exe",
              base_prefix: "C:\\Python312",
              is_venv: false,
              on_path: true,
              sources: ["path"],
              has_pip: true,
              pip_version: "25.0.1",
              has_venv: true,
              has_ensurepip: true,
              has_ssl: true,
              ssl_version: "OpenSSL 3.0",
              ssl_ca_count: 140,
              ssl_ready: true,
              is_embedded_pth: false,
              supported_python: true,
              ml_compatible: true,
              compatibility_status: "ready",
              compatibility_notes: [],
            },
          ],
          rejected_candidates: [],
        },
      })
    )
  );
  assert.doesNotMatch(presentHtml, />Open Python Download</);
});

test("FixScreen renders all Python feature readiness states, MappingUnverified, EnvironmentUnavailable, loading, and error states", () => {
  const html = renderToStaticMarkup(
    React.createElement(FixScreen, makeBaseFixProps())
  );
  assert.match(html, /Python Feature-Module Readiness/);
  assert.match(html, /Mappings Unverified/);
  assert.match(html, /MappingUnverified/);
  assert.match(html, />Ready</);
  assert.match(html, />VersionMismatch</);
  assert.match(html, />InspectionFailed</);
  assert.match(html, />Missing</);

  const envUnavailHtml = renderToStaticMarkup(
    React.createElement(
      FixScreen,
      makeBaseFixProps({
        snapshot: makeSnapshot({
          python_feature_readiness: makeFeatureReadiness({
            env_id: null,
            env_readiness: "environment_unavailable",
            modules: [
              {
                id: "whisper",
                import_name: "whisper",
                pip_name: "openai-whisper",
                display_name: "OpenAI Whisper",
                requires_64bit: true,
                readiness: "environment_unavailable",
                installed: false,
                import_ok: false,
                installed_version: null,
                note: "No valid managed Python environment.",
              },
            ],
          }),
        }),
      })
    )
  );
  assert.match(envUnavailHtml, />EnvironmentUnavailable</);

  const loadingErrHtml = renderToStaticMarkup(
    React.createElement(
      FixScreen,
      makeBaseFixProps({
        snapshot: null,
        diagnosticsError: "Diagnostics worker timed out.",
      })
    )
  );
  assert.match(loadingErrHtml, /Diagnostics error:/);
  assert.match(loadingErrHtml, /Diagnostics worker timed out/);
});

test("FixScreen displays severity, fixability, blocked reasons, and post-remediation verification status honestly", () => {
  const html = renderToStaticMarkup(
    React.createElement(
      FixScreen,
      makeBaseFixProps({
        lastVerificationNotice: {
          action: "enable_csxs_debug",
          target: "HKCU\\Software\\Adobe\\CSXS.9..14",
          verifiedResolved: false,
          detail: "Post-scan did not observe PlayerDebugMode=1.",
        },
        batchResult: {
          confirmed: true,
          pre_issue_count: 1,
          post_issue_count: 1,
          all_verified: false,
          steps: [
            {
              step_id: "s1",
              action: "enable_csxs_debug",
              target: "HKCU\\CSXS",
              status: "succeeded",
              detail: "Returned ok but post-scan unverified",
              verified_resolved: false,
            },
          ],
        },
      })
    )
  );
  assert.match(html, /Severity: High/);
  assert.match(html, /Severity: Advisory/);
  assert.match(html, /Fixable/);
  assert.match(html, /Manual \/ Blocked/);
  assert.match(html, /Blocked: automated remediation refuses Windows reparse points/);
  assert.match(html, /Not Resolved \/ Needs Review/);
  assert.match(html, /Unverified \/ Remaining Issues/);
  assert.match(html, /succeeded \(unverified after re-scan\)/);
  assert.match(html, /Save Diagnostic Report to Desktop…/);
});

test("Fix IPC wrappers and App.tsx enforce confirmation gates and post-remediation refresh", async () => {
  recordedInvokes.length = 0;
  mockInTauri = true;
  globalThis.window = globalThis.window || {};
  globalThis.window.__TAURI_INTERNALS__ = {};

  await assert.rejects(() => ipc.openPythonDownload(false), /Explicit confirmation is required/);
  await ipc.openPythonDownload(true);
  assert.equal(recordedInvokes.at(-1).cmd, "open_python_download");
  assert.deepEqual(recordedInvokes.at(-1).args, { confirmed: true });

  await ipc.exportReportToDesktop(true);
  assert.equal(recordedInvokes.at(-1).cmd, "export_report_to_desktop");
  assert.equal(recordedInvokes.at(-1).args.confirmed, true);

  const appSrc = fs.readFileSync(path.join(projectRoot, "src/App.tsx"), "utf8");
  assert.match(appSrc, /handleRequestOpenPythonDownload/);
  assert.match(appSrc, /https:\/\/www\.python\.org\/downloads\/windows\//);
  assert.match(appSrc, /setLastFixVerificationNotice/);
  assert.match(appSrc, /runSystemDiagnostics\(\)/);
});

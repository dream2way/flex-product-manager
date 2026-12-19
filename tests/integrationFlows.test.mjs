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

function createMemoryStorage() {
  const m = new Map();
  return {
    getItem: (k) => (m.has(k) ? m.get(k) : null),
    setItem: (k, v) => m.set(k, String(v)),
    removeItem: (k) => m.delete(k),
    clear: () => m.clear(),
  };
}

globalThis.window = {
  localStorage: createMemoryStorage(),
  __TAURI_INTERNALS__: {},
};

function resolveLocalModule(fromDir, specifier) {
  if (specifier === "@tauri-apps/api/core") return { stub: "tauri-core" };
  if (specifier === "@tauri-apps/api/event") return { stub: "tauri-event" };
  if (!specifier.startsWith(".")) return { nodePkg: specifier };

  const base = path.resolve(fromDir, specifier);
  for (const cand of [
    base,
    `${base}.ts`,
    `${base}.tsx`,
    `${base}.js`,
    path.join(base, "index.ts"),
    path.join(base, "index.tsx"),
  ]) {
    if (fs.existsSync(cand) && fs.statSync(cand).isFile()) {
      return { filePath: cand };
    }
  }
  throw new Error(`Cannot resolve '${specifier}' from '${fromDir}'`);
}

function createCoordinatedMockInvoke() {
  const state = {
    csxsEnabled: false,
    activePython: null,
    panelVersion: "1.0.0",
    previousVersion: null,
    receiptStatus: "verified",
    pluginUpdateAvailable: false,
    modelCorrupt: false,
    settings: {
      last_page: "home",
      cep_debug_mode: false,
      stt_models_dir: "C:\\Users\\Test\\Models",
      active_python_path: null,
      confirmed_permissions: {},
      technical_drawer_open: false,
      catalog_server_url: null,
      trusted_public_key_b64: null,
      session_token_configured: false,
    },
    backups: [],
  };

  return {
    state,
    invoke: async (cmd, args = {}) => {
      switch (cmd) {
        case "deploy_cep_product": {
          state.previousVersion = state.panelVersion;
          state.panelVersion = args.version || "1.2.0";
          state.receiptStatus = "verified";
          return {
            product_id: args.productId,
            bundle_id: "com.independent.samplepanel",
            version: state.panelVersion,
            scope: args.scope || "user",
            install_path: "C:\\Users\\Test\\AppData\\Roaming\\Adobe\\CEP\\extensions\\com.independent.samplepanel",
            receipt_status: "verified",
            rollback_created: Boolean(state.previousVersion),
            package_sha256: "a".repeat(64),
          };
        }
        case "rollback_cep_product": {
          if (state.receiptStatus !== "verified") {
            throw new Error("Refusing rollback: receipt integrity check failed");
          }
          const restored = state.previousVersion || "1.0.0";
          state.panelVersion = restored;
          state.previousVersion = null;
          return {
            product_id: args.productId,
            bundle_id: "com.independent.samplepanel",
            version: restored,
            scope: args.scope || "user",
            install_path: "C:\\Users\\Test\\AppData\\Roaming\\Adobe\\CEP\\extensions\\com.independent.samplepanel",
            receipt_status: "verified",
            rollback_created: false,
            package_sha256: "b".repeat(64),
          };
        }
        case "scan_panels":
          return {
            cep_debug_enabled: state.csxsEnabled,
            cep_debug_keys: [
              {
                version: "CSXS.11",
                registry_path: "HKCU\\Software\\Adobe\\CSXS.11",
                value: state.csxsEnabled ? "1" : "0",
                enabled: state.csxsEnabled,
              },
            ],
            roots: [],
            panels: [
              {
                target_key: "user:com.independent.samplepanel",
                bundle_id: "com.independent.samplepanel",
                name: "Clean Room Panel",
                version: state.panelVersion,
                hosts: ["AEFT"],
                scope: "user",
                folder_name: "com.independent.samplepanel",
                install_path: "C:\\Users\\Test\\AppData\\Roaming\\Adobe\\CEP\\extensions\\com.independent.samplepanel",
                is_flex: true,
                is_backup: false,
                is_reparse_point: false,
                has_manifest: true,
                receipt_status: state.receiptStatus,
                receipt_product_id: "cep-sample-panel",
                rollback_available: Boolean(state.previousVersion),
                manifest_error: null,
              },
            ],
            flex_count: 1,
            other_count: 0,
            duplicate_groups: [],
          };
        case "apply_csxs_debug_registry":
          if (!args.confirmed) throw new Error("Confirmation required");
          state.csxsEnabled = Boolean(args.enable);
          return {
            folders: [],
            consent_entries: [],
            csxs_keys: [
              {
                version: "CSXS.11",
                registry_path: "HKCU\\Software\\Adobe\\CSXS.11",
                value: state.csxsEnabled ? "1" : "0",
                enabled: state.csxsEnabled,
              },
            ],
            csxs_debug_enabled: state.csxsEnabled,
          };
        case "select_python_interpreter":
          state.activePython = args.executable;
          state.settings.active_python_path = args.executable;
          return {
            selected_path: args.executable,
            preserved_environments_count: 1,
            settings_info: {
              settings_path: "C:\\Users\\Test\\settings.json",
              persisted_on_disk: true,
              settings: { ...state.settings },
            },
          };
        case "clear_selected_python_interpreter":
          state.activePython = null;
          state.settings.active_python_path = null;
          return {
            selected_path: null,
            preserved_environments_count: 1,
            settings_info: {
              settings_path: "C:\\Users\\Test\\settings.json",
              persisted_on_disk: true,
              settings: { ...state.settings },
            },
          };
        case "save_settings":
          state.settings = { ...args.settings };
          return {
            settings_path: "C:\\Users\\Test\\settings.json",
            persisted_on_disk: true,
            settings: { ...state.settings },
          };
        case "load_settings":
          return {
            settings_path: "C:\\Users\\Test\\settings.json",
            persisted_on_disk: true,
            settings: { ...state.settings },
          };
        case "export_config_backup": {
          const entry = {
            filename: "backup-int.json",
            path: "C:\\Users\\Test\\backups\\backup-int.json",
            size_bytes: 256,
            modified_unix: 1734500100,
          };
          state.backups.push({ entry, settings: { ...state.settings } });
          return entry;
        }
        case "restore_config_backup": {
          if (!args.confirmed) throw new Error("Confirmation required");
          const match = state.backups.find((b) => b.entry.path === args.backupPath);
          if (!match) throw new Error("Backup missing");
          state.settings = { ...match.settings };
          return {
            settings_path: "C:\\Users\\Test\\settings.json",
            persisted_on_disk: true,
            settings: { ...state.settings },
          };
        }
        case "run_system_diagnostics":
          return {
            issue_count: state.activePython ? 0 : 1,
            recommendation_count: 0,
            interpreters: state.activePython
              ? [{ path: state.activePython, version: "3.12.4", arch: "64-bit", usable: true }]
              : [],
            csxs_keys: [
              {
                version: "CSXS.11",
                registry_path: "HKCU\\Software\\Adobe\\CSXS.11",
                value: state.csxsEnabled ? "1" : "0",
                enabled: state.csxsEnabled,
              },
            ],
            cep_logs_dir: null,
            cep_log_count: 0,
            adobe_cep_present: true,
            scanned_roots: [],
            checks: [
              {
                id: "python",
                title: "Python 3 Environment",
                kind: state.activePython ? "ok" : "issue",
                fixable: false,
                action_id: null,
                blocked_reason: state.activePython
                  ? null
                  : "No validated Python 3 interpreter selected.",
                detail: state.activePython || "Python 3 missing",
                path: state.activePython,
              },
            ],
            duplicate_groups: [],
            quarantined_entries: [],
            cep_logs_inspection: {
              logs_dir: null,
              exists: false,
              files: [],
              total_bytes: 0,
              truncated: false,
              error: null,
            },
            remediation_plan: {
              plan_id: "plan-1",
              steps: [],
              fixable_count: 0,
            },
            python_feature_readiness: null,
          };
        case "export_diagnostic_report":
          return {
            path: args.writeFile ? "C:\\Users\\Test\\reports\\diag.txt" : null,
            size_bytes: 64,
            content: "Diagnostic Report\nBearer [REDACTED]\nMachineGuid=hashed",
          };
        default:
          return { ok: true, cmd, args };
      }
    },
  };
}

const mockEnv = createCoordinatedMockInvoke();

function loadTsModule(filePath) {
  const normalized = path.resolve(filePath);
  if (moduleCache.has(normalized)) return moduleCache.get(normalized).exports;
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
      return { invoke: mockEnv.invoke };
    }
    if (resolved.stub === "tauri-event") {
      return { listen: async () => () => {} };
    }
    if (resolved.nodePkg) return require(resolved.nodePkg);
    return loadTsModule(resolved.filePath);
  };
  const compiled = vm.runInThisContext(
    `(function(exports, require, module, __filename, __dirname) {\n${outputText}\n})`,
    { filename: normalized }
  );
  compiled(mod.exports, customRequire, mod, normalized, dir);
  return mod.exports;
}

const ipc = loadTsModule(path.join(projectRoot, "src/services/ipc.ts"));
const shellUi = loadTsModule(path.join(projectRoot, "src/utils/shellUi.ts"));
const { PanelsScreen } = loadTsModule(path.join(projectRoot, "src/screens/PanelsScreen.tsx"));
const { PermissionsScreen } = loadTsModule(path.join(projectRoot, "src/screens/PermissionsScreen.tsx"));
const { FixScreen } = loadTsModule(path.join(projectRoot, "src/screens/FixScreen.tsx"));
const { SettingsScreen } = loadTsModule(path.join(projectRoot, "src/screens/SettingsScreen.tsx"));

test("Workflow 1 & 9: CEP deploy -> Panels discovery -> tampered receipt blocks rollback -> valid receipt rollback restores v1", async () => {
  const deployed = await ipc.deployCepProduct({
    productId: "cep-sample-panel",
    version: "1.2.0",
    localZipPath: "C:\\Temp\\panel-1.2.0.zip",
    scope: "user",
    allowSharedScope: false,
    confirmed: true,
  });
  assert.equal(deployed.version, "1.2.0");
  assert.equal(deployed.rollback_created, true);

  let panels = await ipc.scanPanels();
  assert.equal(panels.panels[0].version, "1.2.0");
  assert.equal(panels.panels[0].rollback_available, true);

  // Tampered receipt refuses rollback both in backend contract and PanelsScreen UI
  mockEnv.state.receiptStatus = "tampered";
  const tamperedHtml = renderToStaticMarkup(
    React.createElement(PanelsScreen, {
      scanResult: await ipc.scanPanels(),
      filter: "flex",
      detailsPanel: null,
      rowJobs: {},
      panelsError: null,
      debugBusy: false,
      onFilterChange: () => {},
      onRefresh: () => {},
      onSelectDetails: () => {},
      onRequestUninstall: () => {},
      onRequestRollback: () => {},
      onRequestToggleCsxsDebug: () => {},
    })
  );
  assert.doesNotMatch(tamperedHtml, /Rollback…/);
  await assert.rejects(() =>
    ipc.rollbackCepProduct({
      productId: "cep-sample-panel",
      installDirName: "com.independent.samplepanel",
      scope: "user",
      allowSharedScope: false,
      confirmed: true,
    })
  );

  // Restoring valid receipt enables rollback and restores v1.0.0
  mockEnv.state.receiptStatus = "verified";
  const rb = await ipc.rollbackCepProduct({
    productId: "cep-sample-panel",
    installDirName: "com.independent.samplepanel",
    scope: "user",
    allowSharedScope: false,
    confirmed: true,
  });
  assert.equal(rb.version, "1.0.0");
  panels = await ipc.scanPanels();
  assert.equal(panels.panels[0].version, "1.0.0");
});

test("Workflow 2, 3, 4 & 10: Python change syncs Fix/Settings, CSXS toggle syncs Panels/Permissions, Add-ons badge tracks real state", async () => {
  // CSXS toggle synchronizes Permissions and Panels screens
  const permSnap = await ipc.applyCsxsDebugRegistry(true, true);
  const panelsAfterDebug = await ipc.scanPanels();
  const csxsUi = shellUi.classifyCsxsRegistryState(permSnap);
  assert.equal(csxsUi.enabled, true);
  assert.equal(panelsAfterDebug.cep_debug_enabled, true);

  const permHtml = renderToStaticMarkup(
    React.createElement(PermissionsScreen, {
      snapshot: permSnap,
      confirmedPermissions: {},
      rowJobs: {},
      onRefresh: () => {},
      onRequestToggleCsxsRegistry: () => {},
      onRequestSharedFolderAcl: () => {},
      onRequestOpenPrivacySettings: () => {},
      onConfirmToolPermission: async () => {},
    })
  );
  assert.match(permHtml, /Enabled \(1\/1\)/);

  // Python missing -> Fix shows issue + Open Python Download, then selecting interpreter clears it and updates Settings
  const diagBefore = await ipc.runSystemDiagnostics();
  assert.equal(diagBefore.issue_count, 1);
  const fixBeforeHtml = renderToStaticMarkup(
    React.createElement(FixScreen, {
      snapshot: diagBefore,
      cepPanels: panelsAfterDebug.panels,
      activePythonPath: null,
      pythonDiscovery: {
        interpreters: [],
        selected_path: null,
        selected_valid: false,
        selection_warning: null,
        launcher_detected: false,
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
    })
  );
  assert.match(fixBeforeHtml, /Open Python Download/);

  const sel = await ipc.selectPythonInterpreter("C:\\Python312\\python.exe");
  assert.equal(sel.selected_path, "C:\\Python312\\python.exe");
  const diagAfter = await ipc.runSystemDiagnostics();
  assert.equal(diagAfter.issue_count, 0);

  const settingsHtml = renderToStaticMarkup(
    React.createElement(SettingsScreen, {
      settings: sel.settings_info.settings,
      settingsPath: sel.settings_info.settings_path,
      persistedOnDisk: true,
      runtimeEnv: { os: "windows", arch: "x86_64", app_version: "0.1.0", mode: "tauri-desktop" },
      backups: [],
      deviceIdentity: null,
      pythonDiscovery: null,
      onRefreshDeviceIdentity: () => {},
      onClearSelectedPython: () => {},
      onOpenPythonRuntimes: () => {},
      onSaveServerConfig: async () => {},
      onSyncCatalog: () => {},
      onToggleCepDebug: () => {},
      onValidateDir: async (p) => ({ path: p, valid: true, exists: true, writable: true, error: null }),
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
  assert.match(settingsHtml, /C:\\Python312\\python\.exe/);

  // Badges remain 0 when installed assets are healthy and jump only on genuine update/corruption
  const cleanBadges = shellUi.computeShellBadges(
    { products: [] },
    diagAfter,
    permSnap,
    { modelScanReport: { models: [], interrupted_staging_dirs: [], orphaned_install_dirs: [] } }
  );
  assert.equal(cleanBadges.addons, 0);
  assert.equal(cleanBadges.settings, 0);

  const dirtyBadges = shellUi.computeShellBadges(
    { products: [] },
    diagAfter,
    permSnap,
    { modelScanReport: { models: [{ model_id: "m1", install_state: "corrupt", interrupted_staging_present: false }], interrupted_staging_dirs: [], orphaned_install_dirs: [] } }
  );
  assert.equal(dirtyBadges.addons, 1);
  assert.equal(dirtyBadges.settings, 0);
});

test("Workflow 5, 6, 7 & Regression: Backup/restore persistence, monotonic cancellation cleanup, redacted report, and modal cancel", async () => {
  const saved = await ipc.savePersistedSettings({
    ...mockEnv.state.settings,
    stt_models_dir: "D:\\CustomModels",
    technical_drawer_open: true,
  });
  assert.equal(saved.settings.stt_models_dir, "D:\\CustomModels");

  const backup = await ipc.exportConfigBackup();
  await ipc.savePersistedSettings({
    ...mockEnv.state.settings,
    stt_models_dir: "C:\\Different",
  });
  const restored = await ipc.restoreConfigBackup(backup.path, true);
  assert.equal(restored.settings.stt_models_dir, "D:\\CustomModels");

  // Progress starts, stays monotonic, and clears completely on cancellation/done
  let job = shellUi.applyMonotonicBusyJob(null, {
    job_id: "op-1",
    target_id: "mod-1",
    stage: "Staging",
    pct: 35,
    got_bytes: 100,
    total_bytes: 400,
    done: false,
  });
  job = shellUi.applyMonotonicBusyJob(job, {
    job_id: "op-1",
    target_id: "mod-1",
    stage: "Cancelling",
    pct: 10,
    got_bytes: null,
    total_bytes: null,
    done: false,
  });
  assert.equal(job.pct, 35);
  job = shellUi.applyMonotonicBusyJob(job, {
    job_id: "op-1",
    target_id: "mod-1",
    stage: "Cancelled",
    pct: 100,
    got_bytes: null,
    total_bytes: null,
    done: true,
  });
  assert.equal(job, null);

  // Report and logs preserve redaction
  const report = await ipc.exportDiagnosticReport(false);
  assert.doesNotMatch(report.content, /secret/i);
  const logs = shellUi.appendLogEntry([], "info", "Cancelled op-1 with token=secret_xyz", "11:00:00");
  assert.match(logs[0].message, /token=\[REDACTED\]/);

  // Regression guard: verify App.tsx wires modal onCancel for cancelling local CEP .zip deployment
  const appSource = fs.readFileSync(path.join(projectRoot, "src/App.tsx"), "utf8");
  assert.match(appSource, /onCancel:\s*\(\)\s*=>\s*\{\s*deployingLocalZipRef\.current\s*=\s*false;\s*setDeployingLocalZip\(false\);\s*\}/);
});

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
    if (resolved.stub === "tauri-core") return { invoke: async () => ({}) };
    if (resolved.stub === "tauri-event") return { listen: async () => () => {} };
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

const shellUi = loadTsModule(path.join(projectRoot, "src/utils/shellUi.ts"));
const { Sidebar } = loadTsModule(
  path.join(projectRoot, "src/components/Sidebar.tsx")
);
const { StatusBar } = loadTsModule(
  path.join(projectRoot, "src/components/StatusBar.tsx")
);
const { LogDrawer } = loadTsModule(
  path.join(projectRoot, "src/components/LogDrawer.tsx")
);

test("Sidebar renders all 7 destinations, active state, and omits zero/absent Settings & Add-ons badges", () => {
  const html = renderToStaticMarkup(
    React.createElement(Sidebar, {
      activePage: "permissions",
      appVersion: "0.1.0",
      runtimeMode: "tauri-desktop",
      onNavigate: () => {},
      onOpenSettings: () => {},
      badges: {
        home: 1,
        addons: 0,
        fix: 2,
        permissions: 1,
        settings: 0,
      },
    })
  );

  for (const label of [
    "Home",
    "Panels",
    "Add-ons",
    "Fix",
    "Permissions",
    "Settings",
    "Help",
  ]) {
    assert.ok(html.includes(label), `Missing sidebar label: ${label}`);
  }
  assert.match(html, /aria-current="page" class="nav-item active"[^>]*>[\s\S]*?Permissions/);
  assert.equal((html.match(/class="nav-badge/g) || []).length, 3);
  assert.match(html, /v0\.1\.0 · tauri-desktop/);
  assert.match(html, /Local mode/);
});

test("computeShellBadges derives Add-ons badge from real updates/issues only and keeps settings at 0", () => {
  const cleanBadges = shellUi.computeShellBadges(
    { products: [{ id: "p1", installed: true, update_available: false }] },
    { issue_count: 0 },
    { folders: [{ exists: true, writable: true, requires_elevation: false }] },
    {
      nativePlugins: {
        catalog_entries: [
          {
            plugin_id: "np1",
            installed: true,
            update_available: false,
            install_state: "installed_verified",
          },
          {
            plugin_id: "np2",
            installed: false,
            update_available: false,
            install_state: "not_installed",
          },
        ],
      },
      companionApps: {
        apps: [
          {
            app_id: "ca1",
            installed: true,
            update_available: false,
            install_state: "installed_verified",
          },
        ],
      },
      helperBinaries: {
        helpers: [
          {
            helper_id: "hb1",
            installed: true,
            update_available: false,
            install_state: "installed_verified",
          },
        ],
      },
      modelScanReport: {
        models: [{ model_id: "m1", install_state: "installed_verified", interrupted_staging_present: false }],
        interrupted_staging_dirs: [],
        orphaned_install_dirs: [],
      },
      pythonEnvironments: [
        { env_id: "e1", environment_healthy: true, can_repair: false, environment_status: "valid" },
      ],
      pythonPackagesOverview: {
        modules: [{ id: "whisper", state: "installed" }],
        failed_modules: [],
      },
    }
  );
  assert.deepEqual(cleanBadges, {
    home: 0,
    addons: 0,
    fix: 0,
    permissions: 0,
    settings: 0,
  });

  const actionableBadges = shellUi.computeShellBadges(
    { products: [{ id: "p1", installed: true, update_available: true }] },
    { issue_count: 3 },
    { folders: [{ exists: true, writable: false, requires_elevation: true }] },
    {
      nativePlugins: {
        catalog_entries: [
          { plugin_id: "np1", installed: true, update_available: true, install_state: "installed_verified" },
        ],
      },
      companionApps: {
        apps: [
          { app_id: "ca1", installed: true, update_available: false, install_state: "installed_invalid_binary" },
        ],
      },
      helperBinaries: {
        helpers: [
          { helper_id: "hb1", installed: true, update_available: false, install_state: "probe_timed_out" },
        ],
      },
      modelScanReport: {
        models: [{ model_id: "m1", install_state: "corrupt", interrupted_staging_present: false }],
        interrupted_staging_dirs: ["staging-1"],
        orphaned_install_dirs: [],
      },
      pythonEnvironments: [
        { env_id: "e1", environment_healthy: false, can_repair: true, environment_status: "damaged" },
      ],
      pythonPackagesOverview: {
        modules: [{ id: "torch", state: "import_failed" }],
        failed_modules: [],
      },
    }
  );
  assert.deepEqual(actionableBadges, {
    home: 1,
    addons: 7,
    fix: 3,
    permissions: 1,
    settings: 0,
  });
});

test("applyMonotonicBusyJob prevents backwards percentage jumps and clears cleanly when done", () => {
  const j1 = shellUi.applyMonotonicBusyJob(null, {
    job_id: "job-1",
    target_id: "m1",
    stage: "Downloading model",
    pct: 42,
    got_bytes: 1024,
    total_bytes: 2048,
    done: false,
  });
  assert.equal(j1.pct, 42);

  // Backwards percentage for same job is ignored
  const j2 = shellUi.applyMonotonicBusyJob(j1, {
    job_id: "job-1",
    target_id: "m1",
    stage: "Verifying checksum",
    pct: 15,
    got_bytes: null,
    total_bytes: null,
    done: false,
  });
  assert.equal(j2.pct, 42);
  assert.equal(j2.stage, "Verifying checksum");

  // New job resets progress percentage cleanly
  const j3 = shellUi.applyMonotonicBusyJob(j2, {
    job_id: "job-2",
    target_id: null,
    stage: "Scanning",
    pct: 10,
    got_bytes: null,
    total_bytes: null,
    done: false,
  });
  assert.equal(j3.id, "job-2");
  assert.equal(j3.pct, 10);

  // Completion clears active job
  const jDone = shellUi.applyMonotonicBusyJob(j3, {
    job_id: "job-2",
    target_id: null,
    stage: "Done",
    pct: 100,
    got_bytes: null,
    total_bytes: null,
    done: true,
  });
  assert.equal(jDone, null);
});

test("StatusBar renders idle and busy states cleanly without stale progress", () => {
  const idleHtml = renderToStaticMarkup(
    React.createElement(StatusBar, {
      activeJob: null,
      drawerOpen: false,
      onToggleDrawer: () => {},
      runtimeModeLabel: "tauri-desktop",
    })
  );
  assert.match(idleHtml, /Ready · tauri-desktop/);
  assert.match(idleHtml, /Technical details/);
  assert.equal(idleHtml.includes('class="sprog"'), false);

  const busyHtml = renderToStaticMarkup(
    React.createElement(StatusBar, {
      activeJob: {
        id: "job-9",
        stage: "Downloading archive",
        pct: 60,
        gotBytes: 2048,
        totalBytes: 4096,
      },
      drawerOpen: true,
      onToggleDrawer: () => {},
      runtimeModeLabel: "tauri-desktop",
    })
  );
  assert.match(busyHtml, /Downloading archive/);
  assert.match(busyHtml, /2\.0 KB \/ 4\.0 KB · 60%/);
  assert.match(busyHtml, /Hide technical details/);
});

test("LogDrawer enforces 400-line cap, redacts secret-like patterns, and handles open/close/copy states", () => {
  let entries = [];
  for (let i = 1; i <= 405; i += 1) {
    entries = shellUi.appendLogEntry(entries, "info", `Line ${i}`, "10:00:00", `id-${i}`);
  }
  assert.equal(entries.length, 400);
  assert.equal(entries[0].message, "Line 6");
  assert.equal(entries[399].message, "Line 405");

  const sensitive = shellUi.appendLogEntry(
    [],
    "warn",
    "Authorization: Bearer super_secret_token_123456 key=FLEX-ABCD-EFGH-IJKL token=abc123xyz",
    "10:00:01"
  );
  assert.doesNotMatch(sensitive[0].message, /super_secret_token_123456/);
  assert.doesNotMatch(sensitive[0].message, /EFGH-IJKL/);
  assert.doesNotMatch(sensitive[0].message, /abc123xyz/);
  assert.match(sensitive[0].message, /Bearer \[REDACTED\]/);
  assert.match(sensitive[0].message, /FLEX-ABCD-\[REDACTED\]/);

  const copiedText = shellUi.formatLogsForClipboard(sensitive);
  assert.match(copiedText, /\[10:00:01\] \[WARN\]/);
  assert.doesNotMatch(copiedText, /super_secret_token_123456/);

  const closedHtml = renderToStaticMarkup(
    React.createElement(LogDrawer, {
      open: false,
      logs: sensitive,
      onCopy: () => {},
      onClear: () => {},
      onHide: () => {},
    })
  );
  assert.equal(closedHtml, "");

  const openHtml = renderToStaticMarkup(
    React.createElement(LogDrawer, {
      open: true,
      logs: sensitive,
      onCopy: () => {},
      onClear: () => {},
      onHide: () => {},
    })
  );
  assert.match(openHtml, /Technical details/);
  assert.match(openHtml, /\(1 entries\)/);
  assert.match(openHtml, /Copy log/);
  assert.match(openHtml, /Clear/);
  assert.match(openHtml, /Hide/);
  assert.doesNotMatch(openHtml, /super_secret_token_123456/);
});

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
const { PanelsScreen } = loadTsModule(
  path.join(projectRoot, "src/screens/PanelsScreen.tsx")
);

function makeSamplePanelsScan(overrides = {}) {
  return {
    cep_debug_enabled: true,
    cep_debug_keys: [
      {
        version: "11",
        registry_path: "HKCU\\Software\\Adobe\\CSXS.11",
        value: "1",
        enabled: true,
      },
    ],
    scanned_roots: [
      {
        scope: "user",
        path: "C:\\Users\\Test\\AppData\\Roaming\\Adobe\\CEP\\extensions",
        exists: true,
        writable: true,
        is_reparse_point: false,
        entry_count: 3,
        error: null,
      },
    ],
    panels: [
      {
        target_key: "user:com.flex.managed",
        bundle_id: "com.flex.managed",
        name: "Flex Managed Panel",
        version: "2.1.0",
        hosts: ["After Effects"],
        scope: "user",
        folder_name: "com.flex.managed",
        install_path: "C:\\cep\\user\\com.flex.managed",
        is_flex: true,
        is_backup: false,
        is_reparse_point: false,
        has_manifest: true,
        has_client_index: true,
        csxs_required_runtime: "11.0",
        main_path: "./client/index.html",
        manifest_error: null,
        receipt_status: "verified",
        receipt_note: "Verified",
        receipt_product_id: "flex-managed",
        rollback_available: true,
      },
      {
        target_key: "user:com.flex.tampered",
        bundle_id: "com.flex.tampered",
        name: "Flex Tampered Panel",
        version: "1.0.0",
        hosts: ["Premiere Pro"],
        scope: "user",
        folder_name: "com.flex.tampered",
        install_path: "C:\\cep\\user\\com.flex.tampered",
        is_flex: true,
        is_backup: false,
        is_reparse_point: false,
        has_manifest: true,
        has_client_index: true,
        csxs_required_runtime: "11.0",
        main_path: "./client/index.html",
        manifest_error: null,
        receipt_status: "tampered",
        receipt_note: "Hash mismatch",
        receipt_product_id: "flex-tampered",
        rollback_available: true,
      },
      {
        target_key: "shared:com.thirdparty.ext",
        bundle_id: "com.thirdparty.ext",
        name: "Third Party Tool",
        version: "1.0.0",
        hosts: ["Photoshop"],
        scope: "shared",
        folder_name: "com.thirdparty.ext",
        install_path: "C:\\cep\\shared\\com.thirdparty.ext",
        is_flex: false,
        is_backup: false,
        is_reparse_point: false,
        has_manifest: true,
        has_client_index: true,
        csxs_required_runtime: "11.0",
        main_path: "./index.html",
        manifest_error: null,
        receipt_status: "unverified",
        receipt_note: "No .fpm_receipt.json",
        receipt_product_id: null,
        rollback_available: false,
      },
    ],
    ...overrides,
  };
}

test("PanelsScreen renders Flex vs Other makers counts, debug status (Enabled/Disabled/Unknown), and unknown scan state", () => {
  const unknownHtml = renderToStaticMarkup(
    React.createElement(PanelsScreen, {
      scanResult: null,
      onRefresh: () => {},
      onShowPanelDetail: () => {},
      onRequestRollbackPanel: () => {},
      onRequestToggleCsxsDebug: () => {},
      onRequestUninstallPanel: () => {},
    })
  );
  assert.match(unknownHtml, /CEP Debug Mode: Unknown/);
  assert.match(unknownHtml, /CEP panel discovery unavailable or pending/);

  const enabledHtml = renderToStaticMarkup(
    React.createElement(PanelsScreen, {
      scanResult: makeSamplePanelsScan(),
      onRefresh: () => {},
      onShowPanelDetail: () => {},
      onRequestRollbackPanel: () => {},
      onRequestToggleCsxsDebug: () => {},
      onRequestUninstallPanel: () => {},
    })
  );
  assert.match(enabledHtml, /Flex · 2/);
  assert.match(enabledHtml, /Other makers · 1/);
  assert.match(enabledHtml, /CEP Debug Mode: Enabled/);
  assert.match(enabledHtml, /Disable Debug Mode…/);

  const disabledHtml = renderToStaticMarkup(
    React.createElement(PanelsScreen, {
      scanResult: makeSamplePanelsScan({
        cep_debug_enabled: false,
        cep_debug_keys: [
          { version: "11", registry_path: "HKCU\\Software\\Adobe\\CSXS.11", value: "0", enabled: false },
        ],
      }),
      onRefresh: () => {},
      onShowPanelDetail: () => {},
      onRequestRollbackPanel: () => {},
      onRequestToggleCsxsDebug: () => {},
      onRequestUninstallPanel: () => {},
    })
  );
  assert.match(disabledHtml, /CEP Debug Mode: Disabled/);
  assert.match(disabledHtml, /Enable Debug Mode…/);
});

test("PanelsScreen shows inline Rollback and Uninstall only for receipt-verified managed panels, never tampered/unmanaged", () => {
  const verifiedOnlyHtml = renderToStaticMarkup(
    React.createElement(PanelsScreen, {
      scanResult: makeSamplePanelsScan({
        panels: [makeSamplePanelsScan().panels[0]],
      }),
      onRefresh: () => {},
      onShowPanelDetail: () => {},
      onRequestRollbackPanel: () => {},
      onRequestToggleCsxsDebug: () => {},
      onRequestUninstallPanel: () => {},
    })
  );
  assert.match(verifiedOnlyHtml, /Flex Managed Panel/);
  assert.match(verifiedOnlyHtml, />Rollback…</);
  assert.match(verifiedOnlyHtml, />Uninstall</);

  const tamperedOnlyHtml = renderToStaticMarkup(
    React.createElement(PanelsScreen, {
      scanResult: makeSamplePanelsScan({
        panels: [makeSamplePanelsScan().panels[1]],
      }),
      onRefresh: () => {},
      onShowPanelDetail: () => {},
      onRequestRollbackPanel: () => {},
      onRequestToggleCsxsDebug: () => {},
      onRequestUninstallPanel: () => {},
    })
  );
  assert.match(tamperedOnlyHtml, /Flex Tampered Panel/);
  assert.match(tamperedOnlyHtml, /Receipt tampered/);
  assert.doesNotMatch(tamperedOnlyHtml, />Rollback…</);
  assert.doesNotMatch(tamperedOnlyHtml, />Uninstall</);
});

test("PanelsScreen renders inline rollback progress and error callout", () => {
  const progressAndErrHtml = renderToStaticMarkup(
    React.createElement(PanelsScreen, {
      scanResult: makeSamplePanelsScan(),
      rowJobs: {
        "flex-managed": {
          id: "cep-rollback",
          targetId: "flex-managed",
          stage: "Rolling back CEP extension 'flex-managed'...",
          pct: 45,
        },
      },
      panelsError: "Refusing rollback: installation receipt verification failed.",
      onRefresh: () => {},
      onShowPanelDetail: () => {},
      onRequestRollbackPanel: () => {},
      onRequestToggleCsxsDebug: () => {},
      onRequestUninstallPanel: () => {},
    })
  );
  assert.match(progressAndErrHtml, /Rolling back CEP extension &#x27;flex-managed&#x27/);
  assert.match(progressAndErrHtml, /Panels action error:/);
  assert.match(progressAndErrHtml, /receipt verification failed/);
});

test("Panels IPC and App.tsx wiring enforce confirmation, refresh, and no speculative .disabled renames", async () => {
  recordedInvokes.length = 0;
  mockInTauri = true;
  globalThis.window = globalThis.window || {};
  globalThis.window.__TAURI_INTERNALS__ = {};

  await ipc.applyCsxsDebugRegistry(true, true);
  assert.equal(recordedInvokes.at(-1).cmd, "apply_csxs_debug_registry");
  assert.equal(recordedInvokes.at(-1).args.confirmed, true);

  await ipc.rollbackCepProduct({
    productId: "flex-managed",
    installDirName: "com.flex.managed",
    scope: "user",
    confirmed: true,
  });
  assert.equal(recordedInvokes.at(-1).cmd, "rollback_cep_product");
  assert.equal(recordedInvokes.at(-1).args.confirmed, true);

  const panelsSrc = fs.readFileSync(path.join(projectRoot, "src/screens/PanelsScreen.tsx"), "utf8");
  const appSrc = fs.readFileSync(path.join(projectRoot, "src/App.tsx"), "utf8");

  assert.doesNotMatch(panelsSrc, /\.disabled/);
  assert.match(panelsSrc, /onRequestRollbackPanel/);
  assert.match(panelsSrc, /onRequestToggleCsxsDebug/);
  assert.match(appSrc, /onRequestRollbackPanel=\{handleRequestRollbackCep\}/);
  assert.match(appSrc, /onRequestToggleCsxsDebug=\{handleRequestToggleCsxsRegistry\}/);
});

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

globalThis.window = {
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
const { HelpScreen } = loadTsModule(
  path.join(projectRoot, "src/screens/HelpScreen.tsx")
);

function makeProps(overrides = {}) {
  return {
    envInfo: {
      app_name: "Flex Product Manager",
      app_version: "0.1.0",
      mode: "tauri-desktop",
      os: "windows",
      arch: "x86_64",
      windows_product_name: "Windows 11 Pro",
      windows_display_version: "24H2",
      windows_build: "26100",
      config_dir: "C:\\Users\\Test\\AppData\\Local\\flex-product-manager",
      packages_dir: "C:\\Users\\Test\\AppData\\Local\\flex-product-manager\\packages",
      cep_panel_count: 2,
      installed_package_count: 1,
      python_count: 1,
    },
    helpError: null,
    onRefreshEnv: async () => {},
    onGenerateReport: async () => null,
    onOpenFolder: () => {},
    onToast: () => {},
    ...overrides,
  };
}

test("HelpScreen displays runtime version, paths, folder shortcuts, and local-only support honesty", () => {
  const html = renderToStaticMarkup(React.createElement(HelpScreen, makeProps()));
  assert.match(html, /Flex Product Manager v0\.1\.0/);
  assert.match(html, /Windows 11 Pro/);
  assert.match(html, /2 Adobe CEP extension\(s\) · 1 local package\(s\) · 1 Python 3 interpreter\(s\)/);
  assert.match(html, /Open Config Dir/);
  assert.match(html, /Open Packages Dir/);
  assert.match(html, /Support &amp; Update Availability \(Local-Only\)/);
  assert.match(html, /Local Only/);
  assert.match(html, /Unsupported/);
  // Must not contain any invented email addresses or external URLs.
  assert.equal(/[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}/i.test(html), false);
  assert.equal(/https?:\/\//i.test(html), false);
});

test("HelpScreen handles missing envInfo and error banners safely by disabling directory opens", () => {
  const html = renderToStaticMarkup(
    React.createElement(
      HelpScreen,
      makeProps({
        envInfo: null,
        helpError: "Failed collecting diagnostic environment snapshot",
      })
    )
  );
  assert.match(html, /Help diagnostics error/);
  assert.match(html, /Failed collecting diagnostic environment snapshot/);
  assert.match(html, /Environment runtime details are unavailable or still loading\./);
  assert.match(html, /disabled=""[^>]*>Open Config Dir<\/button>/);
  assert.match(html, /disabled=""[^>]*>Open Packages Dir<\/button>/);
});

test("Help IPC commands call get_environment_info and export_diagnostic_report", async () => {
  recordedInvokes.length = 0;
  await ipc.getEnvironmentInfo();
  await ipc.exportDiagnosticReport(false);
  await ipc.exportDiagnosticReport(true);
  assert.deepEqual(
    recordedInvokes.map((x) => x.cmd),
    ["get_environment_info", "export_diagnostic_report", "export_diagnostic_report"]
  );
  assert.deepEqual(recordedInvokes[1].args, { writeFile: false });
  assert.deepEqual(recordedInvokes[2].args, { writeFile: true });
});

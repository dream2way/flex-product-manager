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
const { SettingsScreen } = loadTsModule(
  path.join(projectRoot, "src/screens/SettingsScreen.tsx")
);

function makeProps(overrides = {}) {
  return {
    settings: {
      last_page: "settings",
      cep_debug_mode: false,
      stt_models_dir: "C:\\Users\\Test\\Models",
      active_python_path: "C:\\Python312\\python.exe",
      confirmed_permissions: {},
      technical_drawer_open: false,
      catalog_server_url: null,
      trusted_public_key_b64: null,
      session_token_configured: false,
    },
    settingsPath: "C:\\Users\\Test\\AppData\\Local\\flex-product-manager\\settings.json",
    persistedOnDisk: true,
    runtimeEnv: {
      os: "windows",
      arch: "x86_64",
      app_version: "0.1.0",
      mode: "tauri-desktop",
    },
    backups: [
      {
        filename: "backup-2026.json",
        path: "C:\\Users\\Test\\AppData\\Local\\flex-product-manager\\backups\\backup-2026.json",
        size_bytes: 512,
        modified_unix: 1734500000,
      },
    ],
    deviceIdentity: {
      status: "verified",
      device_id_masked: "sha256:abc...xyz",
      device_binding_hash: "012345",
      registry_source: "HKLM\\SOFTWARE\\Microsoft\\Cryptography\\MachineGuid (read-only)",
      privacy_explanation: "Hashed in memory.",
      error: null,
    },
    pythonDiscovery: null,
    cacheDirs: [
      {
        id: "packages",
        label: "Managed Local Packages Store",
        path: "C:\\Users\\Test\\AppData\\Local\\flex-product-manager\\packages",
        exists: true,
        file_count: 3,
        total_bytes: 4096,
        truncated: false,
        sample_files: [],
        creatable: true,
      },
      {
        id: "rembg",
        label: "U2Net / Background Removal Cache",
        path: "C:\\Users\\Test\\.u2net",
        exists: false,
        file_count: 0,
        total_bytes: 0,
        truncated: false,
        sample_files: [],
        creatable: false,
      },
    ],
    settingsError: null,
    onRefreshDeviceIdentity: () => {},
    onClearSelectedPython: () => {},
    onOpenPythonRuntimes: () => {},
    onSaveServerConfig: async () => {},
    onSyncCatalog: () => {},
    onToggleCepDebug: () => {},
    onValidateDir: async (p) => ({
      path: p,
      valid: true,
      exists: true,
      writable: true,
      error: null,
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
    ...overrides,
  };
}

test("SettingsScreen renders persistence state, cache directories, and disables Open for missing paths", () => {
  const html = renderToStaticMarkup(React.createElement(SettingsScreen, makeProps()));
  assert.match(html, /Persisted/);
  assert.match(html, /saved on disk/);
  assert.match(html, /Cache &amp; Storage Directories/);
  assert.match(html, /2 paths/);
  assert.match(html, /Managed Local Packages Store/);
  assert.match(html, /Available/);
  assert.match(html, /U2Net \/ Background Removal Cache/);
  assert.match(html, /Missing/);
  assert.match(html, /disabled=""[^>]*>Open<\/button>/);
  assert.match(html, /backup-2026\.json/);
  assert.match(html, /Reset JSON/);
});

test("SettingsScreen surfaces empty cache state, error callouts, and disables Open config folder when path invalid", () => {
  const html = renderToStaticMarkup(
    React.createElement(
      SettingsScreen,
      makeProps({
        settingsPath: "loading...",
        persistedOnDisk: false,
        cacheDirs: [],
        backups: [],
        settingsError: "Failed opening cache folder: reparse point rejected",
      })
    )
  );
  assert.match(html, /Settings operation failed/);
  assert.match(html, /Failed opening cache folder: reparse point rejected/);
  assert.match(html, /defaults in memory/);
  assert.match(html, /Cache directory inventory is unavailable or has not been scanned yet\./);
  assert.match(html, /No configuration backup snapshots created yet\./);
  assert.match(html, /disabled=""[^>]*>Open config folder<\/button>/);
});

test("Settings IPC persistence, reset, backup, and safe folder opening invoke exact commands", async () => {
  recordedInvokes.length = 0;
  await ipc.loadPersistedSettings();
  await ipc.resetPersistedSettings();
  await ipc.exportConfigBackup();
  await ipc.restoreConfigBackup("C:\\Users\\Test\\backup.json", true);
  await ipc.openExistingFolder("C:\\Users\\Test\\AppData\\Local\\flex-product-manager\\packages");

  assert.deepEqual(
    recordedInvokes.map((x) => x.cmd),
    [
      "load_settings",
      "reset_settings",
      "export_config_backup",
      "restore_config_backup",
      "open_existing_folder",
    ]
  );
  assert.deepEqual(recordedInvokes[3].args, {
    backupPath: "C:\\Users\\Test\\backup.json",
    confirmed: true,
  });
  assert.deepEqual(recordedInvokes[4].args, {
    path: "C:\\Users\\Test\\AppData\\Local\\flex-product-manager\\packages",
  });
});

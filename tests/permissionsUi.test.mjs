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
const shellUi = loadTsModule(path.join(projectRoot, "src/utils/shellUi.ts"));
const { PermissionsScreen } = loadTsModule(
  path.join(projectRoot, "src/screens/PermissionsScreen.tsx")
);

function makeProps(overrides = {}) {
  return {
    snapshot: {
      folders: [
        {
          id: "user_cep",
          label: "User CEP Extensions",
          scope: "user",
          path: "C:\\Users\\Test\\AppData\\Roaming\\Adobe\\CEP\\extensions",
          exists: true,
          writable: true,
          requires_elevation: false,
          note: "Writable by current user.",
        },
        {
          id: "shared_cep",
          label: "Shared CEP Extensions",
          scope: "shared",
          path: "C:\\Program Files (x86)\\Common Files\\Adobe\\CEP\\extensions",
          exists: true,
          writable: false,
          requires_elevation: true,
          note: "Read-only; requires Administrator ACL grant.",
        },
        {
          id: "mediacore",
          label: "Adobe MediaCore Plug-ins",
          scope: "shared",
          path: "C:\\Program Files\\Adobe\\Common\\Plug-ins\\7.0\\MediaCore",
          exists: false,
          writable: false,
          requires_elevation: false,
          note: "Folder does not exist on disk.",
        },
        {
          id: "app_config",
          label: "App Config Directory",
          scope: "user",
          path: "C:\\Users\\Test\\AppData\\Local\\flex-product-manager",
          exists: true,
          writable: false,
          requires_elevation: false,
          note: "Rejected junction/reparse point.",
        },
      ],
      consent_entries: [
        {
          capability: "microphone",
          label: "Microphone",
          registry_path: "HKCU\\...\\ConsentStore\\microphone",
          state: "Allow",
          desktop_apps_allowed: "Allow",
          privacy_uri: "ms-settings:privacy-microphone",
        },
        {
          capability: "webcam",
          label: "Camera",
          registry_path: "HKCU\\...\\ConsentStore\\webcam",
          state: "Deny",
          desktop_apps_allowed: "Deny",
          privacy_uri: "ms-settings:privacy-webcam",
        },
      ],
      csxs_keys: [
        {
          version: "CSXS.11",
          registry_path: "HKCU\\Software\\Adobe\\CSXS.11",
          value: "1",
          enabled: true,
        },
        {
          version: "CSXS.12",
          registry_path: "HKCU\\Software\\Adobe\\CSXS.12",
          value: "0",
          enabled: false,
        },
      ],
      csxs_debug_enabled: true,
    },
    confirmedPermissions: { "flex-wheel": true },
    rowJobs: {},
    permissionsError: null,
    onRefresh: () => {},
    onRequestToggleCsxsRegistry: () => {},
    onRequestSharedFolderAcl: () => {},
    onRequestOpenPrivacySettings: () => {},
    onConfirmToolPermission: async () => {},
    ...overrides,
  };
}

test("PermissionsScreen classifies writable, shared UAC-required, missing, and reparse-blocked folders honestly", () => {
  const html = renderToStaticMarkup(React.createElement(PermissionsScreen, makeProps()));
  assert.match(html, /Writable/);
  assert.match(html, /Denied · UAC Required/);
  assert.match(html, /Grant ACL \(UAC\)…/);
  assert.match(html, /Unavailable/);
  assert.match(html, /Blocked \(Reparse\)/);
  assert.match(html, /1 shared Adobe folder\(s\) are read-only for current user/);
  assert.match(html, /Enabled \(1\/2\)/);
  assert.match(html, /Disable with confirmation…/);
});

test("PermissionsScreen distinguishes Unknown CSXS and uninspected state when snapshot is null or empty", () => {
  const html = renderToStaticMarkup(
    React.createElement(
      PermissionsScreen,
      makeProps({
        snapshot: null,
        permissionsError: "Registry inspection failed: access denied",
      })
    )
  );
  assert.match(html, /Permissions operation failed or was cancelled/);
  assert.match(html, /Registry inspection failed: access denied/);
  assert.match(html, /Permissions state has not been inspected yet/);
  assert.match(html, /No folder permissions inspected yet\./);
  assert.match(html, /Unknown/);
  assert.match(html, /Enable with confirmation…/);

  const disabledState = shellUi.classifyCsxsRegistryState({
    folders: [],
    consent_entries: [],
    csxs_keys: [
      {
        version: "CSXS.11",
        registry_path: "HKCU\\Software\\Adobe\\CSXS.11",
        value: "0",
        enabled: false,
      },
    ],
    csxs_debug_enabled: false,
  });
  assert.equal(disabledState.known, true);
  assert.equal(disabledState.enabled, false);
  assert.equal(disabledState.label, "Disabled");
  assert.equal(disabledState.tone, "bad");
});

test("Permissions folder classifier handles read-only non-elevation folder cleanly", () => {
  const ro = shellUi.classifyFolderPermission({
    id: "ro",
    label: "Read Only",
    scope: "user",
    path: "C:\\ReadOnly",
    exists: true,
    writable: false,
    requires_elevation: false,
    note: "",
  });
  assert.equal(ro.label, "Read-Only / Denied");
  assert.equal(ro.tone, "warn");
});

test("Permissions IPC wrappers forward confirmation flags to Rust commands", async () => {
  recordedInvokes.length = 0;
  await ipc.inspectPermissions();
  await ipc.applyCsxsDebugRegistry(true, true);
  await ipc.requestSharedFolderPermission("shared_cep", true);
  await ipc.openWindowsPrivacy("microphone", true);

  assert.deepEqual(
    recordedInvokes.map((x) => x.cmd),
    [
      "inspect_permissions",
      "apply_csxs_debug_registry",
      "request_shared_folder_permission",
      "open_windows_privacy",
    ]
  );
  assert.deepEqual(recordedInvokes[1].args, { enable: true, confirmed: true });
  assert.deepEqual(recordedInvokes[2].args, {
    targetId: "shared_cep",
    confirmed: true,
  });
  assert.deepEqual(recordedInvokes[3].args, {
    capability: "microphone",
    confirmed: true,
  });
});

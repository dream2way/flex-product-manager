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

function createMemoryStorage() {
  const map = new Map();
  return {
    getItem: (k) => (map.has(k) ? map.get(k) : null),
    setItem: (k, v) => map.set(k, String(v)),
    removeItem: (k) => map.delete(k),
    clear: () => map.clear(),
  };
}

globalThis.window = {
  localStorage: createMemoryStorage(),
};

function setTauriMode(enabled) {
  mockInTauri = enabled;
  if (enabled) {
    globalThis.window.__TAURI_INTERNALS__ = {};
  } else {
    delete globalThis.window.__TAURI_INTERNALS__;
  }
}

setTauriMode(true);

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
          if (!mockInTauri) {
            throw new Error("Not in Tauri runtime");
          }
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
const { HomeScreen } = loadTsModule(
  path.join(projectRoot, "src/screens/HomeScreen.tsx")
);

function makeBaseHomeProps(overrides = {}) {
  return {
    snapshot: {
      catalog_path: "C:\\Users\\Test\\AppData\\Roaming\\com.independent.flexproductmanager\\catalog.json",
      source: "local-json",
      remote_backend_status: "not-configured (local catalog active)",
      remote_synced_at_unix: null,
      products: [
        {
          id: "cep-sample-panel",
          initials: "SP",
          name: "Sample Studio Panel",
          description: "Sample clean-room CEP panel.",
          category: "cep-panel",
          bundle_id: "com.independent.samplepanel",
          install_dir_name: "com.independent.samplepanel",
          host: "After Effects & Premiere Pro",
          latest_version: "1.2.0",
          available: true,
          requires_license: true,
          compatibility: { os_targets: ["windows"], min_app_version: "0.1.0", adobe_hosts: ["After Effects"] },
          versions: [
            {
              version: "1.2.0",
              released_at: "2026-12-18T00:00:00Z",
              sha256: "a".repeat(64),
              size_bytes: 12345,
              changelog: "Initial",
              package_url: "https://example.invalid/panel.zip",
              package_signature_b64: null,
            },
          ],
          remote_synced: false,
          installed: true,
          installed_version: "1.0.0",
          install_path: "C:\\Users\\Test\\AppData\\Roaming\\Adobe\\CEP\\extensions\\com.independent.samplepanel",
          install_source: "cep-user",
          update_available: true,
          status_note: "Detected in Adobe CEP (user)",
        },
        {
          id: "local-workflow-pack",
          initials: "WP",
          name: "Local Workflow Pack",
          description: "Local package slot.",
          category: "local-package",
          bundle_id: "com.independent.workflowpack",
          install_dir_name: "local-workflow-pack",
          host: "Desktop Local Package",
          latest_version: "2.0.0",
          available: true,
          requires_license: false,
          compatibility: null,
          versions: [],
          remote_synced: false,
          installed: true,
          installed_version: "2.0.0",
          install_path: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\packages\\local-workflow-pack",
          install_source: "local-package",
          update_available: false,
          status_note: "Detected local package",
        },
      ],
    },
    licenseStates: {
      "cep-sample-panel": {
        product_id: "cep-sample-panel",
        lease_path: "C:\\lease.json",
        status: "active",
        valid: true,
        license_key_masked: "FLEX-****-****-3333",
        lease_id: "lease-1",
        issued_at_unix: 1700000000,
        expires_at_unix: 1893456000,
        max_devices: 2,
        active_devices: 1,
        reason: "Offline P-256 lease valid",
      },
    },
    cepPanels: [
      {
        target_key: "user:com.independent.samplepanel",
        bundle_id: "com.independent.samplepanel",
        name: "Sample Studio Panel",
        version: "1.0.0",
        hosts: ["After Effects"],
        scope: "user",
        folder_name: "com.independent.samplepanel",
        install_path: "C:\\Users\\Test\\AppData\\Roaming\\Adobe\\CEP\\extensions\\com.independent.samplepanel",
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
        receipt_product_id: "cep-sample-panel",
        rollback_available: true,
      },
    ],
    cepPanelCount: 1,
    cepDebugEnabled: true,
    settings: ipc.DEFAULT_SETTINGS,
    rowJobs: {},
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
          sources: ["py_launcher"],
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
    pythonEnvironments: [
      {
        env_id: "default",
        environment_path: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\python_envs\\default",
        environment_status: "valid",
        environment_healthy: true,
        receipt_present: true,
        base_interpreter_path: "C:\\Python312\\python.exe",
        base_python_version: "3.12.10",
        base_arch_bits: 64,
        probed_version: "3.12.10",
        probed_arch_bits: 64,
        can_repair: true,
        can_remove: true,
        issues: [],
        notes: [],
      },
    ],
    permissionsSnapshot: {
      folders: [
        {
          id: "shared_cep",
          label: "Shared Adobe CEP Extensions",
          scope: "shared",
          path: "C:\\Program Files (x86)\\Common Files\\Adobe\\CEP\\extensions",
          exists: true,
          writable: false,
          requires_elevation: true,
          note: "Read-only",
        },
      ],
      consent_entries: [],
      csxs_keys: [],
      csxs_debug_enabled: true,
    },
    modelCatalog: [
      {
        id: "whisper-tiny",
        reference_id: "tiny",
        display_name: "Whisper Tiny",
        category: "whisper",
        provider: "OpenAI",
        file_format: "py_torch_pt",
        artifact_filename: "tiny.pt",
        associated_feature_id: "captions",
        feature_relationship_verified: false,
        required_python_modules: ["whisper"],
        compatibility: {
          python_min_version: "3.9",
          python_max_version: "3.12",
          required_python_modules: ["whisper"],
          optional_python_modules: [],
          cpu_architecture: "x64_only",
          gpu_requirement: "optional",
          cuda_requirement: "optional",
          min_ram_mb: 1024,
          min_storage_bytes: 100000000,
          verified: false,
          notes: "",
        },
        expected_size_bytes: null,
        expected_sha256: null,
        source: null,
        provenance: "checksum_unavailable",
        integrity_mode: "signed_manifest_pending",
        metadata_status: "checksum_unavailable",
        metadata_verified: false,
        availability: "signed_manifest_pending",
        warnings: [],
        notes: "",
      },
    ],
    modelScanReport: {
      managed_root: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\models",
      root_exists: true,
      available_disk_bytes: 100_000_000_000,
      total_installed_bytes: 0,
      models: [
        {
          model_id: "whisper-tiny",
          category: "whisper",
          managed_root: "C:\\models",
          model_dir: "C:\\models\\whisper-tiny",
          install_state: "not_installed",
          receipt_present: false,
          receipt: null,
          local_digest_valid: false,
          trusted_provenance: false,
          metadata_verified: false,
          integrity_mode: "signed_manifest_pending",
          provenance: "checksum_unavailable",
          metadata_status: "checksum_unavailable",
          artifact_present: false,
          actual_size_bytes: null,
          actual_sha256: null,
          interrupted_staging_present: false,
          interrupted_staging_dirs: [],
          can_delete: false,
          issues: [],
          notes: [],
        },
      ],
      orphaned_install_dirs: [],
      interrupted_staging_dirs: [],
      issues: [],
    },
    deployingLocalZip: false,
    onDeployFromLocalZip: () => {},
    onNavigate: () => {},
    onRefresh: () => {},
    onSaveProduct: async () => {},
    onRemoveProduct: () => {},
    onCheckRemoteSync: async () => {},
    onActivateLicense: async () => {},
    onRefreshLease: async () => {},
    onDeactivateLicense: () => {},
    onRequestDeployCep: () => {},
    onRequestRollbackCep: () => {},
    onRequestUninstallCep: () => {},
    onToast: () => {},
    ...overrides,
  };
}

test("HomeScreen renders loading state, empty catalog, version comparison badges, and Deploy from local .zip...", () => {
  const loadingHtml = renderToStaticMarkup(
    React.createElement(HomeScreen, makeBaseHomeProps({ snapshot: null }))
  );
  assert.match(loadingHtml, /Loading local catalog and system detection/);

  const emptyHtml = renderToStaticMarkup(
    React.createElement(
      HomeScreen,
      makeBaseHomeProps({
        snapshot: {
          catalog_path: "C:\\catalog.json",
          source: "local-json",
          remote_backend_status: "not-configured",
          remote_synced_at_unix: null,
          products: [],
        },
      })
    )
  );
  assert.match(emptyHtml, /No products in catalog\.json/);
  assert.match(emptyHtml, /Deploy from local \.zip\.\.\./);

  const loadedHtml = renderToStaticMarkup(
    React.createElement(HomeScreen, makeBaseHomeProps())
  );
  assert.match(loadedHtml, /1 catalog item\(s\) behind target version/);
  assert.match(loadedHtml, /v1\.0\.0 → v1\.2\.0/);
  assert.match(loadedHtml, /Installed v2\.0\.0/);
  assert.match(loadedHtml, /Update v1\.2\.0/);
  assert.match(loadedHtml, /Rollback/);
  assert.match(loadedHtml, /Uninstall/);
  assert.match(loadedHtml, /\.flexbundle.*unsupported/i);
});

test("HomeScreen renders aligned 3 summary tiles with real backend states and unavailable fallbacks", () => {
  const liveHtml = renderToStaticMarkup(
    React.createElement(HomeScreen, makeBaseHomeProps())
  );
  assert.match(liveHtml, /<b>Python Runtime<\/b>/);
  assert.match(liveHtml, /Python 3\.12\.10, 64-bit/);
  assert.match(liveHtml, /1\/1 healthy venv\(s\)/);
  assert.match(liveHtml, /Inspect Python &amp; Fix/);

  assert.match(liveHtml, /<b>Permissions<\/b>/);
  assert.match(liveHtml, /1 shared folder\(s\) require UAC/);
  assert.match(liveHtml, /CSXS Debug: On/);
  assert.match(liveHtml, /Review Permissions/);

  assert.match(liveHtml, /<b>Local AI Models<\/b>/);
  assert.match(liveHtml, /0\/1 installed locally \(0 verified provenance\)/);
  assert.match(liveHtml, /Remote downloads blocked \(signed manifests pending\)/);
  assert.match(liveHtml, /Manage Local Models/);

  const unavailHtml = renderToStaticMarkup(
    React.createElement(
      HomeScreen,
      makeBaseHomeProps({
        pythonDiscovery: null,
        pythonEnvironments: [],
        permissionsSnapshot: null,
        modelScanReport: null,
      })
    )
  );
  assert.match(unavailHtml, /Python interpreter &amp; managed runtime discovery unavailable or pending/);
  assert.match(unavailHtml, /Permissions inspection unavailable or pending/);
  assert.match(unavailHtml, /Local AI model scan unavailable or pending/);
});

test("HomeScreen prevents duplicate local zip deployment while cep-deploy job or deployingLocalZip is active", () => {
  const busyHtml = renderToStaticMarkup(
    React.createElement(
      HomeScreen,
      makeBaseHomeProps({
        deployingLocalZip: true,
        rowJobs: {
          "cep-sample-panel": {
            id: "cep-deploy",
            targetId: "cep-sample-panel",
            stage: "Deploying CSXS/manifest.xml...",
            pct: 75,
          },
        },
      })
    )
  );
  assert.match(busyHtml, /Deploying local \.zip\.\.\./);
  assert.match(busyHtml, /Deploying CSXS\/manifest\.xml/);
  assert.match(busyHtml, /disabled=""/);
});

test("Home IPC wrappers cover local catalog CRUD, fail-closed remote sync, and localZipPath deploy", async () => {
  recordedInvokes.length = 0;

  // Browser preview CRUD works cleanly in localStorage
  setTauriMode(false);
  globalThis.window.localStorage.clear();
  const initial = await ipc.getCatalogSnapshot();
  assert.equal(initial.products.length, 2);

  const added = await ipc.upsertCatalogProduct({
    id: "custom-home-panel",
    initials: "CH",
    name: "Custom Home Panel",
    description: "Added in test",
    category: "cep-panel",
    bundle_id: "com.independent.customhome",
    install_dir_name: "com.independent.customhome",
    host: "After Effects",
    latest_version: "1.1.0",
  });
  assert.equal(added.products.length, 3);

  const edited = await ipc.upsertCatalogProduct({
    id: "custom-home-panel",
    initials: "CH",
    name: "Custom Home Panel Edited",
    description: "Edited",
    category: "cep-panel",
    bundle_id: "com.independent.customhome",
    install_dir_name: "com.independent.customhome",
    host: "Premiere Pro",
    latest_version: "1.2.0",
  });
  assert.equal(
    edited.products.find((p) => p.id === "custom-home-panel").name,
    "Custom Home Panel Edited"
  );

  const removed = await ipc.removeCatalogProduct("custom-home-panel");
  assert.equal(removed.products.length, 2);

  await assert.rejects(
    () => ipc.syncRemoteCatalog(),
    /Remote catalog sync requires/
  );
  await assert.rejects(
    () => ipc.deployCepProduct({ productId: "cep-sample-panel", localZipPath: "C:\\a.zip", confirmed: true }),
    /desktop Tauri runtime/
  );

  // Tauri mode sends exact localZipPath & confirmation flags
  setTauriMode(true);
  await ipc.deployCepProduct({
    productId: "cep-sample-panel",
    version: "1.2.0",
    localZipPath: "C:\\packages\\sample.fpmpkg.zip",
    scope: "user",
    allowSharedScope: false,
    confirmed: true,
  });
  assert.equal(recordedInvokes.at(-1).cmd, "deploy_cep_product");
  assert.equal(
    recordedInvokes.at(-1).args.localZipPath,
    "C:\\packages\\sample.fpmpkg.zip"
  );
  assert.equal(recordedInvokes.at(-1).args.confirmed, true);
});

test("App.tsx wires Home local zip picker, confirmation, tile deep-links, and post-deploy refresh", () => {
  const homeSrc = fs.readFileSync(path.join(projectRoot, "src/screens/HomeScreen.tsx"), "utf8");
  const appSrc = fs.readFileSync(path.join(projectRoot, "src/App.tsx"), "utf8");

  assert.match(homeSrc, /onDeployFromLocalZip/);
  assert.match(homeSrc, /onNavigate\("fix"\)/);
  assert.match(homeSrc, /onNavigate\("permissions"\)/);
  assert.match(homeSrc, /onNavigate\("addons", "models"\)/);

  assert.match(appSrc, /handleDeployFromLocalZip/);
  assert.match(appSrc, /pickZipFile\(\)/);
  assert.match(appSrc, /validatePackageZip\(picked\)/);
  assert.match(appSrc, /val\.manifest\.kind !== "cep-panel"/);
  assert.match(appSrc, /Destructive Replacement/);
  assert.match(appSrc, /refreshHomeAndPanels\(\)/);
  assert.match(appSrc, /deployingLocalZipRef\.current/);
});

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

const ipc = loadTsModule(path.join(projectRoot, "src/services/ipc.ts"));
const m6Ui = loadTsModule(path.join(projectRoot, "src/utils/milestone6Ui.ts"));
const { NativePluginsSection } = loadTsModule(
  path.join(projectRoot, "src/components/Milestone6DiscoverySections.tsx")
);

function buildSyntheticPluginsReport(overrides = {}) {
  return {
    schema_version: 1,
    target_dir: "C:\\Program Files\\Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
    directory_exists: true,
    target_writable: true,
    entries_examined: 4,
    truncated: false,
    skipped_reparse_entries: 0,
    acquisition_policy: {
      availability: "download_unavailable",
      production_downloads_enabled: false,
      trusted_manifest_public_key_configured: false,
      approved_release_hosts_configured: false,
      authenticode_verification_enforced: false,
      reason:
        "Production release manifests, approved HTTPS hosts, and trusted ECDSA P-256 verification public key are not configured.",
    },
    catalog_entries: [
      {
        plugin_id: "flex-preview",
        display_name: "Flex Preview",
        aex_filename: "FlexPreview.aex",
        install_kind: "single",
        requires_license_key: false,
        install_state: "installed_verified",
        installed: true,
        install_path:
          "C:\\Program Files\\Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins\\FlexPreview.aex",
        detected_version: "1.4.0.0",
        installed_version: "1.4.0",
        latest_verified_version: "1.5.0",
        update_available: true,
        rollback_available: true,
        blocked_reason: null,
        install_allowed: false,
        update_allowed: true,
        remove_allowed: true,
        size_bytes: 204800,
        sha256: "a".repeat(64),
        authenticity_status: "trusted_signed_provenance",
        publisher_authenticity_verified: false,
        receipt: null,
        availability: "verified_source_ready",
        provenance: "verified_trusted",
        diagnostic_note: "Verified against signed FPM-MANIFEST-V1 receipt.",
      },
      {
        plugin_id: "flex-glow",
        display_name: "Flex Glow",
        aex_filename: "FlexGlow.aex",
        install_kind: "single",
        requires_license_key: false,
        install_state: "installed_unverified",
        installed: true,
        install_path:
          "C:\\Program Files\\Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins\\FlexGlow.aex",
        detected_version: "1.1.0",
        installed_version: "1.1.0",
        latest_verified_version: null,
        update_available: false,
        rollback_available: false,
        blocked_reason: "Signed manifests pending.",
        install_allowed: false,
        update_allowed: false,
        remove_allowed: false,
        size_bytes: 102400,
        sha256: "b".repeat(64),
        authenticity_status: "unverified_local_hash_only",
        publisher_authenticity_verified: false,
        receipt: null,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "User-placed unreceipted .aex.",
      },
      {
        plugin_id: "flex-grid",
        display_name: "Flex Grid",
        aex_filename: "FlexGrid.aex",
        install_kind: "single",
        requires_license_key: false,
        install_state: "not_installed",
        installed: false,
        install_path: null,
        detected_version: null,
        installed_version: null,
        latest_verified_version: null,
        update_available: false,
        rollback_available: false,
        blocked_reason: "Signed manifests pending.",
        install_allowed: false,
        update_allowed: false,
        remove_allowed: false,
        size_bytes: null,
        sha256: null,
        authenticity_status: null,
        publisher_authenticity_verified: false,
        receipt: null,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "Not installed in MediaCore.",
      },
      {
        plugin_id: "flex-masker",
        display_name: "Flex Masker",
        aex_filename: "FlexMasker.aex",
        install_kind: "single",
        requires_license_key: false,
        install_state: "not_installed",
        installed: false,
        install_path: null,
        detected_version: null,
        installed_version: null,
        latest_verified_version: "1.2.0",
        update_available: false,
        rollback_available: false,
        blocked_reason: null,
        install_allowed: true,
        update_allowed: false,
        remove_allowed: false,
        size_bytes: null,
        sha256: null,
        authenticity_status: null,
        publisher_authenticity_verified: false,
        receipt: null,
        availability: "verified_source_ready",
        provenance: "unresolved",
        diagnostic_note: "Ready for test install.",
      },
    ],
    detected_artifacts: [],
    unmanaged_aex_artifacts: [],
    scan_warnings: [],
    ...overrides,
  };
}

test("nativePluginStateBadge maps installed_verified and management UI renders statuses, actions, and writability", () => {
  const verifiedBadge = m6Ui.nativePluginStateBadge("installed_verified");
  assert.equal(verifiedBadge.label, "Installed – Verified");
  assert.equal(verifiedBadge.tone, "ok");

  const report = buildSyntheticPluginsReport();
  const html = renderToStaticMarkup(
    React.createElement(NativePluginsSection, {
      state: { report, loading: false, error: null },
      onRefresh: async () => {},
      activePluginOperations: {},
      lastPluginOutcomes: {
        "flex-preview": {
          operationId: "plug-1",
          pluginId: "flex-preview",
          action: "install",
          status: "completed",
          message: "Installed Flex Preview v1.4.0 into MediaCore Flex Plugins.",
        },
      },
      onInstallPlugin: async () => {},
      onUpdatePlugin: async () => {},
      onRequestRollbackPlugin: () => {},
      onRequestRemovePlugin: () => {},
      onCancelPluginOperation: async () => {},
      onCleanupStaging: async () => {},
    })
  );

  assert.match(html, /Installed – Verified/);
  assert.match(html, /Installed – Unverified/);
  assert.match(html, /Installed: v1\.4\.0/);
  assert.match(html, /Latest verified: v1\.5\.0/);
  assert.match(html, /Update Available/);
  assert.match(html, /Blocked/);
  assert.match(html, /Downloads Blocked:/);
  assert.match(html, /Writable/);
  assert.match(html, /Clean Staging/);
  assert.match(html, /aria-label="Update Flex Preview"/);
  assert.match(html, /aria-label="Rollback Flex Preview"/);
  assert.match(html, /aria-label="Remove Flex Preview"/);
  assert.doesNotMatch(html, /aria-label="Remove Flex Glow"/);
  assert.match(html, /Last run \(completed\): Installed Flex Preview v1\.4\.0/);

  // Read-only MediaCore directory surfaces clear guidance and disables write buttons
  const roHtml = renderToStaticMarkup(
    React.createElement(NativePluginsSection, {
      state: {
        report: buildSyntheticPluginsReport({ target_writable: false }),
        loading: false,
        error: null,
      },
      onRefresh: async () => {},
      activePluginOperations: {},
      onInstallPlugin: async () => {},
      onRequestRollbackPlugin: () => {},
    })
  );
  assert.match(roHtml, /Read-only \(grant access in Permissions\)/);
  assert.match(
    roHtml,
    /<button[^>]*disabled=""[^>]*aria-label="Rollback Flex Preview"/
  );
});

test("NativePluginsSection disables conflicting buttons, renders ProgressBar + Cancel during active op, and renders loading/error", () => {
  const report = buildSyntheticPluginsReport();
  const htmlActive = renderToStaticMarkup(
    React.createElement(NativePluginsSection, {
      state: { report, loading: false, error: null },
      onRefresh: async () => {},
      activePluginOperations: { "flex-masker": "plug-op-9" },
      rowJobs: {
        "plug-op-9": {
          id: "plug-op-9",
          stage: "Verifying signed manifest & SHA-256",
          pct: 58,
          got: 58000,
          total: 100000,
          done: false,
        },
      },
      onInstallPlugin: async () => {},
      onCancelPluginOperation: async () => {},
      onCleanupStaging: async () => {},
    })
  );

  assert.match(htmlActive, /Verifying signed manifest &amp; SHA-256/);
  assert.match(htmlActive, /58%/);
  assert.match(htmlActive, /aria-label="Cancel Flex Masker"/);
  assert.match(
    htmlActive,
    /<button[^>]*disabled=""[^>]*aria-label="Install Flex Masker"/
  );
  assert.match(
    htmlActive,
    /<button[^>]*disabled=""[^>]*aria-label="Clean Native Plug-in Staging"/
  );

  const htmlLoading = renderToStaticMarkup(
    React.createElement(NativePluginsSection, {
      state: { report: null, loading: true, error: null },
      onRefresh: async () => {},
      onInstallPlugin: async () => {},
    })
  );
  assert.match(htmlLoading, /Scanning Adobe MediaCore Flex Plugins…/);

  const htmlError = renderToStaticMarkup(
    React.createElement(NativePluginsSection, {
      state: { report: null, loading: false, error: "MediaCore scan failed" },
      onRefresh: async () => {},
      onInstallPlugin: async () => {},
    })
  );
  assert.match(htmlError, /Scan Failed/);
  assert.match(htmlError, /MediaCore scan failed/);
  assert.match(htmlError, /Retry/);
});

test("Native Plugin IPC wrappers enforce allowlist, confirmation, op-ID checks, and App.tsx wiring", async () => {
  recordedInvokes.length = 0;
  const origWindow = globalThis.window;

  try {
    globalThis.window = { __TAURI_INTERNALS__: { invoke: () => {} } };

    await assert.rejects(
      () => ipc.installOrUpdateNativePlugin("unknown-plugin", "{}"),
      /rejected by Milestone 6 allowlist/
    );
    await assert.rejects(
      () => ipc.removeNativePlugin("flex-preview", false),
      /Explicit confirmation is required/
    );
    await assert.rejects(
      () => ipc.rollbackNativePlugin("flex-preview", false),
      /Explicit confirmation is required/
    );
    await assert.rejects(
      () => ipc.cancelNativePluginOperation("   "),
      /Invalid native plug-in operation ID/
    );

    await ipc.installOrUpdateNativePlugin("flex-preview", "{}", "plug-1");
    await ipc.removeNativePlugin("flex-preview", true, "plug-rm-1");
    await ipc.rollbackNativePlugin("flex-preview", true, "plug-rb-1");
    await ipc.cleanupNativePluginStaging();
    await ipc.cancelNativePluginOperation("plug-1");

    assert.deepEqual(
      recordedInvokes.map((x) => x.cmd),
      [
        "install_or_update_native_plugin",
        "remove_native_plugin_command",
        "rollback_native_plugin_command",
        "cleanup_native_plugin_staging_command",
        "cancel_native_plugin_operation",
      ]
    );
  } finally {
    globalThis.window = origWindow;
  }

  const appSrc = fs.readFileSync(path.join(projectRoot, "src/App.tsx"), "utf8");
  for (const snippet of [
    "inFlightPluginOpsRef",
    "handleInstallOrUpdatePlugin",
    "handleRequestRemovePlugin",
    "handleRequestRollbackPlugin",
    "handleCancelPluginOperation",
    "handleCleanupPluginStaging",
    "activePluginOperations={activePluginOperations}",
    "await refreshNativePlugins()",
  ]) {
    assert.ok(appSrc.includes(snippet), `App.tsx missing Day 3 wiring: ${snippet}`);
  }
});

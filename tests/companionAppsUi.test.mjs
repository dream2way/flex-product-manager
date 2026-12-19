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
const { CompanionAppsSection } = loadTsModule(
  path.join(projectRoot, "src/components/Milestone6DiscoverySections.tsx")
);

function buildSyntheticAppsReport(overrides = {}) {
  return {
    schema_version: 1,
    scanned_roots: [
      "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\companion_apps",
      "C:\\Program Files",
    ],
    managed_apps_root:
      "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\companion_apps",
    entries_examined: 6,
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
    apps: [
      {
        app_id: "flexbrowser",
        display_name: "FlexBrowser",
        expected_windows_executable: "FlexBrowser.exe",
        macos_only: false,
        installable_on_current_os: true,
        install_state: "installed_verified",
        installed: true,
        install_path:
          "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\companion_apps\\flexbrowser\\FlexBrowser.exe",
        detected_version: "1.0.0.0",
        installed_version: "1.0.0",
        latest_verified_version: "1.1.0",
        update_available: true,
        rollback_available: true,
        blocked_reason: null,
        install_allowed: false,
        update_allowed: true,
        launch_allowed: true,
        remove_allowed: true,
        size_bytes: 409600,
        sha256: "a".repeat(64),
        authenticity_status: "trusted_signed_provenance",
        publisher_authenticity_verified: false,
        receipt: null,
        availability: "verified_source_ready",
        provenance: "verified_trusted",
        diagnostic_note: "Verified against signed FPM-MANIFEST-V1 receipt.",
      },
      {
        app_id: "flex-ai",
        display_name: "Flex AI",
        expected_windows_executable: "FlexAI.exe",
        macos_only: false,
        installable_on_current_os: false,
        install_state: "installed_unverified",
        installed: true,
        install_path: "C:\\Program Files\\FlexAI\\FlexAI.exe",
        detected_version: "2.0.0",
        installed_version: "2.0.0",
        latest_verified_version: null,
        update_available: false,
        rollback_available: false,
        blocked_reason: "Signed manifests pending.",
        install_allowed: false,
        update_allowed: false,
        launch_allowed: false,
        remove_allowed: false,
        size_bytes: 1024000,
        sha256: "b".repeat(64),
        authenticity_status: "unverified_local_hash_only",
        publisher_authenticity_verified: false,
        receipt: null,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "User-installed external copy.",
      },
      {
        app_id: "flex-dial",
        display_name: "Flex Dial",
        expected_windows_executable: null,
        macos_only: true,
        installable_on_current_os: false,
        install_state: "unsupported_platform",
        installed: false,
        install_path: null,
        detected_version: null,
        installed_version: null,
        latest_verified_version: null,
        update_available: false,
        rollback_available: false,
        blocked_reason: "macOS-only companion application.",
        install_allowed: false,
        update_allowed: false,
        launch_allowed: false,
        remove_allowed: false,
        size_bytes: null,
        sha256: null,
        authenticity_status: null,
        publisher_authenticity_verified: false,
        receipt: null,
        availability: "unsupported_on_current_os",
        provenance: "unresolved",
        diagnostic_note: "macOS-only utility.",
      },
      {
        app_id: "flex-maps",
        display_name: "Flex Maps (Beta)",
        expected_windows_executable: "MapRigs.exe",
        macos_only: false,
        installable_on_current_os: true,
        install_state: "not_installed",
        installed: false,
        install_path: null,
        detected_version: null,
        installed_version: null,
        latest_verified_version: "1.0.0",
        update_available: false,
        rollback_available: false,
        blocked_reason: null,
        install_allowed: true,
        update_allowed: false,
        launch_allowed: false,
        remove_allowed: false,
        size_bytes: null,
        sha256: null,
        authenticity_status: null,
        publisher_authenticity_verified: false,
        receipt: null,
        availability: "verified_source_ready",
        provenance: "unresolved",
        diagnostic_note: "Not installed.",
      },
    ],
    scan_warnings: [],
    ...overrides,
  };
}

test("companionAppStateBadge maps installed_verified and CompanionAppsSection enforces ownership/OS/policy gates", () => {
  const verifiedBadge = m6Ui.companionAppStateBadge("installed_verified");
  assert.equal(verifiedBadge.label, "Installed – Verified");
  assert.equal(verifiedBadge.tone, "ok");

  const report = buildSyntheticAppsReport();
  const html = renderToStaticMarkup(
    React.createElement(CompanionAppsSection, {
      state: { report, loading: false, error: null },
      onRefresh: async () => {},
      activeAppOperations: {},
      lastAppOutcomes: {
        flexbrowser: {
          operationId: "app-open-1",
          appId: "flexbrowser",
          action: "launch",
          status: "completed",
          message: "Launched FlexBrowser v1.0.0 (PID 4242).",
        },
      },
      onInstallApp: async () => {},
      onUpdateApp: async () => {},
      onLaunchApp: async () => {},
      onRequestRollbackApp: () => {},
      onRequestRemoveApp: () => {},
      onCancelAppOperation: async () => {},
      onCleanupStaging: async () => {},
    })
  );

  assert.match(html, /Installed – Verified/);
  assert.match(html, /Installed – Unverified/);
  assert.match(html, /Unsupported Platform/);
  assert.match(html, /Update Available/);
  assert.match(html, /Downloads Blocked:/);
  assert.match(html, /Clean Staging/);
  assert.match(html, /aria-label="Launch FlexBrowser"/);
  assert.match(html, /aria-label="Update FlexBrowser"/);
  assert.match(html, /aria-label="Rollback FlexBrowser"/);
  assert.match(html, /aria-label="Remove FlexBrowser"/);
  // Unverified ProgramFiles Flex AI & macOS-only Flex Dial must NEVER render Launch, Remove, or Install
  assert.doesNotMatch(html, /aria-label="Launch Flex AI"/);
  assert.doesNotMatch(html, /aria-label="Remove Flex AI"/);
  assert.doesNotMatch(html, /aria-label="Launch Flex Dial"/);
  assert.doesNotMatch(html, /aria-label="Install Flex Dial"/);
  assert.match(html, /Last run \(completed\): Launched FlexBrowser v1\.0\.0/);
});

test("CompanionAppsSection renders ProgressBar, Cancel, button disabling, loading, and scan error retry", () => {
  const report = buildSyntheticAppsReport();
  const htmlActive = renderToStaticMarkup(
    React.createElement(CompanionAppsSection, {
      state: { report, loading: false, error: null },
      onRefresh: async () => {},
      activeAppOperations: { "flex-maps": "app-op-12" },
      rowJobs: {
        "app-op-12": {
          id: "app-op-12",
          stage: "Staging signed companion package",
          pct: 64,
          got: 64000,
          total: 100000,
          done: false,
        },
      },
      onInstallApp: async () => {},
      onCancelAppOperation: async () => {},
      onCleanupStaging: async () => {},
    })
  );

  assert.match(htmlActive, /Staging signed companion package/);
  assert.match(htmlActive, /64%/);
  assert.match(htmlActive, /aria-label="Cancel Flex Maps \(Beta\)"/);
  assert.match(
    htmlActive,
    /<button[^>]*disabled=""[^>]*aria-label="Install Flex Maps \(Beta\)"/
  );
  assert.match(
    htmlActive,
    /<button[^>]*disabled=""[^>]*aria-label="Clean Companion App Staging"/
  );

  const htmlLoading = renderToStaticMarkup(
    React.createElement(CompanionAppsSection, {
      state: { report: null, loading: true, error: null },
      onRefresh: async () => {},
      onInstallApp: async () => {},
    })
  );
  assert.match(htmlLoading, /Scanning Companion Flex Apps…/);

  const htmlError = renderToStaticMarkup(
    React.createElement(CompanionAppsSection, {
      state: { report: null, loading: false, error: "Root probe failed" },
      onRefresh: async () => {},
      onInstallApp: async () => {},
    })
  );
  assert.match(htmlError, /Scan Failed/);
  assert.match(htmlError, /Root probe failed/);
});

test("Companion App IPC wrappers enforce allowlist, flex-dial block, confirmations, op-ID checks, and App.tsx wiring", async () => {
  recordedInvokes.length = 0;
  const origWindow = globalThis.window;

  try {
    globalThis.window = { __TAURI_INTERNALS__: { invoke: () => {} } };

    await assert.rejects(
      () => ipc.installOrUpdateCompanionApp("unknown-app", "{}"),
      /rejected by Milestone 6 allowlist/
    );
    await assert.rejects(
      () => ipc.installOrUpdateCompanionApp("flex-dial", "{}"),
      /macOS-only/
    );
    await assert.rejects(
      () => ipc.launchCompanionApp("flex-dial"),
      /macOS-only/
    );
    await assert.rejects(
      () => ipc.removeCompanionApp("flexbrowser", false),
      /Explicit confirmation is required/
    );
    await assert.rejects(
      () => ipc.rollbackCompanionApp("flexbrowser", false),
      /Explicit confirmation is required/
    );
    await assert.rejects(
      () => ipc.cancelCompanionAppOperation("   "),
      /Invalid companion app operation ID/
    );

    await ipc.installOrUpdateCompanionApp("flexbrowser", "{}", "app-1");
    await ipc.launchCompanionApp("flexbrowser", "app-open-1");
    await ipc.removeCompanionApp("flexbrowser", true, "app-rm-1");
    await ipc.rollbackCompanionApp("flexbrowser", true, "app-rb-1");
    await ipc.cleanupCompanionAppStaging();
    await ipc.cancelCompanionAppOperation("app-1");

    assert.deepEqual(
      recordedInvokes.map((x) => x.cmd),
      [
        "install_or_update_companion_app",
        "launch_companion_app_command",
        "remove_companion_app_command",
        "rollback_companion_app_command",
        "cleanup_companion_app_staging_command",
        "cancel_companion_app_operation",
      ]
    );
  } finally {
    globalThis.window = origWindow;
  }

  const appSrc = fs.readFileSync(path.join(projectRoot, "src/App.tsx"), "utf8");
  for (const snippet of [
    "inFlightAppOpsRef",
    "handleInstallOrUpdateApp",
    "handleLaunchApp",
    "handleRequestRemoveApp",
    "handleRequestRollbackApp",
    "handleCancelAppOperation",
    "handleCleanupAppStaging",
    "activeAppOperations={activeAppOperations}",
    "await refreshCompanionApps()",
  ]) {
    assert.ok(appSrc.includes(snippet), `App.tsx missing Day 4 wiring: ${snippet}`);
  }
});

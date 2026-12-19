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
const { HelperBinariesSection } = loadTsModule(
  path.join(projectRoot, "src/components/Milestone6DiscoverySections.tsx")
);

function buildSyntheticHelpersReport(overrides = {}) {
  return {
    schema_version: 1,
    tools_root: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\tools",
    root_exists: true,
    probe_timeout_ms: 3000,
    acquisition_policy: {
      availability: "download_unavailable",
      production_downloads_enabled: false,
      trusted_manifest_public_key_configured: false,
      approved_release_hosts_configured: false,
      authenticode_verification_enforced: false,
      reason:
        "Production release manifests, approved HTTPS hosts, and trusted ECDSA P-256 verification public key are not configured.",
    },
    helpers: [
      {
        helper_id: "bin:ffmpeg",
        display_name: "FFmpeg",
        executable_name: "ffmpeg.exe",
        feature_relationship: "Audio extraction",
        install_state: "installed_verified",
        installed: true,
        install_path: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\tools\\ffmpeg\\ffmpeg.exe",
        detected_version_output: "ffmpeg version 7.1.0",
        installed_version: "7.1.0",
        latest_verified_version: "7.2.0",
        update_available: true,
        rollback_available: true,
        blocked_reason: null,
        install_allowed: false,
        update_allowed: true,
        remove_allowed: true,
        probe_exit_code: 0,
        probe_timed_out: false,
        size_bytes: 73400320,
        sha256: "a".repeat(64),
        authenticity_status: "trusted_signed_provenance",
        publisher_authenticity_verified: false,
        receipt: null,
        availability: "verified_source_ready",
        provenance: "verified_trusted",
        diagnostic_note: "Verified against signed manifest receipt.",
      },
      {
        helper_id: "bin:yt-dlp",
        display_name: "yt-dlp",
        executable_name: "yt-dlp.exe",
        feature_relationship: "Media downloader",
        install_state: "not_installed",
        installed: false,
        install_path: null,
        detected_version_output: null,
        installed_version: null,
        latest_verified_version: null,
        update_available: false,
        rollback_available: false,
        blocked_reason: "Signed manifests pending.",
        install_allowed: false,
        update_allowed: false,
        remove_allowed: false,
        probe_exit_code: null,
        probe_timed_out: false,
        size_bytes: null,
        sha256: null,
        authenticity_status: null,
        publisher_authenticity_verified: false,
        receipt: null,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "Helper binary not detected.",
      },
      {
        helper_id: "bin:deno",
        display_name: "Deno",
        executable_name: "deno.exe",
        feature_relationship: "JS runtime",
        install_state: "not_installed",
        installed: false,
        install_path: null,
        detected_version_output: null,
        installed_version: null,
        latest_verified_version: null,
        update_available: false,
        rollback_available: false,
        blocked_reason: null,
        install_allowed: true,
        update_allowed: false,
        remove_allowed: false,
        probe_exit_code: null,
        probe_timed_out: false,
        size_bytes: null,
        sha256: null,
        authenticity_status: null,
        publisher_authenticity_verified: false,
        receipt: null,
        availability: "verified_source_ready",
        provenance: "verified_trusted",
        diagnostic_note: "Ready to install.",
      },
    ],
    scan_warnings: [],
    ...overrides,
  };
}

test("helperBinaryStateBadge maps installed_verified and management UI renders versions, blocked state, update/rollback/remove", () => {
  assert.deepEqual(m6Ui.helperBinaryStateBadge("installed_verified"), {
    label: "Installed – Verified",
    tone: "ok",
  });

  const html = renderToStaticMarkup(
    React.createElement(HelperBinariesSection, {
      state: { report: buildSyntheticHelpersReport(), loading: false, error: null },
      onRefresh: async () => {},
      activeHelperOperations: {},
      lastHelperOutcomes: {
        "bin:ffmpeg": {
          operationId: "op-1",
          helperId: "bin:ffmpeg",
          status: "completed",
          message: "Installed FFmpeg v7.1.0",
        },
        "bin:yt-dlp": {
          operationId: "op-2",
          helperId: "bin:yt-dlp",
          status: "blocked",
          message: "Download unavailable until signed manifest is configured.",
        },
      },
      rowJobs: {},
      onInstallHelper: async () => {},
      onImportLocalHelper: async () => {},
      onUpdateHelper: async () => {},
      onRequestRollbackHelper: () => {},
      onRequestRemoveHelper: () => {},
      onCancelHelperOperation: async () => {},
    })
  );

  assert.match(html, /Downloads Blocked:/);
  assert.match(html, /Installed – Verified/);
  assert.match(html, /Update Available/);
  assert.match(html, /Installed: v7\.1\.0/);
  assert.match(html, /Latest verified: v7\.2\.0/);
  assert.match(html, /Last run \(completed\): Installed FFmpeg v7\.1\.0/);
  assert.match(html, /Last run \(blocked\): Download unavailable/);
  assert.match(html, /aria-label="Update FFmpeg"/);
  assert.match(html, /aria-label="Import Signed Package yt-dlp"/);
  assert.match(html, /aria-label="Rollback FFmpeg"/);
  assert.match(html, /aria-label="Remove FFmpeg"/);
  const ytBtn = html.match(/<button[^>]*aria-label="Install yt-dlp"[^>]*>/)?.[0] ?? "";
  assert.ok(ytBtn.includes("disabled"), `Expected Install yt-dlp button disabled, got: ${ytBtn}`);
  const denoBtn = html.match(/<button[^>]*aria-label="Install Deno"[^>]*>/)?.[0] ?? "";
  assert.ok(denoBtn.length > 0 && !denoBtn.includes("disabled"), `Expected Install Deno button enabled, got: ${denoBtn}`);
});

test("HelperBinariesSection disables conflicting buttons, renders ProgressBar + Cancel during active op, and renders loading/error", () => {
  const activeHtml = renderToStaticMarkup(
    React.createElement(HelperBinariesSection, {
      state: { report: buildSyntheticHelpersReport(), loading: false, error: null },
      onRefresh: async () => {},
      activeHelperOperations: {
        "bin:ffmpeg": "helper-inst-42",
        "bin:deno": "helper-inst-43",
      },
      rowJobs: {
        "helper-inst-42": {
          id: "helper-inst-42",
          targetId: "bin:ffmpeg",
          stage: "Streaming verified payload to staging",
          pct: 55,
          gotBytes: 5120,
          totalBytes: 10240,
          done: false,
        },
      },
      onInstallHelper: async () => {},
      onImportLocalHelper: async () => {},
      onUpdateHelper: async () => {},
      onRequestRollbackHelper: () => {},
      onRequestRemoveHelper: () => {},
      onCancelHelperOperation: async () => {},
    })
  );

  assert.match(activeHtml, /Streaming verified payload to staging/);
  assert.match(activeHtml, /aria-label="Cancel FFmpeg operation"/);
  for (const label of ["Update FFmpeg", "Rollback FFmpeg", "Remove FFmpeg", "Install Deno"]) {
    const btn = activeHtml.match(new RegExp(`<button[^>]*aria-label="${label}"[^>]*>`))?.[0] ?? "";
    assert.ok(btn.includes("disabled"), `Expected button '${label}' disabled during active op, got: ${btn}`);
  }
  assert.match(activeHtml, /aria-label="Cancel Deno operation"/);

  const loadingHtml = renderToStaticMarkup(
    React.createElement(HelperBinariesSection, {
      state: { report: null, loading: true, error: null },
      onRefresh: async () => {},
      onInstallHelper: async () => {},
    })
  );
  assert.match(loadingHtml, /Probing managed Helper Binaries/);

  const errHtml = renderToStaticMarkup(
    React.createElement(HelperBinariesSection, {
      state: { report: null, loading: false, error: "Helper scan failed cleanly" },
      onRefresh: async () => {},
      onInstallHelper: async () => {},
    })
  );
  assert.match(errHtml, /Scan Failed/);
  assert.match(errHtml, /Helper scan failed cleanly/);
});

test("Helper IPC wrappers enforce allowlist, confirmation, op-ID validation, and exact Tauri commands", async () => {
  await assert.rejects(() => ipc.installOrUpdateHelperBinary("bin:unknown"), /Unsupported helper/);
  await assert.rejects(
    () => ipc.importLocalHelperPackage("bin:unknown", "C:\\Temp\\ffmpeg.zip", "{}"),
    /Unsupported helper/
  );
  await assert.rejects(
    () => ipc.importLocalHelperPackage("bin:ffmpeg", "   ", "{}"),
    /cannot be empty/
  );
  await assert.rejects(() => ipc.removeHelperBinary("bin:ffmpeg", false), /Explicit confirmation/);
  await assert.rejects(() => ipc.rollbackHelperBinary("bin:ffmpeg", false), /Explicit confirmation/);
  await assert.rejects(() => ipc.cancelHelperOperation("  "), /Invalid helper operation ID/);

  globalThis.window = { __TAURI_INTERNALS__: {} };
  recordedInvokes.length = 0;
  try {
    await ipc.pickLocalHelperPackage();
    await ipc.importLocalHelperPackage("bin:ffmpeg", "C:\\Temp\\ffmpeg.zip", "{}", "op-imp-1");
    await ipc.installOrUpdateHelperBinary("bin:ffmpeg", "{}", "op-h-1");
    await ipc.removeHelperBinary("bin:yt-dlp", true, "op-h-2");
    await ipc.rollbackHelperBinary("bin:ffmpeg", true, "op-h-3");
    await ipc.cancelHelperOperation("op-h-1");

    assert.deepEqual(
      recordedInvokes.map((r) => r.cmd),
      [
        "pick_local_helper_package",
        "import_local_helper_package",
        "install_or_update_helper_binary",
        "remove_helper_binary_command",
        "rollback_helper_binary_command",
        "cancel_helper_operation",
      ]
    );
  } finally {
    delete globalThis.window;
  }

  // Verify App.tsx wires helper actions + readiness refresh + inFlightHelperOpsRef duplicate guard
  const appSrc = fs.readFileSync(path.join(projectRoot, "src/App.tsx"), "utf8");
  assert.ok(appSrc.includes("inFlightHelperOpsRef"));
  assert.ok(appSrc.includes("Promise.all([refreshHelperBinaries(), refreshMediaReadiness()])"));
  assert.ok(appSrc.includes("onInstallHelper={handleInstallOrUpdateHelper}"));
  assert.ok(appSrc.includes("onImportLocalHelper={handleImportLocalHelperPackage}"));
  assert.ok(appSrc.includes("onRequestRemoveHelper={handleRequestRemoveHelper}"));
});

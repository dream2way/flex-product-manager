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

const ipcMod = loadTsModule(path.join(projectRoot, "src/services/ipc.ts"));
const m6Ui = loadTsModule(path.join(projectRoot, "src/utils/milestone6Ui.ts"));
const {
  NativePluginsSection,
  CompanionAppsSection,
  HelperBinariesSection,
  SttEnginesSection,
} = loadTsModule(path.join(projectRoot, "src/components/Milestone6DiscoverySections.tsx"));
const { AddonsScreen } = loadTsModule(path.join(projectRoot, "src/screens/AddonsScreen.tsx"));

function baseAddonsScreenProps(overrides = {}) {
  return {
    filter: "all",
    onChangeFilter: () => {},
    inventory: null,
    rowJobs: {},
    onRefresh: () => {},
    onPickZip: async () => null,
    onCreateSampleZip: async () => null,
    onValidateZip: async () => null,
    onInstallZip: async () => {},
    onRequestRemovePackage: () => {},
    onEnsureCacheFolder: async () => {},
    onOpenFolder: async () => {},
    onNavigate: () => {},
    onToast: () => {},
    pythonDiscovery: null,
    pythonEnvironments: [],
    selectedPythonEnvId: null,
    pythonPackagesOverview: null,
    lastPackageResult: null,
    loadingPythonDiscovery: false,
    loadingPythonEnvironments: false,
    loadingPythonPackages: false,
    activePythonOperationId: null,
    activePythonOperationEnvId: null,
    busyPythonEnvironmentAction: false,
    pythonErrorBanner: null,
    onRefreshPythonInterpreters: async () => {},
    onSelectPythonInterpreter: async () => {},
    onClearSelectedPythonInterpreter: async () => {},
    onInspectPythonInterpreterDetails: async () => null,
    onRefreshPythonEnvironments: async () => {},
    onSelectPythonEnv: () => {},
    onCreatePythonEnvironment: async () => {},
    onInspectPythonEnvironment: async () => {},
    onVerifyPythonPackages: async () => {},
    onRequestRepairPythonEnvironment: () => {},
    onRequestRemovePythonEnvironment: () => {},
    onInstallPythonModule: async () => {},
    onUninstallPythonModule: async () => {},
    onInstallPythonGroup: async () => {},
    onCancelPythonPackageOperation: async () => {},
    ...overrides,
  };
}

test("1. NativePluginsSection renders all Rust scanner states, version/size/path, unmanaged files, and warnings", () => {
  const report = {
    schema_version: 1,
    target_dir: "C:\\Program Files\\Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
    directory_exists: true,
    entries_examined: 5,
    truncated: false,
    skipped_reparse_entries: 1,
    catalog_entries: [
      {
        plugin_id: "flex-preview",
        display_name: "Flex Preview",
        aex_filename: "FlexPreview.aex",
        install_kind: "single",
        requires_license_key: false,
        install_state: "installed_unverified",
        installed: true,
        install_path: "C:\\Program Files\\Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins\\FlexPreview.aex",
        detected_version: "1.4.0",
        size_bytes: 204800,
        sha256: "a".repeat(64),
        authenticity_status: "unverified_local_hash_only",
        publisher_authenticity_verified: false,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "Valid PE header; local SHA-256 computed.",
      },
      {
        plugin_id: "flex-glow",
        display_name: "Flex Glow",
        aex_filename: "FlexGlow.aex",
        install_kind: "single",
        requires_license_key: false,
        install_state: "installed_invalid_binary",
        installed: false,
        install_path: "C:\\Program Files\\Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins\\FlexGlow.aex",
        detected_version: null,
        size_bytes: 128,
        sha256: "b".repeat(64),
        authenticity_status: "invalid_or_corrupt",
        publisher_authenticity_verified: false,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "Invalid or corrupted .aex binary.",
      },
      {
        plugin_id: "flex-masker",
        display_name: "Flex Masker",
        aex_filename: "FlexMasker.aex",
        install_kind: "single",
        requires_license_key: false,
        install_state: "rejected_reparse_point",
        installed: false,
        install_path: null,
        detected_version: null,
        size_bytes: null,
        sha256: null,
        authenticity_status: null,
        publisher_authenticity_verified: false,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "Rejected symbolic link or junction reparse point.",
      },
      {
        plugin_id: "flex-nemitrix",
        display_name: "Flex Nemitrix",
        aex_filename: null,
        install_kind: "suite",
        requires_license_key: true,
        install_state: "not_installed",
        installed: false,
        install_path: null,
        detected_version: null,
        size_bytes: null,
        sha256: null,
        authenticity_status: null,
        publisher_authenticity_verified: false,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "Suite entry lacks confirmed single .aex filename mapping.",
      },
    ],
    detected_artifacts: [],
    unmanaged_aex_artifacts: [
      {
        plugin_id: null,
        filename: "CustomThirdParty.aex",
        install_path: "C:\\Program Files\\Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins\\CustomThirdParty.aex",
        size_bytes: 4096,
        sha256: "c".repeat(64),
        pe_valid: true,
        machine: "x64",
        detected_version: null,
        authenticity_status: "unverified_local_hash_only",
        authenticity_note: "Unmanaged binary.",
        error: null,
      },
    ],
    scan_warnings: ["Skipped reparse point/symlink during MediaCore scan."],
  };

  const html = renderToStaticMarkup(
    React.createElement(NativePluginsSection, {
      state: { report, loading: false, error: null },
      onRefresh: async () => {},
    })
  );

  assert.match(html, /Adobe Native Plug-ins/);
  assert.match(html, /ID: flex-preview/);
  assert.match(html, /Installed – Unverified/);
  assert.match(html, /v1\.4\.0/);
  assert.match(html, /200\.0 KB/);
  assert.match(html, /Local SHA-256 Only \(Publisher Unverified\)/);
  assert.match(html, /Source Unresolved/);
  assert.match(html, /Invalid Binary/);
  assert.match(html, /Reparse Point Rejected/);
  assert.match(html, /Not Installed/);
  assert.match(html, /Requires key/);
  assert.match(html, /Unmanaged \.aex Files Detected \(1\)/);
  assert.match(html, /CustomThirdParty\.aex/);
  assert.match(html, /Skipped reparse point\/symlink during MediaCore scan/);
});

test("2. CompanionAppsSection renders installed unverified, invalid binary, not installed, and unsupported platform (Flex Dial)", () => {
  const report = {
    schema_version: 1,
    scanned_roots: ["C:\\Program Files", "C:\\Users\\Test\\AppData\\Local\\Programs"],
    entries_examined: 10,
    truncated: false,
    skipped_reparse_entries: 0,
    apps: [
      {
        app_id: "flexbrowser",
        display_name: "FlexBrowser",
        expected_windows_executable: "FlexBrowser.exe",
        macos_only: false,
        installable_on_current_os: false,
        install_state: "installed_unverified",
        installed: true,
        install_path: "C:\\Program Files\\FlexBrowser\\FlexBrowser.exe",
        detected_version: "2.1.0",
        size_bytes: 5242880,
        sha256: "d".repeat(64),
        authenticity_status: "unverified_local_hash_only",
        publisher_authenticity_verified: false,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "Valid Windows PE executable; publisher unverified.",
      },
      {
        app_id: "flex-void",
        display_name: "Flex VOID",
        expected_windows_executable: "Flex VOID.exe",
        macos_only: false,
        installable_on_current_os: false,
        install_state: "installed_invalid_binary",
        installed: false,
        install_path: "C:\\Program Files\\Flex VOID\\Flex VOID.exe",
        detected_version: null,
        size_bytes: 64,
        sha256: null,
        authenticity_status: "invalid_or_corrupt",
        publisher_authenticity_verified: false,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "Failed read-only PE validation.",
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
        size_bytes: null,
        sha256: null,
        authenticity_status: null,
        publisher_authenticity_verified: false,
        availability: "unsupported_on_current_os",
        provenance: "unresolved",
        diagnostic_note: "macOS-only companion application; unavailable on Windows.",
      },
      {
        app_id: "flex-ai",
        display_name: "Flex AI",
        expected_windows_executable: "FlexAI.exe",
        macos_only: false,
        installable_on_current_os: false,
        install_state: "not_installed",
        installed: false,
        install_path: null,
        detected_version: null,
        size_bytes: null,
        sha256: null,
        authenticity_status: null,
        publisher_authenticity_verified: false,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "Not found in scanned Windows application roots.",
      },
    ],
    scan_warnings: [],
  };

  const html = renderToStaticMarkup(
    React.createElement(CompanionAppsSection, {
      state: { report, loading: false, error: null },
      onRefresh: async () => {},
    })
  );

  assert.match(html, /Companion Flex Apps/);
  assert.match(html, /ID: flexbrowser/);
  assert.match(html, /Installed – Unverified/);
  assert.match(html, /v2\.1\.0/);
  assert.match(html, /5\.0 MB/);
  assert.match(html, /Invalid Binary/);
  assert.match(html, /ID: flex-dial/);
  assert.match(html, /macOS Only/);
  assert.match(html, /Unsupported Platform/);
  assert.match(html, /Not Installed/);
});

test("3. HelperBinariesSection renders installed unverified, invalid binary, probe timeout, and not installed", () => {
  const report = {
    schema_version: 1,
    tools_root: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\tools",
    root_exists: true,
    probe_timeout_ms: 3000,
    helpers: [
      {
        helper_id: "bin:deno",
        display_name: "Deno",
        executable_name: "deno.exe",
        feature_relationship: "JS runtime required by yt-dlp",
        install_state: "installed_unverified",
        installed: true,
        install_path: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\tools\\deno.exe",
        detected_version_output: "deno 2.1.0",
        probe_exit_code: 0,
        probe_timed_out: false,
        size_bytes: 104857600,
        sha256: "e".repeat(64),
        authenticity_status: "unverified_local_hash_only",
        publisher_authenticity_verified: false,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "Detected and probed inside managed tools dir.",
      },
      {
        helper_id: "bin:yt-dlp",
        display_name: "yt-dlp",
        executable_name: "yt-dlp.exe",
        feature_relationship: "Media downloader",
        install_state: "installed_invalid_binary",
        installed: false,
        install_path: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\tools\\yt-dlp.exe",
        detected_version_output: null,
        probe_exit_code: null,
        probe_timed_out: false,
        size_bytes: 15,
        sha256: "f".repeat(64),
        authenticity_status: "invalid_or_corrupt",
        publisher_authenticity_verified: false,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "Invalid PE executable (not invoked).",
      },
      {
        helper_id: "bin:ffmpeg",
        display_name: "FFmpeg",
        executable_name: "ffmpeg.exe",
        feature_relationship: "Audio extraction",
        install_state: "probe_timed_out",
        installed: false,
        install_path: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\tools\\ffmpeg.exe",
        detected_version_output: null,
        probe_exit_code: null,
        probe_timed_out: true,
        size_bytes: 83886080,
        sha256: "1".repeat(64),
        authenticity_status: "unverified_local_hash_only",
        publisher_authenticity_verified: false,
        availability: "unavailable_unresolved_source",
        provenance: "unresolved",
        diagnostic_note: "Helper binary probe timed out after 3000 ms.",
      },
    ],
    scan_warnings: [],
  };

  const html = renderToStaticMarkup(
    React.createElement(HelperBinariesSection, {
      state: { report, loading: false, error: null },
      onRefresh: async () => {},
    })
  );

  assert.match(html, /Helper Binaries/);
  assert.match(html, /ID: bin:deno/);
  assert.match(html, /Probe: deno 2\.1\.0/);
  assert.match(html, /100\.0 MB/);
  assert.match(html, /Installed – Unverified/);
  assert.match(html, /Invalid Binary/);
  assert.match(html, /Probe Timed Out/);
});

test("4. SttEnginesSection renders gated engines, provisioning disabled, and existing unverified cache without ever marking ready/installed", () => {
  const report = {
    schema_version: 1,
    stt_models_dir: "C:\\Users\\Public\\FlexProductManager\\stt_models",
    stt_models_dir_exists: true,
    python_envs_root: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\python_envs",
    valid_managed_env_count: 1,
    truncated: false,
    skipped_reparse_entries: 0,
    engines: [
      {
        engine_id: "qwen3-asr",
        display_name: "Qwen3-ASR 0.6B",
        provider: "Alibaba",
        gated: false,
        terms_url: null,
        huggingface_repos: ["Qwen/Qwen3-ASR-0.6B"],
        discovery_state: "existing_cache_detected_unverified",
        ready_for_inference: false,
        provisioning_enabled: false,
        huggingface_auth_supported: false,
        expected_cache_dir: "C:\\Users\\Public\\FlexProductManager\\stt_models\\stt_engines\\qwen3-asr",
        cache_dir_exists: true,
        detected_cache_file_count: 3,
        provenance: "unresolved",
        availability: "unavailable_unresolved_source",
        diagnostic_note: "Existing directory detected without verified provisioning receipt.",
      },
      {
        engine_id: "moonshine",
        display_name: "Moonshine Medium",
        provider: "Moonshine AI",
        gated: false,
        terms_url: null,
        huggingface_repos: [],
        discovery_state: "provisioning_not_implemented",
        ready_for_inference: false,
        provisioning_enabled: false,
        huggingface_auth_supported: false,
        expected_cache_dir: "C:\\Users\\Public\\FlexProductManager\\stt_models\\stt_engines\\moonshine",
        cache_dir_exists: false,
        detected_cache_file_count: 0,
        provenance: "unresolved",
        availability: "unavailable_unresolved_source",
        diagnostic_note: "Not provisioned.",
      },
      {
        engine_id: "indicconformer",
        display_name: "AI4Bharat IndicConformer 600M",
        provider: "AI4Bharat",
        gated: true,
        terms_url: "https://huggingface.co/ai4bharat/indic-conformer-600m-multilingual",
        huggingface_repos: ["ai4bharat/indic-conformer-600m-multilingual"],
        discovery_state: "gated_access_unavailable",
        ready_for_inference: false,
        provisioning_enabled: false,
        huggingface_auth_supported: false,
        expected_cache_dir: "C:\\Users\\Public\\FlexProductManager\\stt_models\\stt_engines\\indicconformer",
        cache_dir_exists: false,
        detected_cache_file_count: 0,
        provenance: "unresolved",
        availability: "unavailable_unresolved_source",
        diagnostic_note: "Gated Hugging Face model; credential storage disabled.",
      },
    ],
    scan_warnings: [],
  };

  const html = renderToStaticMarkup(
    React.createElement(SttEnginesSection, {
      state: { report, loading: false, error: null },
      onRefresh: async () => {},
    })
  );

  assert.match(html, /STT Engines/);
  assert.match(html, /ID: qwen3-asr/);
  assert.match(html, /Existing Cache – Unverified/);
  assert.match(html, /3 cached file\(s\)/);
  assert.match(html, /Not ready for inference/);
  assert.match(html, /ID: moonshine/);
  assert.match(html, /Provisioning Disabled/);
  assert.match(html, /ID: indicconformer/);
  assert.match(html, /Gated – Unavailable/);
  assert.match(html, /https:\/\/huggingface\.co\/ai4bharat\/indic-conformer-600m-multilingual/);
  assert.doesNotMatch(html, />Installed</);
});

test("5. Empty catalog and missing directories render safely without mutation notices", () => {
  const emptyPluginsHtml = renderToStaticMarkup(
    React.createElement(NativePluginsSection, {
      state: {
        report: {
          schema_version: 1,
          target_dir: "C:\\Program Files\\Adobe\\Common\\Plug-ins\\7.0\\MediaCore\\Flex Plugins",
          directory_exists: false,
          entries_examined: 0,
          truncated: false,
          skipped_reparse_entries: 0,
          catalog_entries: [],
          detected_artifacts: [],
          unmanaged_aex_artifacts: [],
          scan_warnings: [],
        },
        loading: false,
        error: null,
      },
      onRefresh: async () => {},
    })
  );
  assert.match(emptyPluginsHtml, /MediaCore directory not present on disk \(read-only check; not created\)/);
  assert.match(emptyPluginsHtml, /No Adobe Native Plug-in catalog entries loaded yet/);

  const emptyHelpersHtml = renderToStaticMarkup(
    React.createElement(HelperBinariesSection, {
      state: {
        report: {
          schema_version: 1,
          tools_root: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\tools",
          root_exists: false,
          probe_timeout_ms: 3000,
          helpers: [],
          scan_warnings: [],
        },
        loading: false,
        error: null,
      },
      onRefresh: async () => {},
    })
  );
  assert.match(emptyHelpersHtml, /Tools directory not present on disk \(read-only check; not created\)/);
  assert.match(emptyHelpersHtml, /No Helper Binary catalog entries loaded yet/);

  const emptyAppsHtml = renderToStaticMarkup(
    React.createElement(CompanionAppsSection, {
      state: {
        report: {
          schema_version: 1,
          scanned_roots: [],
          entries_examined: 0,
          truncated: false,
          skipped_reparse_entries: 0,
          apps: [],
          scan_warnings: [],
        },
        loading: false,
        error: null,
      },
      onRefresh: async () => {},
    })
  );
  assert.match(emptyAppsHtml, /No Companion Flex App catalog entries loaded yet/);

  const emptySttHtml = renderToStaticMarkup(
    React.createElement(SttEnginesSection, {
      state: {
        report: {
          schema_version: 1,
          stt_models_dir: "C:\\Users\\Public\\FlexProductManager\\stt_models",
          stt_models_dir_exists: false,
          python_envs_root: "C:\\envs",
          valid_managed_env_count: 0,
          truncated: false,
          skipped_reparse_entries: 0,
          engines: [],
          scan_warnings: [],
        },
        loading: false,
        error: null,
      },
      onRefresh: async () => {},
    })
  );
  assert.match(emptySttHtml, /not present/);
  assert.match(emptySttHtml, /No STT Engine catalog entries loaded yet/);
});

test("6. Scan error, retry state, loading state, and unknown enum fail-closed guard", () => {
  const errHtml = renderToStaticMarkup(
    React.createElement(HelperBinariesSection, {
      state: {
        report: null,
        loading: false,
        error: "probe_timeout_ms must be between 100 and 15000 ms.",
      },
      onRefresh: async () => {},
    })
  );
  assert.match(errHtml, /Scan Failed/);
  assert.match(errHtml, /probe_timeout_ms must be between 100 and 15000 ms\./);
  assert.match(errHtml, /Retry Scan/);
  assert.match(errHtml, /role="alert"/);
  assert.match(errHtml, />Retry</);

  const loadingHtml = renderToStaticMarkup(
    React.createElement(NativePluginsSection, {
      state: { report: null, loading: true, error: null },
      onRefresh: async () => {},
    })
  );
  assert.match(loadingHtml, /Scanning Adobe MediaCore Flex Plugins…/);
  assert.match(loadingHtml, /disabled=""/);
  assert.match(loadingHtml, /Scanning…/);

  // Unknown enum states must NEVER silently map to Installed
  assert.equal(m6Ui.nativePluginStateBadge("unexpected_future_state").label, "Unknown Status");
  assert.equal(m6Ui.companionAppStateBadge("unexpected_future_state").label, "Unknown Status");
  assert.equal(m6Ui.helperBinaryStateBadge("unexpected_future_state").label, "Unknown Status");
  assert.equal(m6Ui.sttEngineStateBadge("unexpected_future_state").label, "Unknown Status");
});

test("7. Duplicate simultaneous refresh prevention & non-blocking sibling execution", async () => {
  let resolveFirst;
  let callCountA = 0;
  let callCountB = 0;
  const refA = { current: null };
  const refB = { current: null };
  let stateA = { report: null, loading: false, error: null };
  let stateB = { report: null, loading: false, error: null };

  const setStateA = (updater) => {
    stateA = updater(stateA);
  };
  const setStateB = (updater) => {
    stateB = updater(stateB);
  };

  // Start subsystem A scan (held open) and simultaneously call it again
  const p1 = m6Ui.executeSubsystemScan(
    refA,
    setStateA,
    () => {
      callCountA += 1;
      return new Promise((resolve) => {
        resolveFirst = resolve;
      });
    },
    (e) => String(e)
  );
  const p2 = m6Ui.executeSubsystemScan(
    refA,
    setStateA,
    () => {
      callCountA += 1;
      return Promise.resolve({ ok: true });
    },
    (e) => String(e)
  );

  // Subsystem B runs independently and completes immediately without waiting for A
  const pB = m6Ui.executeSubsystemScan(
    refB,
    setStateB,
    () => {
      callCountB += 1;
      return Promise.resolve({ b: 1 });
    },
    (e) => String(e)
  );
  await pB;

  assert.equal(callCountA, 1);
  assert.equal(callCountB, 1);
  assert.equal(stateA.loading, true);
  assert.equal(stateB.loading, false);
  assert.deepEqual(stateB.report, { b: 1 });

  resolveFirst({ a: 1 });
  await Promise.all([p1, p2]);
  assert.equal(stateA.loading, false);
  assert.deepEqual(stateA.report, { a: 1 });
  assert.equal(refA.current, null);

  // Error followed by retry clears error and updates report
  let shouldFail = true;
  await m6Ui.executeSubsystemScan(
    refA,
    setStateA,
    async () => {
      if (shouldFail) throw new Error("disk error");
      return { a: 2 };
    },
    (e) => (e instanceof Error ? e.message : String(e))
  );
  assert.equal(stateA.error, "disk error");
  assert.deepEqual(stateA.report, { a: 1 });

  shouldFail = false;
  await m6Ui.executeSubsystemScan(
    refA,
    setStateA,
    async () => ({ a: 2 }),
    (e) => String(e)
  );
  assert.equal(stateA.error, null);
  assert.deepEqual(stateA.report, { a: 2 });
});

test("8. Browser-preview fallback stays clearly separate from real Tauri IPC results", async () => {
  delete globalThis.window;

  const [plugins, apps, helpers, stt] = await Promise.all([
    ipcMod.scanNativePlugins(),
    ipcMod.scanCompanionApps(),
    ipcMod.scanHelperBinaries(),
    ipcMod.scanSttEngines(),
  ]);

  assert.equal(plugins.catalog_entries.length, 12);
  assert.ok(plugins.catalog_entries.every((e) => !e.installed && e.install_state === "not_installed"));
  assert.ok(plugins.target_dir.startsWith("browser-preview"));
  assert.ok(plugins.scan_warnings.includes(ipcMod.BROWSER_PREVIEW_DISCOVERY_WARNING));

  assert.equal(apps.apps.length, 12);
  assert.ok(apps.apps.every((a) => !a.installed));
  assert.equal(apps.apps.find((a) => a.app_id === "flex-dial")?.install_state, "unsupported_platform");
  assert.ok(apps.scanned_roots[0].startsWith("browser-preview"));

  assert.equal(helpers.helpers.length, 3);
  assert.ok(helpers.helpers.every((h) => !h.installed && h.install_state === "not_installed"));
  assert.ok(helpers.tools_root.startsWith("browser-preview"));

  assert.equal(stt.engines.length, 5);
  assert.ok(stt.engines.every((e) => !e.ready_for_inference && !e.provisioning_enabled));
  assert.equal(stt.engines.find((e) => e.engine_id === "indicconformer")?.discovery_state, "gated_access_unavailable");
  assert.ok(stt.stt_models_dir.startsWith("browser-preview"));

  const previewHtml = renderToStaticMarkup(
    React.createElement(AddonsScreen, {
      ...baseAddonsScreenProps({
        nativePluginsState: { report: plugins, loading: false, error: null },
        companionAppsState: { report: apps, loading: false, error: null },
        helperBinariesState: { report: helpers, loading: false, error: null },
        sttEnginesState: { report: stt, loading: false, error: null },
      }),
    })
  );
  assert.match(previewHtml, /Browser Preview/);
  assert.match(previewHtml, /Browser preview cannot scan local Windows directories/);

  // Real Tauri IPC mode invokes exact backend command names & validates probeTimeoutMs
  globalThis.window = { __TAURI_INTERNALS__: {} };
  recordedInvokes.length = 0;
  try {
    await assert.rejects(() => ipcMod.scanHelperBinaries(0), /between 100 and 15000/);
    await assert.rejects(() => ipcMod.scanHelperBinaries(60000), /between 100 and 15000/);
    assert.equal(recordedInvokes.length, 0);

    await ipcMod.scanNativePlugins();
    await ipcMod.scanCompanionApps();
    await ipcMod.scanHelperBinaries(1500);
    await ipcMod.scanSttEngines();

    assert.deepEqual(
      recordedInvokes.map((r) => r.cmd),
      [
        "scan_native_plugins",
        "scan_companion_apps",
        "scan_helper_binaries",
        "scan_stt_engines",
      ]
    );
    assert.deepEqual(recordedInvokes[2].args, { probeTimeoutMs: 1500 });
  } finally {
    delete globalThis.window;
  }
});

test("9. AddonsScreen Milestone 6 sections are strictly read-only with no mutation/launch controls and App.tsx wires all 4 subsystems", () => {
  const html = renderToStaticMarkup(
    React.createElement(
      AddonsScreen,
      baseAddonsScreenProps({
        nativePluginsState: {
          report: ipcMod.buildBrowserPreviewNativePluginsReport(),
          loading: false,
          error: null,
        },
        companionAppsState: {
          report: ipcMod.buildBrowserPreviewCompanionAppsReport(),
          loading: false,
          error: null,
        },
        helperBinariesState: {
          report: ipcMod.buildBrowserPreviewHelperBinariesReport(),
          loading: false,
          error: null,
        },
        sttEnginesState: {
          report: ipcMod.buildBrowserPreviewSttEnginesReport(),
          loading: false,
          error: null,
        },
      })
    )
  );

  // Extract each Milestone 6 section chunk by isolating each section's HTML and ensure only Refresh/Retry buttons exist
  const m6Sections = [
    ["Adobe Native Plug-ins", NativePluginsSection, { report: ipcMod.buildBrowserPreviewNativePluginsReport(), loading: false, error: null }],
    ["Companion Flex Apps", CompanionAppsSection, { report: ipcMod.buildBrowserPreviewCompanionAppsReport(), loading: false, error: null }],
    ["Helper Binaries", HelperBinariesSection, { report: ipcMod.buildBrowserPreviewHelperBinariesReport(), loading: false, error: null }],
    ["STT Engines", SttEnginesSection, { report: ipcMod.buildBrowserPreviewSttEnginesReport(), loading: false, error: null }],
  ];
  for (const [label, SectionComp, state] of m6Sections) {
    const sectionHtml = renderToStaticMarkup(
      React.createElement(SectionComp, { state, onRefresh: async () => {} })
    );
    const buttonMatches = [...sectionHtml.matchAll(/<button[^>]*>([^<]*)<\/button>/g)].map((m) => m[1]);
    assert.deepEqual(buttonMatches, ["Refresh"], `Expected only a single Refresh button in ${label}`);
    assert.ok(html.includes(label), `Expected ${label} rendered inside AddonsScreen`);
  }

  // Verify App.tsx wires all 4 Milestone 6 states and refresh handlers into AddonsScreen
  const appSource = fs.readFileSync(path.join(projectRoot, "src/App.tsx"), "utf8");
  for (const expectedProp of [
    "nativePluginsState={nativePluginsState}",
    "companionAppsState={companionAppsState}",
    "helperBinariesState={helperBinariesState}",
    "sttEnginesState={sttEnginesState}",
    "onRefreshNativePlugins={refreshNativePlugins}",
    "onRefreshCompanionApps={refreshCompanionApps}",
    "onRefreshHelperBinaries={refreshHelperBinaries}",
    "onRefreshSttEngines={refreshSttEngines}",
  ]) {
    assert.ok(appSource.includes(expectedProp), `App.tsx missing ${expectedProp}`);
  }
});

test("10. Step 4C SttEnginesSection renders all 5 engines, 7 readiness dimensions, suppressed disallowed actions, permitted actions, progress & cancel", () => {
  const baseReport = ipcMod.buildBrowserPreviewSttProvisioningInventory();
  // Create a synthetic desktop inventory report (non-preview paths) exercising mixed states:
  // - qwen3-asr: dependency_unverified (pinned qwen-asr/transformers/accelerate, torch unresolved) -> Provision/Prefetch suppressed
  // - moonshine: synthetic permitted package_install_allowed & repair/remove allowed with active job -> shows Provision, Repair Env, Remove, ProgressBar, Cancel
  // - canary: synthetic env valid + prefetch_allowed + interrupted weights -> shows Prefetch Weights, Weights: Interrupted
  // - indicconformer & sravaani: gated_access_unavailable -> Gated – Unavailable, no functional Provision/Prefetch
  const syntheticProv = {
    schema_version: 1,
    managed_stt_root: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\stt_engines",
    managed_stt_root_exists: true,
    python_envs_root: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\python_envs",
    active_python_path: "C:\\Python312\\python.exe",
    active_python_ready: true,
    warnings: [],
    engines: baseReport.engines.map((e) => {
      if (e.engine_id === "moonshine") {
        return {
          ...e,
          environment_integrity: "valid",
          environment_path: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\python_envs\\stt-moonshine",
          dependency_verification: "verified_ready",
          package_installation: "not_installed",
          package_install_allowed: true,
          repair_allowed: true,
          remove_allowed: true,
          model_dir: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\stt_engines\\moonshine",
          unresolved_packages: [],
        };
      }
      if (e.engine_id === "canary") {
        return {
          ...e,
          environment_integrity: "valid",
          environment_path: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\python_envs\\stt-canary",
          dependency_verification: "verified_ready",
          package_installation: "verified",
          model_download: "interrupted",
          model_integrity: "invalid",
          prefetch_allowed: true,
          repair_allowed: true,
          remove_allowed: true,
          model_dir: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\stt_engines\\canary",
          unresolved_packages: [],
        };
      }
      return {
        ...e,
        model_dir: `C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\stt_engines\\${e.engine_id}`,
      };
    }),
  };

  const html = renderToStaticMarkup(
    React.createElement(SttEnginesSection, {
      state: { report: null, loading: false, error: null },
      onRefresh: async () => {},
      provisioningState: { report: syntheticProv, loading: false, error: null },
      activeSttOperations: {
        "stt-op-7": {
          operation_id: "stt-op-7",
          engine_id: "canary",
          operation_kind: "prefetch",
          found: true,
          active: true,
          cancelled: false,
          stage: "Downloading verified snapshot...",
          pct: 42,
          got_bytes: 1024,
          total_bytes: 4096,
          done: false,
          error: null,
        },
      },
      lastSttOutcomes: {
        "qwen3-asr": {
          operationId: "stt-op-2",
          engineId: "qwen3-asr",
          status: "blocked",
          message: "Blocked: unresolved torch pin",
        },
      },
      onRefreshProvisioning: async () => {},
      onInspectEngineStatus: async () => {},
      onProvisionEngine: async () => {},
      onPrefetchEngine: async () => {},
      onRequestRepairEngine: () => {},
      onRequestRemoveEngine: () => {},
      onCancelSttOperation: async () => {},
    })
  );

  // All 5 engines rendered
  for (const id of ["qwen3-asr", "moonshine", "canary", "indicconformer", "sravaani"]) {
    assert.match(html, new RegExp(`ID: ${id}`));
  }

  // Multi-dimensional readiness pills & CPU-only note
  assert.match(html, /Torch: CPU-only baseline/);
  assert.match(html, /Env: Missing/);
  assert.match(html, /Env: Valid/);
  assert.match(html, /Pins: Dependency Unverified/);
  assert.match(html, /Pins: Verified/);
  assert.match(html, /Packages: Not Installed/);
  assert.match(html, /Packages: Verified/);
  assert.match(html, /Weights: Interrupted/);
  assert.match(html, /Integrity: Invalid/);
  assert.match(html, /Gated – Unavailable/);
  assert.match(html, /Not Ready/);

  // Only moonshine has Provision button; only canary has Prefetch Weights (disabled while activeOp runs) & Cancel
  const provisionAriaMatches = [...html.matchAll(/aria-label="Provision ([^"]+)"/g)].map((m) => m[1]);
  assert.deepEqual(provisionAriaMatches, ["Moonshine Medium"]);

  const prefetchAriaMatches = [...html.matchAll(/aria-label="Prefetch weights for ([^"]+)"/g)].map((m) => m[1]);
  assert.deepEqual(prefetchAriaMatches, ["NVIDIA Canary 1B v2"]);

  const cancelAriaMatches = [...html.matchAll(/aria-label="Cancel operation for ([^"]+)"/g)].map((m) => m[1]);
  assert.deepEqual(cancelAriaMatches, ["NVIDIA Canary 1B v2"]);

  // Blocked outcome & active progress bar rendered
  assert.match(html, /Downloading verified snapshot\.\.\./);
  assert.match(html, /Last run: Blocked: unresolved torch pin/);
});

test("11. Step 4C SttEnginesSection never exposes functional Provision/Prefetch controls for fail-closed desktop inventory & supports Retry on error", () => {
  const realPathReport = {
    ...ipcMod.buildBrowserPreviewSttProvisioningInventory(),
    managed_stt_root: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\stt_engines",
    managed_stt_root_exists: false,
    python_envs_root: "C:\\Users\\Test\\AppData\\Local\\com.independent.flexproductmanager\\python_envs",
  };

  const failClosedHtml = renderToStaticMarkup(
    React.createElement(SttEnginesSection, {
      state: { report: null, loading: false, error: null },
      onRefresh: async () => {},
      provisioningState: { report: realPathReport, loading: false, error: null },
      onRefreshProvisioning: async () => {},
      onInspectEngineStatus: async () => {},
      onProvisionEngine: async () => {},
      onPrefetchEngine: async () => {},
      onRequestRepairEngine: () => {},
      onRequestRemoveEngine: () => {},
      onCancelSttOperation: async () => {},
    })
  );

  // Every engine in baseline fail-closed state must NOT render Provision, Prefetch Weights, Repair Env, or Remove buttons
  assert.doesNotMatch(failClosedHtml, />Provision</);
  assert.doesNotMatch(failClosedHtml, />Prefetch Weights</);
  assert.doesNotMatch(failClosedHtml, />Repair Env</);
  assert.doesNotMatch(failClosedHtml, />Remove</);
  assert.match(failClosedHtml, /Check Status/);

  // Scan error renders role="alert" and Retry Scan button
  const errorHtml = renderToStaticMarkup(
    React.createElement(SttEnginesSection, {
      state: { report: null, loading: false, error: null },
      onRefresh: async () => {},
      provisioningState: {
        report: null,
        loading: false,
        error: "Sanitized STT provisioning scan failure",
      },
      onRefreshProvisioning: async () => {},
    })
  );
  assert.match(errorHtml, /role="alert"/);
  assert.match(errorHtml, /Sanitized STT provisioning scan failure/);
  assert.match(errorHtml, /Retry Scan/);
});

test("12. Step 4C IPC wrappers validate engine allowlist, confirmation, op IDs, browser-preview gating, and exact Tauri commands", async () => {
  delete globalThis.window;

  const previewInv = await ipcMod.inspectSttProvisioningInventory();
  assert.equal(previewInv.engines.length, 5);
  assert.ok(previewInv.managed_stt_root.startsWith("browser-preview"));
  assert.ok(previewInv.engines.every((e) => !e.package_install_allowed && !e.prefetch_allowed && !e.engine_ready));
  assert.equal(previewInv.engines.find((e) => e.engine_id === "indicconformer")?.gated_access, "unavailable_gated");

  const singlePreview = await ipcMod.inspectSttEngineStatus("qwen3-asr");
  assert.equal(singlePreview.engine_id, "qwen3-asr");

  // Mutating calls fail closed outside desktop Tauri runtime
  await assert.rejects(() => ipcMod.provisionSttEngine("qwen3-asr", "stt-op-1"), /desktop Tauri runtime/);
  await assert.rejects(() => ipcMod.prefetchSttEngineWeights("canary", "stt-op-2"), /desktop Tauri runtime/);
  await assert.rejects(() => ipcMod.repairSttEngineEnvironment("moonshine", true, null, "stt-op-3"), /desktop Tauri runtime/);
  await assert.rejects(() => ipcMod.removeSttEngineEnvironment("moonshine", true, "stt-op-4"), /desktop Tauri runtime/);

  const cancelPreview = await ipcMod.cancelSttOperation("stt-op-1");
  assert.equal(cancelPreview.found, false);
  assert.equal(cancelPreview.cancelled, false);

  // Switch to Tauri runtime mock and verify client validation + exact command dispatch
  globalThis.window = { __TAURI_INTERNALS__: {} };
  recordedInvokes.length = 0;
  try {
    await assert.rejects(() => ipcMod.inspectSttEngineStatus("unknown-engine"), /allowlist/i);
    await assert.rejects(() => ipcMod.provisionSttEngine(" qwen3-asr ", "op-1"), /allowlist/i);
    await assert.rejects(() => ipcMod.repairSttEngineEnvironment("qwen3-asr", false), /Explicit confirmation/);
    await assert.rejects(() => ipcMod.removeSttEngineEnvironment("qwen3-asr", false), /Explicit confirmation/);
    await assert.rejects(() => ipcMod.cancelSttOperation("   "), /Invalid STT operation ID/);
    await assert.rejects(() => ipcMod.getSttOperationStatus(" op-1"), /Invalid STT operation ID/);
    assert.equal(recordedInvokes.length, 0);

    await ipcMod.inspectSttProvisioningInventory();
    await ipcMod.inspectSttEngineStatus("qwen3-asr");
    await ipcMod.provisionSttEngine("qwen3-asr", "stt-op-10");
    await ipcMod.prefetchSttEngineWeights("canary", "stt-op-11");
    await ipcMod.repairSttEngineEnvironment("moonshine", true, null, "stt-op-12");
    await ipcMod.removeSttEngineEnvironment("moonshine", true, "stt-op-13");
    await ipcMod.cancelSttOperation("stt-op-11");
    await ipcMod.getSttOperationStatus("stt-op-11");

    assert.deepEqual(
      recordedInvokes.map((r) => r.cmd),
      [
        "inspect_stt_provisioning_inventory",
        "inspect_stt_engine_status",
        "provision_stt_engine",
        "prefetch_stt_engine_weights",
        "repair_stt_engine_environment",
        "remove_stt_engine_environment",
        "cancel_stt_operation",
        "get_stt_operation_status",
      ]
    );
    assert.deepEqual(recordedInvokes[4].args, {
      engineId: "moonshine",
      confirmed: true,
      overrideBasePython: null,
      operationId: "stt-op-12",
    });
    assert.deepEqual(recordedInvokes[5].args, {
      engineId: "moonshine",
      confirmed: true,
      operationId: "stt-op-13",
    });
  } finally {
    delete globalThis.window;
  }
});

test("13. Step 4C AddonsScreen and App.tsx wire sttProvisioningState and all STT provisioning actions", () => {
  delete globalThis.window;
  const provReport = ipcMod.buildBrowserPreviewSttProvisioningInventory();
  const addonsHtml = renderToStaticMarkup(
    React.createElement(AddonsScreen, {
      ...baseAddonsScreenProps({
        sttEnginesState: {
          report: ipcMod.buildBrowserPreviewSttEnginesReport(),
          loading: false,
          error: null,
        },
        sttProvisioningState: {
          report: provReport,
          loading: false,
          error: null,
        },
        activeSttOperations: {},
        lastSttOutcomes: {},
        onRefreshSttProvisioning: async () => {},
        onInspectSttEngineStatus: async () => {},
        onProvisionSttEngine: async () => {},
        onPrefetchSttEngine: async () => {},
        onRequestRepairSttEngine: () => {},
        onRequestRemoveSttEngine: () => {},
        onCancelSttOperation: async () => {},
      }),
    })
  );
  assert.match(addonsHtml, /Managed STT root:/);
  assert.match(addonsHtml, /Check Status/);

  const appSource = fs.readFileSync(path.join(projectRoot, "src/App.tsx"), "utf8");
  for (const expectedWiring of [
    "sttProvisioningState={sttProvisioningState}",
    "activeSttOperations={activeSttOperations}",
    "lastSttOutcomes={lastSttOutcomes}",
    "onRefreshSttProvisioning={refreshSttProvisioning}",
    "onInspectSttEngineStatus={handleInspectSttEngineStatus}",
    "onProvisionSttEngine={handleProvisionSttEngine}",
    "onPrefetchSttEngine={handlePrefetchSttEngine}",
    "onRequestRepairSttEngine={handleRequestRepairSttEngine}",
    "onRequestRemoveSttEngine={handleRequestRemoveSttEngine}",
    "onCancelSttOperation={handleCancelSttOperation}",
  ]) {
    assert.ok(appSource.includes(expectedWiring), `App.tsx missing ${expectedWiring}`);
  }
});

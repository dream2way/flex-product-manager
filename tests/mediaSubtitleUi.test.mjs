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

const mediaUi = loadTsModule(path.join(projectRoot, "src/utils/mediaSubtitleUi.ts"));
const ipc = loadTsModule(path.join(projectRoot, "src/services/ipc.ts"));
const { MediaSubtitleWorkflowSection } = loadTsModule(
  path.join(projectRoot, "src/components/MediaSubtitleWorkflowSection.tsx")
);
const { AddonsScreen } = loadTsModule(
  path.join(projectRoot, "src/screens/AddonsScreen.tsx")
);

test("mediaSubtitleUi validates timestamps, rejects overlap/empty, and formats Tamil Unicode SRT/VTT", () => {
  const validSegments = [
    {
      index: 1,
      start_ms: 1200,
      end_ms: 3450,
      text: "வணக்கம் team, invoice ₹1,500.75 (100%)",
    },
    {
      index: 2,
      start_ms: 3600,
      end_ms: 6100,
      text: "அடுத்து Export செய்யலாம்.",
    },
  ];

  assert.deepEqual(mediaUi.validateSubtitleSegmentsClient(validSegments), {
    valid: true,
    error: null,
  });

  const badEnd = [{ index: 1, start_ms: 2000, end_ms: 2000, text: "equal" }];
  assert.equal(mediaUi.validateSubtitleSegmentsClient(badEnd).valid, false);

  const overlap = [
    validSegments[0],
    { index: 2, start_ms: 3000, end_ms: 5000, text: "overlap" },
  ];
  assert.equal(mediaUi.validateSubtitleSegmentsClient(overlap).valid, false);

  const srt = mediaUi.formatSubtitlesClient(validSegments, "srt");
  assert.equal(srt.valid, true);
  assert.match(srt.content, /00:00:01,200 --> 00:00:03,450/);
  assert.ok(srt.content.includes("வணக்கம் team, invoice ₹1,500.75 (100%)"));

  const vtt = mediaUi.formatSubtitlesClient(validSegments, "vtt");
  assert.equal(vtt.valid, true);
  assert.ok(vtt.content.startsWith("WEBVTT\n\n"));
  assert.match(vtt.content, /00:00:03\.600 --> 00:00:06\.100/);
  assert.ok(vtt.content.includes("அடுத்து Export செய்யலாம்."));
});

test("mediaSubtitleUi gates extraction and transcription truthfully when FFmpeg or STT unavailable", () => {
  assert.equal(mediaUi.canStartAudioExtraction(false, true, false, false), false);
  assert.equal(mediaUi.canStartAudioExtraction(true, false, false, false), false);
  assert.equal(mediaUi.canStartAudioExtraction(true, true, true, false), false);
  assert.equal(mediaUi.canStartAudioExtraction(true, true, false, false), true);

  assert.equal(mediaUi.canStartTranscription(true, false, false, false), false);
  assert.equal(mediaUi.canStartTranscription(false, true, false, false), false);
  assert.equal(mediaUi.canStartTranscription(true, true, false, false), true);

  const preview = ipc.buildBrowserPreviewMediaReadiness();
  assert.equal(preview.ffmpeg.available, false);
  assert.equal(preview.stt.any_usable_stt_runtime, false);
  assert.equal(
    mediaUi.mediaFfmpegStatusBadge(preview.ffmpeg).label,
    "FFmpeg Not Installed"
  );
  assert.equal(
    mediaUi.mediaSttReadinessBadge(preview.stt).label,
    "No Usable STT Runtime"
  );
});

test("MediaSubtitleWorkflowSection renders fail-closed readiness and zero fabricated segments", () => {
  const html = renderToStaticMarkup(
    React.createElement(MediaSubtitleWorkflowSection, {
      readiness: {
        default_output_dir: "C:\\Users\\Test\\AppData\\Local\\flex\\media_subtitles",
        supported_video_extensions: ["mp4", "mov", "mkv", "avi", "webm", "m4v"],
        supported_subtitle_formats: ["srt", "vtt"],
        ffmpeg: {
          available: false,
          install_state: "not_installed",
          executable_path: null,
          detected_version: null,
          publisher_authenticity_verified: false,
          tools_root: "C:\\Users\\Test\\AppData\\Local\\flex\\tools",
          note: "FFmpeg is not installed in managed tools directory.",
        },
        stt: {
          any_usable_stt_runtime: false,
          ready_engine_ids: [],
          ready_whisper_model_ids: [],
          python_captions_verified: false,
          active_python_path: null,
          hma_legal_blocked_note: "Hima-ASR-ONNX remains excluded pending legal review.",
          blocker_summary: "No usable verified STT runtime or model is currently provisioned.",
        },
      },
      loadingReadiness: false,
      readinessError: null,
      activeExtractOperationId: null,
      onRefreshReadiness: async () => {},
      onPickVideoFile: async () => null,
      onInspectVideoFile: async () => null,
      onPickOutputDir: async () => null,
      onExtractAudio: async () => null,
      onCancelExtraction: async () => {},
      onTranscribeAudio: async () => null,
      onExportSubtitles: async () => null,
      onOpenFolder: async () => {},
      onToast: () => {},
    })
  );

  assert.ok(html.includes("Video Audio Extraction"));
  assert.ok(html.includes("FFmpeg Not Installed"));
  assert.ok(html.includes("No Usable STT Runtime"));
  assert.ok(html.includes("Hima-ASR-ONNX remains excluded"));
  assert.ok(html.includes("No generated subtitle segments yet."));
});

test("AddonsScreen integrates MediaSubtitleWorkflowSection under models filter without duplicate shell", () => {
  const html = renderToStaticMarkup(
    React.createElement(AddonsScreen, {
      filter: "models",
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
      mediaReadinessState: {
        report: ipc.buildBrowserPreviewMediaReadiness(),
        loading: false,
        error: null,
      },
    })
  );

  assert.ok(html.includes("data-testid=\"media-subtitle-workflow-section\""));
  assert.ok(!html.includes("class=\"sidebar\""));
});

test("media IPC wrappers enforce browser-preview gates, op-ID checks, and exact Tauri commands", async () => {
  recordedInvokes.length = 0;
  await assert.rejects(() => ipc.cancelMediaOperation("  "), /Invalid media operation ID/);
  await assert.rejects(() => ipc.inspectVideoInputFile("   "), /desktop Tauri runtime/);
  await assert.rejects(() => ipc.extractAudioFromVideo("   "), /desktop Tauri runtime/);
  assert.equal(recordedInvokes.length, 0);

  globalThis.window = { __TAURI_INTERNALS__: {} };
  try {
    await ipc.inspectVideoInputFile("C:\\Users\\Admin\\Downloads\\IMG_5981.MOV");
    await ipc.extractAudioFromVideo(
      "C:\\Users\\Admin\\Downloads\\IMG_5981.MOV",
      "C:\\Temp\\out",
      "op-mov-1"
    );
    await ipc.cancelMediaOperation("op-mov-1");
    assert.deepEqual(
      recordedInvokes.map((r) => r.cmd),
      [
        "inspect_video_input_file",
        "extract_audio_from_video_command",
        "cancel_media_operation",
      ]
    );
  } finally {
    delete globalThis.window;
  }
});

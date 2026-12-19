import React, { useMemo, useState } from "react";
import { ProgressBar } from "./ProgressBar";
import { SegmentedControl } from "./SegmentedControl";
import { StatusPill, TagBadge } from "./StatusPill";
import type {
  BusyJob,
  ExportedSubtitlesResult,
  ExtractedAudioInfo,
  MediaSubtitleReadinessSnapshot,
  SubtitleFormat,
  SubtitleSegment,
  TranscriptionLanguage,
  VideoInputInspection,
} from "../types/app";
import {
  canStartAudioExtraction,
  canStartTranscription,
  formatMediaDuration,
  formatSubtitlesClient,
  mediaFfmpegStatusBadge,
  mediaSttReadinessBadge,
  validateSubtitleSegmentsClient,
} from "../utils/mediaSubtitleUi";
import { formatDiscoveryBytes, isBrowserPreviewPath } from "../utils/milestone6Ui";

interface MediaSubtitleWorkflowSectionProps {
  readiness: MediaSubtitleReadinessSnapshot | null;
  loadingReadiness: boolean;
  readinessError: string | null;
  extractionJob?: BusyJob;
  activeExtractOperationId: string | null;
  onRefreshReadiness: () => Promise<void>;
  onPickVideoFile: () => Promise<string | null>;
  onInspectVideoFile: (videoPath: string) => Promise<VideoInputInspection | null>;
  onPickOutputDir: (initialDir?: string) => Promise<string | null>;
  onExtractAudio: (
    videoPath: string,
    outputDir: string | null,
    operationId: string
  ) => Promise<ExtractedAudioInfo | null>;
  onCancelExtraction: (operationId: string) => Promise<void>;
  onTranscribeAudio: (
    audioPath: string,
    language: TranscriptionLanguage,
    engineId: string | null,
    operationId: string
  ) => Promise<SubtitleSegment[] | null>;
  onExportSubtitles: (
    outputDir: string | null,
    baseName: string,
    format: SubtitleFormat,
    segments: SubtitleSegment[]
  ) => Promise<ExportedSubtitlesResult | null>;
  onOpenFolder: (path: string) => Promise<void>;
  onToast: (msg: string, err?: boolean) => void;
}

export const MediaSubtitleWorkflowSection: React.FC<
  MediaSubtitleWorkflowSectionProps
> = ({
  readiness,
  loadingReadiness,
  readinessError,
  extractionJob,
  activeExtractOperationId,
  onRefreshReadiness,
  onPickVideoFile,
  onInspectVideoFile,
  onPickOutputDir,
  onExtractAudio,
  onCancelExtraction,
  onTranscribeAudio,
  onExportSubtitles,
  onOpenFolder,
  onToast,
}) => {
  const [videoPathInput, setVideoPathInput] = useState("");
  const [videoInfo, setVideoInfo] = useState<VideoInputInspection | null>(null);
  const [outputDirInput, setOutputDirInput] = useState("");
  const [extractedAudio, setExtractedAudio] =
    useState<ExtractedAudioInfo | null>(null);
  const [language, setLanguage] = useState<TranscriptionLanguage>("ta-en");
  const [segments, setSegments] = useState<SubtitleSegment[]>([]);
  const [subtitleFormat, setSubtitleFormat] = useState<SubtitleFormat>("srt");
  const [exportBaseName, setExportBaseName] = useState("captions");
  const [showRawPreview, setShowRawPreview] = useState(false);
  const [lastExport, setLastExport] = useState<ExportedSubtitlesResult | null>(
    null
  );
  const [busyAction, setBusyAction] = useState(false);
  const [workflowError, setWorkflowError] = useState<string | null>(null);

  const previewMode = isBrowserPreviewPath(readiness?.default_output_dir);
  const effectiveOutputDir =
    outputDirInput.trim() || readiness?.default_output_dir || "";

  const ffmpegBadge = readiness
    ? mediaFfmpegStatusBadge(readiness.ffmpeg)
    : null;
  const sttBadge = readiness ? mediaSttReadinessBadge(readiness.stt) : null;

  const extractAllowed =
    readiness !== null &&
    canStartAudioExtraction(
      readiness.ffmpeg.available,
      Boolean(videoInfo?.valid),
      busyAction || Boolean(activeExtractOperationId),
      previewMode
    );

  const transcribeAllowed =
    readiness !== null &&
    canStartTranscription(
      Boolean(extractedAudio),
      readiness.stt.any_usable_stt_runtime,
      busyAction || Boolean(activeExtractOperationId),
      previewMode
    );

  const segmentCheck = useMemo(
    () => validateSubtitleSegmentsClient(segments),
    [segments]
  );
  const formattedPreview = useMemo(
    () => formatSubtitlesClient(segments, subtitleFormat),
    [segments, subtitleFormat]
  );

  const handleBrowseVideo = async () => {
    const picked = await onPickVideoFile();
    if (!picked) return;
    setVideoPathInput(picked);
    setWorkflowError(null);
    setBusyAction(true);
    try {
      const inspected = await onInspectVideoFile(picked);
      setVideoInfo(inspected);
      if (inspected) {
        const stem = inspected.filename.replace(/\.[^.]+$/, "");
        if (stem) setExportBaseName(stem);
      }
    } finally {
      setBusyAction(false);
    }
  };

  const handleInspectVideoClick = async () => {
    if (!videoPathInput.trim()) {
      onToast("Select or enter a local video file path first.", true);
      return;
    }
    setWorkflowError(null);
    setBusyAction(true);
    try {
      const inspected = await onInspectVideoFile(videoPathInput.trim());
      setVideoInfo(inspected);
      if (inspected) {
        const stem = inspected.filename.replace(/\.[^.]+$/, "");
        if (stem) setExportBaseName(stem);
      }
    } finally {
      setBusyAction(false);
    }
  };

  const handleBrowseOutputDir = async () => {
    const picked = await onPickOutputDir(effectiveOutputDir || undefined);
    if (picked) setOutputDirInput(picked);
  };

  const handleExtractAudioClick = async () => {
    if (!videoInfo?.path) return;
    setWorkflowError(null);
    setBusyAction(true);
    const opId = `media-ext-${Date.now()}`;
    try {
      const audio = await onExtractAudio(
        videoInfo.path,
        outputDirInput.trim() || null,
        opId
      );
      if (audio) {
        setExtractedAudio(audio);
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setWorkflowError(msg);
    } finally {
      setBusyAction(false);
    }
  };

  const handleTranscribeClick = async () => {
    if (!extractedAudio) return;
    setWorkflowError(null);
    setBusyAction(true);
    const opId = `media-stt-${Date.now()}`;
    try {
      const engineId = readiness?.stt.ready_engine_ids[0] ?? null;
      const resultSegments = await onTranscribeAudio(
        extractedAudio.path,
        language,
        engineId,
        opId
      );
      if (resultSegments) {
        setSegments(resultSegments);
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setWorkflowError(msg);
    } finally {
      setBusyAction(false);
    }
  };

  const handleSegmentChange = (
    idx: number,
    patch: Partial<SubtitleSegment>
  ) => {
    setSegments((prev) =>
      prev.map((seg, pos) => (pos === idx ? { ...seg, ...patch } : seg))
    );
  };

  const handleRemoveSegment = (idx: number) => {
    setSegments((prev) =>
      prev
        .filter((_, pos) => pos !== idx)
        .map((seg, pos) => ({ ...seg, index: pos + 1 }))
    );
  };

  const handleExportClick = async () => {
    if (!segmentCheck.valid) {
      onToast(segmentCheck.error ?? "Subtitle segments are invalid.", true);
      return;
    }
    setWorkflowError(null);
    setBusyAction(true);
    try {
      const res = await onExportSubtitles(
        outputDirInput.trim() || null,
        exportBaseName.trim() || "subtitles",
        subtitleFormat,
        segments
      );
      if (res) {
        setLastExport(res);
      }
    } finally {
      setBusyAction(false);
    }
  };

  return (
    <div data-testid="media-subtitle-workflow-section">
      <div className="sect-head">
        <h2>Video Audio Extraction &amp; Subtitles</h2>
        <div className="right" style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <TagBadge>Local Media Pipeline</TagBadge>
          {previewMode && <TagBadge tone="evidence">Browser Preview</TagBadge>}
          {ffmpegBadge && (
            <StatusPill tone={ffmpegBadge.tone}>{ffmpegBadge.label}</StatusPill>
          )}
          {sttBadge && (
            <StatusPill tone={sttBadge.tone}>{sttBadge.label}</StatusPill>
          )}
          <button
            type="button"
            className="sm"
            disabled={loadingReadiness}
            onClick={() => void onRefreshReadiness()}
          >
            {loadingReadiness ? "Checking…" : "Refresh Status"}
          </button>
        </div>
      </div>

      <div className="callout" style={{ marginBottom: 10 }}>
        <strong>Clean-Room Media Workflow:</strong> Reference 3.0.4 provisions{" "}
        <code>bin:ffmpeg</code>, Python, and STT weights for external Adobe CEP
        panels. This local section validates video inputs, extracts 16 kHz mono WAV
        via verified local <code>ffmpeg.exe</code>, checks actual STT model
        readiness (without fabricating transcripts), and exports validated UTF-8{" "}
        <code>.srt</code> / <code>.vtt</code> files preserving Tamil Unicode and
        numeric digits.
      </div>

      {readinessError && (
        <div
          className="callout"
          role="alert"
          style={{ color: "var(--bad)", marginBottom: 10 }}
        >
          <strong>Readiness Check Failed:</strong> {readinessError}
        </div>
      )}

      {workflowError && (
        <div
          className="callout"
          role="alert"
          style={{ color: "var(--bad)", marginBottom: 10 }}
        >
          <strong>Workflow Notice:</strong> {workflowError}
        </div>
      )}

      <div className="card">
        {readiness && (
          <div style={{ marginBottom: 12 }}>
            <div style={{ fontSize: 12, color: "var(--muted)", marginBottom: 4 }}>
              <strong>FFmpeg (`bin:ffmpeg`):</strong> {readiness.ffmpeg.note}
            </div>
            <div style={{ fontSize: 12, color: "var(--muted)" }}>
              <strong>STT Runtime Readiness:</strong>{" "}
              {readiness.stt.blocker_summary} ({readiness.stt.hma_legal_blocked_note})
            </div>
          </div>
        )}

        <div className="inline-bar" style={{ marginTop: 0 }}>
          <input
            type="text"
            aria-label="Video file path"
            placeholder="Select local video file (.mp4, .mov, .mkv, .avi, .webm, .m4v)"
            value={videoPathInput}
            onChange={(e) => setVideoPathInput(e.target.value)}
          />
          <button
            type="button"
            className="sm"
            disabled={busyAction || previewMode}
            onClick={() => void handleBrowseVideo()}
          >
            Browse Video…
          </button>
          <button
            type="button"
            className="sm"
            disabled={busyAction || previewMode}
            onClick={() => void handleInspectVideoClick()}
          >
            Validate Video
          </button>
        </div>

        {videoInfo && (
          <div className="callout" style={{ marginTop: 10, marginBottom: 10 }}>
            <strong>Selected Video:</strong> <code>{videoInfo.filename}</code> ·{" "}
            {videoInfo.format_label} · {formatDiscoveryBytes(videoInfo.size_bytes)}
            <div style={{ marginTop: 4, fontSize: 12, color: "var(--muted)" }}>
              {videoInfo.notes.join(" · ")}
            </div>
          </div>
        )}

        <div className="inline-bar" style={{ marginTop: 8 }}>
          <input
            type="text"
            aria-label="Media output directory"
            placeholder="Audio & subtitle output folder (defaults to managed media_subtitles dir)"
            value={outputDirInput}
            onChange={(e) => setOutputDirInput(e.target.value)}
          />
          <button
            type="button"
            className="sm"
            disabled={busyAction || previewMode}
            onClick={() => void handleBrowseOutputDir()}
          >
            Output Folder…
          </button>
          <button
            type="button"
            className="sm primary"
            disabled={!extractAllowed}
            title={
              !readiness?.ffmpeg.available
                ? "Requires verified bin:ffmpeg in managed tools directory"
                : !videoInfo?.valid
                ? "Select and validate a supported video file first"
                : "Extract 16 kHz mono WAV audio"
            }
            onClick={() => void handleExtractAudioClick()}
          >
            Extract Audio (WAV)
          </button>
          {activeExtractOperationId && (
            <button
              type="button"
              className="sm danger"
              onClick={() => void onCancelExtraction(activeExtractOperationId)}
            >
              Cancel Extraction
            </button>
          )}
        </div>

        {extractionJob && !extractionJob.done && (
          <div style={{ marginTop: 10 }} role="status" aria-live="polite">
            <ProgressBar job={extractionJob} />
          </div>
        )}

        {extractedAudio && (
          <div className="callout" style={{ marginTop: 10, marginBottom: 10 }}>
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 8 }}>
              <div>
                <strong>Extracted Audio (Preserved):</strong>{" "}
                <code>{extractedAudio.filename}</code> · {extractedAudio.sample_rate_hz}{" "}
                Hz · {extractedAudio.channels} ch · {extractedAudio.bits_per_sample}
                -bit PCM · {formatMediaDuration(extractedAudio.duration_seconds)} ·{" "}
                {formatDiscoveryBytes(extractedAudio.size_bytes)}
              </div>
              <button
                type="button"
                className="sm"
                onClick={() => void onOpenFolder(effectiveOutputDir)}
              >
                Open Folder
              </button>
            </div>
            <div style={{ marginTop: 4, fontSize: 12, color: "var(--muted)" }}>
              Path: <code>{extractedAudio.path}</code> · SHA-256:{" "}
              <code>{extractedAudio.sha256.slice(0, 16)}…</code>
            </div>
          </div>
        )}

        <div
          className="inline-bar"
          style={{ marginTop: 10, display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}
        >
          <label style={{ fontSize: 12, color: "var(--muted)" }}>
            Language:{" "}
            <select
              aria-label="Subtitle transcription language"
              value={language}
              onChange={(e) =>
                setLanguage(e.target.value as TranscriptionLanguage)
              }
            >
              <option value="ta-en">Tamil + English (Code-Switched)</option>
              <option value="ta">Tamil (Unicode)</option>
              <option value="en">English</option>
            </select>
          </label>
          <button
            type="button"
            className="sm primary"
            disabled={!transcribeAllowed}
            onClick={() => void handleTranscribeClick()}
          >
            Generate Subtitles
          </button>
          {!readiness?.stt.any_usable_stt_runtime && (
            <span style={{ fontSize: 12, color: "var(--warn)" }}>
              Transcription paused until an approved STT runtime &amp; model are
              verified and provisioned. Extracted audio remains preserved.
            </span>
          )}
        </div>
      </div>

      <div className="sect-head" style={{ marginTop: 14 }}>
        <h2>Subtitle Preview, Editor &amp; Export</h2>
        <div className="right" style={{ display: "flex", gap: 8, alignItems: "center" }}>
          <TagBadge>{segments.length} segment(s)</TagBadge>
          {segments.length > 0 && (
            <StatusPill tone={segmentCheck.valid ? "ok" : "bad"}>
              {segmentCheck.valid ? "Valid" : "Invalid Timestamps"}
            </StatusPill>
          )}
          <SegmentedControl
            value={subtitleFormat}
            onChange={setSubtitleFormat}
            options={[
              { value: "srt", label: "SRT (.srt)" },
              { value: "vtt", label: "WebVTT (.vtt)" },
            ]}
          />
        </div>
      </div>

      <div className="card">
        {segments.length === 0 ? (
          <div className="empty">
            No generated subtitle segments yet. Run transcription once an approved
            STT engine is provisioned, or inspect readiness diagnostics above.
          </div>
        ) : (
          <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
            {segments.map((seg, idx) => (
              <div
                key={`${seg.index}-${idx}`}
                className="callout"
                style={{ margin: 0, display: "flex", flexDirection: "column", gap: 6 }}
              >
                <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                  <TagBadge>#{idx + 1}</TagBadge>
                  <label style={{ fontSize: 12 }}>
                    Start ms:{" "}
                    <input
                      type="number"
                      min={0}
                      value={seg.start_ms}
                      onChange={(e) =>
                        handleSegmentChange(idx, {
                          start_ms: Number(e.target.value) || 0,
                        })
                      }
                      style={{ width: 96 }}
                    />
                  </label>
                  <label style={{ fontSize: 12 }}>
                    End ms:{" "}
                    <input
                      type="number"
                      min={1}
                      value={seg.end_ms}
                      onChange={(e) =>
                        handleSegmentChange(idx, {
                          end_ms: Number(e.target.value) || 0,
                        })
                      }
                      style={{ width: 96 }}
                    />
                  </label>
                  <button
                    type="button"
                    className="xs danger"
                    onClick={() => handleRemoveSegment(idx)}
                  >
                    Remove
                  </button>
                </div>
                <textarea
                  aria-label={`Subtitle text segment ${idx + 1}`}
                  rows={2}
                  value={seg.text}
                  onChange={(e) =>
                    handleSegmentChange(idx, { text: e.target.value })
                  }
                  style={{ width: "100%" }}
                />
              </div>
            ))}
          </div>
        )}

        {segments.length > 0 && !segmentCheck.valid && segmentCheck.error && (
          <div style={{ color: "var(--bad)", marginTop: 8, fontSize: 12 }}>
            {segmentCheck.error}
          </div>
        )}

        <div className="inline-bar" style={{ marginTop: 10 }}>
          <input
            type="text"
            aria-label="Subtitle export base filename"
            placeholder="Output filename stem (without extension)"
            value={exportBaseName}
            onChange={(e) => setExportBaseName(e.target.value)}
          />
          <button
            type="button"
            className="sm"
            disabled={!formattedPreview.valid}
            onClick={() => setShowRawPreview((v) => !v)}
          >
            {showRawPreview ? "Hide Preview" : `Preview .${subtitleFormat}`}
          </button>
          <button
            type="button"
            className="sm primary"
            disabled={!segmentCheck.valid || busyAction || previewMode}
            onClick={() => void handleExportClick()}
          >
            Export .{subtitleFormat.toUpperCase()}
          </button>
        </div>

        {showRawPreview && formattedPreview.valid && (
          <pre
            className="callout"
            style={{
              marginTop: 10,
              marginBottom: 0,
              maxHeight: 180,
              overflow: "auto",
              whiteSpace: "pre-wrap",
            }}
          >
            {formattedPreview.content}
          </pre>
        )}

        {lastExport && (
          <div className="callout" style={{ marginTop: 10, marginBottom: 0 }}>
            <strong>Exported:</strong> <code>{lastExport.output_path}</code> (
            {lastExport.segment_count} segment(s), {lastExport.bytes_written} bytes,
            SHA-256 <code>{lastExport.sha256.slice(0, 16)}…</code>)
          </div>
        )}
      </div>
    </div>
  );
};

import type {
  ManagedFfmpegStatus,
  MediaSttReadinessReport,
  PillTone,
  SubtitleFormat,
  SubtitleSegment,
} from "../types/app";

export function formatMediaDuration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return "0:00";
  const rounded = Math.round(seconds * 10) / 10;
  const mins = Math.floor(rounded / 60);
  const rem = rounded - mins * 60;
  const secStr = rem < 10 ? `0${rem.toFixed(1)}` : rem.toFixed(1);
  return `${mins}:${secStr}`;
}

export function formatSubtitleTimestamp(
  ms: number,
  format: SubtitleFormat
): string {
  const clamped = Math.max(0, Math.floor(ms));
  const millis = clamped % 1000;
  const totalSec = Math.floor(clamped / 1000);
  const secs = totalSec % 60;
  const totalMin = Math.floor(totalSec / 60);
  const mins = totalMin % 60;
  const hours = Math.floor(totalMin / 60);
  const sep = format === "srt" ? "," : ".";
  return `${String(hours).padStart(2, "0")}:${String(mins).padStart(
    2,
    "0"
  )}:${String(secs).padStart(2, "0")}${sep}${String(millis).padStart(3, "0")}`;
}

export function validateSubtitleSegmentsClient(
  segments: SubtitleSegment[]
): { valid: boolean; error: string | null } {
  if (segments.length === 0) {
    return { valid: false, error: "No subtitle segments available yet." };
  }
  let prevEnd = 0;
  for (let i = 0; i < segments.length; i++) {
    const seg = segments[i];
    const num = i + 1;
    if (!Number.isFinite(seg.start_ms) || !Number.isFinite(seg.end_ms)) {
      return {
        valid: false,
        error: `Segment #${num} contains non-numeric timestamps.`,
      };
    }
    if (seg.start_ms < 0 || seg.end_ms <= seg.start_ms) {
      return {
        valid: false,
        error: `Segment #${num} end time must exceed start time.`,
      };
    }
    if (i > 0 && seg.start_ms < prevEnd) {
      return {
        valid: false,
        error: `Segment #${num} overlaps or precedes segment #${i}.`,
      };
    }
    if (!seg.text || seg.text.trim().length === 0) {
      return {
        valid: false,
        error: `Segment #${num} has empty subtitle text.`,
      };
    }
    prevEnd = seg.end_ms;
  }
  return { valid: true, error: null };
}

export function formatSubtitlesClient(
  segments: SubtitleSegment[],
  format: SubtitleFormat
): { valid: boolean; content: string; error: string | null } {
  const check = validateSubtitleSegmentsClient(segments);
  if (!check.valid) {
    return { valid: false, content: "", error: check.error };
  }
  const lines: string[] = [];
  if (format === "vtt") {
    lines.push("WEBVTT", "");
  }
  segments.forEach((seg, idx) => {
    const start = formatSubtitleTimestamp(seg.start_ms, format);
    const end = formatSubtitleTimestamp(seg.end_ms, format);
    const text = seg.text.replace(/\r\n/g, "\n").trim();
    if (format === "srt") {
      lines.push(String(idx + 1));
    }
    lines.push(`${start} --> ${end}`, text, "");
  });
  return { valid: true, content: `${lines.join("\n")}\n`, error: null };
}

export function mediaFfmpegStatusBadge(ffmpeg: ManagedFfmpegStatus): {
  label: string;
  tone: PillTone;
} {
  if (ffmpeg.available && ffmpeg.publisher_authenticity_verified) {
    return { label: "FFmpeg Verified", tone: "ok" };
  }
  if (ffmpeg.available) {
    return { label: "FFmpeg Local (Unverified Origin)", tone: "warn" };
  }
  if (ffmpeg.install_state === "probe_timed_out") {
    return { label: "FFmpeg Probe Timeout", tone: "bad" };
  }
  if (ffmpeg.install_state === "installed_invalid_binary") {
    return { label: "FFmpeg Invalid Binary", tone: "bad" };
  }
  return { label: "FFmpeg Not Installed", tone: "warn" };
}

export function mediaSttReadinessBadge(stt: MediaSttReadinessReport): {
  label: string;
  tone: PillTone;
} {
  if (stt.any_usable_stt_runtime) {
    return {
      label: `STT Ready (${stt.ready_engine_ids.length + stt.ready_whisper_model_ids.length})`,
      tone: "ok",
    };
  }
  return { label: "No Usable STT Runtime", tone: "warn" };
}

export function canStartAudioExtraction(
  ffmpegAvailable: boolean,
  videoValid: boolean,
  busy: boolean,
  previewMode: boolean
): boolean {
  return ffmpegAvailable && videoValid && !busy && !previewMode;
}

export function canStartTranscription(
  audioReady: boolean,
  sttUsable: boolean,
  busy: boolean,
  previewMode: boolean
): boolean {
  return audioReady && sttUsable && !busy && !previewMode;
}

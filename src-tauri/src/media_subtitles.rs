use crate::helper_binaries::{
    default_managed_tools_root, scan_helper_binaries_in_root, HelperBinaryDiscoveryStatus,
    HelperBinaryInstallState,
};
use crate::model_manager::{
    default_managed_models_root, scan_managed_models_in_root, ModelCategory, ModelInstallState,
};
use crate::panels::is_metadata_reparse_point;
use crate::python_environment::{
    check_ancestors_and_self_reparse_free, compute_file_sha256, default_managed_envs_root,
    next_staging_seq, resolve_windows_local_appdata, validate_managed_root_for, APP_IDENTIFIER,
};
use crate::python_manager::FEATURE_GROUPS;
use crate::storage::{
    canonicalize_existing_or_ancestor, inspect_pe_file_readonly, is_windows_reserved_name,
    validate_windows_local_path,
};
use crate::stt_provisioning::{
    default_managed_stt_root, inspect_stt_provisioning_inventory_in_roots, sanitize_stt_log_text,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const MEDIA_SUBTITLES_DIRNAME: &str = "media_subtitles";
pub const SUPPORTED_VIDEO_EXTENSIONS: &[&str] = &["mp4", "mov", "mkv", "avi", "webm", "m4v"];
pub const DEFAULT_FFMPEG_EXTRACT_TIMEOUT: Duration = Duration::from_secs(300);
pub const MAX_PROCESS_OUTPUT_BYTES: usize = 64 * 1024;
pub const MAX_INSPECTED_WAV_HEADER_BYTES: usize = 1024 * 1024;
pub const MAX_SUBTITLE_SEGMENTS: usize = 50_000;
const COLLISION_ATTEMPT_LIMIT: u32 = 999;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleFormat {
    Srt,
    Vtt,
}

impl SubtitleFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::Vtt => "vtt",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MediaSubtitleErrorKind {
    ValidationRejected,
    FfmpegMissing,
    FfmpegInvalid,
    ExtractionFailed,
    AudioInvalid,
    SttUnavailable,
    TranscriptionFailed,
    SubtitleInvalid,
    ExportFailed,
    Cancelled,
    TimedOut,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MediaSubtitleError {
    pub kind: MediaSubtitleErrorKind,
    pub code: String,
    pub message: String,
    pub hint: Option<String>,
    pub preserved_audio_path: Option<String>,
}

impl fmt::Display for MediaSubtitleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl MediaSubtitleError {
    pub fn new(
        kind: MediaSubtitleErrorKind,
        message: impl Into<String>,
        hint: Option<String>,
        preserved_audio_path: Option<String>,
    ) -> Self {
        let code = match kind {
            MediaSubtitleErrorKind::ValidationRejected => "invalid_input",
            MediaSubtitleErrorKind::FfmpegMissing => "ffmpeg_unavailable",
            MediaSubtitleErrorKind::FfmpegInvalid => "ffmpeg_invalid",
            MediaSubtitleErrorKind::ExtractionFailed => "extraction_failed",
            MediaSubtitleErrorKind::AudioInvalid => "audio_invalid",
            MediaSubtitleErrorKind::SttUnavailable => "stt_unavailable",
            MediaSubtitleErrorKind::TranscriptionFailed => "transcription_failed",
            MediaSubtitleErrorKind::SubtitleInvalid => "subtitle_invalid",
            MediaSubtitleErrorKind::ExportFailed => "export_failed",
            MediaSubtitleErrorKind::Cancelled => "operation_cancelled",
            MediaSubtitleErrorKind::TimedOut => "operation_timed_out",
        }
        .to_string();
        Self {
            kind,
            code,
            message: sanitize_stt_log_text(&message.into()),
            hint: hint.map(|h| sanitize_stt_log_text(&h)),
            preserved_audio_path,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VideoInputInspection {
    pub path: String,
    pub filename: String,
    pub extension: String,
    pub format_label: String,
    pub size_bytes: u64,
    pub valid: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExtractedAudioInfo {
    pub path: String,
    pub filename: String,
    pub container: String,
    pub audio_format_code: u16,
    pub channels: u16,
    pub sample_rate_hz: u32,
    pub byte_rate: u32,
    pub bits_per_sample: u16,
    pub data_bytes: u32,
    pub size_bytes: u64,
    pub duration_seconds: f64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ManagedFfmpegStatus {
    pub available: bool,
    pub install_state: HelperBinaryInstallState,
    pub executable_path: Option<String>,
    pub detected_version: Option<String>,
    pub publisher_authenticity_verified: bool,
    pub tools_root: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MediaSttReadinessReport {
    pub any_usable_stt_runtime: bool,
    pub ready_engine_ids: Vec<String>,
    pub ready_whisper_model_ids: Vec<String>,
    pub python_captions_verified: bool,
    pub active_python_path: Option<String>,
    pub hma_legal_blocked_note: String,
    pub blocker_summary: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MediaSubtitleReadinessSnapshot {
    pub default_output_dir: String,
    pub supported_video_extensions: Vec<String>,
    pub supported_subtitle_formats: Vec<SubtitleFormat>,
    pub ffmpeg: ManagedFfmpegStatus,
    pub stt: MediaSttReadinessReport,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AudioExtractionResult {
    pub video: VideoInputInspection,
    pub audio: ExtractedAudioInfo,
    pub ffmpeg_path: String,
    pub ffmpeg_authenticity_note: String,
    pub collision_resolved: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SubtitleSegment {
    pub index: usize,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SubtitleTranscriptionResult {
    pub engine_id: String,
    pub language: String,
    pub audio_path: String,
    pub segments: Vec<SubtitleSegment>,
    pub warnings: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExportedSubtitlesResult {
    pub output_path: String,
    pub format: SubtitleFormat,
    pub segment_count: usize,
    pub bytes_written: u64,
    pub sha256: String,
    pub collision_resolved: bool,
    pub message: String,
}

pub fn default_media_output_root() -> Result<PathBuf, String> {
    let local_appdata = resolve_windows_local_appdata()?;
    Ok(local_appdata
        .join(APP_IDENTIFIER)
        .join(MEDIA_SUBTITLES_DIRNAME))
}

fn validate_local_regular_file(raw_path: &str, label: &str) -> Result<PathBuf, String> {
    let candidate = validate_windows_local_path(raw_path)?;
    let meta = fs::symlink_metadata(&candidate).map_err(|e| {
        format!(
            "{} '{}' cannot be accessed: {}",
            label,
            candidate.display(),
            e
        )
    })?;
    if is_metadata_reparse_point(&meta) {
        return Err(format!(
            "{} '{}' is a Windows reparse point/symlink and is rejected.",
            label,
            candidate.display()
        ));
    }
    if !meta.is_file() {
        return Err(format!(
            "{} '{}' is not a regular file.",
            label,
            candidate.display()
        ));
    }
    check_ancestors_and_self_reparse_free(&candidate, true)?;
    let canon = canonicalize_existing_or_ancestor(&candidate)?;
    check_ancestors_and_self_reparse_free(&canon, true)?;
    Ok(canon)
}

fn detect_container_signature(header: &[u8], ext: &str) -> (&'static str, Option<String>) {
    if header.len() >= 12 && &header[4..8] == b"ftyp" {
        let label = match ext {
            "mov" => "QuickTime / MOV container (ISO BMFF)",
            "m4v" => "M4V container (ISO BMFF)",
            _ => "MP4 container (ISO BMFF)",
        };
        return (label, None);
    }
    if header.len() >= 4 && header[..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        let label = if ext == "webm" {
            "WebM container (EBML)"
        } else {
            "Matroska MKV container (EBML)"
        };
        return (label, None);
    }
    if header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"AVI " {
        return ("AVI container (RIFF)", None);
    }
    let fallback = match ext {
        "mp4" => "MP4 file (extension validated; header signature unconfirmed)",
        "mov" => "MOV file (extension validated; header signature unconfirmed)",
        "mkv" => "MKV file (extension validated; header signature unconfirmed)",
        "avi" => "AVI file (extension validated; header signature unconfirmed)",
        "webm" => "WebM file (extension validated; header signature unconfirmed)",
        "m4v" => "M4V file (extension validated; header signature unconfirmed)",
        _ => "Unknown",
    };
    (
        fallback,
        Some(
            "Container header magic bytes did not match typical signature; actual stream decoding will be verified by FFmpeg.".to_string(),
        ),
    )
}

/// Validates a local video path, checks extension support against `SUPPORTED_VIDEO_EXTENSIONS`,
/// and reads basic size/container header metadata without launching external tools.
pub fn inspect_video_input(raw_path: &str) -> Result<VideoInputInspection, MediaSubtitleError> {
    let canon = validate_local_regular_file(raw_path, "Video input").map_err(|e| {
        MediaSubtitleError::new(MediaSubtitleErrorKind::ValidationRejected, e, None, None)
    })?;

    let filename = canon
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| {
            MediaSubtitleError::new(
                MediaSubtitleErrorKind::ValidationRejected,
                "Video filename is not valid UTF-8.",
                None,
                None,
            )
        })?
        .to_string();

    if is_windows_reserved_name(&filename) {
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::ValidationRejected,
            format!(
                "Video filename '{}' is a reserved Windows device name.",
                filename
            ),
            None,
            None,
        ));
    }

    let ext = canon
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if !SUPPORTED_VIDEO_EXTENSIONS.contains(&ext.as_str()) {
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::ValidationRejected,
            format!(
                "Unsupported video extension '.{}' for '{}'. Supported extensions: {}.",
                if ext.is_empty() { "<none>" } else { &ext },
                filename,
                SUPPORTED_VIDEO_EXTENSIONS.join(", ")
            ),
            Some("Choose an MP4, MOV, MKV, AVI, WebM, or M4V video file.".to_string()),
            None,
        ));
    }

    let meta = fs::metadata(&canon).map_err(|e| {
        MediaSubtitleError::new(
            MediaSubtitleErrorKind::ValidationRejected,
            format!("Failed reading metadata for '{}': {}", filename, e),
            None,
            None,
        )
    })?;
    let size_bytes = meta.len();
    if size_bytes == 0 {
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::ValidationRejected,
            format!("Video file '{}' is empty (0 bytes).", filename),
            None,
            None,
        ));
    }

    let mut file = File::open(&canon).map_err(|e| {
        MediaSubtitleError::new(
            MediaSubtitleErrorKind::ValidationRejected,
            format!("Cannot open video file '{}': {}", filename, e),
            None,
            None,
        )
    })?;
    let mut header = [0u8; 16];
    let n = file.read(&mut header).map_err(|e| {
        MediaSubtitleError::new(
            MediaSubtitleErrorKind::ValidationRejected,
            format!("Cannot read header from video file '{}': {}", filename, e),
            None,
            None,
        )
    })?;

    let (format_label, warning) = detect_container_signature(&header[..n], &ext);
    let mut notes = vec![
        "Exact audio track encoding will be decoded by local FFmpeg during extraction.".to_string(),
    ];
    if let Some(w) = warning {
        notes.push(w);
    }

    Ok(VideoInputInspection {
        path: canon.to_string_lossy().to_string(),
        filename,
        extension: ext,
        format_label: format_label.to_string(),
        size_bytes,
        valid: true,
        notes,
    })
}

/// Parses a RIFF/WAVE file header directly in pure Rust to return verified audio parameters.
pub fn inspect_extracted_audio(raw_path: &str) -> Result<ExtractedAudioInfo, MediaSubtitleError> {
    let canon = validate_local_regular_file(raw_path, "Audio file").map_err(|e| {
        MediaSubtitleError::new(MediaSubtitleErrorKind::AudioInvalid, e, None, None)
    })?;
    let filename = canon
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("audio.wav")
        .to_string();

    let meta = fs::metadata(&canon).map_err(|e| {
        MediaSubtitleError::new(
            MediaSubtitleErrorKind::AudioInvalid,
            format!("Failed inspecting extracted audio '{}': {}", filename, e),
            None,
            None,
        )
    })?;
    let size_bytes = meta.len();
    if size_bytes < 44 {
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::AudioInvalid,
            format!(
                "Extracted audio '{}' is too small ({} bytes) to contain a valid WAV header.",
                filename, size_bytes
            ),
            None,
            None,
        ));
    }

    let mut file = File::open(&canon).map_err(|e| {
        MediaSubtitleError::new(
            MediaSubtitleErrorKind::AudioInvalid,
            format!("Failed opening extracted audio '{}': {}", filename, e),
            None,
            None,
        )
    })?;
    let mut buf = Vec::new();
    let to_read = (size_bytes as usize).min(MAX_INSPECTED_WAV_HEADER_BYTES);
    (&mut file)
        .take(to_read as u64)
        .read_to_end(&mut buf)
        .map_err(|e| {
            MediaSubtitleError::new(
                MediaSubtitleErrorKind::AudioInvalid,
                format!("Failed reading WAV header from '{}': {}", filename, e),
                None,
                None,
            )
        })?;

    if buf.len() < 12 || &buf[0..4] != b"RIFF" || &buf[8..12] != b"WAVE" {
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::AudioInvalid,
            format!("Audio file '{}' is not a valid RIFF/WAVE header.", filename),
            None,
            None,
        ));
    }

    let mut pos = 12usize;
    let mut fmt_parsed: Option<(u16, u16, u32, u32, u16)> = None;
    let mut data_bytes: Option<u32> = None;

    for _ in 0..64 {
        if pos + 8 > buf.len() {
            break;
        }
        let chunk_id = &buf[pos..pos + 4];
        let chunk_size =
            u32::from_le_bytes([buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]]);
        let payload_start = pos + 8;

        if chunk_id == b"fmt " {
            if chunk_size < 16 || payload_start + 16 > buf.len() {
                return Err(MediaSubtitleError::new(
                    MediaSubtitleErrorKind::AudioInvalid,
                    format!("WAV '{}' has a truncated fmt chunk.", filename),
                    None,
                    None,
                ));
            }
            let p = &buf[payload_start..payload_start + 16];
            let audio_format = u16::from_le_bytes([p[0], p[1]]);
            let channels = u16::from_le_bytes([p[2], p[3]]);
            let sample_rate = u32::from_le_bytes([p[4], p[5], p[6], p[7]]);
            let byte_rate = u32::from_le_bytes([p[8], p[9], p[10], p[11]]);
            let bits_per_sample = u16::from_le_bytes([p[14], p[15]]);
            fmt_parsed = Some((
                audio_format,
                channels,
                sample_rate,
                byte_rate,
                bits_per_sample,
            ));
        } else if chunk_id == b"data" {
            data_bytes = Some(chunk_size);
        }

        if fmt_parsed.is_some() && data_bytes.is_some() {
            break;
        }

        let padded_size = (chunk_size as usize).saturating_add((chunk_size as usize) & 1);
        match payload_start.checked_add(padded_size) {
            Some(next_pos) if next_pos > pos => pos = next_pos,
            _ => break,
        }
    }

    let (audio_format_code, channels, sample_rate_hz, byte_rate, bits_per_sample) = fmt_parsed
        .ok_or_else(|| {
            MediaSubtitleError::new(
                MediaSubtitleErrorKind::AudioInvalid,
                format!("WAV '{}' is missing a valid 'fmt ' chunk.", filename),
                None,
                None,
            )
        })?;
    let data_bytes = data_bytes.ok_or_else(|| {
        MediaSubtitleError::new(
            MediaSubtitleErrorKind::AudioInvalid,
            format!("WAV '{}' is missing a 'data' chunk.", filename),
            None,
            None,
        )
    })?;
    if audio_format_code != 1 || channels == 0 || sample_rate_hz == 0 || byte_rate == 0 || bits_per_sample == 0 {
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::AudioInvalid,
            format!(
                "WAV '{}' is not a valid uncompressed PCM stream (format={}, channels={}, hz={}, bits={}, byte_rate={}).",
                filename, audio_format_code, channels, sample_rate_hz, bits_per_sample, byte_rate
            ),
            None,
            None,
        ));
    }
    if data_bytes == 0 || size_bytes < u64::from(data_bytes).saturating_add(44) {
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::AudioInvalid,
            format!(
                "WAV '{}' is empty or truncated (size={} bytes, data_bytes={}).",
                filename, size_bytes, data_bytes
            ),
            None,
            None,
        ));
    }

    let sha256 = compute_file_sha256(&canon).map_err(|e| {
        MediaSubtitleError::new(MediaSubtitleErrorKind::AudioInvalid, e, None, None)
    })?;
    let duration_seconds = f64::from(data_bytes) / f64::from(byte_rate);

    Ok(ExtractedAudioInfo {
        path: canon.to_string_lossy().to_string(),
        filename,
        container: "WAV (RIFF)".to_string(),
        audio_format_code,
        channels,
        sample_rate_hz,
        byte_rate,
        bits_per_sample,
        data_bytes,
        size_bytes,
        duration_seconds,
        sha256,
    })
}

pub fn resolve_managed_ffmpeg_status(
    tools_root_override: Option<&Path>,
) -> Result<ManagedFfmpegStatus, MediaSubtitleError> {
    let tools_root = match tools_root_override {
        Some(p) => p.to_path_buf(),
        None => default_managed_tools_root().map_err(|e| {
            MediaSubtitleError::new(MediaSubtitleErrorKind::FfmpegMissing, e, None, None)
        })?,
    };
    let report = scan_helper_binaries_in_root(&tools_root, None).map_err(|e| {
        MediaSubtitleError::new(MediaSubtitleErrorKind::FfmpegInvalid, e, None, None)
    })?;
    let ffmpeg_entry: &HelperBinaryDiscoveryStatus = report
        .helpers
        .iter()
        .find(|h| h.helper_id == "bin:ffmpeg")
        .ok_or_else(|| {
            MediaSubtitleError::new(
                MediaSubtitleErrorKind::FfmpegMissing,
                "Helper binary catalog does not contain bin:ffmpeg.",
                None,
                None,
            )
        })?;

    let note = if ffmpeg_entry.installed {
        if ffmpeg_entry.install_state == HelperBinaryInstallState::InstalledVerified {
            "Managed FFmpeg binary verified via signed manifest receipt and local SHA-256 (Authenticode unresolved).".to_string()
        } else {
            "Managed FFmpeg binary present and passed local PE/version probe (publisher Authenticode/signed-manifest provenance unverified).".to_string()
        }
    } else if ffmpeg_entry.install_state == HelperBinaryInstallState::NotInstalled {
        format!(
            "FFmpeg is not installed in managed tools directory '{}'. Automatic helper downloads remain disabled pending signed release manifests and SHA-256 verification.",
            report.tools_root
        )
    } else {
        ffmpeg_entry.diagnostic_note.clone()
    };

    Ok(ManagedFfmpegStatus {
        available: ffmpeg_entry.installed,
        install_state: ffmpeg_entry.install_state,
        executable_path: ffmpeg_entry.install_path.clone(),
        detected_version: ffmpeg_entry.detected_version_output.clone(),
        publisher_authenticity_verified: ffmpeg_entry.publisher_authenticity_verified,
        tools_root: report.tools_root,
        note,
    })
}

pub fn inspect_media_stt_readiness_in_roots(
    stt_root: Option<&Path>,
    envs_root: Option<&Path>,
    models_root: Option<&Path>,
    active_python_path: Option<&str>,
) -> MediaSttReadinessReport {
    let mut ready_engine_ids = Vec::new();
    let mut ready_whisper_model_ids = Vec::new();

    if let (Ok(stt), Ok(envs)) = (
        stt_root
            .map(PathBuf::from)
            .ok_or_else(String::new)
            .or_else(|_| default_managed_stt_root()),
        envs_root
            .map(PathBuf::from)
            .ok_or_else(String::new)
            .or_else(|_| default_managed_envs_root()),
    ) {
        if let Ok(inv) =
            inspect_stt_provisioning_inventory_in_roots(&stt, &envs, active_python_path)
        {
            for eng in &inv.engines {
                if eng.engine_ready {
                    ready_engine_ids.push(eng.engine_id.clone());
                }
            }
        }
    }

    if let Ok(mroot) = models_root
        .map(PathBuf::from)
        .ok_or_else(String::new)
        .or_else(|_| default_managed_models_root())
    {
        if let Ok(scan) = scan_managed_models_in_root(&mroot) {
            for m in &scan.models {
                if m.category == ModelCategory::Whisper
                    && m.install_state == ModelInstallState::InstalledVerified
                    && m.local_digest_valid
                    && m.trusted_provenance
                {
                    ready_whisper_model_ids.push(m.model_id.clone());
                }
            }
        }
    }

    let python_captions_verified = FEATURE_GROUPS
        .iter()
        .find(|g| g.id == "captions")
        .is_some_and(|g| g.package_mappings_verified);

    let any_usable_stt_runtime = !ready_engine_ids.is_empty()
        || (!ready_whisper_model_ids.is_empty() && python_captions_verified);

    let blocker_summary = if any_usable_stt_runtime {
        format!(
            "Ready STT engine(s): {}; Whisper models: {}.",
            if ready_engine_ids.is_empty() {
                "none".to_string()
            } else {
                ready_engine_ids.join(", ")
            },
            if ready_whisper_model_ids.is_empty() {
                "none".to_string()
            } else {
                ready_whisper_model_ids.join(", ")
            }
        )
    } else {
        "No usable verified STT runtime or model is currently provisioned. All 5 STT engines remain fail-closed pending verified PyPI dependency pins and signed model manifests; Whisper models remain SignedManifestPending; and Python captions group pins remain unverified.".to_string()
    };

    MediaSttReadinessReport {
        any_usable_stt_runtime,
        ready_engine_ids,
        ready_whisper_model_ids,
        python_captions_verified,
        active_python_path: active_python_path.map(|s| s.to_string()),
        hma_legal_blocked_note:
            "Hima-ASR-ONNX remains excluded pending Gemma Terms of Use legal review (Step 4D.6); ADA-STT Tamil 74M remains scratch-only ConditionalCandidate."
                .to_string(),
        blocker_summary,
    }
}

fn sanitize_stem(raw_stem: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(raw_stem.len());
    for ch in raw_stem.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            out.push(ch);
        } else if ch == ' ' {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches(|c: char| c == '.' || c == '_' || c == '-');
    let candidate = if trimmed.is_empty() {
        fallback
    } else {
        trimmed
    };
    let bounded: String = candidate.chars().take(64).collect();
    if is_windows_reserved_name(&bounded) {
        format!("{}_media", fallback)
    } else {
        bounded
    }
}

fn resolve_collision_free_path(
    dir: &Path,
    stem: &str,
    suffix_ext: &str,
) -> Result<(PathBuf, bool), String> {
    let first = dir.join(format!("{}.{}", stem, suffix_ext));
    if !first.exists() {
        return Ok((first, false));
    }
    for n in 1..=COLLISION_ATTEMPT_LIMIT {
        let cand = dir.join(format!("{}-{}.{}", stem, n, suffix_ext));
        if !cand.exists() {
            return Ok((cand, true));
        }
    }
    Err(format!(
        "Unable to find collision-free filename in '{}' after {} attempts.",
        dir.display(),
        COLLISION_ATTEMPT_LIMIT
    ))
}

fn validate_or_prepare_output_dir(output_dir: &Path) -> Result<PathBuf, MediaSubtitleError> {
    validate_managed_root_for(output_dir, true, "media output").map_err(|e| {
        MediaSubtitleError::new(MediaSubtitleErrorKind::ValidationRejected, e, None, None)
    })
}

fn read_bounded_pipe<R: Read + Send + 'static>(pipe: Option<R>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = pipe {
            let _ = (&mut r)
                .take(MAX_PROCESS_OUTPUT_BYTES as u64)
                .read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    })
}

/// Extracts 16 kHz mono 16-bit PCM WAV audio using an explicitly supplied FFmpeg executable path.
/// Intended both for the verified managed `bin:ffmpeg` runtime and isolated unit tests with mock executables.
pub fn extract_audio_with_ffmpeg_binary<FP>(
    ffmpeg_exe: &Path,
    video_path: &Path,
    output_dir: &Path,
    ffmpeg_authenticity_note: &str,
    cancel_flag: Option<&AtomicBool>,
    timeout: Duration,
    mut progress_cb: Option<&mut FP>,
) -> Result<AudioExtractionResult, MediaSubtitleError>
where
    FP: FnMut(&str, u8),
{
    if let Some(cb) = progress_cb.as_deref_mut() {
        cb("Validating video input and output directory…", 10);
    }
    if cancel_flag.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::Cancelled,
            "Audio extraction was cancelled before execution.",
            None,
            None,
        ));
    }

    let video_info = inspect_video_input(&video_path.to_string_lossy())?;
    let canon_ffmpeg = validate_local_regular_file(&ffmpeg_exe.to_string_lossy(), "FFmpeg binary")
        .map_err(|e| {
            MediaSubtitleError::new(MediaSubtitleErrorKind::FfmpegInvalid, e, None, None)
        })?;
    let pe = inspect_pe_file_readonly(&canon_ffmpeg);
    if !pe.pe_valid || pe.is_dll == Some(true) {
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::FfmpegInvalid,
            format!(
                "Binary '{}' failed PE executable validation and was not executed.",
                canon_ffmpeg.display()
            ),
            None,
            None,
        ));
    }

    let canon_out_dir = validate_or_prepare_output_dir(output_dir)?;
    let raw_stem = Path::new(&video_info.filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let stem = format!("{}.audio", sanitize_stem(raw_stem, "video"));
    let (final_wav_path, collision_resolved) =
        resolve_collision_free_path(&canon_out_dir, &stem, "wav").map_err(|e| {
            MediaSubtitleError::new(MediaSubtitleErrorKind::ExtractionFailed, e, None, None)
        })?;

    if final_wav_path
        .to_string_lossy()
        .eq_ignore_ascii_case(&video_info.path)
    {
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::ValidationRejected,
            "Output audio path must never overwrite the source video file.",
            None,
            None,
        ));
    }

    let seq = next_staging_seq();
    let staging_wav_path = canon_out_dir.join(format!(".fpm_extract_tmp_{}.wav", seq));

    if let Some(cb) = progress_cb.as_deref_mut() {
        cb("Extracting 16 kHz mono WAV audio with local FFmpeg…", 35);
    }

    let video_arg = video_info.path.clone();
    let staging_arg = staging_wav_path.to_string_lossy().to_string();
    let mut cmd = Command::new(&canon_ffmpeg);
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-y",
        "-i",
        &video_arg,
        "-vn",
        "-acodec",
        "pcm_s16le",
        "-ar",
        "16000",
        "-ac",
        "1",
        &staging_arg,
    ])
    .current_dir(&canon_out_dir)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd.spawn().map_err(|e| {
        MediaSubtitleError::new(
            MediaSubtitleErrorKind::ExtractionFailed,
            format!("Failed launching FFmpeg: {}", e),
            None,
            None,
        )
    })?;

    let stdout_thread = read_bounded_pipe(child.stdout.take());
    let stderr_thread = read_bounded_pipe(child.stderr.take());

    let started = Instant::now();
    let exit_status = loop {
        if cancel_flag.is_some_and(|c| c.load(Ordering::Relaxed)) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_thread.join();
            let _ = stderr_thread.join();
            let _ = fs::remove_file(&staging_wav_path);
            return Err(MediaSubtitleError::new(
                MediaSubtitleErrorKind::Cancelled,
                "Audio extraction cancelled by user; temporary staging cleaned up.",
                None,
                None,
            ));
        }

        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    let _ = fs::remove_file(&staging_wav_path);
                    return Err(MediaSubtitleError::new(
                        MediaSubtitleErrorKind::TimedOut,
                        format!(
                            "FFmpeg audio extraction exceeded the {}s timeout and was terminated.",
                            timeout.as_secs()
                        ),
                        None,
                        None,
                    ));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                let _ = fs::remove_file(&staging_wav_path);
                return Err(MediaSubtitleError::new(
                    MediaSubtitleErrorKind::ExtractionFailed,
                    format!("Failed waiting on FFmpeg process: {}", e),
                    None,
                    None,
                ));
            }
        }
    };

    let _stdout_text = stdout_thread.join().unwrap_or_default();
    let stderr_text = stderr_thread.join().unwrap_or_default();

    if !exit_status.success() {
        let _ = fs::remove_file(&staging_wav_path);
        let detail = sanitize_stt_log_text(stderr_text.trim());
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::ExtractionFailed,
            format!(
                "FFmpeg failed with exit code {:?}{}.",
                exit_status.code(),
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(": {}", detail)
                }
            ),
            None,
            None,
        ));
    }

    if let Some(cb) = progress_cb.as_deref_mut() {
        cb("Inspecting extracted RIFF/WAV header…", 80);
    }

    let staged_info = match inspect_extracted_audio(&staging_wav_path.to_string_lossy()) {
        Ok(info) => info,
        Err(err) => {
            let _ = fs::remove_file(&staging_wav_path);
            return Err(err);
        }
    };
    if staged_info.audio_format_code != 1
        || staged_info.sample_rate_hz != 16000
        || staged_info.channels != 1
        || staged_info.bits_per_sample != 16
    {
        let _ = fs::remove_file(&staging_wav_path);
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::AudioInvalid,
            format!(
                "Extracted WAV did not match expected 16 kHz mono 16-bit PCM format (got {} Hz, {} ch, {}-bit, fmt {}).",
                staged_info.sample_rate_hz,
                staged_info.channels,
                staged_info.bits_per_sample,
                staged_info.audio_format_code
            ),
            None,
            None,
        ));
    }

    fs::rename(&staging_wav_path, &final_wav_path).map_err(|e| {
        let _ = fs::remove_file(&staging_wav_path);
        MediaSubtitleError::new(
            MediaSubtitleErrorKind::ExtractionFailed,
            format!("Failed committing extracted audio file: {}", e),
            None,
            None,
        )
    })?;

    let mut final_info = staged_info;
    final_info.path = final_wav_path.to_string_lossy().to_string();
    final_info.filename = final_wav_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("audio.wav")
        .to_string();

    if let Some(cb) = progress_cb {
        cb("Audio extraction completed.", 100);
    }

    let message = format!(
        "Extracted audio to '{}' ({} Hz, {} ch).",
        final_wav_path.display(),
        final_info.sample_rate_hz,
        final_info.channels
    );

    Ok(AudioExtractionResult {
        video: video_info,
        audio: final_info,
        ffmpeg_path: canon_ffmpeg.to_string_lossy().to_string(),
        ffmpeg_authenticity_note: ffmpeg_authenticity_note.to_string(),
        collision_resolved,
        message,
    })
}

/// Executes audio extraction strictly using the managed `bin:ffmpeg` installation in `tools_root`.
/// Fails closed if `ffmpeg.exe` is missing or invalid instead of running unverified executables.
pub fn extract_audio_from_managed_ffmpeg<FP>(
    tools_root_override: Option<&Path>,
    video_path: &Path,
    output_dir: &Path,
    cancel_flag: Option<&AtomicBool>,
    timeout: Duration,
    progress_cb: Option<&mut FP>,
) -> Result<AudioExtractionResult, MediaSubtitleError>
where
    FP: FnMut(&str, u8),
{
    let ffmpeg = resolve_managed_ffmpeg_status(tools_root_override)?;
    if !ffmpeg.available {
        let kind = if ffmpeg.install_state == HelperBinaryInstallState::NotInstalled {
            MediaSubtitleErrorKind::FfmpegMissing
        } else {
            MediaSubtitleErrorKind::FfmpegInvalid
        };
        return Err(MediaSubtitleError::new(
            kind,
            ffmpeg.note.clone(),
            Some("Provision verified bin:ffmpeg into the managed tools directory once release manifests are configured.".to_string()),
            None,
        ));
    }
    let exe_path = ffmpeg.executable_path.as_deref().ok_or_else(|| {
        MediaSubtitleError::new(
            MediaSubtitleErrorKind::FfmpegMissing,
            ffmpeg.note.clone(),
            Some("Provision verified bin:ffmpeg into the managed tools directory once release manifests are configured.".to_string()),
            None,
        )
    })?;

    extract_audio_with_ffmpeg_binary(
        Path::new(exe_path),
        video_path,
        output_dir,
        &ffmpeg.note,
        cancel_flag,
        timeout,
        progress_cb,
    )
}

pub fn validate_transcription_language(raw: &str) -> Result<String, MediaSubtitleError> {
    let trimmed = raw.trim().to_ascii_lowercase();
    match trimmed.as_str() {
        "ta" | "ta-en" | "en" => Ok(trimmed),
        _ => Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::ValidationRejected,
            format!(
                "Unsupported language selector '{}'. Expected 'ta', 'ta-en', or 'en'.",
                raw
            ),
            None,
            None,
        )),
    }
}

pub trait SttTranscriptionRunner {
    fn transcribe(
        &self,
        audio: &ExtractedAudioInfo,
        language: &str,
        engine_id: Option<&str>,
        cancel_flag: Option<&AtomicBool>,
    ) -> Result<SubtitleTranscriptionResult, MediaSubtitleError>;
}

/// Production clean-room runner: checks verified readiness and fails closed whenever no usable,
/// approved local STT engine or Whisper runtime is provisioned. Never fabricates transcripts.
pub struct ProvisionedSttRunner {
    pub readiness: MediaSttReadinessReport,
}

impl SttTranscriptionRunner for ProvisionedSttRunner {
    fn transcribe(
        &self,
        audio: &ExtractedAudioInfo,
        _language: &str,
        _engine_id: Option<&str>,
        _cancel_flag: Option<&AtomicBool>,
    ) -> Result<SubtitleTranscriptionResult, MediaSubtitleError> {
        Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::SttUnavailable,
            format!(
                "Speech-to-text cannot start: {} Your extracted audio has been preserved at '{}'.",
                self.readiness.blocker_summary, audio.path
            ),
            Some("Verify and provision an approved STT runtime and model before transcribing, or inspect/export the preserved WAV file manually.".to_string()),
            Some(audio.path.clone()),
        ))
    }
}

pub fn transcribe_extracted_audio_with_runner<R: SttTranscriptionRunner>(
    audio_path: &Path,
    language: &str,
    engine_id: Option<&str>,
    cancel_flag: Option<&AtomicBool>,
    runner: &R,
) -> Result<SubtitleTranscriptionResult, MediaSubtitleError> {
    let lang = validate_transcription_language(language)?;
    let audio = inspect_extracted_audio(&audio_path.to_string_lossy())?;

    if cancel_flag.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::Cancelled,
            format!(
                "Transcription cancelled before start; extracted audio remains preserved at '{}'.",
                audio.path
            ),
            None,
            Some(audio.path),
        ));
    }

    let mut result = runner
        .transcribe(&audio, &lang, engine_id, cancel_flag)
        .map_err(|mut err| {
            if err.preserved_audio_path.is_none() {
                err.preserved_audio_path = Some(audio.path.clone());
            }
            err
        })?;

    validate_subtitle_segments(&result.segments).map_err(|mut err| {
        err.preserved_audio_path = Some(audio.path.clone());
        err
    })?;

    result.audio_path = audio.path;
    Ok(result)
}

/// Validates chronological order, strictly positive durations, and safe UTF-8 text while preserving
/// Tamil Unicode characters (`U+0B80..U+0BFF` including vowel signs & pulli), English words, and numeric digits.
pub fn validate_subtitle_segments(segments: &[SubtitleSegment]) -> Result<(), MediaSubtitleError> {
    if segments.is_empty() {
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::SubtitleInvalid,
            "At least one non-empty subtitle segment is required.",
            None,
            None,
        ));
    }
    if segments.len() > MAX_SUBTITLE_SEGMENTS {
        return Err(MediaSubtitleError::new(
            MediaSubtitleErrorKind::SubtitleInvalid,
            format!(
                "Segment count ({}) exceeds maximum safety limit ({}).",
                segments.len(),
                MAX_SUBTITLE_SEGMENTS
            ),
            None,
            None,
        ));
    }

    let mut prev_end = 0u64;
    for (idx, seg) in segments.iter().enumerate() {
        let display_idx = idx + 1;
        if seg.end_ms <= seg.start_ms {
            return Err(MediaSubtitleError::new(
                MediaSubtitleErrorKind::SubtitleInvalid,
                format!(
                    "Subtitle segment #{} has invalid timestamps (start={}ms, end={}ms); end time must exceed start time.",
                    display_idx, seg.start_ms, seg.end_ms
                ),
                None,
                None,
            ));
        }
        if idx > 0 && seg.start_ms < prev_end {
            return Err(MediaSubtitleError::new(
                MediaSubtitleErrorKind::SubtitleInvalid,
                format!(
                    "Subtitle segment #{} overlaps or precedes segment #{} ({}ms < {}ms).",
                    display_idx, idx, seg.start_ms, prev_end
                ),
                None,
                None,
            ));
        }
        if seg.text.trim().is_empty() {
            return Err(MediaSubtitleError::new(
                MediaSubtitleErrorKind::SubtitleInvalid,
                format!("Subtitle segment #{} has empty text.", display_idx),
                None,
                None,
            ));
        }
        if seg
            .text
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t')
        {
            return Err(MediaSubtitleError::new(
                MediaSubtitleErrorKind::SubtitleInvalid,
                format!(
                    "Subtitle segment #{} contains disallowed control characters.",
                    display_idx
                ),
                None,
                None,
            ));
        }
        prev_end = seg.end_ms;
    }

    Ok(())
}

fn format_timestamp(ms: u64, decimal_sep: char) -> String {
    let total_seconds = ms / 1000;
    let millis = ms % 1000;
    let secs = total_seconds % 60;
    let total_minutes = total_seconds / 60;
    let mins = total_minutes % 60;
    let hours = total_minutes / 60;
    format!(
        "{:02}:{:02}:{:02}{}{:03}",
        hours, mins, secs, decimal_sep, millis
    )
}

pub fn format_subtitles(
    segments: &[SubtitleSegment],
    format: SubtitleFormat,
) -> Result<String, MediaSubtitleError> {
    validate_subtitle_segments(segments)?;
    let mut out = String::new();
    let sep = match format {
        SubtitleFormat::Srt => ',',
        SubtitleFormat::Vtt => {
            out.push_str("WEBVTT\n\n");
            '.'
        }
    };

    for (pos, seg) in segments.iter().enumerate() {
        let cue_num = pos + 1;
        let normalized_text = seg.text.replace("\r\n", "\n").trim().to_string();
        match format {
            SubtitleFormat::Srt => {
                out.push_str(&format!(
                    "{}\n{} --> {}\n{}\n\n",
                    cue_num,
                    format_timestamp(seg.start_ms, sep),
                    format_timestamp(seg.end_ms, sep),
                    normalized_text
                ));
            }
            SubtitleFormat::Vtt => {
                out.push_str(&format!(
                    "{} --> {}\n{}\n\n",
                    format_timestamp(seg.start_ms, sep),
                    format_timestamp(seg.end_ms, sep),
                    normalized_text
                ));
            }
        }
    }

    Ok(out)
}

pub fn export_subtitles_file(
    output_dir: &Path,
    base_name: &str,
    format: SubtitleFormat,
    segments: &[SubtitleSegment],
) -> Result<ExportedSubtitlesResult, MediaSubtitleError> {
    let formatted = format_subtitles(segments, format)?;
    let canon_dir = validate_or_prepare_output_dir(output_dir)?;
    let stem = sanitize_stem(base_name, "subtitles");
    let (final_path, collision_resolved) =
        resolve_collision_free_path(&canon_dir, &stem, format.extension()).map_err(|e| {
            MediaSubtitleError::new(MediaSubtitleErrorKind::ExportFailed, e, None, None)
        })?;

    let seq = next_staging_seq();
    let tmp_path = canon_dir.join(format!(".fpm_sub_tmp_{}.{}", seq, format.extension()));
    let bytes = formatted.as_bytes();
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let sha256 = hex::encode(hasher.finalize());

    {
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp_path)
            .map_err(|e| {
                MediaSubtitleError::new(
                    MediaSubtitleErrorKind::ExportFailed,
                    format!("Failed creating temporary subtitle file: {}", e),
                    None,
                    None,
                )
            })?;
        f.write_all(bytes).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            MediaSubtitleError::new(
                MediaSubtitleErrorKind::ExportFailed,
                format!("Failed writing UTF-8 subtitle payload: {}", e),
                None,
                None,
            )
        })?;
        f.sync_all().map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            MediaSubtitleError::new(
                MediaSubtitleErrorKind::ExportFailed,
                format!("Failed syncing subtitle file: {}", e),
                None,
                None,
            )
        })?;
    }

    fs::rename(&tmp_path, &final_path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        MediaSubtitleError::new(
            MediaSubtitleErrorKind::ExportFailed,
            format!("Failed committing exported subtitle file: {}", e),
            None,
            None,
        )
    })?;

    Ok(ExportedSubtitlesResult {
        output_path: final_path.to_string_lossy().to_string(),
        format,
        segment_count: segments.len(),
        bytes_written: bytes.len() as u64,
        sha256,
        collision_resolved,
        message: format!(
            "Exported {} {} subtitle segment(s) to '{}'.",
            segments.len(),
            format.extension().to_uppercase(),
            final_path.display()
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fresh_temp_dir(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fpm_media_sub_{}_{}_{}",
            label,
            std::process::id(),
            nonce
        ));
        fs::create_dir_all(&dir).unwrap();
        canonicalize_existing_or_ancestor(&dir).unwrap()
    }

    fn build_synthetic_mp4_bytes() -> Vec<u8> {
        let mut v = Vec::from(&b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isomiso2"[..]);
        v.extend_from_slice(&[0u8; 64]);
        v
    }

    fn build_valid_pcm_wav_bytes(sample_rate: u32, channels: u16, data_len: u32) -> Vec<u8> {
        let bits_per_sample: u16 = 16;
        let block_align = channels * (bits_per_sample / 8);
        let byte_rate = sample_rate * u32::from(block_align);
        let riff_size = 36 + data_len;
        let mut wav = Vec::with_capacity(44 + data_len as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&riff_size.to_le_bytes());
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&byte_rate.to_le_bytes());
        wav.extend_from_slice(&block_align.to_le_bytes());
        wav.extend_from_slice(&bits_per_sample.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        wav.resize(44 + data_len as usize, 0);
        wav
    }

    fn compile_mock_ffmpeg(src_rs: &Path, out_exe: &Path, body: &str) {
        fs::write(src_rs, body).unwrap();
        let out = std::process::Command::new("rustc")
            .args([
                &src_rs.to_string_lossy(),
                "-O",
                "-o",
                &out_exe.to_string_lossy(),
            ])
            .output()
            .expect("rustc available during cargo test");
        assert!(
            out.status.success(),
            "rustc failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn test_1_supported_and_unsupported_video_inputs() {
        let root = fresh_temp_dir("formats");
        for ext in SUPPORTED_VIDEO_EXTENSIONS {
            let p = root.join(format!("sample.{}", ext));
            fs::write(&p, build_synthetic_mp4_bytes()).unwrap();
            let info = inspect_video_input(&p.to_string_lossy()).expect("supported ext passes");
            assert_eq!(info.extension, *ext);
            assert!(info.valid);
        }

        let bad_ext = root.join("notes.txt");
        fs::write(&bad_ext, b"not a video").unwrap();
        let err = inspect_video_input(&bad_ext.to_string_lossy()).unwrap_err();
        assert_eq!(err.kind, MediaSubtitleErrorKind::ValidationRejected);

        let empty_mp4 = root.join("empty.mp4");
        fs::write(&empty_mp4, b"").unwrap();
        let err_empty = inspect_video_input(&empty_mp4.to_string_lossy()).unwrap_err();
        assert_eq!(err_empty.kind, MediaSubtitleErrorKind::ValidationRejected);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_2_invalid_and_inaccessible_paths_rejected() {
        let root = fresh_temp_dir("bad_paths");
        assert_eq!(
            inspect_video_input("").unwrap_err().kind,
            MediaSubtitleErrorKind::ValidationRejected
        );
        assert_eq!(
            inspect_video_input(r"\\server\share\clip.mp4")
                .unwrap_err()
                .kind,
            MediaSubtitleErrorKind::ValidationRejected
        );
        assert_eq!(
            inspect_video_input(r"C:\Temp\..\clip.mp4")
                .unwrap_err()
                .kind,
            MediaSubtitleErrorKind::ValidationRejected
        );
        assert_eq!(
            inspect_video_input(&root.to_string_lossy())
                .unwrap_err()
                .kind,
            MediaSubtitleErrorKind::ValidationRejected
        );
        assert_eq!(
            inspect_video_input(&root.join("missing.mp4").to_string_lossy())
                .unwrap_err()
                .kind,
            MediaSubtitleErrorKind::ValidationRejected
        );

        #[cfg(windows)]
        {
            let target_dir = root.join("real_target");
            fs::create_dir_all(&target_dir).unwrap();
            let v = target_dir.join("clip.mp4");
            fs::write(&v, build_synthetic_mp4_bytes()).unwrap();
            let junction = root.join("junc_dir");
            let j_str = junction.to_string_lossy().to_string();
            let t_str = target_dir.to_string_lossy().to_string();
            let status = Command::new("cmd")
                .args(["/C", "mklink", "/J", &j_str, &t_str])
                .output();
            if status.is_ok_and(|o| o.status.success()) {
                let through_junc = junction.join("clip.mp4");
                let res = inspect_video_input(&through_junc.to_string_lossy());
                assert!(res.is_err());
            }
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_3_and_5_audio_extraction_success_wav_inspection_and_collision_safety() {
        let root = fresh_temp_dir("extract_ok");
        let tools_dir = root.join("tools");
        let out_dir = root.join("out");
        fs::create_dir_all(&tools_dir).unwrap();
        fs::create_dir_all(&out_dir).unwrap();

        let video = root.join("interview clip.mp4");
        fs::write(&video, build_synthetic_mp4_bytes()).unwrap();

        let mock_ffmpeg = tools_dir.join("ffmpeg.exe");
        let code = r#"
use std::io::Write;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "-version") {
        println!("ffmpeg version 7.0-mock");
        return;
    }
    let out_path = args.last().expect("output path");
    let data_len: u32 = 32000;
    let riff_size: u32 = 36 + data_len;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&32000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.resize(44 + data_len as usize, 0);
    let mut f = std::fs::File::create(out_path).unwrap();
    f.write_all(&wav).unwrap();
}
"#;
        compile_mock_ffmpeg(&root.join("mock_ffmpeg.rs"), &mock_ffmpeg, code);

        let mut stages: Vec<(String, u8)> = Vec::new();
        let mut cb = |s: &str, p: u8| stages.push((s.to_string(), p));
        let res1 = extract_audio_from_managed_ffmpeg(
            Some(&tools_dir),
            &video,
            &out_dir,
            None,
            Duration::from_secs(10),
            Some(&mut cb),
        )
        .expect("first extraction succeeds");

        assert!(!res1.collision_resolved);
        assert!(Path::new(&res1.audio.path).ends_with("interview_clip.audio.wav"));
        assert_eq!(res1.audio.sample_rate_hz, 16000);
        assert_eq!(res1.audio.channels, 1);
        assert_eq!(res1.audio.bits_per_sample, 16);
        assert!((res1.audio.duration_seconds - 1.0).abs() < 0.001);
        assert!(!stages.is_empty());

        // Second extraction on same video must NOT overwrite first file.
        let sentinel = b"KEEP-ORIGINAL";
        fs::write(&res1.audio.path, sentinel).unwrap();
        let mut noop = |_: &str, _: u8| {};
        let res2 = extract_audio_from_managed_ffmpeg(
            Some(&tools_dir),
            &video,
            &out_dir,
            None,
            Duration::from_secs(10),
            Some(&mut noop),
        )
        .expect("collision extraction succeeds");
        assert!(res2.collision_resolved);
        assert!(Path::new(&res2.audio.path).ends_with("interview_clip.audio-1.wav"));
        assert_eq!(fs::read(&res1.audio.path).unwrap(), sentinel);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_4_audio_extraction_failure_and_missing_ffmpeg() {
        let root = fresh_temp_dir("extract_fail");
        let missing_tools = root.join("no_tools");
        let out_dir = root.join("out");
        let video = root.join("clip.mp4");
        fs::write(&video, build_synthetic_mp4_bytes()).unwrap();

        let mut noop = |_: &str, _: u8| {};
        let err_missing = extract_audio_from_managed_ffmpeg(
            Some(&missing_tools),
            &video,
            &out_dir,
            None,
            Duration::from_secs(5),
            Some(&mut noop),
        )
        .unwrap_err();
        assert_eq!(err_missing.kind, MediaSubtitleErrorKind::FfmpegMissing);

        // Non-zero exit from mock ffmpeg leaves no leftover wav/staging
        let fail_exe = root.join("ffmpeg_fail.exe");
        compile_mock_ffmpeg(
            &root.join("fail.rs"),
            &fail_exe,
            r#"fn main() { eprintln!("decoder error: invalid stream"); std::process::exit(2); }"#,
        );
        let err_fail = extract_audio_with_ffmpeg_binary(
            &fail_exe,
            &video,
            &out_dir,
            "test",
            None,
            Duration::from_secs(5),
            Some(&mut noop),
        )
        .unwrap_err();
        assert_eq!(err_fail.kind, MediaSubtitleErrorKind::ExtractionFailed);
        assert!(err_fail.message.contains("decoder error"));
        let entries: Vec<_> = fs::read_dir(&out_dir).unwrap().collect();
        assert!(entries.is_empty(), "failed extraction left stray files");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_6_and_7_stt_unavailable_and_transcription_failure_preserve_audio() {
        let root = fresh_temp_dir("stt_preserve");
        let stt_root = root.join("stt");
        let envs_root = root.join("envs");
        let models_root = root.join("models");
        let wav_path = root.join("preserved.audio.wav");
        fs::write(&wav_path, build_valid_pcm_wav_bytes(16000, 1, 32000)).unwrap();

        let readiness = inspect_media_stt_readiness_in_roots(
            Some(&stt_root),
            Some(&envs_root),
            Some(&models_root),
            None,
        );
        assert!(!readiness.any_usable_stt_runtime);
        let runner = ProvisionedSttRunner { readiness };
        let err_unavail =
            transcribe_extracted_audio_with_runner(&wav_path, "ta-en", None, None, &runner)
                .unwrap_err();
        assert_eq!(err_unavail.kind, MediaSubtitleErrorKind::SttUnavailable);
        assert_eq!(
            err_unavail.preserved_audio_path.as_deref(),
            Some(
                canonicalize_existing_or_ancestor(&wav_path)
                    .unwrap()
                    .to_string_lossy()
                    .as_ref()
            )
        );
        assert!(wav_path.is_file());

        struct FailingRunner;
        impl SttTranscriptionRunner for FailingRunner {
            fn transcribe(
                &self,
                _audio: &ExtractedAudioInfo,
                _language: &str,
                _engine_id: Option<&str>,
                _cancel_flag: Option<&AtomicBool>,
            ) -> Result<SubtitleTranscriptionResult, MediaSubtitleError> {
                Err(MediaSubtitleError::new(
                    MediaSubtitleErrorKind::TranscriptionFailed,
                    "Worker crashed mid-utterance",
                    None,
                    None,
                ))
            }
        }
        let err_fail = transcribe_extracted_audio_with_runner(
            &wav_path,
            "ta",
            Some("moonshine"),
            None,
            &FailingRunner,
        )
        .unwrap_err();
        assert_eq!(err_fail.kind, MediaSubtitleErrorKind::TranscriptionFailed);
        assert!(err_fail.preserved_audio_path.is_some());
        assert!(wav_path.is_file());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_8_9_10_tamil_unicode_preservation_timestamps_and_export() {
        let root = fresh_temp_dir("sub_export");
        let segments = vec![
            SubtitleSegment {
                index: 1,
                start_ms: 500,
                end_ms: 2350,
                text: "வணக்கம் friends, invoice ₹1,250.50 ready (100%).".to_string(),
            },
            SubtitleSegment {
                index: 2,
                start_ms: 2500,
                end_ms: 4800,
                text: "இப்போது Export பண்ணலாம்.".to_string(),
            },
        ];

        // Validation rejects inverted or overlapping timestamps
        let bad_order = vec![SubtitleSegment {
            index: 1,
            start_ms: 2000,
            end_ms: 1000,
            text: "bad".to_string(),
        }];
        assert_eq!(
            validate_subtitle_segments(&bad_order).unwrap_err().kind,
            MediaSubtitleErrorKind::SubtitleInvalid
        );

        let overlap = vec![
            segments[0].clone(),
            SubtitleSegment {
                index: 2,
                start_ms: 2000,
                end_ms: 3500,
                text: "overlap".to_string(),
            },
        ];
        assert_eq!(
            validate_subtitle_segments(&overlap).unwrap_err().kind,
            MediaSubtitleErrorKind::SubtitleInvalid
        );

        // Export SRT & VTT and confirm Tamil pulli & vowel signs preserved byte-for-byte
        let srt_res =
            export_subtitles_file(&root, "tamil clip", SubtitleFormat::Srt, &segments).unwrap();
        assert!(!srt_res.collision_resolved);
        let srt_body = fs::read_to_string(&srt_res.output_path).unwrap();
        assert!(srt_body.contains("00:00:00,500 --> 00:00:02,350"));
        assert!(srt_body.contains("வணக்கம் friends, invoice ₹1,250.50 ready (100%)."));

        // Second SRT export avoids overwriting the first
        let srt_res_2 =
            export_subtitles_file(&root, "tamil clip", SubtitleFormat::Srt, &segments).unwrap();
        assert!(srt_res_2.collision_resolved);
        assert!(srt_res_2.output_path.ends_with("tamil_clip-1.srt"));

        let vtt_res =
            export_subtitles_file(&root, "tamil clip", SubtitleFormat::Vtt, &segments).unwrap();
        let vtt_body = fs::read_to_string(&vtt_res.output_path).unwrap();
        assert!(vtt_body.starts_with("WEBVTT\n\n"));
        assert!(vtt_body.contains("00:00:02.500 --> 00:00:04.800"));
        assert!(vtt_body.contains("இப்போது Export பண்ணலாம்."));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_11_cancellation_kills_ffmpeg_and_cleans_staging() {
        let root = fresh_temp_dir("cancel_extract");
        let out_dir = root.join("out");
        let video = root.join("long.mp4");
        fs::create_dir_all(&out_dir).unwrap();
        fs::write(&video, build_synthetic_mp4_bytes()).unwrap();

        let sleep_ffmpeg = root.join("ffmpeg_sleep.exe");
        compile_mock_ffmpeg(
            &root.join("sleep.rs"),
            &sleep_ffmpeg,
            r#"fn main() {
                let args: Vec<String> = std::env::args().collect();
                if let Some(out) = args.last() {
                    let _ = std::fs::write(out, b"partial");
                }
                std::thread::sleep(std::time::Duration::from_secs(10));
            }"#,
        );

        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_trigger = Arc::clone(&cancel);
        let killer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(120));
            cancel_trigger.store(true, Ordering::Relaxed);
        });

        let mut noop = |_: &str, _: u8| {};
        let err = extract_audio_with_ffmpeg_binary(
            &sleep_ffmpeg,
            &video,
            &out_dir,
            "test",
            Some(&cancel),
            Duration::from_secs(15),
            Some(&mut noop),
        )
        .unwrap_err();
        let _ = killer.join();

        assert_eq!(err.kind, MediaSubtitleErrorKind::Cancelled);
        let remaining: Vec<_> = fs::read_dir(&out_dir).unwrap().collect();
        assert!(
            remaining.is_empty(),
            "cancellation must remove temporary staging files"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn day14_verified_ffmpeg_mov_extraction_enforces_absolute_path_and_16khz_mono_wav() {
        use crate::helper_binaries::import_local_helper_package_with_key_in_root;
        use crate::model_manager::ModelDownloadConfig;
        use crate::remote_acquisition::{
            canonical_signed_manifest_message, AcquisitionPayloadKind, ManifestSignatureMetadata,
            SignedAddonArtifactManifest, SIGNED_MANIFEST_FORMAT, SIGNED_MANIFEST_SCHEMA_VERSION,
            SIGNED_MANIFEST_SIGNATURE_ALG,
        };
        use sha2::{Digest, Sha256};

        let root = fresh_temp_dir("mov_verified_extract");
        let tools_dir = root.join("tools");
        let out_dir = root.join("out");
        fs::create_dir_all(&out_dir).unwrap();

        // Synthetic QuickTime MOV input (ftypqt  )
        let mov_path = root.join("IMG_5981_synthetic.MOV");
        let mut mov_bytes = Vec::from(&b"\x00\x00\x00\x14ftypqt  \x00\x00\x02\x00qt  "[..]);
        mov_bytes.extend_from_slice(&[0x5Au8; 128]);
        fs::write(&mov_path, &mov_bytes).unwrap();
        let mov_orig_sha = compute_file_sha256(&mov_path).unwrap();

        let mov_info = inspect_video_input(&mov_path.to_string_lossy()).expect("MOV validates");
        assert_eq!(mov_info.extension, "mov");
        assert_eq!(mov_info.format_label, "QuickTime / MOV container (ISO BMFF)");
        assert!(mov_info.valid);

        // Compile synthetic PE ffmpeg that asserts args order and emits 16 kHz mono 16-bit PCM WAV
        let raw_ff_exe = root.join("ffmpeg_src.exe");
        let ff_code = r#"
use std::io::Write;
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let exe_path = std::env::current_exe().unwrap();
    assert!(exe_path.is_absolute(), "ffmpeg must run via absolute managed path");
    if args.iter().any(|a| a == "-version") {
        println!("ffmpeg version 7.1.0-day14-test");
        return;
    }
    assert!(args.windows(2).any(|w| w[0] == "-ar" && w[1] == "16000"));
    assert!(args.windows(2).any(|w| w[0] == "-ac" && w[1] == "1"));
    assert!(args.windows(2).any(|w| w[0] == "-acodec" && w[1] == "pcm_s16le"));
    let out_path = args.last().expect("output path");
    let data_len: u32 = 32000;
    let riff_size: u32 = 36 + data_len;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&32000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.resize(44 + data_len as usize, 1);
    std::fs::File::create(out_path).unwrap().write_all(&wav).unwrap();
}
"#;
        compile_mock_ffmpeg(&root.join("ff_src.rs"), &raw_ff_exe, ff_code);
        let payload = fs::read(&raw_ff_exe).unwrap();

        let key = crate::crypto_p256::test_support::EphemeralP256TestKey::generate();
        let mut manifest = SignedAddonArtifactManifest {
            schema_version: SIGNED_MANIFEST_SCHEMA_VERSION,
            subsystem: crate::remote_acquisition::AddonSubsystem::HelperBinary,
            resource_id: "bin:ffmpeg".to_string(),
            version: "7.1.0".to_string(),
            download_url: "https://cdn.example.invalid/ffmpeg/7.1.0/ffmpeg.exe".to_string(),
            payload_kind: AcquisitionPayloadKind::DirectBinary,
            expected_size_bytes: payload.len() as u64,
            expected_sha256: hex::encode(Sha256::digest(&payload)),
            expected_relative_path: "ffmpeg.exe".to_string(),
            signature: ManifestSignatureMetadata {
                format: SIGNED_MANIFEST_FORMAT.to_string(),
                algorithm: SIGNED_MANIFEST_SIGNATURE_ALG.to_string(),
                key_id: "day14-key".to_string(),
                signature_b64: String::new(),
            },
        };
        let msg = canonical_signed_manifest_message(&manifest);
        manifest.signature.signature_b64 = key.sign(msg.as_bytes());
        let manifest_json = serde_json::to_string(&manifest).unwrap();

        let imported = import_local_helper_package_with_key_in_root(
            &tools_dir,
            "bin:ffmpeg",
            "op-day14-ff",
            &raw_ff_exe.to_string_lossy(),
            &manifest_json,
            Some(&key.public_spki_b64),
            &ModelDownloadConfig::default(),
            None,
            None,
            None,
        )
        .expect("verified ffmpeg local import succeeds");
        let managed_abs = imported.status.install_path.unwrap();

        let mut stages = Vec::new();
        let mut cb = |s: &str, p: u8| stages.push((s.to_string(), p));
        let extracted = extract_audio_from_managed_ffmpeg(
            Some(&tools_dir),
            &mov_path,
            &out_dir,
            None,
            Duration::from_secs(10),
            Some(&mut cb),
        )
        .expect("MOV extraction via verified managed ffmpeg succeeds");

        assert_eq!(extracted.ffmpeg_path, managed_abs);
        assert_eq!(extracted.audio.audio_format_code, 1);
        assert_eq!(extracted.audio.sample_rate_hz, 16000);
        assert_eq!(extracted.audio.channels, 1);
        assert_eq!(extracted.audio.bits_per_sample, 16);
        assert_eq!(extracted.audio.data_bytes, 32000);
        assert!(extracted.audio.duration_seconds >= 0.99);
        assert_eq!(compute_file_sha256(&mov_path).unwrap(), mov_orig_sha);

        // Wrong output format (48 kHz stereo) or 0-byte data WAV must be rejected cleanly
        let wrong_fmt_exe = root.join("ffmpeg_48k.exe");
        compile_mock_ffmpeg(
            &root.join("ff_48k.rs"),
            &wrong_fmt_exe,
            r#"
use std::io::Write;
fn main() {
    let out_path = std::env::args().last().unwrap();
    let data_len: u32 = 1600;
    let riff_size: u32 = 36 + data_len;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&48000u32.to_le_bytes());
    wav.extend_from_slice(&192000u32.to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.resize(44 + data_len as usize, 0);
    std::fs::File::create(out_path).unwrap().write_all(&wav).unwrap();
}
"#,
        );
        let err_fmt = extract_audio_with_ffmpeg_binary(
            &wrong_fmt_exe,
            &mov_path,
            &out_dir,
            "test",
            None,
            Duration::from_secs(5),
            Some(&mut cb),
        )
        .unwrap_err();
        assert_eq!(err_fmt.kind, MediaSubtitleErrorKind::AudioInvalid);

        let empty_wav = root.join("empty_data.wav");
        fs::write(&empty_wav, build_valid_pcm_wav_bytes(16000, 1, 0)).unwrap();
        assert_eq!(
            inspect_extracted_audio(&empty_wav.to_string_lossy())
                .unwrap_err()
                .kind,
            MediaSubtitleErrorKind::AudioInvalid
        );

        let _ = fs::remove_dir_all(&root);
    }
}

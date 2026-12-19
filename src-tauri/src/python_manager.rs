use crate::diagnostics::{is_valid_python_binary_name, validate_python_executable_path};
use crate::panels::is_metadata_reparse_point;
use crate::storage::{
    is_windows_reserved_name, resolve_system_executable, strip_verbatim_disk_prefix,
    validate_windows_local_path,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
use winreg::RegKey;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MAX_DISCOVERED_PYTHONS: usize = 16;
const MAX_PROBE_STDOUT_BYTES: u64 = 256 * 1024;
const MAX_PROBE_STDERR_BYTES: u64 = 64 * 1024;
const DEFAULT_PROBE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PythonModuleSpec {
    pub id: &'static str,
    pub import_name: &'static str,
    pub pip_name: &'static str,
    pub display_name: &'static str,
    pub requires_64bit: bool,
    pub heavy_download_note: Option<&'static str>,
    pub conflict_note: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PythonFeatureGroupSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub default_env_id: &'static str,
    pub supports_isolated_env: bool,
    pub module_ids: &'static [&'static str],
    pub requires_64bit: bool,
    pub package_mappings_verified: bool,
    pub verification_note: &'static str,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResolvedPackageInstallSpec {
    pub module_id: String,
    pub import_name: String,
    pub pip_name: String,
    pub version_constraint: Option<String>,
    pub target_env_id: String,
}

pub const FEATURE_MODULES: [PythonModuleSpec; 11] = [
    PythonModuleSpec {
        id: "whisper",
        import_name: "whisper",
        pip_name: "openai-whisper",
        display_name: "OpenAI Whisper",
        requires_64bit: true,
        heavy_download_note: Some("Requires torch and ffmpeg; Whisper .pt weights download separately."),
        conflict_note: Some("Do not confuse PyPI 'openai-whisper' with the unrelated PyPI package 'whisper'."),
    },
    PythonModuleSpec {
        id: "torch",
        import_name: "torch",
        pip_name: "torch",
        display_name: "PyTorch",
        requires_64bit: true,
        heavy_download_note: Some("Large wheel download (~180 MB+ CPU, >2 GB CUDA depending on wheel index)."),
        conflict_note: None,
    },
    PythonModuleSpec {
        id: "moviepy",
        import_name: "moviepy",
        pip_name: "moviepy",
        display_name: "MoviePy",
        requires_64bit: false,
        heavy_download_note: Some("Pulls imageio, imageio-ffmpeg, numpy, and pillow."),
        conflict_note: Some("MoviePy v2 changed import layout compared to v1 'moviepy.editor'."),
    },
    PythonModuleSpec {
        id: "rembg",
        import_name: "rembg",
        pip_name: "rembg",
        display_name: "Rembg",
        requires_64bit: true,
        heavy_download_note: Some("Downloads ONNX background-removal model weights (~170 MB) when invoked unless pre-cached."),
        conflict_note: Some("May fail on 32-bit Windows or Python versions lacking scipy/pymatting/numba wheels."),
    },
    PythonModuleSpec {
        id: "pil",
        import_name: "PIL",
        pip_name: "pillow",
        display_name: "Pillow (PIL)",
        requires_64bit: false,
        heavy_download_note: None,
        conflict_note: Some("Python import root is 'PIL' while the PyPI package name is 'pillow'."),
    },
    PythonModuleSpec {
        id: "onnxruntime",
        import_name: "onnxruntime",
        pip_name: "onnxruntime",
        display_name: "ONNX Runtime",
        requires_64bit: true,
        heavy_download_note: None,
        conflict_note: Some("Do not install both 'onnxruntime' and 'onnxruntime-gpu' into the same virtual environment."),
    },
    PythonModuleSpec {
        id: "diffusers",
        import_name: "diffusers",
        pip_name: "diffusers",
        display_name: "Hugging Face Diffusers",
        requires_64bit: true,
        heavy_download_note: Some("Requires PyTorch and multi-GB diffusion weights for inference."),
        conflict_note: Some("Must match compatible transformers, accelerate, and huggingface-hub versions."),
    },
    PythonModuleSpec {
        id: "transformers",
        import_name: "transformers",
        pip_name: "transformers",
        display_name: "Hugging Face Transformers",
        requires_64bit: true,
        heavy_download_note: Some("Pulls tokenizers, safetensors, and huggingface-hub."),
        conflict_note: None,
    },
    PythonModuleSpec {
        id: "accelerate",
        import_name: "accelerate",
        pip_name: "accelerate",
        display_name: "Hugging Face Accelerate",
        requires_64bit: true,
        heavy_download_note: None,
        conflict_note: None,
    },
    PythonModuleSpec {
        id: "numpy",
        import_name: "numpy",
        pip_name: "numpy",
        display_name: "NumPy",
        requires_64bit: false,
        heavy_download_note: None,
        conflict_note: Some("NumPy 2.x vs 1.x ABI mismatch can break older compiled binary wheels."),
    },
    PythonModuleSpec {
        id: "cv2",
        import_name: "cv2",
        pip_name: "opencv-python",
        display_name: "OpenCV (cv2)",
        requires_64bit: true,
        heavy_download_note: None,
        conflict_note: Some("Python import name is 'cv2'; do not mix 'opencv-python' and 'opencv-python-headless' in one venv."),
    },
];

pub const FEATURE_GROUPS: [PythonFeatureGroupSpec; 4] = [
    PythonFeatureGroupSpec {
        id: "captions",
        label: "Captions",
        description: "Clean-room speech transcription and video subtitle runtime modules.",
        default_env_id: "default",
        supports_isolated_env: true,
        module_ids: &["whisper", "torch", "moviepy", "numpy"],
        requires_64bit: true,
        package_mappings_verified: false,
        verification_note: "Clean-room package grouping; exact reference Flex 3.0.4 PyPI version pins and CUDA wheel rules are unverified.",
    },
    PythonFeatureGroupSpec {
        id: "bgremove",
        label: "Background Removal",
        description: "Clean-room ONNX matting and image segmentation runtime modules.",
        default_env_id: "default",
        supports_isolated_env: true,
        module_ids: &["rembg", "onnxruntime", "pil", "numpy"],
        requires_64bit: true,
        package_mappings_verified: false,
        verification_note: "Clean-room package grouping; exact reference Flex 3.0.4 PyPI version pins and GPU package variant rules are unverified.",
    },
    PythonFeatureGroupSpec {
        id: "imagen",
        label: "Image Generation",
        description: "Clean-room diffusion and tensor inference runtime modules.",
        default_env_id: "default",
        supports_isolated_env: true,
        module_ids: &["diffusers", "transformers", "accelerate", "torch", "pil", "numpy"],
        requires_64bit: true,
        package_mappings_verified: false,
        verification_note: "Clean-room package grouping; exact reference Flex 3.0.4 PyPI version pins and CUDA index rules are unverified.",
    },
    PythonFeatureGroupSpec {
        id: "colour",
        label: "Colour",
        description: "Clean-room frame/image array processing modules for colour workflows.",
        default_env_id: "default",
        supports_isolated_env: true,
        module_ids: &["cv2", "numpy", "pil"],
        requires_64bit: true,
        package_mappings_verified: false,
        verification_note: "Unverified clean-room mapping: exact reference package membership for the 'colour' group is undocumented in available workspace evidence.",
    },
];

pub fn list_feature_modules() -> &'static [PythonModuleSpec] {
    &FEATURE_MODULES
}

pub fn list_feature_groups() -> &'static [PythonFeatureGroupSpec] {
    &FEATURE_GROUPS
}

pub fn lookup_module_spec(module_id_or_import: &str) -> Result<&'static PythonModuleSpec, String> {
    let trimmed = module_id_or_import.trim();
    if trimmed.is_empty() {
        return Err("Python module identifier cannot be empty.".to_string());
    }
    FEATURE_MODULES
        .iter()
        .find(|m| m.id.eq_ignore_ascii_case(trimmed) || m.import_name == trimmed)
        .ok_or_else(|| {
            format!(
                "Unknown Python feature module '{}': rejected by static allowlist.",
                trimmed
            )
        })
}

pub fn lookup_feature_group(group_id: &str) -> Result<&'static PythonFeatureGroupSpec, String> {
    let trimmed = group_id.trim();
    if trimmed.is_empty() {
        return Err("Python feature group identifier cannot be empty.".to_string());
    }
    FEATURE_GROUPS
        .iter()
        .find(|g| g.id.eq_ignore_ascii_case(trimmed))
        .ok_or_else(|| {
            format!(
                "Unknown Python feature group '{}': expected one of captions, bgremove, imagen, colour.",
                trimmed
            )
        })
}

pub fn resolve_group_module_specs(group_id: &str) -> Result<Vec<&'static PythonModuleSpec>, String> {
    let group = lookup_feature_group(group_id)?;
    group
        .module_ids
        .iter()
        .map(|id| lookup_module_spec(id))
        .collect()
}

/// Resolves ordered install specs for a feature group while supporting optional per-group
/// environment isolation and future version constraints without hardcoding install execution.
pub fn resolve_group_install_targets(
    group_id: &str,
    isolate_per_group: bool,
    version_constraints: Option<&BTreeMap<String, String>>,
) -> Result<Vec<ResolvedPackageInstallSpec>, String> {
    let group = lookup_feature_group(group_id)?;
    let target_env_id = if isolate_per_group && group.supports_isolated_env {
        group.id.to_string()
    } else {
        group.default_env_id.to_string()
    };

    let specs = resolve_group_module_specs(group_id)?;
    Ok(specs
        .into_iter()
        .map(|m| ResolvedPackageInstallSpec {
            module_id: m.id.to_string(),
            import_name: m.import_name.to_string(),
            pip_name: m.pip_name.to_string(),
            version_constraint: version_constraints
                .and_then(|map| map.get(m.id))
                .cloned(),
            target_env_id: target_env_id.clone(),
        })
        .collect())
}

#[derive(Debug, Clone, Serialize)]
pub struct RejectedPythonCandidate {
    pub raw_path: String,
    pub source: String,
    pub is_store_stub: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManagedPythonInterpreter {
    pub version: String,
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    pub arch_bits: u8,
    pub machine: String,
    pub executable: String,
    pub base_prefix: Option<String>,
    pub is_venv: bool,
    pub on_path: bool,
    pub sources: Vec<String>,
    pub has_pip: bool,
    pub pip_version: Option<String>,
    pub has_venv: bool,
    pub has_ensurepip: bool,
    pub has_ssl: bool,
    pub ssl_version: Option<String>,
    pub ssl_ca_count: usize,
    pub ssl_ready: bool,
    pub is_embedded_pth: bool,
    pub supported_python: bool,
    pub ml_compatible: bool,
    /// "ready" | "limited" | "unsupported"
    pub compatibility_status: String,
    pub compatibility_notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModuleProbeStatus {
    pub id: String,
    pub import_name: String,
    pub pip_name: String,
    pub display_name: String,
    pub installed: bool,
    pub import_ok: bool,
    pub installed_version: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PythonDiscoveryReport {
    pub interpreters: Vec<ManagedPythonInterpreter>,
    pub rejected_candidates: Vec<RejectedPythonCandidate>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct RawPythonProbeOutput {
    pub version: String,
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    pub arch_bits: u8,
    pub machine: String,
    pub base_prefix: Option<String>,
    pub is_venv: bool,
    pub has_pip: bool,
    pub pip_version: Option<String>,
    pub has_venv: bool,
    pub has_ensurepip: bool,
    pub has_ssl: bool,
    pub ssl_version: Option<String>,
    pub ssl_ca_count: usize,
    pub is_embedded_pth: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct RawModulesProbeItem {
    id: String,
    import_ok: bool,
    installed_version: Option<String>,
    error: Option<String>,
}

const INTERPRETER_PROBE_SCRIPT: &str = r#"
import glob, importlib.util, json, os, platform, struct, sys
has_pip = importlib.util.find_spec("pip") is not None
pip_ver = None
if has_pip:
    try:
        import importlib.metadata as md
        pip_ver = md.version("pip")
    except Exception:
        pip_ver = None
has_venv = importlib.util.find_spec("venv") is not None
has_ensurepip = importlib.util.find_spec("ensurepip") is not None
has_ssl = importlib.util.find_spec("ssl") is not None
ssl_ver = None
ssl_ca_count = 0
if has_ssl:
    try:
        import ssl
        ssl_ver = getattr(ssl, "OPENSSL_VERSION", None)
        ctx = ssl.create_default_context()
        ssl_ca_count = len(ctx.get_ca_certs())
    except Exception:
        ssl_ca_count = 0
exe_dir = os.path.dirname(os.path.abspath(sys.executable))
is_pth = bool(glob.glob(os.path.join(exe_dir, "*._pth")))
payload = {
    "version": "{}.{}.{}".format(sys.version_info[0], sys.version_info[1], sys.version_info[2]),
    "major": int(sys.version_info[0]),
    "minor": int(sys.version_info[1]),
    "patch": int(sys.version_info[2]),
    "arch_bits": int(struct.calcsize("P") * 8),
    "machine": str(platform.machine() or ""),
    "base_prefix": str(getattr(sys, "base_prefix", sys.prefix) or ""),
    "is_venv": bool(getattr(sys, "base_prefix", sys.prefix) != sys.prefix),
    "has_pip": bool(has_pip),
    "pip_version": pip_ver,
    "has_venv": bool(has_venv),
    "has_ensurepip": bool(has_ensurepip),
    "has_ssl": bool(has_ssl),
    "ssl_version": ssl_ver,
    "ssl_ca_count": int(ssl_ca_count),
    "is_embedded_pth": bool(is_pth),
}
print(json.dumps(payload))
"#;

const MODULES_PROBE_SCRIPT: &str = r#"
import importlib, importlib.metadata, json
SPECS = [
    ("whisper", "whisper", "openai-whisper"),
    ("torch", "torch", "torch"),
    ("moviepy", "moviepy", "moviepy"),
    ("rembg", "rembg", "rembg"),
    ("pil", "PIL", "pillow"),
    ("onnxruntime", "onnxruntime", "onnxruntime"),
    ("diffusers", "diffusers", "diffusers"),
    ("transformers", "transformers", "transformers"),
    ("accelerate", "accelerate", "accelerate"),
    ("numpy", "numpy", "numpy"),
    ("cv2", "cv2", "opencv-python"),
]
out = []
for mod_id, imp_name, pip_name in SPECS:
    ver = None
    try:
        ver = importlib.metadata.version(pip_name)
    except Exception:
        ver = None
    imp_ok = False
    err = None
    try:
        m = importlib.import_module(imp_name)
        imp_ok = True
        if ver is None:
            v = getattr(m, "__version__", None)
            if isinstance(v, str) and v:
                ver = v
    except Exception as exc:
        err = "{}: {}".format(type(exc).__name__, str(exc))[:240]
    out.append({
        "id": mod_id,
        "import_ok": imp_ok,
        "installed_version": ver,
        "error": err,
    })
print(json.dumps(out))
"#;

fn is_store_stub_path_str(raw: &str) -> bool {
    let lower = raw.replace('/', "\\").to_ascii_lowercase();
    lower.contains("\\windowsapps\\python") || lower.contains("\\microsoft\\windowsapps\\")
}

fn check_ancestors_reparse_free(target: &Path) -> Result<(), String> {
    let mut cur = target.parent();
    while let Some(dir) = cur {
        if dir.as_os_str().is_empty() || dir.parent().is_none() {
            break;
        }
        let meta = fs::symlink_metadata(dir).map_err(|e| {
            format!(
                "Unable to inspect ancestor directory metadata '{}': {}",
                dir.display(),
                e
            )
        })?;
        if is_metadata_reparse_point(&meta) {
            return Err(format!(
                "Ancestor directory '{}' is a symbolic link or Windows junction reparse point.",
                dir.display()
            ));
        }
        cur = dir.parent();
    }
    Ok(())
}

/// Validates any discovered or selected Python executable candidate without executing it.
/// Preserves all existing Phase 4A path checks while also rejecting ancestor/leaf Windows junctions.
pub fn validate_python_candidate_path(raw_path: &str) -> Result<PathBuf, String> {
    let trimmed = raw_path.trim();
    if is_store_stub_path_str(trimmed) {
        return Err("Microsoft Store Python redirector stub is not a usable Python runtime.".to_string());
    }

    let local = validate_windows_local_path(trimmed)?;
    if let Some(stem) = local.file_stem().and_then(|s| s.to_str()) {
        if is_windows_reserved_name(stem) {
            return Err(format!(
                "Python executable name '{}' uses a reserved Windows device name.",
                stem
            ));
        }
    }

    let meta = fs::symlink_metadata(&local)
        .map_err(|_| format!("Python executable does not exist on disk: {}", local.display()))?;
    if is_metadata_reparse_point(&meta) {
        return Err(format!(
            "Symbolic links and Windows reparse points are not allowed for Python paths: {}",
            local.display()
        ));
    }
    check_ancestors_reparse_free(&local)?;

    let canon = validate_python_executable_path(trimmed)?;
    let canon_meta = fs::symlink_metadata(&canon).map_err(|e| {
        format!(
            "Failed re-inspecting canonical Python path {}: {}",
            canon.display(),
            e
        )
    })?;
    if is_metadata_reparse_point(&canon_meta) {
        return Err("Canonical Python path resolved to a reparse point.".to_string());
    }
    if is_store_stub_path_str(&canon.to_string_lossy()) {
        return Err("Microsoft Store Python redirector stub is not a usable Python runtime.".to_string());
    }

    Ok(canon)
}

fn is_cwd_hijack_risk(candidate: &Path) -> bool {
    let Ok(cwd) = std::env::current_dir() else {
        return false;
    };
    let Some(parent) = candidate.parent() else {
        return false;
    };
    let cwd_norm = strip_verbatim_disk_prefix(&cwd)
        .unwrap_or(cwd)
        .to_string_lossy()
        .to_ascii_lowercase();
    let parent_norm = parent.to_string_lossy().to_ascii_lowercase();
    if parent_norm != cwd_norm {
        return false;
    }
    let path_env = std::env::var_os("PATH").unwrap_or_default();
    !std::env::split_paths(&path_env).any(|p| {
        p.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .eq_ignore_ascii_case(cwd_norm.trim_end_matches(['\\', '/']))
    })
}

pub(crate) fn run_bounded_command_with_timeout(
    exe: &Path,
    args: &[&str],
    timeout: Duration,
    clear_python_env: bool,
) -> Result<(i32, String, String), String> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if clear_python_env {
        cmd.env_remove("PYTHONPATH")
            .env_remove("PYTHONHOME")
            .env_remove("PYTHONSTARTUP")
            .env_remove("PYTHONUSERBASE");
    }

    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed spawning {}: {}", exe.display(), e))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stdout_pipe {
            let _ = (&mut r).take(MAX_PROBE_STDOUT_BYTES).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });
    let stderr_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = stderr_pipe {
            let _ = (&mut r).take(MAX_PROBE_STDERR_BYTES).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).to_string()
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_thread.join();
                    let _ = stderr_thread.join();
                    return Err(format!(
                        "Timed out after {}s executing {}",
                        timeout.as_secs(),
                        exe.display()
                    ));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = stdout_thread.join();
                let _ = stderr_thread.join();
                return Err(format!("Failed waiting on {}: {}", exe.display(), e));
            }
        }
    };

    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    let code = status.code().unwrap_or(-1);
    Ok((code, stdout, stderr))
}

pub(crate) fn evaluate_interpreter_compatibility(
    raw: RawPythonProbeOutput,
    executable: String,
    on_path: bool,
    sources: Vec<String>,
) -> ManagedPythonInterpreter {
    let supported_python = raw.major == 3 && raw.minor >= 9;
    let ssl_ready = raw.has_ssl && raw.ssl_ca_count > 0;
    let mut notes = Vec::new();

    if raw.major != 3 {
        notes.push(format!("Unsupported major Python version {}.x (Python 3 required).", raw.major));
    } else if raw.minor < 9 {
        notes.push(format!(
            "Python {}.{} is older than supported minimum 3.9.",
            raw.major, raw.minor
        ));
    } else if raw.minor >= 13 {
        notes.push(format!(
            "Python {}.{} detected; some third-party binary ML wheels may not yet target newer minor releases.",
            raw.major, raw.minor
        ));
    }

    if raw.arch_bits != 64 {
        notes.push(format!(
            "{}-bit interpreter detected; 64-bit Windows Python is required for PyTorch, ONNX Runtime, and OpenCV.",
            raw.arch_bits
        ));
    }
    if !raw.has_pip {
        notes.push("pip module is unavailable in this interpreter.".to_string());
    }
    if !raw.has_venv {
        notes.push("Standard library venv module is unavailable; isolated environment creation may fail.".to_string());
    }
    if !raw.has_ssl {
        notes.push("Python ssl module is unavailable; HTTPS package installation cannot verify TLS.".to_string());
    } else if raw.ssl_ca_count == 0 {
        notes.push("OpenSSL default CA certificate store returned 0 certificates.".to_string());
    }
    if raw.is_embedded_pth {
        notes.push("Embedded/._pth distribution detected; standard venv creation and site-packages resolution are restricted.".to_string());
    }

    let ml_compatible = supported_python
        && raw.arch_bits == 64
        && raw.has_venv
        && ssl_ready
        && !raw.is_embedded_pth;

    let compatibility_status = if !supported_python || raw.is_embedded_pth {
        "unsupported"
    } else if ml_compatible && raw.has_pip {
        "ready"
    } else {
        "limited"
    }
    .to_string();

    ManagedPythonInterpreter {
        version: raw.version,
        major: raw.major,
        minor: raw.minor,
        patch: raw.patch,
        arch_bits: raw.arch_bits,
        machine: raw.machine,
        executable,
        base_prefix: raw.base_prefix.filter(|s| !s.is_empty()),
        is_venv: raw.is_venv,
        on_path,
        sources,
        has_pip: raw.has_pip,
        pip_version: raw.pip_version,
        has_venv: raw.has_venv,
        has_ensurepip: raw.has_ensurepip,
        has_ssl: raw.has_ssl,
        ssl_version: raw.ssl_version,
        ssl_ca_count: raw.ssl_ca_count,
        ssl_ready,
        is_embedded_pth: raw.is_embedded_pth,
        supported_python,
        ml_compatible,
        compatibility_status,
        compatibility_notes: notes,
    }
}

pub(crate) fn parse_probe_json_payload(json_line: &str) -> Result<RawPythonProbeOutput, String> {
    serde_json::from_str::<RawPythonProbeOutput>(json_line.trim())
        .map_err(|e| format!("Invalid Python probe JSON payload: {}", e))
}

pub fn probe_validated_interpreter(
    raw_or_canon_path: &str,
    on_path: bool,
    sources: Vec<String>,
) -> Result<ManagedPythonInterpreter, String> {
    let canon = validate_python_candidate_path(raw_or_canon_path)?;
    let (code, stdout, stderr) = run_bounded_command_with_timeout(
        &canon,
        &["-I", "-c", INTERPRETER_PROBE_SCRIPT],
        DEFAULT_PROBE_TIMEOUT,
        true,
    )?;
    if code != 0 {
        return Err(format!(
            "Python probe exited with status {} ({}): {}",
            code,
            canon.display(),
            stderr.trim()
        ));
    }
    let last_line = stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .ok_or_else(|| "Python probe produced empty output.".to_string())?;
    let parsed = parse_probe_json_payload(last_line)?;
    Ok(evaluate_interpreter_compatibility(
        parsed,
        canon.to_string_lossy().to_string(),
        on_path,
        sources,
    ))
}

pub fn probe_interpreter_modules(raw_or_canon_path: &str) -> Result<Vec<ModuleProbeStatus>, String> {
    let canon = validate_python_candidate_path(raw_or_canon_path)?;
    let (code, stdout, stderr) = run_bounded_command_with_timeout(
        &canon,
        &["-I", "-c", MODULES_PROBE_SCRIPT],
        DEFAULT_PROBE_TIMEOUT,
        true,
    )?;
    if code != 0 {
        return Err(format!(
            "Python module probe exited with status {} ({}): {}",
            code,
            canon.display(),
            stderr.trim()
        ));
    }
    let last_line = stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .ok_or_else(|| "Python module probe produced empty output.".to_string())?;

    let raw_items: Vec<RawModulesProbeItem> = serde_json::from_str(last_line)
        .map_err(|e| format!("Failed parsing module probe JSON: {}", e))?;

    let mut statuses = Vec::with_capacity(FEATURE_MODULES.len());
    for spec in &FEATURE_MODULES {
        let found = raw_items.iter().find(|r| r.id == spec.id);
        let (import_ok, installed_version, error) = match found {
            Some(item) => (
                item.import_ok,
                item.installed_version.clone(),
                item.error.clone(),
            ),
            None => (false, None, Some("Module status omitted by probe.".to_string())),
        };
        let installed = import_ok || installed_version.is_some();
        statuses.push(ModuleProbeStatus {
            id: spec.id.to_string(),
            import_name: spec.import_name.to_string(),
            pip_name: spec.pip_name.to_string(),
            display_name: spec.display_name.to_string(),
            installed,
            import_ok,
            installed_version,
            error,
        });
    }
    Ok(statuses)
}

/// Pure helper extracting candidate executable paths from PEP 514 `SOFTWARE\Python` registry trees.
/// Read-only; returned raw strings must still pass `validate_python_candidate_path` before probing.
pub fn collect_pep514_candidates_from_hive(
    hive: winreg::HKEY,
    view_flag: u32,
    source_label: &str,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let root = RegKey::predef(hive);
    let Ok(py_root) = root.open_subkey_with_flags("SOFTWARE\\Python", KEY_READ | view_flag) else {
        return out;
    };

    for company_res in py_root.enum_keys() {
        let Ok(company) = company_res else {
            continue;
        };
        if company.eq_ignore_ascii_case("PyLauncher") {
            continue;
        }
        let Ok(company_key) = py_root.open_subkey_with_flags(&company, KEY_READ | view_flag) else {
            continue;
        };
        for tag_res in company_key.enum_keys() {
            let Ok(tag) = tag_res else {
                continue;
            };
            let Ok(tag_key) = company_key.open_subkey_with_flags(&tag, KEY_READ | view_flag) else {
                continue;
            };
            let Ok(inst_key) = tag_key.open_subkey_with_flags("InstallPath", KEY_READ | view_flag)
            else {
                continue;
            };
            if let Ok(exec_path) = inst_key.get_value::<String, _>("ExecutablePath") {
                let trimmed = exec_path.trim().to_string();
                if !trimmed.is_empty() {
                    out.push((trimmed, format!("{}:{}/{}", source_label, company, tag)));
                    continue;
                }
            }
            if let Ok(dir_path) = inst_key.get_value::<String, _>("") {
                let trimmed = dir_path.trim();
                if !trimmed.is_empty() {
                    let exe = PathBuf::from(trimmed).join("python.exe");
                    out.push((
                        exe.to_string_lossy().to_string(),
                        format!("{}:{}/{}", source_label, company, tag),
                    ));
                }
            }
        }
    }
    out
}

pub(crate) fn parse_py_launcher_0p_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(idx) = trimmed.to_ascii_lowercase().find(":\\") {
        let start = idx.saturating_sub(1);
        let candidate = trimmed[start..].trim();
        if candidate.is_empty() {
            return None;
        }
        return Some(candidate.to_string());
    }
    None
}

fn record_candidate(
    valid_map: &mut BTreeMap<String, (PathBuf, Vec<String>, bool)>,
    rejected: &mut Vec<RejectedPythonCandidate>,
    rejected_seen: &mut HashSet<String>,
    raw_path: &str,
    source: &str,
    from_path: bool,
    check_cwd: bool,
) {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return;
    }
    match validate_python_candidate_path(trimmed) {
        Ok(canon) => {
            if check_cwd && is_cwd_hijack_risk(&canon) {
                let key = format!("cwd:{}", canon.to_string_lossy().to_ascii_lowercase());
                if rejected_seen.insert(key) {
                    rejected.push(RejectedPythonCandidate {
                        raw_path: canon.to_string_lossy().to_string(),
                        source: source.to_string(),
                        is_store_stub: false,
                        reason: "Rejected PATH candidate from current working directory (CWD hijack risk).".to_string(),
                    });
                }
                return;
            }
            let norm = canon.to_string_lossy().to_ascii_lowercase();
            let entry = valid_map
                .entry(norm)
                .or_insert_with(|| (canon, Vec::new(), false));
            if !entry.1.iter().any(|s| s == source) {
                entry.1.push(source.to_string());
            }
            if from_path {
                entry.2 = true;
            }
        }
        Err(reason) => {
            let store_stub = is_store_stub_path_str(trimmed);
            let key = format!("{}|{}", trimmed.to_ascii_lowercase(), source);
            if rejected_seen.insert(key) {
                rejected.push(RejectedPythonCandidate {
                    raw_path: trimmed.to_string(),
                    source: source.to_string(),
                    is_store_stub: store_stub,
                    reason,
                });
            }
        }
    }
}

pub fn discover_python_interpreters_detailed() -> PythonDiscoveryReport {
    let mut valid_map: BTreeMap<String, (PathBuf, Vec<String>, bool)> = BTreeMap::new();
    let mut rejected = Vec::new();
    let mut rejected_seen = HashSet::new();

    // 1. PATH via verified %SystemRoot%\System32\where.exe
    if let Ok(where_exe) = resolve_system_executable("where") {
        if let Ok((0, stdout, _)) = run_bounded_command_with_timeout(
            &where_exe,
            &["python"],
            Duration::from_secs(5),
            false,
        ) {
            for line in stdout.lines() {
                record_candidate(
                    &mut valid_map,
                    &mut rejected,
                    &mut rejected_seen,
                    line.trim(),
                    "path",
                    true,
                    true,
                );
            }
        }
    }

    // 2. Python Launcher (py.exe -0p)
    let py_launcher = resolve_system_executable("py").ok().or_else(|| {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|d| d.join("Programs").join("Python").join("Launcher").join("py.exe"))
            .filter(|p| p.is_file())
    });
    if let Some(py_exe) = py_launcher {
        if let Ok((0, stdout, _)) = run_bounded_command_with_timeout(
            &py_exe,
            &["-0p"],
            Duration::from_secs(5),
            false,
        ) {
            for line in stdout.lines() {
                if let Some(p) = parse_py_launcher_0p_line(line) {
                    record_candidate(
                        &mut valid_map,
                        &mut rejected,
                        &mut rejected_seen,
                        &p,
                        "py_launcher",
                        false,
                        false,
                    );
                }
            }
        }
    }

    // 3. Per-user %LOCALAPPDATA%\Programs\Python\Python*
    if let Some(local_app) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        let base = local_app.join("Programs").join("Python");
        if let Ok(base_meta) = fs::symlink_metadata(&base) {
            if !is_metadata_reparse_point(&base_meta) {
                if let Ok(entries) = fs::read_dir(&base) {
                    for entry in entries.flatten() {
                        let candidate = entry.path().join("python.exe");
                        if candidate.exists() {
                            record_candidate(
                                &mut valid_map,
                                &mut rejected,
                                &mut rejected_seen,
                                &candidate.to_string_lossy(),
                                "localappdata",
                                false,
                                false,
                            );
                        }
                    }
                }
            }
        }
    }

    // 4. Read-only Windows PEP 514 registry discovery (HKCU + HKLM, 64-bit & 32-bit views)
    for (hive, view, label) in [
        (HKEY_CURRENT_USER, KEY_WOW64_64KEY, "pep514_hkcu_64"),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, "pep514_hklm_64"),
        (HKEY_CURRENT_USER, KEY_WOW64_32KEY, "pep514_hkcu_32"),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, "pep514_hklm_32"),
    ] {
        for (raw_path, src) in collect_pep514_candidates_from_hive(hive, view, label) {
            record_candidate(
                &mut valid_map,
                &mut rejected,
                &mut rejected_seen,
                &raw_path,
                &src,
                false,
                false,
            );
        }
    }

    let mut interpreters = Vec::new();
    for (_norm, (canon, sources, on_path)) in valid_map.into_iter().take(MAX_DISCOVERED_PYTHONS) {
        match probe_validated_interpreter(&canon.to_string_lossy(), on_path, sources) {
            Ok(info) => interpreters.push(info),
            Err(err) => rejected.push(RejectedPythonCandidate {
                raw_path: canon.to_string_lossy().to_string(),
                source: "probe".to_string(),
                is_store_stub: false,
                reason: err,
            }),
        }
    }

    // Sort: ready & 64-bit newest first, then on_path, then executable
    interpreters.sort_by(|a, b| {
        b.ml_compatible
            .cmp(&a.ml_compatible)
            .then_with(|| b.major.cmp(&a.major))
            .then_with(|| b.minor.cmp(&a.minor))
            .then_with(|| b.patch.cmp(&a.patch))
            .then_with(|| b.on_path.cmp(&a.on_path))
            .then_with(|| a.executable.cmp(&b.executable))
    });

    PythonDiscoveryReport {
        interpreters,
        rejected_candidates: rejected,
    }
}

pub fn check_binary_name_allowed(name: &str) -> bool {
    is_valid_python_binary_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fresh_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("{}_{}_{}", prefix, std::process::id(), nanos));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn validates_and_rejects_python_candidates_including_store_stubs_unc_junctions_and_cwd_hijack() {
        let root = fresh_temp_dir("fpm_pymgr_sec");
        let safe_dir = root.join("Python312");
        fs::create_dir_all(&safe_dir).unwrap();
        let fake_py = safe_dir.join("python.exe");
        fs::write(&fake_py, b"not-executed-in-validation-test").unwrap();

        // Valid candidate path passes path validation
        let validated = validate_python_candidate_path(&fake_py.to_string_lossy()).unwrap();
        assert!(validated.ends_with("python.exe"));

        // Versioned binary name allowed
        let fake_py311 = safe_dir.join("python3.11.exe");
        fs::write(&fake_py311, b"stub").unwrap();
        assert!(validate_python_candidate_path(&fake_py311.to_string_lossy()).is_ok());

        // Reject WindowsApps Store stubs without executing
        assert!(validate_python_candidate_path(
            r"C:\Users\Admin\AppData\Local\Microsoft\WindowsApps\python.exe"
        )
        .is_err());
        assert!(is_store_stub_path_str(
            r"C:\Users\Admin\AppData\Local\Microsoft\WindowsApps\PythonSoftwareFoundation.Python.3.12\python.exe"
        ));

        // Reject UNC, traversal, reserved names, non-Python binary
        for bad in [
            r"\\server\share\python.exe",
            r"\\.\COM1",
            &format!("{}\\..\\Python312\\python.exe", safe_dir.display()),
            r"C:\Windows\System32\cmd.exe",
            r"C:\Temp\CON\python.exe",
            &safe_dir.to_string_lossy(),
        ] {
            assert!(
                validate_python_candidate_path(bad).is_err(),
                "expected validate_python_candidate_path to reject '{}'",
                bad
            );
        }

        // Reject NTFS junction parent directory
        let junc_parent = root.join("junc_py_dir");
        let link_out = Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junc_parent.to_string_lossy(),
                &safe_dir.to_string_lossy(),
            ])
            .output()
            .unwrap();
        assert!(link_out.status.success(), "mklink /J failed: {:?}", link_out);
        let junc_py = junc_parent.join("python.exe");
        let junc_err = validate_python_candidate_path(&junc_py.to_string_lossy()).unwrap_err();
        assert!(
            junc_err.to_lowercase().contains("reparse") || junc_err.to_lowercase().contains("junction"),
            "unexpected junction rejection message: {}",
            junc_err
        );

        // Record candidate rejects CWD hijack and records Store stub safely
        let mut valid_map = BTreeMap::new();
        let mut rejected = Vec::new();
        let mut seen = HashSet::new();
        record_candidate(
            &mut valid_map,
            &mut rejected,
            &mut seen,
            r"C:\Users\Admin\AppData\Local\Microsoft\WindowsApps\python.exe",
            "path",
            true,
            true,
        );
        assert!(valid_map.is_empty());
        assert_eq!(rejected.len(), 1);
        assert!(rejected[0].is_store_stub);

        // Simulate CWD hijack check with an actual file inside CWD if needed
        if let Ok(cwd) = std::env::current_dir() {
            let cwd_py = cwd.join("python.exe");
            // Only test is_cwd_hijack_risk behavior without touching workspace files
            assert_eq!(is_cwd_hijack_risk(&cwd_py), !std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|p| p == cwd));
        }

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn parses_probe_payload_and_evaluates_arch_ssl_venv_and_version_readiness() {
        let ready_json = r#"{
            "version":"3.12.7","major":3,"minor":12,"patch":7,
            "arch_bits":64,"machine":"AMD64","base_prefix":"C:\\Python312",
            "is_venv":false,"has_pip":true,"pip_version":"24.2",
            "has_venv":true,"has_ensurepip":true,"has_ssl":true,
            "ssl_version":"OpenSSL 3.0.15","ssl_ca_count":42,"is_embedded_pth":false
        }"#;
        let parsed = parse_probe_json_payload(ready_json).unwrap();
        let info = evaluate_interpreter_compatibility(
            parsed,
            r"C:\Python312\python.exe".to_string(),
            true,
            vec!["path".to_string(), "pep514_hklm_64".to_string()],
        );
        assert_eq!(info.version, "3.12.7");
        assert_eq!(info.arch_bits, 64);
        assert!(info.has_pip);
        assert!(info.has_venv);
        assert!(info.ssl_ready);
        assert_eq!(info.ssl_ca_count, 42);
        assert!(info.ml_compatible);
        assert_eq!(info.compatibility_status, "ready");

        // 32-bit + 0 CA certs + no pip -> limited & ml_compatible == false
        let x86_json = r#"{
            "version":"3.11.4","major":3,"minor":11,"patch":4,
            "arch_bits":32,"machine":"x86","base_prefix":"C:\\Python311-32",
            "is_venv":false,"has_pip":false,"pip_version":null,
            "has_venv":true,"has_ensurepip":false,"has_ssl":true,
            "ssl_version":"OpenSSL 1.1.1","ssl_ca_count":0,"is_embedded_pth":false
        }"#;
        let x86_info = evaluate_interpreter_compatibility(
            parse_probe_json_payload(x86_json).unwrap(),
            r"C:\Python311-32\python.exe".to_string(),
            false,
            vec!["pep514_hklm_32".to_string()],
        );
        assert!(!x86_info.ssl_ready);
        assert!(!x86_info.ml_compatible);
        assert_eq!(x86_info.compatibility_status, "limited");
        assert!(x86_info
            .compatibility_notes
            .iter()
            .any(|n| n.contains("32-bit")));
        assert!(x86_info
            .compatibility_notes
            .iter()
            .any(|n| n.contains("0 certificates")));

        // Embedded ._pth Python 3.12 -> unsupported
        let pth_json = r#"{
            "version":"3.12.0","major":3,"minor":12,"patch":0,
            "arch_bits":64,"machine":"AMD64","base_prefix":"C:\\EmbedPy",
            "is_venv":false,"has_pip":false,"pip_version":null,
            "has_venv":false,"has_ensurepip":false,"has_ssl":true,
            "ssl_version":"OpenSSL 3.0","ssl_ca_count":10,"is_embedded_pth":true
        }"#;
        let pth_info = evaluate_interpreter_compatibility(
            parse_probe_json_payload(pth_json).unwrap(),
            r"C:\EmbedPy\python.exe".to_string(),
            false,
            vec![],
        );
        assert!(!pth_info.ml_compatible);
        assert_eq!(pth_info.compatibility_status, "unsupported");
    }

    #[test]
    fn exposes_eleven_modules_four_groups_with_pip_mappings_and_rejects_unknown_ids() {
        let mods = list_feature_modules();
        assert_eq!(mods.len(), 11);

        let expected_pairs = [
            ("whisper", "whisper", "openai-whisper"),
            ("torch", "torch", "torch"),
            ("moviepy", "moviepy", "moviepy"),
            ("rembg", "rembg", "rembg"),
            ("pil", "PIL", "pillow"),
            ("onnxruntime", "onnxruntime", "onnxruntime"),
            ("diffusers", "diffusers", "diffusers"),
            ("transformers", "transformers", "transformers"),
            ("accelerate", "accelerate", "accelerate"),
            ("numpy", "numpy", "numpy"),
            ("cv2", "cv2", "opencv-python"),
        ];
        for (id, imp, pip_pkg) in expected_pairs {
            let spec = lookup_module_spec(id).unwrap();
            assert_eq!(spec.import_name, imp);
            assert_eq!(spec.pip_name, pip_pkg);
            // Lookup by Python import_name also resolves
            assert_eq!(lookup_module_spec(imp).unwrap().id, id);
        }

        // All 4 feature groups resolve and explicitly mark unverified reference status
        let groups = list_feature_groups();
        assert_eq!(groups.len(), 4);
        for g_id in ["captions", "bgremove", "imagen", "colour"] {
            let grp = lookup_feature_group(g_id).unwrap();
            assert!(!grp.package_mappings_verified);
            assert!(!grp.verification_note.is_empty());
            assert!(grp.supports_isolated_env);
            let resolved = resolve_group_module_specs(g_id).unwrap();
            assert!(!resolved.is_empty());
        }
        assert!(lookup_feature_group("colour")
            .unwrap()
            .verification_note
            .contains("Unverified clean-room mapping"));

        // Also verify optional per-group isolation and caller-supplied version overrides work cleanly
        let mut overrides = BTreeMap::new();
        overrides.insert("torch".to_string(), ">=2.0,<3.0".to_string());
        let shared_targets = resolve_group_install_targets("captions", false, None).unwrap();
        assert!(shared_targets.iter().all(|t| t.target_env_id == "default"));
        assert!(shared_targets.iter().all(|t| t.version_constraint.is_none()));
        let isolated_targets =
            resolve_group_install_targets("captions", true, Some(&overrides)).unwrap();
        assert!(isolated_targets
            .iter()
            .all(|t| t.target_env_id == "captions"));
        assert_eq!(
            isolated_targets
                .iter()
                .find(|t| t.module_id == "torch")
                .and_then(|t| t.version_constraint.as_deref()),
            Some(">=2.0,<3.0")
        );

        // Unknown / injection attempts fail closed
        for bad_mod in ["", "pandas", "openai-whisper;calc", "--extra-index-url", "torch==2.0"] {
            assert!(lookup_module_spec(bad_mod).is_err());
        }
        for bad_grp in ["", "all", "captions;whoami", "../imagen"] {
            assert!(lookup_feature_group(bad_grp).is_err());
        }
    }

    #[test]
    fn host_discovery_pep514_and_module_probe_run_read_only() {
        // Parse py -0p formatting variations
        assert_eq!(
            parse_py_launcher_0p_line(r" -V:3.12 *        C:\Python312\python.exe").as_deref(),
            Some(r"C:\Python312\python.exe")
        );
        assert!(parse_py_launcher_0p_line("   ").is_none());

        // Read-only PEP 514 + full discovery must never panic or execute unverified candidates
        let pep_hkcu = collect_pep514_candidates_from_hive(
            HKEY_CURRENT_USER,
            KEY_WOW64_64KEY,
            "pep514_hkcu_64",
        );
        for (p, src) in &pep_hkcu {
            assert!(!p.is_empty() && !src.is_empty());
        }

        let report = discover_python_interpreters_detailed();
        for py in &report.interpreters {
            assert!(validate_python_candidate_path(&py.executable).is_ok());
            assert!(check_binary_name_allowed(
                Path::new(&py.executable)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
            ));
        }

        // If a real Python interpreter exists on the test machine, probe all 11 modules read-only
        if let Some(first) = report.interpreters.first() {
            let statuses = probe_interpreter_modules(&first.executable).unwrap();
            assert_eq!(statuses.len(), 11);
            assert_eq!(statuses[0].pip_name, "openai-whisper");
            assert_eq!(statuses[4].import_name, "PIL");
            assert_eq!(statuses[4].pip_name, "pillow");
            assert_eq!(statuses[10].import_name, "cv2");
            assert_eq!(statuses[10].pip_name, "opencv-python");
        }
    }
}

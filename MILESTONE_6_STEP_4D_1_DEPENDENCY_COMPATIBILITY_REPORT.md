# Milestone 6 – Step 4D.1: STT Dependency Research & Windows CPU Compatibility Audit

**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Audit Date:** 2026-12-18  
**Scope:** Research-and-documentation-only Windows x64 CPU-only dependency, Python intersection, native binary, language coverage, and supply-chain audit for all five Milestone 6 STT engines (`qwen3-asr`, `moonshine`, `canary`, `indicconformer`, `sravaani`).  
**Execution Boundary Preserved:** Zero source, configuration, pin, or permission changes were made; zero `pip install` / `pip download` / `ensurepip` runs occurred; zero model weights or gated Hugging Face files were accessed; all five engines remain fail-closed (`DependencyUnverified` / `GatedAccessUnavailable`).

---

## 1. Executive Summary

- **No engine can be marked `VerifiedCandidate` from metadata alone.** All five engines require at least either clean-room Windows CPU runtime testing, dependency/API resolution, or security/credential approval before production enablement.
- **Most viable CPU candidate — `moonshine` (`CandidateNeedsRuntimeTest`, Python 3.12 x64 recommended; compatible 3.10–3.13):**
  - `moonshine-voice==0.1.6` ships a single `moonshine_voice-0.1.6-py3-none-win_amd64.whl` that bundles native `moonshine.dll` and `onnxruntime.dll`, requires **no PyTorch** and **no `transformers`**, and uses only 7 lightweight dependencies (`numpy`, `sounddevice`, `requests`, `tqdm`, `filelock`, `platformdirs`, `google-crc32c`).
  - However, upstream `download_file.py` reads `MOONSHINE_VOICE_CACHE` (not the reference executable's `FLEX_MOONSHINE_CACHE`), `moonshine_api.py` loads MSVC-built DLLs (`moonshine.dll` / `onnxruntime.dll`), `sounddevice` uses PortAudio, and PyPI provenance attestation is missing (HTTP 404). Runtime smoke testing is mandatory before enablement.
- **Second candidate — `qwen3-asr` (`CandidateNeedsRuntimeTest`, Python 3.12 x64 recommended):**
  - Upstream `qwen-asr==0.0.6` supports Python 3.12 cleanly across `transformers==4.57.6`, `accelerate==1.12.0`, `nagisa==0.2.11` (`cp312-win_amd64`), `DyNet38==2.2` (`cp312-win_amd64`), `soynlp==0.0.493`, `qwen-omni-utils==0.0.9`, `av==19.1.0` (`cp312-abi3-win_amd64`), `librosa==0.11.0`, `soundfile==0.14.0`, `flask==3.1.3`, `pytz==2026.6`, and official Windows CPU PyTorch (`torch==2.8.0+cpu` from `https://download.pytorch.org/whl/cpu`).
  - Critical caveats: `qwen-asr==0.0.6` mandates unpinned **`gradio`** (`gradio==6.34.0` conflicts with `transformers==4.57.6`'s `huggingface-hub<1.0,>=0.34.0`, requiring an explicit pin such as `gradio==5.50.0` whose full transitive tree has not been offline-solved here) and unpinned **`sox`** (`sox==1.5.0` has **no `.whl`**, sdist `.tar.gz` only). Static source audit confirms `qwen_asr` supports `torch.device("cpu")` and `float32`/eager attention, but real Windows CPU execution (~1.9 GB + ~1.9 GB aligner) is untested and documented to hit a `nagisa`/`DyNet38` non-ASCII Windows path bug and ~3.5s eager import latency. Note also: Qwen3-ASR covers 30 languages + 22 Chinese dialects and does **not** list Tamil.
- **Blocked European model — `canary` (`DependencyUnverified`; native NeMo = `WindowsUnsupported`):**
  - `nvidia/canary-1b-v2` officially instructs users to install NVIDIA `nemo_toolkit[asr]` and optimize for NVIDIA GPUs; NVIDIA NeMo (`nemo-toolkit==3.1.0`) requires `>=3.12`, injects `cuda-bindings`, relies on Linux/WSL2 build dependencies (`kaldialign`), and is **officially unsupported natively on Windows**.
  - Although the Hugging Face repo also includes `model.safetensors` (`"architectures": ["CanaryForConditionalGeneration"]`, `"transformers_version": "5.15.0.dev0"`), **no official `.onnx` weights exist** in `nvidia/canary-1b-v2`, `transformers>=5.15` (`>=3.11.0` in `5.27.1`) conflicts with Qwen's `4.57.6` and leaves `onnx==1.20.1`/`onnxruntime==1.20.1` unused/unverified, and Windows CPU inference for this ~1B-parameter encoder-decoder is unverified. **Language warning:** `canary-1b-v2` explicitly supports **25 European languages only and does NOT list Tamil (`ta`)**. Recommend keeping `canary` blocked.
- **Gated Indic models — `indicconformer` & `sravaani` (`GatedAccessUnavailable`; secondary: `DependencyUnverified`):**
  - Both repositories (`ai4bharat/indic-conformer-600m-multilingual`, `ARTPARK-IISc/SraVaani-1.0`) are **gated** on Hugging Face and require Windows Credential Manager / DPAPI storage approval before any credential/download flow.
  - Public model cards and papers show both rely on **`trust_remote_code=True`** (`AutoModel.from_pretrained(..., trust_remote_code=True)`) and custom Python wrappers/NeMo-derived codepaths, violating our `FPM_TRUST_REMOTE_CODE=0` policy until audited and cleanly decoupled. Keep gated access disabled.

---

## 2. Sources and Research Methodology

All claims below come strictly from read-only unauthenticated HTTP GET queries and public web search over official primary sources run on 2026-12-18:

1. **Workspace Baseline Specs (Read-Only):**
   - [MILESTONE_6_STEP_4A_STT_REFERENCE_PARITY_AUDIT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4A_STT_REFERENCE_PARITY_AUDIT.md)
   - [stt_provisioning.rs](file:///C:/Users/Admin/Downloads/flex-product-manager/src-tauri/src/stt_provisioning.rs#L535-L800)
2. **Official PyPI JSON & PEP 740 Integrity/Provenance APIs:**
   - `https://pypi.org/pypi/<package>/json` and `https://pypi.org/pypi/<package>/<version>/json`
   - `https://pypi.org/integrity/<package>/<version>/<filename>/provenance`
3. **Official PyTorch CPU PEP 503 Index:**
   - `https://download.pytorch.org/whl/cpu/torch/`
   - `https://download.pytorch.org/whl/cpu/torchaudio/`
   - `https://download.pytorch.org/whl/cpu/torchvision/`
4. **Official GitHub Project Repositories & Source Code:**
   - Qwen3-ASR: `https://github.com/QwenLM/Qwen3-ASR` (`pyproject.toml`, `README.md`, `qwen_asr/__init__.py`, `qwen_asr/inference/qwen3_asr.py`, `qwen_asr/inference/utils.py`, `qwen_asr/core/transformers_backend/modeling_qwen3_asr.py`, `examples/example_qwen3_asr_transformers.py`)
   - Moonshine: `https://github.com/moonshine-ai/moonshine` (`language-bindings/python/pyproject.toml`, `scripts/build-pip.bat`, `scripts/run-windows-ci.ps1`, `language-bindings/python/src/moonshine_voice/{moonshine_api.py,download.py,download_file.py,utils.py}`, GitHub Releases `v0.1.2`–`v0.1.6`)
   - AI4Bharat Public GitHub Org & IndicConformerASR: `https://api.github.com/orgs/AI4Bharat/repos`, `https://github.com/AI4Bharat/IndicConformerASR`, `https://github.com/AI4Bharat/NeMo`
   - NVIDIA NeMo: `https://github.com/NVIDIA/NeMo`
5. **Non-Gated Public Hugging Face Metadata & Model Cards (Zero Authentication Used):**
   - `https://huggingface.co/api/models/Qwen/Qwen3-ASR-0.6B`
   - `https://huggingface.co/api/models/nvidia/canary-1b-v2`, `README.md`, `config.json`, `processor_config.json`
6. **Public Documentation & Literature Searches (No Authenticated Fetches on Gated Repos):**
   - `ai4bharat/indic-conformer-600m-multilingual` public documentation / community notes
   - `ARTPARK-IISc/SraVaani-1.0` & arXiv:2608.08235 public documentation

---

## 3. Python Compatibility Matrix (Windows x64: 3.10, 3.11, 3.12, 3.13)

| Engine | Python 3.10 | Python 3.11 | Python 3.12 | Python 3.13 | Intersection Constraint Summary |
|---|---|---|---|---|---|
| **`qwen3-asr`** (`qwen-asr==0.0.6`) | **Blocked** unless `av` downgraded; `av@19.1.0` (`>=3.12`) & `av@18.1.1` (`>=3.11`) exclude 3.10 (`av@14.4.0` had no `win_amd64` wheel) | **Partial** (`av==18.1.1` works; `scikit-learn>=1.10.0` needs `>=3.12` -> must pin older `1.6.1`); `librosa==0.11.0` works | **Best Candidate** (`QwenLM` README target: `python=3.12`; `torch 2.8.0+cpu`, `nagisa==0.2.11`, `DyNet38==2.2`, `av==19.1.0`, `librosa==0.11.0`, `gradio==5.50.0` all have Py3.12 / universal wheels) | **Risky / Unverified** (Py3.13 removes stdlib `aifc`/`sunau` -> `librosa==0.11.0` adds `standard-aifc`/`standard-sunau`; unpinned `librosa@1.1.0` forces `>=3.13` + `numpy>=2.3.0`; `gradio` audio needs `audioop-lts`; unverified `nagisa`/`DyNet38` stability) | **`>=3.10` (`accelerate`), `>=3.12` (`av@19.1.0`), `huggingface-hub<1.0` (`transformers==4.57.6`)** intersect cleanly at **Python 3.12 x64** |
| **`moonshine`** (`moonshine-voice==0.1.6`) | **Compatible** (`requires_python >=3.8`; `google-crc32c==1.9.1` `>=3.10`; `moonshine_voice-0.1.6-py3-none-win_amd64.whl` uses pure C ABI via `ctypes`) | **Compatible** | **Compatible (Recommended)** | **Compatible** (C-ABI `py3-none-win_amd64`, all 7 deps have `cp313` or universal wheels) | Classifier lists up to 3.12 (`>=3.8`), `google-crc32c==1.9.1` needs `>=3.10` and publishes `cp310`–`cp313` `win_amd64` wheels |
| **`canary`** (`nvidia/canary-1b-v2`) | **Ineligible** (`transformers>=5.x` latest `5.27.1` requires `>=3.11.0`; `nemo-toolkit==3.1.0` requires `>=3.12`) | **Unresolved** (`transformers>=5.15.0` vs `nemo-toolkit==3.1.0` (`>=3.12`) WindowsUnsupported) | **Unresolved / Blocked** (native NeMo `WindowsUnsupported`; no official ONNX files; `CanaryForConditionalGeneration` CPU path untested) | **Unresolved / Blocked** | `nemo-toolkit` is Linux/WSL2-only on Windows (`kaldialign`, `cuda-bindings`); non-NeMo CPU execution unverified |
| **`indicconformer`** (`ai4bharat/indic-conformer-600m-multilingual`) | **Gated / Unresolved** (`onnx==1.20.1` requires `>=3.10`; `AI4Bharat/NeMo` docs target 3.8–3.10 WSL2/Linux) | **Gated / Unresolved** (`onnx==1.20.1`, `onnxruntime==1.20.1` have `cp311` wheels) | **Gated / Unresolved** (`onnx==1.20.1` uses `cp312-abi3-win_amd64`; `onnxruntime==1.20.1` has `cp312`) | **Gated / Caveated** (`onnx==1.20.1` lacks dedicated standard `cp313` wheel, relies on `cp312-abi3` while `cp313t` is free-threaded only) | Blocked by **Gated Access**, **`trust_remote_code=True`**, and unverified dependency intersection |
| **`sravaani`** (`ARTPARK-IISc/SraVaani-1.0`) | **Gated / Unresolved** (public docs list Python 3.10+) | **Gated / Unresolved** | **Gated / Unresolved** | **Gated / Caveated** (`onnx==1.20.1` abi3 caveat if ONNX pinned) | Blocked by **Gated Access**, **`trust_remote_code=True`**, and unverified dependency intersection |

---

## 4. PyTorch & TorchAudio Windows CPU-Only Wheel Matrix

Source: Official PyTorch CPU PEP 503 index (`https://download.pytorch.org/whl/cpu/torch/` and `https://download.pytorch.org/whl/cpu/torchaudio/`).  
**Critical policy finding:** PyPI's default index hosts `torch==2.16.0` (`>=3.11`, **without `+cpu` guarantees / pulls CUDA runtime wheels on Linux and larger default wheels on PyPI**). Windows CPU-only provisioning MUST target `https://download.pytorch.org/whl/cpu` explicitly and pair matching `torch` + `torchaudio` versions. Note: **`2.5.1+cpu` lacks Python 3.13 (`cp313`)**, and **`2.9.0+cpu`+ drops Python 3.9 (`cp39`)**.

| Release Pair | Python 3.10 (`cp310`) | Python 3.11 (`cp311`) | Python 3.12 (`cp312`) | Python 3.13 (`cp313`) | `torch` `win_amd64` Wheel & SHA-256 (Selected Tags) | `torchaudio` `win_amd64` Wheel & SHA-256 | Engine Applicability |
|---|---|---|---|---|---|---|---|
| **`2.5.1+cpu`** | Yes | Yes | Yes | **No** | `torch-2.5.1+cpu-cp312-cp312-win_amd64.whl`<br>`a6b720410350765d3d77c01a5ce098a6c45af446284e45e87a98b8a16e7d564d` | `torchaudio-2.5.1+cpu-cp312-cp312-win_amd64.whl`<br>`68b58c1dae7bb738df8a36f0d147d2c9c69e56a35ff40dedb84ac30aff2e59e1` | Legacy Py<=3.12; excluded if Py3.13 needed |
| **`2.6.0+cpu`** | Yes | Yes | Yes | Yes | `torch-2.6.0+cpu-cp312-cp312-win_amd64.whl`<br>`4027d982eb2781c93825ab9527f17fbbb12dbabf422298e4b954be60016f87d8` | `torchaudio-2.6.0+cpu-cp312-cp312-win_amd64.whl`<br>`75266c25d394bb5d70f83a38b1b4d858c074a767c18f7ff87443bdf193c1b236` | First CPU release supporting 3.10–3.13 |
| **`2.7.1+cpu`** | Yes | Yes | Yes | Yes | `torch-2.7.1+cpu-cp312-cp312-win_amd64.whl`<br>`0bc887068772233f532b51a3e8c8cfc682ae62bef74bf4e0c53526c8b9e4138f` | `torchaudio-2.7.1+cpu-cp312-cp312-win_amd64.whl`<br>`a71ef774991658188721f53ebf05c8858b2baf0abb17b65bf447b294f3e63e2e` | Matches `nemo>=2.7.0` lower bound (though NeMo unsupported on Windows) |
| **`2.8.0+cpu`** *(Candidate for `qwen3-asr`)* | Yes | Yes | Yes | Yes | `cp310`: `7cc4af6ba954f36c2163eab98cf113c137fc25aa8bbf1b06ef155968627beed2`<br>`cp311`: `7631ef49fbd38d382909525b83696dc12a55d68492ade4ace3883c62b9fc140f`<br>`cp312`: `2be20b2c05a0cce10430cc25f32b689259640d273232b2de357c35729132256d`<br>`cp313`: `e1ee1b2346ade3ea90306dfbec7e8ff17bc220d344109d189ae09078333b0856` | `cp310`: `e9e68f16f1afe108f0cb1c7d636d0242fdc43cbbcaab222a72a373b9d2799134`<br>`cp311`: `db37df7eee906f8fe0a639fdc673f3541cb2e173169b16d4133447eb922d1938`<br>`cp312`: `9b302192b570657c1cc787a4d487ae4bbb7f2aab1c01b1fcc46757e7f86f391e`<br>`cp313`: `0c2d081e24204768e636cbf05e1377c8a6964b8ed6fa3aa5092ba9af9bbc19c5` | **Strongest CPU-only baseline** for `qwen3-asr` on Py3.12 (`transformers==4.57.6` requires `>=2.2`, `accelerate==1.12.0` requires `>=2.0.0`); `torchaudio` not required for `qwen-asr` |
| **`2.9.1+cpu`** | Yes | Yes | Yes | Yes | `cp312`: `a4e06b4f441675d26b462123c8a83e77c55f1ec8ebc081203be2db1ea8054add` | `cp312`: `53dd3155b794019e8de2dc49d044f410e6bce081d23a0e6548c156f37dfc9d0d` | Newer alternative for Py3.10–3.14; slightly less ecosystem soak with `transformers==4.57.6` |

### CPU Inference Code-Path Audit
- **`qwen3-asr` (`qwen_asr==0.0.6`)**:
  - `qwen_asr/inference/qwen3_asr.py` lines 164–170 fall back to `torch.device("cpu")` and `torch.float32` if no CUDA device is attached.
  - `qwen_asr/core/transformers_backend/modeling_qwen3_asr.py` uses standard `ALL_ATTENTION_FUNCTIONS` / eager attention when `_attn_implementation != "flash_attention_2"`, and casts rotary embeddings under `torch.autocast(..., enabled=False)` (`# Force float32`).
  - **Caveat:** Official examples pass `dtype=torch.bfloat16, device_map="cuda:0"`; on CPU, callers must pass `dtype=torch.float32, device_map="cpu"` (no `flash_attention_2`, no `vllm`).
- **`moonshine` (`moonshine-voice==0.1.6`)**: Uses **native C++ / ONNX Runtime CPU** (`moonshine.dll` + `onnxruntime.dll`); does **not** import or require PyTorch at runtime (`[lora]`/`[finetune]` extras pull `torch` only for LoRA training and must be excluded).
- **`canary`**: Model card states `"designed and/or optimized to run on NVIDIA GPU-accelerated systems"`; NeMo runtime has Linux/GPU bias; CPU `CanaryForConditionalGeneration` (~978M–1B params) is untested and lacks verified deps.
- **`indicconformer` / `sravaani`**: Community/public docs show `.to("cpu")` in `AutoModel.from_pretrained(..., trust_remote_code=True)` scripts (`indicconformer` also uses `model_onnx.py` + `torchaudio.load`/`Resample`), but native CPU execution remains unverified without inspecting gated repository code.

---

## 5. Separate Dependency Tables by Engine

### 5.1 `qwen3-asr` (`qwen-asr==0.0.6`)

| Package | Relation | Declared Pin (`qwen-asr==0.0.6`) | Candidate Audit Version | `requires_python` | Win x64 `.whl`? | PyPI Provenance | Role & Notes |
|---|---|---|---|---|---|---|---|
| `qwen-asr` | Direct | `==0.0.6` | `0.0.6` | `>=3.9` | Pure Python (`py3-none-any.whl`) | `none` (404) | ASR wrapper + CLI (`vllm==0.14.0` extra excluded) |
| `transformers` | Direct | `==4.57.6` | `4.57.6` | `>=3.9.0` | Pure Python (`py3-none-any.whl`) | `none` (404) | Needs `huggingface-hub<1.0,>=0.34.0`, `tokenizers<=0.23.0,>=0.22.0`, `safetensors>=0.4.3`, `numpy>=1.17` |
| `accelerate` | Direct | `==1.12.0` | `1.12.0` | `>=3.10.0` | Pure Python (`py3-none-any.whl`) | `none` (404) | Needs `torch>=2.0.0`, `huggingface_hub>=0.21.0`, `safetensors>=0.4.3`, `psutil` |
| `torch` | Runtime (unlisted in `qwen-asr` `pyproject.toml`, required by `modeling_qwen3_asr.py`) | Reference unpinned | `2.8.0+cpu` (`whl/cpu`) | `>=3.9` (wheel `cp312`) | Yes (`win_amd64`) | PyTorch index (`sha256` present) | Must pin `+cpu` index; PyPI latest `2.16.0` is `>=3.11` without CPU-only filter |
| `nagisa` | Direct | `==0.2.11` | `0.2.11` | *(empty)* | Yes (`cp310`–`cp313`) | `none` (404) | Eagerly imported by `__init__.py` via `Qwen3ForcedAligner`; Japanese tokenizer (~3.5s load, non-ASCII path bug) |
| `DyNet38` | Transitive (`nagisa`) | *(unpinned by `nagisa`)* | `2.2` | *(empty)* | Yes (`cp310`–`cp313`) | `none` (404) | Native C++ neural net lib for `nagisa`; no PyPI attestation |
| `soynlp` | Direct | `==0.0.493` | `0.0.493` | *(empty)* | Pure Python (`py3-none-any.whl`) | `none` (404) | 2019 Korean NLP package; depends on `numpy`, `psutil`, `scipy`, `scikit-learn` |
| `qwen-omni-utils` | Direct | *(unpinned)* | `0.0.9` | `>=3.8` | Pure Python (`py3-none-any.whl`) | `none` (404) | Depends on `av`, `librosa`, `packaging`, `pillow`, `requests` (`decord` optional extra excluded) |
| `av` | Transitive (`qwen-omni-utils`) | *(unpinned)* | `19.1.0` | `>=3.12` | Yes (`cp312-abi3-win_amd64`) | `present` (GitHub) | PyAV (bundles FFmpeg DLLs); locks Python >=3.12 (or `18.1.1` for `>=3.11`) |
| `librosa` | Direct | *(unpinned)* | `0.11.0` | `>=3.8` | Pure Python (`py3-none-any.whl`) | `present` (GitHub) | Warning: `librosa@latest` (`1.1.0`) requires `>=3.13` & `numpy>=2.3.0`; `0.11.0` works cleanly on 3.10–3.12 |
| `soundfile` | Direct | *(unpinned)* | `0.14.0` | `>=3.10` | Yes (`py2.py3-none-win_amd64.whl`) | `none` (404) | Bundles `libsndfile` DLL on Windows; depends on `cffi`, `numpy`, `typing-extensions` |
| `sox` | Direct | *(unpinned)* | `1.5.0` (**Risk**) | `None` | **NO WHEEL (sdist `.tar.gz` only)** | `none` (404) | Pure-Python wrapper around external `sox.exe`; unused in static audit of `qwen_asr/inference/utils.py`, but `pip` builds sdist |
| `gradio` | Direct | *(unpinned)* | `5.50.0` (or **Conflict on 6.x**) | `>=3.10` | Pure Python (`py3-none-any.whl`) | `none` (404 for `5.50.0`) | **CONFLICT:** `gradio@6.34.0` requires `huggingface-hub>=1.16.0`, breaking `transformers==4.57.6` (`<1.0`). Pulls web stack (`fastapi`, `uvicorn`, `pydub`, etc.) |
| `flask` | Direct | *(unpinned)* | `3.1.3` | `>=3.9` | Pure Python (`py3-none-any.whl`) | `present` (GitHub) | Demo server dep |
| `pytz` | Direct | *(unpinned)* | `2026.6` | `None` | `py2.py3-none-any.whl` | `present` (GitHub) | Timezone database |
| `huggingface-hub` | Transitive (`transformers`, `accelerate`, `gradio`) | `>=0.34.0,<1.0` | `0.36.0` | `>=3.8.0` | Pure Python (`py3-none-any.whl`) | `none` (404) | Latest `2.8.0` is incompatible with `transformers==4.57.6` |
| `tokenizers` | Transitive (`transformers`) | `>=0.22.0,<=0.23.0` | `0.22.2` | `>=3.9` | Yes (`cp39-abi3-win_amd64.whl`) | `none` (404) | Latest `1.0.0` requires Python `>=3.11` and violates `<=0.23.0` |
| `safetensors` | Transitive (`transformers`, `accelerate`) | `>=0.4.3` | `0.8.0` | `>=3.10` | Yes (`cp310-abi3-win_amd64.whl`) | `none` (404) | Safe tensor deserialization |

### 5.2 `moonshine` (`moonshine-voice==0.1.6`)

| Package | Relation | Declared Pin | Candidate Version | `requires_python` | Win x64 `.whl`? | PyPI Provenance | Role & Notes |
|---|---|---|---|---|---|---|---|
| `moonshine-voice` | Direct | Reference unpinned | `0.1.6` | `>=3.8` | Yes (`py3-none-win_amd64.whl`) | `none` (404) | Self-contained C API (`moonshine.dll` + `onnxruntime.dll`); `[lora]`/`[finetune]` extras MUST be omitted |
| `numpy` | Direct | *(unpinned)* | `2.2.6` (or `2.5.5` on `>=3.12`) | `>=3.10` (`2.2.6`) | Yes (`cp310`–`cp313`) | `none` (`2.2.6`) / `present` (`2.5.5`) | Audio buffer arrays |
| `sounddevice` | Direct | *(unpinned)* | `0.5.6` | `>=3.7` | Yes (`py3-none-win_amd64.whl`) | `present` (GitHub) | Bundles PortAudio DLL in `win_amd64` wheel; wraps audio devices |
| `requests` | Direct | *(unpinned)* | Unpinned standard HTTP client | — | Universal | — | Model downloads in `download_file.py` |
| `tqdm` | Direct | *(unpinned)* | Unpinned progress bar | — | Universal | — | Download progress display |
| `filelock` | Direct | *(unpinned)* | Unpinned cache locking | — | Universal | — | Cache file lock |
| `platformdirs` | Direct | *(unpinned)* | Unpinned OS dirs | — | Universal | — | Computes `%LOCALAPPDATA%\moonshine_voice` default cache |
| `google-crc32c` | Direct | *(unpinned)* | `1.9.1` | `>=3.10` | Yes (`cp310`–`cp313`) | `present` (Google) | C extension validating GCS `crc32c` checksums on `.ort` model downloads |
| `cffi` | Transitive (`sounddevice`) | *(unpinned)* | `2.1.1` | `>=3.10` | Yes (`cp310`–`cp313`) | `none` (404) | FFI binding for PortAudio (`pycparser` pure Python) |

### 5.3 `canary` (`nvidia/canary-1b-v2`)

| Package | Stack / Role | Reference Pin | Current Upstream / PyPI Reality | `requires_python` | Win x64 CPU Feasibility |
|---|---|---|---|---|---|
| `nemo-toolkit` | Upstream primary (`README.md`) | **Omitted in ref binary** | `3.1.0` | `>=3.12` | **`WindowsUnsupported` natively** (`cuda-bindings`, `[asr-only]` `kaldialign`, NVIDIA recommends WSL2/Linux) |
| `transformers` | Ref `hf` stack & `config.json` (`5.15.0.dev0`) | Unpinned in `hf` stack | `5.15.0` (`>=3.10`) / `5.27.1` (`>=3.11.0`) | `>=3.11.0` (latest) | `CanaryForConditionalGeneration` exists in `5.x`, conflicts with Qwen `4.57.6`, Windows CPU unverified |
| `torch` / `torchaudio` | Ref `hf` stack | Unpinned | `2.8.0+cpu` / `2.11.1` | `>=3.10` | Available as CPU `win_amd64`, ~1B model slow & untested on CPU |
| `onnxruntime` | Ref `hf` stack | `==1.20.1` | `1.20.1` | *(empty)* | `cp310`–`cp313` `win_amd64`, **but `nvidia/canary-1b-v2` has NO `.onnx` weights on HF** |
| `onnx` | Ref `hf` stack | `==1.20.1` | `1.20.1` | `>=3.10` | `cp310`, `cp311`, `cp312-abi3`, `cp313t` (`win_amd64`); GitHub attestation present |
| `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub` | Ref `hf` stack | Unpinned | `0.14.0`, `0.11.0`/`1.1.0`, `0.2.3`, `2.8.0` | Various (`librosa 1.1.0` `>=3.13`) | All have Windows wheels; cannot unblock Canary without verified inference runtime |

### 5.4 `indicconformer` (`ai4bharat/indic-conformer-600m-multilingual`)

- **Reference `hf` stack**: `torch`, `torchaudio`, `transformers`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub`, `onnxruntime==1.20.1`, `onnx==1.20.1`.
- **Gated access**: `gated: true` on Hugging Face (`terms_url` requires license acceptance + token).
- **Upstream architecture**: Originated from `AI4Bharat/NeMo` / `IndicConformerASR` (Linux/WSL2 NeMo). Hugging Face distribution executes ONNX graphs via custom Python wrapper (`model_onnx.py`) loaded with `transformers.AutoModel.from_pretrained(..., trust_remote_code=True)`. Because the repo is gated, exact `transformers` / `torch` / `torchaudio` constraints inside `model_onnx.py` were not inspected directly and remain **`GatedAccessUnavailable`** + **`DependencyUnverified`**.

### 5.5 `sravaani` (`ARTPARK-IISc/SraVaani-1.0`)

- **Reference `hf` stack**: `torch`, `torchaudio`, `transformers`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub`, `onnxruntime==1.20.1`, `onnx==1.20.1`.
- **Gated access**: `gated: true` on Hugging Face (`terms_url` requires license acceptance + token).
- **Upstream architecture**: `arXiv:2608.08235` + public IISc/ARTPARK card describe a ~430M–458M FastConformer TDT-CTC model trained in NeMo, using `transformers.AutoModel.from_pretrained(..., trust_remote_code=True)` + `torch` + `sentencepiece` + `soundfile` (while ONNX exports exist mainly in third-party community repos rather than the main gated repo). Exact runtime pins remain **`GatedAccessUnavailable`** + **`DependencyUnverified`**.

---

## 6. Direct and Transitive Dependencies Summary

- **`qwen3-asr` full closure**: `qwen-asr==0.0.6` -> 11 direct PyPI dependencies (`transformers==4.57.6`, `accelerate==1.12.0`, `nagisa==0.2.11`, `soynlp==0.0.493`, `qwen-omni-utils`, `librosa`, `soundfile`, `sox`, `gradio`, `flask`, `pytz`) + runtime-required `torch`. Those pull transitive native/audio/NLP/web packages: `DyNet38` (`nagisa`), `av` (`qwen-omni-utils`), `numba` + `llvmlite` + `scipy` + `scikit-learn` + `numpy` + `soxr` + `pooch` + `audioread` (`librosa` / `soynlp`), `cffi` + `pycparser` (`soundfile`), `huggingface-hub` + `tokenizers` + `safetensors` + `hf-xet` (`transformers`), and `fastapi` + `uvicorn` + `starlette` + `pydantic` + `httpx` + `pydub` + `gradio-client` + `pillow` (`gradio`) + `werkzeug` + `jinja2` (`flask`). Optional `[vllm]` (`vllm==0.14.0`) MUST be excluded.
- **`moonshine` full closure**: `moonshine-voice==0.1.6` -> 7 direct dependencies (`numpy`, `sounddevice`, `requests`, `tqdm`, `filelock`, `platformdirs`, `google-crc32c`) + minimal transitive (`cffi`, `pycparser`, `urllib3`/`certifi`/`charset-normalizer`/`idna`). Optional `[lora]`/`[finetune]` (`torch`, `transformers>=5.15`, `onnx`, `onnxscript`, etc.) MUST be excluded.
- **`hf` stack engines (`canary`, `indicconformer`, `sravaani`)**: 9 reference dependencies (`torch`, `torchaudio`, `transformers`, `soundfile`, `librosa`, `sentencepiece`, `huggingface_hub`, `onnxruntime==1.20.1`, `onnx==1.20.1`), plus ONNX deps (`coloredlogs`, `flatbuffers`, `protobuf`, `sympy`, `ml_dtypes`) and upstream NeMo/custom code requirements when applicable.

---

## 7. Windows x64 Wheel Availability Summary

- **`win_amd64` native wheels confirmed**: `torch` CPU (`2.5.1`–`2.9.1+cpu`), `torchaudio` CPU (`2.5.1`–`2.9.1+cpu`), `moonshine-voice==0.1.6`, `onnxruntime==1.20.1`, `onnx==1.20.1` (`cp310`/`cp311`/`cp312-abi3`/`cp313t`), `nagisa==0.2.11`, `DyNet38==2.2`, `soundfile==0.14.0`, `sounddevice==0.5.6`, `google-crc32c==1.9.1`, `sentencepiece==0.2.3`, `tokenizers==0.22.2` (`cp39-abi3`), `safetensors==0.8.0` (`cp310-abi3`), `av==19.1.0` (`cp312-abi3`), `numpy==2.2.6`, `scipy==1.15.3`, `scikit-learn==1.6.1`/`1.10.0`, `numba==0.68.1`, `llvmlite==0.50.0`, `cffi==2.1.1`.
- **Wheel gaps / sdist-only traps**:
  - `sox==1.5.0` has **zero wheels** (only `sox-1.5.0.tar.gz`) — `pip` must run source-archive build metadata extraction (pure Python `setuptools`) at install time.
  - `av==14.4.0` had **no `win_amd64` wheel** on PyPI; `av>=18.1.1` provides `abi3-win_amd64` (`>=3.11`) and `av==19.1.0` provides `cp312-abi3-win_amd64` (`>=3.12`).

---

## 8. Native Binary Requirements

1. **Microsoft Visual C++ Redistributable (MSVC CRT)**: Required by `moonshine.dll` + `onnxruntime.dll` (inside `moonshine-voice`), `onnxruntime==1.20.1`, `torch` CPU, `DyNet38`, and `google-crc32c`. (`moonshine_api.py` explicitly calls `moonshine_free_buffer` to prevent cross-CRT heap corruption on Windows.)
2. **Bundled C++ / ONNX Runtime DLLs (`moonshine-voice`)**: `scripts/build-pip.bat` compiles `moonshine.dll` via CMake (`-DMOONSHINE_BUILD_SHARED=YES`) and copies `core/third-party/onnxruntime/lib/windows/x86_64/onnxruntime*.dll` directly into site-packages `moonshine_voice/`. `_MoonshineLib` loads `moonshine.dll` via `ctypes.CDLL`.
3. **FFmpeg & libsndfile (`qwen3-asr` / `hf` stack)**:
   - `soundfile-0.14.0-py2.py3-none-win_amd64.whl` bundles `libsndfile`.
   - `av-19.1.0-cp312-abi3-win_amd64.whl` bundles FFmpeg C libraries for PyAV; however, `librosa` fallback decoding of compressed audio (`.mp3`/`.mp4`/`.m4a`) via `audioread` may still look for system `ffmpeg.exe` if `soundfile`/`av` fails unless input is normalized WAV/PCM.
   - `sox` (`pysox`) wraps an external `sox.exe` binary not bundled in PyPI (`qwen_asr/inference/utils.py` does not call `sox`, using `librosa` + `soundfile` instead, though `pip` still installs `sox`).
4. **PortAudio (`sounddevice`)**: `sounddevice-0.5.6-py3-none-win_amd64.whl` bundles PortAudio DLL for live capture; verify headless import succeeds cleanly in clean-room subprocesses without audio hardware attached.

---

## 9. Package Provenance & Supply-Chain Concerns

1. **Widespread Absence of PEP 740 PyPI Attestations:**
   - Checked via `https://pypi.org/integrity/<pkg>/<ver>/<whl>/provenance`:
   - **Missing attestations (`HTTP 404`)**: `qwen-asr==0.0.6`, `transformers==4.57.6` (and `5.27.1`), `accelerate==1.12.0`, `huggingface-hub==0.36.0`, `tokenizers==0.22.2`, `safetensors==0.8.0`, `nagisa==0.2.11`, `DyNet38==2.2`, `soynlp==0.0.493`, `qwen-omni-utils==0.0.9`, `soundfile==0.14.0`, `sox==1.5.0`, `gradio==5.50.0`, `moonshine-voice==0.1.6` (and `0.0.49`), `onnxruntime==1.20.1`, `sentencepiece==0.2.3`, `cffi==2.1.1`. (Reminder: PyPI SHA-256 proves byte identity with PyPI's stored file, **not** publisher code-signing authenticity.)
   - **Present PyPI Attestations (OIDC / Trusted Publisher verified)**: `av==19.1.0` (GitHub), `librosa==0.11.0` & `1.1.0` (GitHub), `flask==3.1.3` (GitHub), `pytz==2026.6` (GitHub), `gradio==6.34.0` (GitHub), `google-crc32c==1.9.1` (Google), `sounddevice==0.5.6` (GitHub), `huggingface-hub==2.8.0` (GitHub), `onnx==1.20.1` (GitHub), `llvmlite==0.50.0` (GitHub), `numba==0.68.1` (GitHub), `numpy==2.5.5` (GitHub), `scipy==1.18.1` (GitHub), `scikit-learn==1.10.0` (GitHub).
2. **`DyNet38` & `soynlp` Maintenance Risk**: `soynlp==0.0.493` dates to 2019 (`2019-08-25`) and `DyNet38==2.2` to `2024-01-23` without attestations; `DyNet38` + `nagisa` also exhibit documented Windows non-ASCII path bugs (`Qwen3-ASR` issue #216).
3. **`moonshine-voice` Dynamic Model Download Surface**: `moonshine_voice/download.py` retrieves model filenames, sizes, CDN URLs, and base64 **CRC32C** digests from inside `moonshine.dll` (`moonshine_get_stt_dependencies_string`), defaulting cache paths to `os.environ.get("MOONSHINE_VOICE_CACHE", user_cache_dir("moonshine_voice"))` rather than `HF_HOME` or `FLEX_MOONSHINE_CACHE`. Any clean-room runner must either supply a vetted cache path to `download_model(..., cache_root=...)` or download via our Rust `HttpStreamTransport` using verified manifests.
4. **Remote Code Execution (`trust_remote_code=True`) & Unsafe Weights**:
   - `indicconformer` and `sravaani` upstream examples rely on `AutoModel.from_pretrained(..., trust_remote_code=True)`, executing arbitrary Hugging Face Python code. Forbidden by our `FPM_TRUST_REMOTE_CODE=0` security boundary without explicit audit/refactoring.
5. **Unpinned Transitive Explosion (`qwen-asr==0.0.6`)**: Installing unpinned `gradio` (latest `6.34.0`) + `librosa` (`1.1.0` on 3.13) + `sox` triggers transitive solver conflicts (`huggingface-hub>=1.16.0` vs `<1.0`) unless every required transitive package is explicitly pinned in the Step 4D.2 lockset.

---

## 10. Language Support & Model Suitability Matrix

| Engine ID | Parameter Scale / Footprint (Ref + Upstream) | Verified Supported Languages | Indian Languages / Tamil (`ta`)? | Suitability Assessment |
|---|---|---|---|---|
| `qwen3-asr` | `Qwen3-ASR-0.6B` (~1.9 GB) + `Qwen3-ForcedAligner-0.6B` (~1.9 GB) | **30 languages + 22 Chinese dialects** (`zh`, `en`, `yue`, `ar`, `de`, `fr`, `es`, `pt`, `id`, `it`, `ko`, `ru`, `th`, `vi`, `ja`, `tr`, `hi`, `ms`, `nl`, `sv`, `da`, `fi`, `pl`, `cs`, `fil`, `fa`, `el`, `hu`, `mk`, `ro`); Aligner: 11 languages | Includes Hindi (`hi`), **does NOT list Tamil (`ta`)** | General multilingual & Chinese dialect ASR; heavy CPU footprint (~3.8 GB total with aligner) |
| `moonshine` | Lightweight on-device `.ort` (~420 MB for medium in ref notes; native catalog varies by arch/lang) | Small multilingual set (~10 languages in ref; exact languages embedded in C catalog of `moonshine.dll`) | English & major languages; **no documented Tamil support** | **Best Windows CPU runtime fit** for fast local English/multilingual captions |
| `canary` | `canary-1b-v2` (978M / ~1B params; `canary-1b-v2.nemo` + `model.safetensors`, ~4 GB) | **25 European languages only**: `bg`, `hr`, `cs`, `da`, `nl`, `en`, `et`, `fi`, `fr`, `de`, `el`, `hu`, `it`, `lv`, `lt`, `mt`, `pl`, `pt`, `ro`, `sk`, `sl`, `es`, `sv`, `ru`, `uk` | **NO Tamil (`ta`)** and NO Indian languages | GPU-targeted European ASR/AST; unsuitable for Tamil/Indic use cases and Windows CPU baseline |
| `indicconformer` | ~600M params (~2.4 GB; Conformer hybrid CTC+RNNT) | **22 official Indian languages**: `as`, `bn`, `brx`, `doi`, `gu`, `hi`, `kn`, `kok`, `ks`, `mai`, `ml`, `mni`, `mr`, `ne`, `or`, `pa`, `sa`, `sat`, `sd`, **Tamil (`ta`)**, `te`, `ur` | **Yes (`hi`, `ta`, + 20 Indic languages)** | Blocked by Gated HF access + `trust_remote_code=True` + unverified ONNX/Torch deps |
| `sravaani` | ~430M–458M params (~900 MB; FastConformer TDT-CTC) | **65–67+ Indian languages & dialects** (ref notes 63; arXiv/IISc notes 65–67+ incl. Hindi, Tamil, and regional dialects) | **Yes (broad Indic incl. `ta`, `hi`, dialects)** | Blocked by Gated HF access + `trust_remote_code=True` + unverified pins/ONNX status |

---

## 11. Proposed Exact Candidate Pins with Source Evidence (For Future Step 4D.2 Test Harness Only — NOT Applied)

> **Policy Note:** Do **not** apply these pins to `stt_provisioning.rs` in Step 4D.1. They represent candidate locks strictly for controlled Step 4D.2 dry-run / runtime tests on **Python 3.12 x64** where viable.

### 11.1 Candidate Pins for `moonshine` (`CandidateNeedsRuntimeTest`, Python 3.12 x64)

| Package | Version | Official Source URL | Release Date | `requires_python` | Win x64 Wheel & Tag | SHA-256 | Provenance | Direct/Transitive |
|---|---|---|---|---|---|---|---|---|
| `moonshine-voice` | `0.1.6` | `https://pypi.org/pypi/moonshine-voice/0.1.6/json` | `2026-11-06T04:57:00Z` | `>=3.8` | `moonshine_voice-0.1.6-py3-none-win_amd64.whl` | `29a54f9249d41735db62b1f97272905cf114554f293c166f0f4f81655a4a2cfc` | `none` (404) | Direct (bundles `moonshine.dll` + `onnxruntime.dll`) |
| `numpy` | `2.2.6` | `https://pypi.org/pypi/numpy/2.2.6/json` | `2025-05-17T21:30:48Z` | `>=3.10` | `numpy-2.2.6-cp312-cp312-win_amd64.whl` | `c1f9540be57940698ed329904db803cf7a402f3fc200bfe599334c9bd84a40b2` | `none` (404) | Direct (or `2.5.5` with GitHub attestation on `>=3.12`) |
| `sounddevice` | `0.5.6` | `https://pypi.org/pypi/sounddevice/0.5.6/json` | `2026-08-17T07:54:57Z` | `>=3.7` | `sounddevice-0.5.6-py3-none-win_amd64.whl` | `7f4162f514f007b0bf25a3ccfed3f1705bc2ec311888a90232729eec4f57a4f4` | `present` (GitHub) | Direct |
| `google-crc32c` | `1.9.1` | `https://pypi.org/pypi/google-crc32c/1.9.1/json` | `2026-12-04T01:26:28Z` | `>=3.10` | `google_crc32c-1.9.1-cp312-cp312-win_amd64.whl` | `0064698c7e3610f6ddbe957095891bea4b17cc74a72fa0f080c91938eb823f90` | `present` (Google) | Direct |
| `cffi` | `2.1.1` | `https://pypi.org/pypi/cffi/2.1.1/json` | `2026-08-03T21:19:15Z` | `>=3.10` | `cffi-2.1.1-cp312-cp312-win_amd64.whl` | `f53e442b08449d42821fa4a4fba000095af9f62742a500f978a9f557ec44339a` | `none` (404) | Transitive (`sounddevice`) |
*(Pure-Python `requests`, `tqdm`, `filelock`, `platformdirs`, `pycparser` should also be exact-pinned from PyPI in a Step 4D.2 lockfile.)*

### 11.2 Candidate Pins for `qwen3-asr` (`CandidateNeedsRuntimeTest`, Python 3.12 x64)

| Package | Version | Official Source URL | Release Date | `requires_python` | Win x64 / Any Wheel Tag | SHA-256 | Provenance | Direct/Transitive & Uncertainty |
|---|---|---|---|---|---|---|---|---|
| `qwen-asr` | `0.0.6` | `https://pypi.org/pypi/qwen-asr/0.0.6/json` | `2026-01-30T03:24:00Z` | `>=3.9` | `qwen_asr-0.0.6-py3-none-any.whl` | `b9c55a38413298f3a990a4475467399daec6e8f4172363053fc42e2166c2dfd3` | `none` (404) | Direct; mandates `gradio`/`sox` |
| `torch` | `2.8.0+cpu` | `https://download.pytorch.org/whl/cpu/torch/` | PyTorch 2.8 CPU | Py3.12 (`cp312`) | `torch-2.8.0+cpu-cp312-cp312-win_amd64.whl` | `2be20b2c05a0cce10430cc25f32b689259640d273232b2de357c35729132256d` | PyTorch index | CPU baseline runtime; needs real CPU inference benchmark |
| `transformers` | `4.57.6` | `https://pypi.org/pypi/transformers/4.57.6/json` | `2026-01-16T10:38:31Z` | `>=3.9.0` | `transformers-4.57.6-py3-none-any.whl` | `4c9e9de11333ddfe5114bc872c9f370509198acf0b87a832a0ab9458e2bd0550` | `none` (404) | Direct (ref pinned); locks `huggingface-hub<1.0,>=0.34.0` |
| `accelerate` | `1.12.0` | `https://pypi.org/pypi/accelerate/1.12.0/json` | `2025-11-21T11:27:44Z` | `>=3.10.0` | `accelerate-1.12.0-py3-none-any.whl` | `3e2091cd341423207e2f084a6654b1efcd250dc326f2a37d6dde446e07cabb11` | `none` (404) | Direct (ref pinned) |
| `nagisa` | `0.2.11` | `https://pypi.org/pypi/nagisa/0.2.11/json` | `2024-01-28T17:28:41Z` | *(empty)* | `nagisa-0.2.11-cp312-cp312-win_amd64.whl` | `6d68ee11ee6e82a37e54ad10885c120ac5e69446fe635d65327c4931b281d996` | `none` (404) | Direct; non-ASCII path bug |
| `DyNet38` | `2.2` | `https://pypi.org/pypi/DyNet38/2.2/json` | `2024-01-23T10:31:30Z` | *(empty)* | `dynet38-2.2-cp312-cp312-win_amd64.whl` | `fd9967ed3ec071cc4c0c084d758ab44dac34cb37beb625ea9fcf2221c2085975` | `none` (404) | Transitive (`nagisa`) |
| `soynlp` | `0.0.493` | `https://pypi.org/pypi/soynlp/0.0.493/json` | `2019-08-25T05:27:54Z` | *(empty)* | `soynlp-0.0.493-py3-none-any.whl` | `2aed0ced1f0f74f7bdd0bdc24a979c5cb9ee4a28393642db52a83d174ed65b7a` | `none` (404) | Direct (requires `numpy`, `scipy`, `scikit-learn`) |
| `qwen-omni-utils` | `0.0.9` | `https://pypi.org/pypi/qwen-omni-utils/0.0.9/json` | `2026-02-10T09:45:28Z` | `>=3.8` | `qwen_omni_utils-0.0.9-py3-none-any.whl` | `f111db07af669c83333411c5177131e18e831fe666d6a55a1af263952ada8939` | `none` (404) | Direct; pulls `av` |
| `av` | `19.1.0` | `https://pypi.org/pypi/av/19.1.0/json` | `2026-12-12T07:07:04Z` | `>=3.12` | `av-19.1.0-cp312-abi3-win_amd64.whl` | `08f65c244f6101d295d0562d7fccec842322c6835559054408d5a07a47b85bd7` | `present` (GitHub) | Transitive (`qwen-omni-utils`) |
| `librosa` | `0.11.0` | `https://pypi.org/pypi/librosa/0.11.0/json` | `2025-03-11T15:09:52Z` | `>=3.8` | `librosa-0.11.0-py3-none-any.whl` | `0b6415c4fd68bff4c29288abe67c6d80b587e0e1e2cfb0aad23e4559504a7fa1` | `present` (GitHub) | Direct; avoid `1.1.0` (`>=3.13`) |
| `soundfile` | `0.14.0` | `https://pypi.org/pypi/soundfile/0.14.0/json` | `2026-06-06T08:58:33Z` | `>=3.10` | `soundfile-0.14.0-py2.py3-none-win_amd64.whl` | `299491d3499460fb1b74bb4bd78b57ffc2d243a5fafa7b6ec1b264875c78453e` | `none` (404) | Direct |
| `sox` | `1.5.0` | `https://pypi.org/pypi/sox/1.5.0/json` | `2024-03-20T16:59:37Z` | `None` | `sox-1.5.0.tar.gz` (**no `.whl`**) | `12c7be5bb1f548d891fe11e82c08cf5f1a1d74e225298f60082e5aeb2469ada0` | `none` | Direct; sdist build risk |
| `gradio` | `5.50.0` | `https://pypi.org/pypi/gradio/5.50.0/json` | `2025-11-21T18:07:19Z` | `>=3.10` | `gradio-5.50.0-py3-none-any.whl` | `d06770d57cdda9b703ef9cf767ac93a890a0e12d82679a310eef74203a3673f4` | `none` (404) | Direct; `6.x` conflicts with `huggingface-hub<1.0`; transitive deps unvetted |
| `flask` | `3.1.3` | `https://pypi.org/pypi/flask/3.1.3/json` | `2026-02-19T05:00:56Z` | `>=3.9` | `flask-3.1.3-py3-none-any.whl` | `f4bcbefc124291925f1a26446da31a5178f9483862233b23c0c96a20701f670c` | `present` (GitHub) | Direct |
| `pytz` | `2026.6` | `https://pypi.org/pypi/pytz/2026.6/json` | `2026-10-29T09:05:45Z` | `None` | `pytz-2026.6-py2.py3-none-any.whl` | `7fed3fee8fd6bd4a2b7b75a8d56021d0624127bf69bd5691f115db929ac570b3` | `present` (GitHub) | Direct |
| `huggingface-hub` | `0.36.0` | `https://pypi.org/pypi/huggingface-hub/0.36.0/json` | `2025-10-23T12:11:59Z` | `>=3.8.0` | `huggingface_hub-0.36.0-py3-none-any.whl` | `7bcc9ad17d5b3f07b57c78e79d527102d08313caa278a641993acddcb894548d` | `none` (404) | Transitive (`transformers`, `accelerate`, `gradio`) |
| `tokenizers` | `0.22.2` | `https://pypi.org/pypi/tokenizers/0.22.2/json` | `2026-01-05T10:40:32Z` | `>=3.9` | `tokenizers-0.22.2-cp39-abi3-win_amd64.whl` | `c9ea31edff2968b44a88f97d784c2f16dc0729b8b143ed004699ebca91f05c48` | `none` (404) | Transitive (`transformers`) |
| `safetensors` | `0.8.0` | `https://pypi.org/pypi/safetensors/0.8.0/json` | `2026-06-09T07:52:07Z` | `>=3.10` | `safetensors-0.8.0-cp310-abi3-win_amd64.whl` | `096ec1a98435df7beb08853bb5aa9081a84f23d0adc67ed1a0a10550f608373f` | `none` (404) | Transitive (`transformers`, `accelerate`) |
*(Plus transitive numeric/audio pins `numpy==2.2.6`, `scipy==1.15.3`, `scikit-learn==1.6.1`, `numba==0.68.1`, `llvmlite==0.50.0`, `cffi==2.1.1` verified with `cp312-win_amd64` wheels.)*

---

## 12. Blocked or Unresolved Packages

- **`nemo-toolkit` (`3.1.0`)**: Native Windows **`WindowsUnsupported`** (pulls `cuda-bindings`, `[asr-only]` `kaldialign` compile failures; NVIDIA supports WSL2/Linux/Docker only).
- **`gradio` (unpinned in `qwen-asr==0.0.6`)**: Latest `6.34.0` conflicts with `transformers==4.57.6`; `5.50.0` satisfies `huggingface-hub<1.0`, **but** its full ~30-package web dependency tree needs dry-run lock verification (or explicit separation if `--no-deps` audited manifest is ever approved).
- **`sox` (`1.5.0`)**: No wheel on PyPI (sdist-only); external `sox.exe` CLI wrapper.
- **`onnx==1.20.1` + `onnxruntime==1.20.1` + `transformers` (`canary` / `indicconformer` / `sravaani`)**:
  - For `canary`: no `.onnx` files in `nvidia/canary-1b-v2`; `transformers>=5.15.0` CPU execution unverified; remains blocked.
  - For `indicconformer` / `sravaani`: gated repos; `trust_remote_code=True` custom wrapper requirements cannot be verified without gated repository audit and security approval.
- **`torch` + `torchaudio` on `hf` stack**: Version pairs (`2.8.0+cpu` vs newer `2.11+` needed by newer `torchaudio` releases) remain unresolved until gated/ONNX codepaths are reviewed.
- **Model File Checksums & Revisions**: Zero verified HF revision SHAs or per-file SHA-256 checksums exist yet for any of the five engines (except internal `.ort` CRC32C hashes compiled inside `moonshine-voice`'s `moonshine.dll`).

---

## 13. Recommended Per-Engine Python Version (Windows x64)

- **`qwen3-asr`**: **Python 3.12** (`cp312`, standard GIL CPython — matches `QwenLM/Qwen3-ASR` official setup, avoids Py3.13 stdlib removals `aifc`/`sunau`/`audioop` and `librosa==1.1.0` jump, and intersects all required `win_amd64` wheels).
- **`moonshine`**: **Python 3.12** (`cp312`; Python 3.10–3.13 all intersect `win_amd64` wheels; 3.12 matches upstream classifier ceiling cleanly).
- **`canary`**: **Unresolved / Keep Blocked** (`nemo-toolkit` is Linux/WSL2-only; non-NeMo `transformers>=5.15` CPU viability unestablished).
- **`indicconformer`**: **Unresolved / Gated Disabled** (candidate future baseline would test Python 3.10–3.12 only after credential approval and `trust_remote_code` elimination/review).
- **`sravaani`**: **Unresolved / Gated Disabled** (same security & pin blockers as `indicconformer`).

---

## 14. Final Engine Eligibility Matrix

| Engine ID | Display Name | Recommended Python | Final Step 4D.1 Classification | Production Enablement Status | Key Blocking Factor(s) |
|---|---|---|---|---|---|
| `qwen3-asr` | Qwen3-ASR 0.6B | Python 3.12 x64 | **`CandidateNeedsRuntimeTest`** | **Remain Fail-Closed (`DependencyUnverified`)** | Unverified transitive lock for `gradio==5.50.0` + `sox==1.5.0` sdist + untested Windows CPU `float32` inference / `DyNet38` non-ASCII hazard / ~3.8 GB size |
| `moonshine` | Moonshine Medium | Python 3.12 x64 | **`CandidateNeedsRuntimeTest`** | **Remain Fail-Closed (`DependencyUnverified`)** | Needs isolated Windows x64 runtime test verifying `moonshine.dll`/`onnxruntime.dll`/VC++ CRT, `sounddevice` headless import, and `MOONSHINE_VOICE_CACHE` vs `FLEX_MOONSHINE_CACHE` mapping + model integrity extraction |
| `canary` | NVIDIA Canary 1B v2 | Unresolved | **`DependencyUnverified`** *(NeMo path: **`WindowsUnsupported`**)* | **Remain Blocked** | NeMo unsupported on native Windows; no official ONNX weights in HF repo; `transformers>=5.15` CPU execution unverified; **no Tamil support (25 European languages only)** |
| `indicconformer` | AI4Bharat IndicConformer 600M | Unresolved | **`GatedAccessUnavailable`** *(Secondary: **`DependencyUnverified`**)* | **Remain Fail-Closed (Gated Disabled)** | Gated Hugging Face terms/token required; Windows Credential Manager/DPAPI unapproved; `trust_remote_code=True` custom wrapper requires security audit |
| `sravaani` | SraVaani 1.0 | Unresolved | **`GatedAccessUnavailable`** *(Secondary: **`DependencyUnverified`**)* | **Remain Fail-Closed (Gated Disabled)** | Gated Hugging Face terms/token required; Windows Credential Manager/DPAPI unapproved; `trust_remote_code=True` custom wrapper + NeMo/ONNX path requires security audit |

---

## 15. Open Questions Requiring Maintainer Approval

1. **Isolated Step 4D.2 Dry-Run Harness Approval**: Should Step 4D.2 start with **`moonshine` (`moonshine-voice==0.1.6`)** and/or **`qwen3-asr` (`qwen-asr==0.0.6` on Python 3.12)** using controlled temporary/test venvs to benchmark real Windows x64 CPU memory usage, VC++ runtime assumptions, and transcription accuracy?
2. **`qwen-asr` Web-UI Transitive Bloat (`gradio` / `flask` / `sox`)**: Given `qwen-asr==0.0.6` declares `gradio`, `flask`, and sdist-only `sox` strictly in packaging metadata even though headless `Qwen3ASRModel` only uses `librosa` + `soundfile`, should we lock the full `gradio==5.50.0` transitive closure (~30 extra packages + `sox` sdist) OR audit whether a clean-room `--no-deps` exact-allowlist spec (excluding `gradio`/`flask`/`sox` CLI servers) is preferred?
3. **`moonshine` Clean-Room Download Architecture**: Upstream `moonshine-voice==0.1.6` embeds model filenames, CDN URLs, sizes, and CRC32C hashes inside `moonshine.dll` and uses `MOONSHINE_VOICE_CACHE` rather than `FLEX_MOONSHINE_CACHE`. Should our clean-room prefetch pass a validated `%LOCALAPPDATA%\com.independent.flexproductmanager\...` path via `MOONSHINE_VOICE_CACHE` / `cache_root` and re-verify SHA-256 receipts, or inspect `moonshine_get_stt_dependencies_string` metadata explicitly in Rust?
4. **Canary Policy Decision**: Since `nvidia/canary-1b-v2` does not support Tamil, lacks native Windows NeMo support, and lacks official ONNX weights, confirm keeping **`canary` permanently blocked/disabled** unless an approved non-NeMo CPU or WSL2 architecture is explicitly scoped.
5. **Gated Indic Engines Security Decision (`indicconformer` / `sravaani`)**: Before enabling any Indic ASR testing, explicit maintainer approval is required for (a) Windows Credential Manager (`keyring`) or DPAPI token vault design, and (b) security review / replacement of `trust_remote_code=True` custom Hugging Face loaders.

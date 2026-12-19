# MILESTONE 6 – STEP 4D.3
## Tamil STT Feasibility and Security Audit

**Date:** 2026-12-18  
**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Target Environment:** Windows x64 Desktop (Tauri v2 + Rust + React + TypeScript), Managed Isolated Python 3.12 x64, CPU-only inference baseline  
**Audit Posture:** Strictly read-only inspection of public metadata, public repositories, PyPI JSON/PEP 740 endpoints, and existing Milestone 6 project reports. Zero production code, dependencies, model weights, credentials, or system settings were altered, installed, or executed.

---

## 1. Executive Summary

Because Tamil transcription is a mandatory product requirement—and completed Steps 4D.2A/4D.2B established that neither Moonshine (English-primary / non-Tamil baseline) nor `qwen3-asr` (Tamil absent from `SUPPORTED_LANGUAGES` and model cards) satisfies Tamil STT—this audit evaluates four primary Tamil-capable candidates plus credible open-weights comparison baselines:

1. **ADA-STT Tamil v0.1 (`abishek-aiml/ada-stt-tamil-74m`) — Classification: `ConditionalCandidate`**  
   Public MIT-licensed `whisper-base` (74M params) fine-tune stored cleanly as a `76.40 MB` (`78 MB` int8) CTranslate2 `model.bin` (total repo `81.96 MB`). Requires no `trust_remote_code`, no PyTorch, no pickle deserialization, and no gated Hugging Face token; runs CPU-only via `faster-whisper` (`ctranslate2` + `onnxruntime` + `tokenizers` + `av`) with published Windows-relevant CPU benchmarks (`0.13` RTF, `~256 MB` RAM claim on 4 threads, `3.13%–10.68%` Tamil CER). **Key caveats:** No punctuation, numbers spelled as Tamil words, long audio must be VAD-chunked `<=15s`, Tamil-English code-switching is untested, and PyPI PEP 740 provenance is missing on `ada-speech`, `faster-whisper`, `ctranslate2`, and `onnxruntime`.
2. **Hima-ASR (`Prahaladha/hima-asr` & `Prahaladha/hima-asr-ONNX`) — Classification: `ConditionalCandidate` (ONNX path) / `DependencyUnverified` (PyTorch path)**  
   Publicly accessible (`gated=False`) 0.46B hybrid `Qwen3-ASR-1.7B` audio encoder + `google/gemma-3-270m` text decoder supporting 11 Indian languages (including Tamil) + English, with native `mixed` (Latin English words) code-switching mode (`17.4%` overall Tamil WER claimed; `36.4%–37.5%` on conversational SPRING-INX). The PyTorch repo requires `trust_remote_code=True`, `transformers>=5.13`, `torch`, and `torchaudio`; however, the publisher's **official ONNX repo (`Prahaladha/hima-asr-ONNX`)** runs PyTorch-free (`onnxruntime` + `numpy` + `tokenizers` + `soundfile`, `int8` ~`487 MB`, `q4` ~`360 MB` plus `114 MB` shared assets). **Key caveats:** Derived from `google/gemma-3-270m` under **Gemma Terms of Use / Prohibited Use Policy** (`apache-2.0-and-gemma`), dynamic `head_np.py` import if decision head is used, and CPU benchmarks were measured only on Apple M4 Pro (Windows x64 CPU performance and accuracy remain unverified).
3. **AI4Bharat IndicConformer Tamil (`ai4bharat/indicconformer_stt_ta_hybrid_ctc_rnnt_large`) — Classification: `AccessBlocked` (Secondary: `Incompatible` / `SecurityBlocked` on Windows CPU NeMo stack)**  
   MIT-licensed ~120M–130M Hybrid CTC+RNNT `.nemo` archive (`523.19 MB`) on a **`gated: auto`** HF repository (`HTTP 401` without login). Upstream `AI4Bharat/IndicConformerASR` instructs installing a modified `AI4Bharat/NeMo` Linux bash fork (`nemo-v2`), while PyPI `nemo-toolkit==3.1.0` pulls `cuda-bindings` unconditionally on Windows and relies on `.nemo` tar/pickle checkpoint restoration plus Linux-centric C++ dependencies (`youtokentome`, `pynini`, `kaldifeat` lack Windows wheels). A separate gated ONNX export exists only in `ai4bharat/indic-conformer-600m-multilingual`, not in this monolingual repo.
4. **SraVaani 1.0 (`ARTPARK-IISc/SraVaani-1.0`) — Classification: `AccessBlocked` (Secondary: `SecurityBlocked` / `DependencyUnverified`)**  
   Gated (`gated: auto`, `HTTP 401` on README and all custom `.py` source files without login/approval). Public sibling metadata reveals custom Hugging Face Python code (`configuration_sravaani.py`, `modeling_sravaani.py`, `processing_sravaani.py` requiring `trust_remote_code=True`), a `908.85 MB` TorchScript `model-asr.fp16.ts`, and a pickle-backed `preproc.pt` artifact, alongside FastConformer TDT-CTC NeMo tooling (`ARTPARK-Speech-Models/SraVaani` GitHub requiring `nemo_toolkit[asr,cu13]`). Without token authentication (prohibited here) and custom-code security review, neither dependencies nor runtime safety can be verified.

**Recommended Next Step (for Step 4D.4 validation upon maintainer approval):** Validate **`abishek-aiml/ada-stt-tamil-74m`** directly on **`faster-whisper` (`ctranslate2` + `onnxruntime` + `tokenizers` + `av`)** (or minimal lock without `ada-speech` wrapper) in an isolated Windows x64 Python 3.12 CPU test environment, using **`Prahaladha/hima-asr-ONNX`** as a secondary comparison track if Gemma Terms of Use legal review is cleared and Tamil-English code-switching or punctuation/digits prove mandatory.

---

## 2. Audit Scope and Restrictions

- **Workspace inspected:** `C:\Users\Admin\Downloads\flex-product-manager` (prior reports `MILESTONE_6_STEP_4A_STT_REFERENCE_PARITY_AUDIT.md`, `MILESTONE_6_STEP_4D_1_DEPENDENCY_COMPATIBILITY_REPORT.md` used solely for cross-referencing prior gated/ref findings).
- **Compliance boundaries observed:**
  - Zero edits to Rust, TypeScript, React, Cargo, `package.json`, Tauri config, or production STT readiness states.
  - Zero package installations (`pip install`), zero system modifications, zero Host Python mutations.
  - Zero weight downloads (`.bin`, `.safetensors`, `.nemo`, `.ts`, `.pt`, `.onnx` weights untouched; only metadata, JSON configs, READMEs, licenses, and pure-Python text files inspected—including static inspection of `20,087`-byte pure-Python wheel `ada_speech-0.2.0-py3-none-any.whl` saved solely inside brain scratch `scratch\tamil_4d3_audit\` without installing or importing).
  - Zero Hugging Face tokens, logins, or gated access requests; `HTTP 401` on gated repos respected as hard evidence.
  - Zero execution of upstream model code.

---

## 3. Candidate-by-Candidate Findings

### 3.1 Candidate 1: ADA-STT Tamil v0.1 (`abishek-aiml/ada-stt-tamil-74m`)

- **Official Publisher & Repository:** `abishek-aiml` on Hugging Face (`https://huggingface.co/abishek-aiml/ada-stt-tamil-74m`), commit **`96cbf94dada11368f3639ca93cc52d2f0d36ee4b`**, created `2026-12-09`, modified `2026-12-11`. Companion Python package `ada-speech==0.2.0` uploaded to PyPI on `2026-12-12` (note: CLI `0.2.0` defaults to `abishek-aiml/ada-stt-tamil-244m` and routes `--lite` to `ada-stt-tamil-74m`).
- **Access & Licence:** Public (`gated=False`, `98` downloads, `3` likes). **`MIT`** licence (`cardData.license = "mit"`), matching base model `openai/whisper-base`. Training datasets include Common Voice `ta` (`CC0 1.0`), AI4Bharat Kathbath `ta` (`CC BY 4.0`), IISc-MILE Tamil (`CC BY 2.0`), and LibriSpeech English (`CC BY 4.0`); test sets include Google FLEURS `ta` (`CC BY 4.0`, repo `sample_ta.wav`).
- **Architecture & Artifacts:** Whisper `base` (`74M` params) fine-tuned on ~354 hours / 766 speakers, quantized to **CTranslate2 `int8`** (`model.bin`: `76,396,677` bytes, SHA-256 `cc46f3279ae0d6ba5c64dadfcdbfdddfb50115f9e2ada0d290607bbb5e5c03b5`). Total repo size: `81,956,823` bytes (`78.16 MB`) across 10 files (`config.json`, `generation_config.json`, `preprocessor_config.json`, `tokenizer.json`, `tokenizer_config.json`, `vocabulary.json`, `sample_ta.wav`, `model.bin`).
- **Tamil Support & Constraints:**
  - **Tamil script:** Explicitly supports native Tamil script (`language="ta"`, verified sample output in Unicode Tamil script).
  - **Code-switching:** **Unverified / Not recommended** for mixed Tamil-English on `74m` (`README.md` line 122: *"Sentences that mix Tamil and English are not tested yet"*). Stock English uses `whisper-base` (`--language en` in `ada-speech`).
  - **Audio / Duration limits:** Standard Whisper 16 kHz mono float32 PCM (`faster_whisper.decode_audio` handles WAV/MP3/etc. via bundled PyAV/FFmpeg). **Critical segmentation constraint:** Model was trained on short single utterances (`<=15s`); decoding unchunked 30s windows drops sentences (`40%–50%` CER on 1-minute clips vs `4.1%` CER when chunked at `<=15s` with Silero VAD enabled via `BatchedInferencePipeline(..., chunk_length=15, without_timestamps=True)`).
  - **Text formatting limits:** Emits **no punctuation**; converts digits/numbers into **spoken Tamil words**.
- **Published Claims (not independent validation):** Reports `3.13%–7.05%` CER on seen/unseen speakers (`Kathbath`, `IISc-MILE`, `Common Voice ta`), `10.68%` CER on FLEURS without digits, `6.53%–7.52%` CER under simulated 8 kHz phone-line / 10 dB noise, `RTF 0.13` (~7.7× real-time on 4 CPU threads), and ~`256 MB` RAM. Real telephone/conversational speech and strong regional dialects remain untested.

---

### 3.2 Candidate 2: AI4Bharat IndicConformer Tamil (`ai4bharat/indicconformer_stt_ta_hybrid_ctc_rnnt_large`)

- **Official Publisher & Repository:** `ai4bharat` (`https://huggingface.co/ai4bharat/indicconformer_stt_ta_hybrid_ctc_rnnt_large`), commit **`8c31aa8d04964b8fc87e4eaaee7916f7d2c024da`**, created `2024-09-05`, modified `2024-11-04`. Companion code repository: `https://github.com/AI4Bharat/IndicConformerASR` (MIT).
- **Access & Licence:** **`gated: "auto"`** on Hugging Face (`451` downloads, `11` likes). Unauthenticated GETs to `README.md` and `.gitattributes` return `HTTP 401` (`Access to model ... is restricted`). Card metadata declares **`MIT`** licence (`cardData.license = "mit"`). Note: `AI4Bharat/IndicConformerASR/README.md` also lists an unauthenticated mirror download URL (`https://objectstore.e2enetworks.net/indicconformer/models/indicconformer_stt_ta_hybrid_rnnt_large.nemo`), which bypasses HF gating but uses an unauthenticated HTTP/S object store outside HF API metadata hashes and still requires AI4Bharat's custom NeMo fork.
- **Architecture & Artifacts:** Hybrid CTC + RNNT Conformer (`library_name: nemo`), containing 3 files: `.gitattributes`, `README.md` (`1,978` bytes), and **`indicconformer_stt_ta_hybrid_rnnt_large.nemo`** (`523,192,320` bytes / `498.96 MB`, SHA-256 `40a6fce3374ceb67daa2a071e92f0948c51c6a95b734d4881a3bcfe0b1bed32a`). No ONNX files exist in this monolingual repo. (By contrast, sibling gated repo `ai4bharat/indic-conformer-600m-multilingual`, commit prior audited in 4D.1, ships `404` files including `assets/encoder.onnx`, `assets/ctc_decoder.onnx`, `assets/joint_*.onnx`, and `assets/joint_post_net_ta.onnx`, plus uninspected `model_onnx.py` gated behind `401`.)
- **Tamil Support & Runtime Status:** Targets monolingual Tamil (`ta`), 16 kHz mono WAV/FLAC standard for NeMo ASR. However, exact Tamil CER/WER benchmarks, precision (`fp32`/`fp16`/`bf16`), and decoding constraints reside inside the gated `README.md` and uninspected `.nemo` archive (**`Unverified` due to `401` access gate**). Code-switching support is **unverified / unlikely** (monolingual Tamil `.nemo` checkpoint).
- **Critical Environment Finding:** `AI4Bharat/IndicConformerASR/README.md` instructs cloning **`AI4Bharat/NeMo`** (`git checkout nemo-v2 && bash reinstall.sh`), targeting Linux (`numba==0.57.1` conda pin, `bash`, `apt` audio libs, `requirements_asr.txt` including `sox`, `resampy`, `texterrors`, `kaldiio`, `kaldi-python-io`).

---

### 3.3 Candidate 3: SraVaani 1.0 (`ARTPARK-IISc/SraVaani-1.0`)

- **Official Publisher & Repository:** `ARTPARK-IISc` (`https://huggingface.co/ARTPARK-IISc/SraVaani-1.0`), commit **`a7254684e699e464fb70d10ad301e28fa0330cad`**, created `2026-02-02`, modified `2026-10-31`, `arXiv:2608.08235`. Public GitHub training helper: `https://github.com/ARTPARK-Speech-Models/SraVaani`.
- **Access & Licence:** **`gated: "auto"`** on Hugging Face (`4,818` downloads, `126` likes). All text and code files (`README.md`, `config.json`, `configuration_sravaani.py`, `modeling_sravaani.py`, `processing_sravaani.py`, `example_inference.py`, `model_meta.json`) return **`HTTP 401`** unauthenticated. Metadata tag shows `license: mit`. Public GitHub `SraVaani/README.md` points `.nemo` / `.ckpt` weights to gated Google Drive / Apps Script approval forms.
- **Architecture & Artifacts (from public HF file listing & GitHub `SraVaani`):**
  - Hybrid TDT + CTC BPE FastConformer (~430M–458M params documented in Step 4D.1 via arXiv/public card; GitHub says pretrained on 63 Indian languages; HF `cardData` lists 14 languages including `"ta"`).
  - **11 HF repo files (`909.34 MB` total):**
    - `model-asr.fp16.ts` (`908,846,278` bytes / `866.74 MB`, SHA-256 `789a21b6df8b0bb2ea2cc1c120edbfd4b898d3a26e6c6673cca45d14b64a47f2`) — **TorchScript `.ts` archive**
    - `preproc.pt` (`135,269` bytes, SHA-256 `8119ff424215f42c11eaf4e745c12bbe3076d5a037593ab523c1f15ef32f5b2f`) — **PyTorch `.pt` preprocessor**
    - `tokenizer.model` (`325,287` bytes, SentencePiece)
    - Custom code (`custom_code` tag): `configuration_sravaani.py`, `modeling_sravaani.py`, `processing_sravaani.py`, `example_inference.py`.
- **Tamil Support & Constraints:** Listed in `cardData.language` (`ta`) and Step 4A/4D.1 notes (`17`-language evaluation averages cited in reference app metadata), but exact Tamil WER/CER, Tamil script vs Latin behavior, code-switching, CPU fp16 compatibility (Note: **`model-asr.fp16.ts` fp16 TorchScript frequently fails or upcasts slowly on x86 CPUs**), and exact Python package pins remain **unverified** due to `HTTP 401` gating. No official ONNX files exist in `ARTPARK-IISc/SraVaani-1.0`.

---

### 3.4 Candidate 4: Hima-ASR (`Prahaladha/hima-asr` & `Prahaladha/hima-asr-ONNX`)

- **Official Publisher & Repositories:** `Prahaladha` (`https://huggingface.co/Prahaladha/hima-asr`, commit **`7f7fd3034a7fed7fdd1c752e3d83251ce0a7dd7b`**, created `2026-10-12`, modified `2026-11-04`, `1,034` downloads; and official CPU ONNX repository `https://huggingface.co/Prahaladha/hima-asr-ONNX`, commit **`18fa854f8ecaf2f48fe7416035643f86da3834d8`**, `0` downloads).
- **Access & Licence (**CRITICAL FINDING**):** **Public (`gated=False`)** — all source files inspectable without credentials. However, `license` is **`other` (`apache-2.0-and-gemma`)**:
  - Encoder initialized from `Qwen/Qwen3-ASR-1.7B` (Apache-2.0); projector & bridge code Apache-2.0 (`LICENSE`).
  - Text decoder initialized from **`google/gemma-3-270m`**: `NOTICE` explicitly declares the text decoder is a **"Model Derivative" under the Gemma Terms of Use (`ai.google.dev/gemma/terms`)**, subject to **Section 3.2 Gemma Prohibited Use Policy** and redistribution notice flow-down. It is **not** unencumbered MIT/Apache-2.0.
- **Architecture & Artifacts:**
  - `0.46B` ASR parameters (default trimmed `63,335`-piece table) + optional `17.5M` `decide/` speech-to-decision head (`full-vocab` revision is `0.59B`). Audio encoder (`Qwen3ASREncoder`, 24 layers, `d_model=1024`) → MLP projector → Gemma-3 text decoder (18 layers, `hidden_size=640`, greedy decode + repetition-loop cutter `_cut_loop`).
  - **PyTorch repo (`1,024.33 MB` total):** `model.safetensors` (`919.88 MB`, `bfloat16`), `decide/head.safetensors` (`70.18 MB`), `tokenizer.json` (`33.38 MB`), `modeling_hima_asr.py`, `configuration_hima_asr.py`, `decide/decide.py`.
  - **Official ONNX repo (`2,727.22 MB` total repo, selectable precision):**
    - `q4` (~`360 MB` encoder+decoder external data + ~`114 MB` shared `embed.npy`/`tokenizer.json`/`keep_ids.json`/`mel_filters.npy` = ~`474 MB`)
    - `int8` (~`487 MB` encoder+decoder external data + ~`114 MB` shared = ~`601 MB`)
    - `fp32` (`1.84 GB` encoder+decoder + ~`114 MB` shared = ~`1.95 GB`)
- **Tamil Support & Code-Switching:**
  - Explicit Tamil support (`ta` / `<tamil native>` and `<tamil mixed>` prompt tags in `modeling_hima_asr.py:217` and `hima_onnx.py:158`). Supports 16 kHz mono audio, `1–30s` clips (`README.md:37`; `HimaONNX.read_audio` uses `soundfile`, plus `librosa` only if resampling from !=16 kHz).
  - **Code-switching (`style="mixed"`):** Explicitly implemented and documented ("English words in Latin letters" via prompt conditioning), though published README benchmarks give Tamil WER only for `style`/`native` defaults (`17.4%` overall Tamil WER; Kathbath `15.4%`, MILE `14.0%`, SPRING-INX conversational `36.4%`–`37.5%`). Exact Tamil-English code-switched WER is unpublished.

---

### 3.5 Credible Openly Documented Comparison Candidates

| Model | Licence / Access | Tamil Coverage | Params / Format | Relevance to Audit |
|---|---|---|---|---|
| **`vasista22/whisper-tamil-small`** (`ac0d71cd...`) | Public / `apache-2.0` | Explicit Tamil (`fleurs`: `9.11%` WER, `cv11`: `7.95%` WER) | `244M`, `1.94 GB` repo (`safetensors`/`bin`) | Strong open Whisper-small Tamil baseline (`136,881` downloads). Convertible to CTranslate2, but `ada_speech` notes hallucination/doubling bug if `without_timestamps=False`. |
| **`vasista22/whisper-tamil-medium`** (`f50aae83...`) | Public / `apache-2.0` | Explicit Tamil (`fleurs`: `6.97%` WER, `cv11`: `6.5%` WER) | `769M`, `6.11 GB` repo | Higher accuracy than small, but heavy RAM/CPU latency for non-GPU desktop CPUs. |
| **`Systran/faster-whisper-small`** / `large-v3` | Public / `MIT` | General multilingual Whisper (`ta` supported) | `486 MB` (`small`) / `3.1 GB` (`large-v3`) | `ada-stt` benchmarks report stock Whisper small at `17.62%–28.56%` Tamil CER and `large-v3` slower than real-time on CPU (`RTF 1.65`). |
| **`facebook/mms-1b-all`** (`3d33597e...`) | Public / **`cc-by-nc-4.0`** | Includes Tamil (`tam`) adapter | `1B` base + `~9 MB` adapter | **Rejected on licence (`CC-BY-NC-4.0` non-commercial restriction)** + 1B acoustic CTC footprint without punctuation/mixed-English strength. |
| **`ai4bharat/indicwav2vec_v1_tamil`** (`166cee5a...`) | **`gated: auto`** / `MIT` | Tamil `ta` (`MUCS` `13.6%` WER w/ KenLM) | `fairseq` `.pt` + KenLM `.binary` | Legacy 2022 `fairseq` + KenLM pipeline; gated on HF and poor Windows x64 CPU packaging story. |

---

## 4. Security Findings with Evidence

| ID | Severity | Affected Candidate(s) | File / Symbol Evidence | Security Risk & Details |
|---|---|---|---|---|
| **SEC-01** | **Critical** | `IndicConformer` (`ta`), `SraVaani-1.0` | `ARTPARK-IISc/SraVaani-1.0` (`modeling_sravaani.py`, `processing_sravaani.py`, `configuration_sravaani.py`, **`preproc.pt`**, **`model-asr.fp16.ts`** — all `HTTP 401`); `indicconformer_stt_ta_hybrid_rnnt_large.nemo` | **Unauditable gated custom code & TorchScript/pickle artifacts.** Both repos return `401` unauthenticated, blocking static review of `trust_remote_code=True` Python hooks (`SraVaani`) and `.pt`/`.ts`/`.nemo` serialization. Executing `.nemo` / `.pt` invokes PyTorch `pickle` (`torch.load`), creating arbitrary code execution risk if a compromised or unreviewed checkpoint is loaded without `weights_only=True` (impossible for legacy `.nemo`/TorchScript custom modules). |
| **SEC-02** | **High** | `Hima-ASR` (PyTorch) & `IndicConformer` / `SraVaani` | `Prahaladha/hima-asr/README.md:51` (`trust_remote_code=True`); `modeling_hima_asr.py:124` (`Qwen3ASRFeatureExtractor.from_pretrained(path)`, `GemmaTokenizer.from_pretrained(path)`) | **Arbitrary Python execution via `trust_remote_code=True` + lazy nested `from_pretrained` network calls.** Passing a Hub repo ID triggers remote Python download/execution and additional Hub network fetches inside `_get_helpers()` during inference unless pinned to a verified local folder and `local_files_only=True` (or bypassed via the ONNX repo). |
| **SEC-03** | **High** | `Hima-ASR` (`Prahaladha/hima-asr-ONNX`) | `Prahaladha/hima-asr-ONNX/hima_onnx.py:189-192` (`spec_from_file_location("hima_head_np", os.path.join(d, "head_np.py")); spec.loader.exec_module(mod)`) & lines `97-102` (`snapshot_download(...)`) | **Dynamic `importlib` execution + implicit Hub download.** Accessing `.head` / `.run()` / `.decide()` dynamically executes `decide/head_np.py` from disk via `importlib`. Calling `HimaONNX("Prahaladha/...")` with a Hub string downloads code and models dynamically into `os.path.join(constants.HF_HOME, "local", ...)`. **Mitigation:** Pre-provision files via our SHA-256 Rust pipeline, pass an already-verified local directory path, and restrict cleanly to `.transcribe(...)` (which never touches `head_np.py` or `snapshot_download`). |
| **SEC-04** | **High** | `Hima-ASR` (PyTorch & ONNX) | `Prahaladha/hima-asr/NOTICE:13-17` (`apache-2.0-and-gemma`) | **Proprietary derivative licence risk (Gemma Terms of Use).** Distribution or commercial usage requires compliance with Google's Gemma Terms of Use and Prohibited Use Policy flow-down, unlike MIT/Apache-2.0 models (`ADA-STT`, `Whisper Tamil`). |
| **SEC-05** | **Medium** | `IndicConformer` (GitHub) & `SraVaani` (GitHub) | `AI4Bharat/IndicConformerASR/README.md:8` (`git clone ... && bash reinstall.sh`; `objectstore.e2enetworks.net` links); `ARTPARK-Speech-Models/SraVaani/README.md:44-47` | **Unsafe upstream provisioning workflows.** Upstream docs prescribe unpinned `bash reinstall.sh` scripts, editable git installs (`pip install -e ".[all]"`), third-party Google Drive Apps Script links, and external S3/E2E object store `.nemo` URLs with no published SHA-256 checksums or PEP 740 provenance. |
| **SEC-06** | **Medium** | `ADA-STT` (`ada-speech==0.2.0` / `faster-whisper`) & PyTorch ecosystem | PyPI `/provenance` checks (Section 5) | **Missing PEP 740 attestations on core inference packages.** `ada-speech==0.2.0`, `faster-whisper==1.2.1`, `ctranslate2==4.9.3`, `onnxruntime==1.32.0`, `soundfile==0.14.0`, `safetensors==0.8.0`, `sentencepiece==0.2.3`, `av==18.1.0`, and `nemo-toolkit==3.1.0` all returned HTTP `404` on PyPI PEP 740 provenance. Strict SHA-256 wheel pinning defends against mirror tampering, not compromised maintainer PyPI accounts. |
| **SEC-07** | **Low** | `Hima-ASR` ONNX | `hima_onnx.py:101` | **Unbounded cache folder construction on Hub ID input.** Uses `path.replace("/", "--")` directly under `HF_HOME/local/`; safe only if repo IDs are strictly allowlisted in Rust before invocation (already enforced by our clean-room runner). |
| **SEC-08** | **Informational** | `ADA-STT` (`ada-speech==0.2.0` & `faster-whisper`) | `ada/stt/inference.py`, `ada/stt/cli.py`, `faster-whisper` (`ctranslate2`, `av`) | **Static scan clean on `ada-speech==0.2.0`:** Zero `subprocess`, zero `pickle`/`torch.load`, zero `trust_remote_code`, zero telemetry calls, zero custom env-var overrides. Note `ada-speech` `0.2.0` CLI silently defaults `--model` to `ada-stt-tamil-244m` unless `--lite` or an explicit local path/repo is passed; invocation via verified `faster-whisper` (`WhisperModel` / `BatchedInferencePipeline`) avoids wrapper surprises completely. Also `faster-whisper` bundles native C++ DLLs (`ctranslate2` + PyAV FFmpeg DLLs) — `av` bundles LGPL/GPL-adjacent codec builds unless verified. |
| **SEC-09** | **Informational** | All candidates | `huggingface_hub` cache behavior | **Network & credential surface:** None of the four repos send telemetry outside standard `huggingface_hub` user-agent headers if online download is invoked. Under our Step 4B.1 `SttRunnerMode::OfflineVerification` (`HF_HUB_OFFLINE=1` + local model dir), all 3 local-runnable formats (`ctranslate2` `model.bin`, `hima_onnx` local folder, `transformers` local dir w/ `local_files_only=True`) execute without outbound network access. |

---

## 5. Dependency Compatibility Matrix (Windows x64, Python 3.12)

PyPI JSON and PEP 740 checks executed read-only on 2026-12-18 (without `pip install`):

| Package | Documented Candidate(s) | Latest / Pinned Version | `Requires-Python` | Windows x64 (`cp312-win_amd64` or `any`) Wheel? | Sdist-only? | PEP 740 Attestation | Compatibility & Policy Notes |
|---|---|---|---|---|---|---|---|
| **`faster-whisper`** | ADA-STT | `1.2.1` | `>=3.9` | **Yes** (`py3-none-any.whl`) | No (`0` sdists) | `Missing (404)` | CPU/CUDA via `ctranslate2<5,>=4.0`, `onnxruntime<2,>=1.14`, `av>=11`, `tokenizers<1,>=0.13`, `huggingface-hub>=0.21`, `tqdm`. Zero PyTorch required. |
| **`ctranslate2`** | ADA-STT | `4.9.3` | `>=3.9` | **Yes** (`cp312-cp312-win_amd64.whl`) | No | `Missing (404)` | Depends only on `numpy` + `pyyaml<7,>=5.3`. Bundled OpenMP/oneDNN C++ runtime on Windows. |
| **`ada-speech`** | ADA-STT (optional CLI wrapper) | `0.2.0` | `>=3.10` | **Yes** (`py3-none-any.whl`) | Optional sdist exists | `Missing (404)` | Pins `faster-whisper>=1.1`, `av<19,>=11`. **Note:** `av<19` forces `av==18.1.0/18.1.1` (`PEP 740 Missing`), whereas using `faster-whisper` directly permits PEP-740-signed `av==19.1.0`. |
| **`av`** | ADA-STT | `19.1.0` (`18.1.1` `<19`) | `>=3.12` (`19.1`) / `>=3.11` (`18.1`) | **Yes** (`cp312-abi3-win_amd64.whl`) | Optional sdist | **`Present`** (`19.1.0`, `PyAV-Org/PyAV`) / `Missing` (`18.1.0`) | Bundles FFmpeg native DLLs inside wheel. Decodes arbitrary container audio cleanly. |
| **`onnxruntime`** | ADA-STT (VAD), Hima-ONNX | `1.32.0` (`1.20.1` in ref pin) | `>=3.11` (`>=3.10` on `1.20.1`) | **Yes** (`win_amd64` wheel) | No (`0` sdists) | `Missing (404)` | Pure CPU `CPUExecutionProvider`; Step 4D.2A/ref baseline pins `onnxruntime==1.20.1` cleanly compatible with `faster-whisper` (`<2,>=1.14`). |
| **`tokenizers`** | ADA-STT, Hima-ONNX, Hima-PT | `1.0.0` (`0.22.2` w/ `transformers 4.57`) | `>=3.11` | **Yes** (`win_amd64` wheel) | Optional sdist | **`Present`** (`1.0.0`) | Native Rust extension; zero external VC++/system blockers observed in 4D.2B. |
| **`numpy`** | All | `2.5.5` | `>=3.12` | **Yes** (`cp312-win_amd64.whl`) | Optional sdist | **`Present`** (`numpy/numpy-release`) | Windows OpenBLAS bundled. |
| **`soundfile`** | Hima-ONNX, Hima-PT, NeMo | `0.14.0` | `>=3.10` | **Yes** (`py2.py3-none-win_amd64.whl`) | Optional sdist | `Missing (404)` | Bundles `libsndfile_x64.dll`. Needs `cffi`. |
| **`huggingface-hub`** | Download-only / Hima-PT | `2.8.0` (`0.36.2` w/ tf `4.57.6`) | `>=3.10.0` | **Yes** (`py3-none-any.whl`) | Optional sdist | **`Present`** (`huggingface/huggingface_hub`) | Uses `hf-xet` on Windows x64 (`platform_machine` check). **Not required during offline inference** for `HimaONNX(local_dir)` or `WhisperModel(local_dir, local_files_only=True)`. |
| **`transformers`** | Hima-PT (`>=5.13` req), SraVaani (`?`) | `5.27.1` (`4.57.6` incompat w/ Hima-PT) | `>=3.11.0` | **Yes** (`py3-none-any.whl`) | Optional sdist | **`Present`** (`5.27.1`) | **`Hima-ASR` PyTorch requires `transformers>=5.13`**, conflicting with `qwen-asr==0.0.6` (`4.57.6`) if shared, though acceptable in a per-engine venv. Hima-ONNX does **not** use `transformers`. |
| **`torch`** | Hima-PT, IndicConformer, SraVaani | `2.8.0+cpu` / `2.16.0` PyPI | `>=3.9` / `>=3.11` | **Yes** (`cp312-cp312-win_amd64.whl` on CPU index) | No | **`Present`** (PyPI only; N/A on CPU R2 index) | `PyTorch` CPU wheels on `download.pytorch.org/whl/cpu` avoid CUDA deps (`torchvision`/`cuda-bindings`). |
| **`torchaudio`** | Hima-PT (only if `sr != 16k`), SraVaani/NeMo | `2.8.0+cpu` / `2.11.1` | `>=3.9` / `>=3.10` | **Yes** (`cp312-cp312-win_amd64.whl` on CPU index) | No | `Missing (404)` (PyPI) | Verified `torchaudio-2.8.0+cpu-cp312-cp312-win_amd64.whl` exists on PyTorch CPU index. |
| **`safetensors`** | Hima-PT, Hima-ONNX (optional `.head`) | `0.8.0` | `>=3.10` | **Yes** (`cp310-abi3-win_amd64.whl`) | Optional sdist | `Missing (404)` | Note `head_np.py` in Hima-ONNX reads `.safetensors` in pure Python+NumPy without needing the `safetensors` wheel! |
| **`sentencepiece`** | SraVaani | `0.2.3` | `>=3.10` | **Yes** (`cp312-cp312-win_amd64.whl`) | Optional sdist | `Missing (404)` | Native C++ tokenizer binary. |
| **`nemo-toolkit`** | IndicConformer (`ta`), SraVaani (tooling) | `3.1.0` (`AI4Bharat/NeMo` `nemo-v2` legacy) | `>=3.12` (`3.1.0`); `AI4Bharat/NeMo` targets `3.10.12` | **Hostile on Windows CPU** | `py3-none-any.whl` + **CUDA/sdist traps** | `Missing (404)` | **`cuda-bindings; platform_system != "Darwin"` is unconditionally required by `nemo-toolkit==3.1.0` (pulls NVIDIA CUDA bindings onto Windows CPU!).** |
| **`youtokentome` / `pynini` / `kaldifeat`** | Legacy NeMo `[asr]` ecosystems | `1.0.6` / `2.1.7` / `1.24` | `>=3.5` / `>=3.8` / `>=3.6` | **NO Windows wheels** | **SDIST-ONLY** | `No wheel` | **Hard blocker for `--only-binary=:all:` Windows x64 provisioning.** (`pynini` requires OpenFST POSIX build; `kaldifeat` compiles PyTorch C++ extensions.) |

### Reproducible Hash-Locked Feasibility Summary

- **ADA-STT via `faster-whisper` (`ctranslate2` + `onnxruntime` + `av` + `tokenizers` + `huggingface-hub` + `numpy` + `pyyaml` + `flatbuffers` + `packaging` + `protobuf` + `tqdm` + dependencies):** **High feasibility (~15–20 packages total, zero sdist-only packages, zero PyTorch, zero CUDA).**
- **Hima-ASR-ONNX (ASR-only `onnxruntime` + `numpy` + `tokenizers` + `soundfile` + optional `librosa` if `sr != 16k`):** **High feasibility (~12–15 packages without `librosa`; ~25 with `librosa`, zero sdist-only packages, zero PyTorch, zero CUDA).**
- **Hima-ASR (PyTorch):** Medium feasibility (`transformers>=5.13` + `torch==...+cpu` + `torchaudio==...+cpu` + `soundfile` + `safetensors`; heavy disk/RAM, `trust_remote_code=True`).
- **IndicConformer (`ta` `.nemo`) & SraVaani-1.0:** **Not feasible** cleanly under hash-locked `--only-binary=:all:` Windows CPU rules (`cuda-bindings` unconditional dep in `nemo-toolkit==3.1.0`, Linux bash forks, `sdist`-only NeMo ASR transitive ecosystem, `401` gated source/code).

---

## 6. Windows CPU Feasibility

| Property | ADA-STT Tamil v0.1 | Hima-ASR ONNX (`q4` / `int8`) | Hima-ASR PyTorch | IndicConformer Tamil | SraVaani 1.0 |
|---|---|---|---|---|---|
| **Official Windows x64 support** | Yes (`ctranslate2` + `faster-whisper` provide official `win_amd64` wheels) | Yes (`onnxruntime` `CPUExecutionProvider` official `win_amd64` wheels; README benchmarks from M4 Mac) | Partial (PyTorch CPU + `transformers>=5.13` exist, repo authored around GPU/Mac, CPU `16x` cited on M4 Pro) | **No** (`AI4Bharat/IndicConformerASR` prescribes Linux bash `AI4Bharat/NeMo`) | **Unverified / Hostile** (Linux GPU/NeMo origin; `model-asr.fp16.ts` uses `fp16` which often fails/slows on x86 CPU) |
| **CPU inference support** | **Primary target** (`device="cpu", compute_type="int8"`) | **Primary target** (`CPUExecutionProvider`, `threads=` configurable) | Supported (`.to("cpu")`, `float32` auto-selected in `decide.py` on CPU) | Unverified on Windows CPU (`NeMo` CPU possible only inside Linux/WSL2) | Unverified (`fp16` TorchScript risk on CPU) |
| **Official ONNX export?** | Uses official **CTranslate2 `int8`** (`model.bin`) + Silero VAD ONNX | **Yes** (`Prahaladha/hima-asr-ONNX`: `fp32`, `int8`, `q4`) | See sibling repo `Prahaladha/hima-asr-ONNX` | **Not in this repo** (only `.nemo`; separate ONNX in gated `indic-conformer-600m-multilingual`) | **No** (third-party Android/Mac exports only; main repo uses TorchScript `.ts`) |
| **MSVC / Native DLL requirements** | `VCRUNTIME140*.dll`, `MSVCP140.dll`, bundled `ctranslate2`, `onnxruntime`, `av` FFmpeg DLLs | `VCRUNTIME140*.dll`, `MSVCP140.dll`, `onnxruntime`, `libsndfile_x64.dll` | VC++ runtime, `torch_cpu.dll`, `libiomp5md.dll`, `torchaudio`, `libsndfile` | PyTorch + Linux-first native extensions | PyTorch + `sentencepiece` + TorchScript runtime |
| **Model disk footprint** | **~82 MB** total repo (`76.4 MB` `model.bin`) | **~474 MB (`q4`)** / **~601 MB (`int8`)** + shared `npy`/`tokenizer.json` | **`~1.02 GB`** (`model.safetensors` `920 MB`) | `523.19 MB` `.nemo` (uncompressed weights + NeMo stack >3 GB) | `909.34 MB` (`fp16.ts`) + PyTorch stack |
| **Expected RAM (CPU)** | Claimed **`~256 MB`** (unverified locally) | Unverified (`int8`/`q4` weights ~`360–487 MB` + ORT graph arenas + `81 MB` `embed.npy`; likely `0.8–1.5 GB`) | Unverified (`>1.8 GB` `fp32` weights upcast from `bf16` + PyTorch overhead `>2.5–3.5 GB`) | Unverified | Unverified |
| **CPU latency / throughput** | Claimed **`0.13` RTF** (4 laptop CPU threads, `int8`) — *unverified on target hardware* | Published M4 Pro Mac `31x` (`q4`) / `35x` (`int8`); **Windows x64 x86_64 unverified** | Published M4 Pro Mac `16x`; **Windows x64 unverified** | Unverified | Unverified |
| **Runs without admin privileges?** | Yes (pure per-user AppData venv) | Yes (pure per-user AppData venv) | Yes (if VC++ runtime already present: system has `14.52.37029.0`) | No clean native Windows path | Unverified |
| **100% offline post-provisioning?** | **Yes** (`WhisperModel(local_dir, local_files_only=True)` + `HF_HUB_OFFLINE=1`; verify Silero VAD ONNX cache inside `faster_whisper` package!) | **Yes** (`HimaONNX(local_dir)` checks `os.path.isdir(path)` and bypasses `huggingface_hub` entirely) | Only if `local_dir` passed and `HF_HUB_OFFLINE=1` patched/verified on internal `from_pretrained` calls | Unverified | Unverified |

---

## 7. Tamil Evaluation Methodology (Reproducible Offline Design)

To ensure objective selection before any engine is marked `VerifiedCandidate`, construct an offline evaluation corpus from open-licenced datasets (`CC0` / `CC BY`) plus clean synthetic/recorded studio probes (never private user recordings, and never uploaded to third-party services):

### 7.1 Required Test Slices

1. **Clean Read Tamil:** Google FLEURS `ta_in` test + AI4Bharat Kathbath `ta` unseen-speaker test + IISc-MILE `ta` unseen test (`Male` and `Female` stratified equally).
2. **Accents & Dialects:** Sri Lankan Tamil, Chennai urban colloquial, Madurai/Kongu regional variations, plus formal news/literary Tamil.
3. **Speaker & Prosody Stress:** Separate balanced male/female subsets; fast (`>180 wpm` / `>6 syll/s`) vs slow deliberate dictation (`<90 wpm`).
4. **Acoustic Degradation:** Additive domestic/street noise (`10 dB` and `5 dB` SNR), room reverberation (`RT60 ~0.6s`), and telephony bandpass simulation (`300–3400 Hz`, `8 kHz` resample + G.711/Opus codec re-encode) — matching real desktop mic vs recorded call audio.
5. **Long-Form Speech:** Continuous `3–15 minute` Tamil monologues and multi-turn dialogues with natural pauses (`<=3s` silences) to verify chunking/VAD boundaries drop zero sentences and introduce no Whisper loop hallucinations (`cut_loop` / `condition_on_previous_text=False`).
6. **Tamil-English Code-Switching:** Real Tamil syntax with embedded English nouns, technical/business terms, software commands, and Tanglish clauses (measuring both Latin-script English accuracy and Tamil-transliterated equivalents).
7. **Proper Nouns & Numerals:** Tamil personal names, district/city names, dates, currency (`₹1,500`, `24`, times, percentages).

### 7.2 Scoring Metrics & Strict Tamil Unicode Normalization

Report **both CER (primary for agglutinative Tamil morphology) and WER (secondary)** via local `jiwer`. Never apply English Whisper normalizers (which strip Tamil vowel signs *uyirmei* diacritics `ா ி ீ ு ூ ெ ே ை ொ ோ ௌ` and *pulli* virama `்`, artificially inflating accuracy by 20–40 WER points):

1. **Unicode normalization:** `unicodedata.normalize("NFC", text)`.
2. **Invisible format stripping:** Remove Unicode category `Cf` (`ZWSP`, `BOM`, `LRM`/`RLM`), except preserve intentional `ZWJ`/`ZWNJ` if non-Tamil Indic scripts appear; replace `NBSP` (`\u00A0`) with ASCII space.
3. **Grantha *Sri* canonicalization:** Normalize legacy `ஶ்ரீ` (`U+0BB6 U+0BCD U+0BB0 U+0BC0`) → `ஸ்ரீ` (`U+0BB8 U+0BCD U+0BB0 U+0BC0`).
4. **Punctuation / whitespace:** Because `ada-stt-tamil-74m` and `hima_onnx.clean_text` omit punctuation, report *punctuation-stripped* CER/WER (`Unicode category P*` and `S*` mapped to space, whitespace collapsed, Latin lowercase) **and separately track punctuation/digit-formatting pass rate** (raw exact vs spoken-Tamil numeral equivalence).
5. **Non-speech false-trigger check:** Run 10–30 second silence, HVAC hum, and keyboard noise clips; assert `0` hallucinated Tamil/English tokens.
6. **Note on validity:** Published README numbers (e.g., ADA-STT's `3.13%–10.68%` CER or Hima-ASR's `17.4%` Tamil WER) serve only for prior plausibility screening and **do not** prove performance on our evaluation suite or Windows x64 runtime.

---

## 8. Candidate Comparison and Classification

| Engine Candidate | Tamil Support | Licence & Access | Windows CPU Compatibility | Python 3.12 Compat | Security Risks | Dependency Complexity | Model Size | Memory Req (CPU) | Offline Feasibility | Code-Switching | Evidence Confidence | Classification |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| **`abishek-aiml/ada-stt-tamil-74m`** (`faster-whisper` / CT2) | **Yes** (`ta` script verified; read/sim speech; no punct/digits) | **MIT / Public** (`gated=False`) | **High** (CTranslate2 `int8` CPU primary target) | **High** (`win_amd64` / `py3-none-any` wheels available) | Low–Medium (no custom code/pickle; missing PEP 740 on CT2/FW/ORT) | **Low** (~15–20 locked wheels, no PyTorch) | **~82 MB** (`76.4 MB` `model.bin`) | Low (~`256 MB` claimed, unverified locally) | **High** (verify Silero VAD cache local packaging) | Low / Untested on `74m` (v1 `244m` claims EN+TA) | **High** (open code + model files + metadata inspected) | **`ConditionalCandidate`** |
| **`Prahaladha/hima-asr-ONNX`** (`q4` / `int8`) | **Yes** (`ta` `<tamil native>` & `<tamil mixed>` in code/card) | **`apache-2.0-and-gemma` (Gemma ToU) / Public** (`gated=False`) | **Medium-High** (`onnxruntime` `CPUExecutionProvider`; Mac M4 bench only) | **High** (`onnxruntime`, `tokenizers`, `soundfile`, `numpy`) | Medium (**Gemma ToU derivative**, dynamic `head_np.py` if `.head` called; clean `.transcribe()`) | **Low–Medium** (~12–15 pkgs w/o `librosa`, no PyTorch) | **~474 MB (`q4`)** / **~601 MB (`int8`)** | Medium (~`0.8–1.5 GB` est., unverified) | **High** (`HimaONNX(local_dir)` bypasses HF Hub) | **Documented** (`style="mixed"`, WER unverified) | **High** (all Python & ONNX driver code inspected) | **`ConditionalCandidate`** |
| **`Prahaladha/hima-asr`** (PyTorch) | **Yes** (same weights/logic as ONNX `bf16`) | **`apache-2.0-and-gemma` / Public** (`gated=False`) | **Medium** (PyTorch CPU; `bf16`->`fp32` slow/heavy) | High (`transformers>=5.13` + CPU torch) | **Medium-High** (`trust_remote_code=True`, nested `from_pretrained`, Gemma ToU) | Medium-High (`transformers>=5.13`, `torch`, `torchaudio`) | **`~1.02 GB`** | High (`~2.5–3.5 GB+` `fp32` est., unverified) | Medium (needs `HF_HUB_OFFLINE=1` verification) | Documented (`style="mixed"`) | High (code inspected) | **`DependencyUnverified`** |
| **`ai4bharat/indicconformer_stt_ta_hybrid_ctc_rnnt_large`** | Claimed (`ta`), metrics hidden (`401`) | **MIT / `gated: auto`** (`HTTP 401`) | **Incompatible / Blocked** (`AI4Bharat/NeMo` Linux bash; PyPI `nemo` forces `cuda-bindings`; sdist-only C++ deps) | **Incompatible** (`nemo-v2` targets 3.10 + Linux conda/bash; `youtokentome`/`pynini` lack Win wheels) | **High** (`401` gated; `.nemo` pickle/YAML hydration; unsigned E2E mirror) | **Very High** (NeMo + CUDA bindings + Linux audio stack) | `523.19 MB` `.nemo` (+ multi-GB NeMo env) | Unverified (`>2–3 GB`) | Unverified | Unlikely / Unverified | **Low-Medium** (gated README, GH `IndicConformerASR` inspected) | **`AccessBlocked`** *(Secondary: `Incompatible` / `SecurityBlocked`)* |
| **`ARTPARK-IISc/SraVaani-1.0`** | Listed (`ta` in `cardData`), per-lang Tamil WER unverified | **`MIT` / `gated: auto`** (`HTTP 401`) | **Unverified / Hostile** (`model-asr.fp16.ts`, NeMo/CUDA origin) | **Unverified** (custom `.py` gated `401`) | **Critical** (`401` blocks review of `trust_remote_code=True` `.py`, `.pt`, `.ts`) | **Unverified** (`custom_code` + PyTorch + TorchScript + SentencePiece) | `909.34 MB` (`fp16.ts`) | Unverified | Unverified | Unverified | **Low** (`401` gated; file list + GH `SraVaani` inspected) | **`AccessBlocked`** *(Secondary: `SecurityBlocked` / `DependencyUnverified`)* |

*(Note: Zero candidates are marked `VerifiedCandidate` because actual isolated Windows x64 runtime execution and Tamil quality evaluation are prohibited in this read-only audit step.)*

---

## 9. Risks and Unresolved Questions

1. **Missing PyPI PEP 740 provenance on CTranslate2 & ONNX Runtime:** Neither `ctranslate2==4.9.3`, `faster-whisper==1.2.1`, nor `onnxruntime==1.32.0` (`1.20.1` ref) carries PEP 740 attestations. Requires explicit maintainer risk acceptance alongside full `--require-hashes` wheel pinning and curated wheel URL verification.
2. **Code-switching vs. pure Tamil accuracy trade-off (`ADA-STT` vs `Hima-ASR-ONNX` vs `ada-stt-tamil-244m`):**
   - `ada-stt-tamil-74m` is compact (`76 MB`), MIT-licensed, and built for CPU, **but drops punctuation/digits and lacks tested Tamil-English code-switching**. (Wait: `ada-speech==0.2.0` CLI references an `abishek-aiml/ada-stt-tamil-244m` Whisper small bilingual Tamil+English checkpoint that was outside our Step 4D.3 target list; if code-switching proves weak in `74m`, auditing `244m` vs `Hima-ASR-ONNX` is worth evaluating.)
   - `Prahaladha/hima-asr-ONNX` provides `style="mixed"` Tamil-English code-switching without PyTorch, **but carries Gemma Terms of Use legal obligations and unverified x86_64 Windows CPU latency/RAM.**
3. **`faster-whisper` Silero VAD offline packaging check:** `faster-whisper` runs VAD filtering (`BatchedInferencePipeline` / `vad_filter=True`), which Step 4D.4 must verify loads its local bundled `silero_vad*.onnx` asset inside `faster_whisper/assets/` with zero internet download when `HF_HUB_OFFLINE=1`!
4. **Hima-ASR Gemma 3 legal clearance:** Legal/maintainer approval is required before distributing or invoking any Gemma 3 Model Derivative (`apache-2.0-and-gemma`).
5. **AI4Bharat multilingual ONNX vs monolingual `.nemo`:** Even if HF authentication (`DPAPI` / Credential Manager) is approved in a later milestone, `indicconformer_stt_ta_hybrid_ctc_rnnt_large` has **no ONNX export** and depends on a Linux NeMo fork; future AI4Bharat evaluation would need `indic-conformer-600m-multilingual` (which does contain `assets/*.onnx`) and full security audit of its gated `model_onnx.py` before any adoption.

---

## 10. Recommended Next Step

Keep all five existing reference STT engines in their current fail-closed states and make zero production changes now. Upon maintainer approval, authorize **Milestone 6 – Step 4D.4 (Isolated Tamil CPU Runtime & Quality Validation)**:

1. **Primary validation track (`abishek-aiml/ada-stt-tamil-74m` via direct `faster-whisper` + `ctranslate2` + `onnxruntime` + `av` + `tokenizers` + `huggingface-hub`):**
   - Lock exact hashes in an isolated Python 3.12 x64 scratch venv (no `ada-speech` wrapper needed, preserving PEP-740-signed `av==19.1.0` and avoiding CLI default surprises).
   - Verify offline initialization (`HF_HUB_OFFLINE=1`, local `model.bin` + `silero_vad` asset check), VC++/DLL loads (`ctranslate2`, `onnxruntime`, `av`), memory footprint, real Windows x64 CPU RTF, `<=15s` VAD-chunked long-form behavior, and CER/WER across the Section 7 test matrix (especially Tamil-English code-switching and numbers).
2. **Optional conditional secondary track (`Prahaladha/hima-asr-ONNX` `int8` / `q4`) — ONLY if maintainer approves Gemma Terms of Use review:**
   - Benchmark pure-ASR `HimaONNX(local_dir).transcribe(...)` (excluding `decide/head_np.py`) on the identical Tamil + mixed Tanglish test set to compare real Windows x64 CPU latency, RAM, and CER/WER against `ada-stt-tamil-74m`.

---

## 11. Exact Files Inspected and Upstream Revisions

### Hugging Face Repositories (Public API `?blobs=true` & Raw Text Inspection Only)
- `abishek-aiml/ada-stt-tamil-74m` — commit **`96cbf94dada11368f3639ca93cc52d2f0d36ee4b`** (`README.md`, `config.json`, `generation_config.json`, `preprocessor_config.json`, `tokenizer_config.json`, `.gitattributes`, file sizes/SHA-256).
- `ai4bharat/indicconformer_stt_ta_hybrid_ctc_rnnt_large` — commit **`8c31aa8d04964b8fc87e4eaaee7916f7d2c024da`** (`api/models` metadata, `siblings` inventory; raw `.md`/`.gitattributes` returned `HTTP 401`).
- `ARTPARK-IISc/SraVaani-1.0` — commit **`a7254684e699e464fb70d10ad301e28fa0330cad`** (`api/models` metadata, `siblings` inventory; raw files returned `HTTP 401`).
- `Prahaladha/hima-asr` — commit **`7f7fd3034a7fed7fdd1c752e3d83251ce0a7dd7b`** (`README.md`, `LICENSE`, `NOTICE`, `config.json`, `configuration_hima_asr.py`, `modeling_hima_asr.py`, `decide/decide.py`, `decide/config.json`, `decide/questions.json`, `preprocessor_config.json`, `tokenizer_config.json`).
- `Prahaladha/hima-asr-ONNX` — commit **`18fa854f8ecaf2f48fe7416035643f86da3834d8`** (`README.md`, `LICENSE`, `NOTICE`, `hima_onnx.py`, `decide/head_np.py`, `decide/config.json`, `decide/questions.json`, `tokenizer_config.json`).
- Comparison HF repos inspected (metadata / README): `vasista22/whisper-tamil-small` (`ac0d71cd70d4c66aec7126996cd9e56e97e698b7`), `vasista22/whisper-tamil-medium` (`f50aae83b70d1262635aabb869cb0a9ac0a3b8dd`), `ai4bharat/indicwav2vec_v1_tamil` (`166cee5a0e3aeb9edb3e14017bd7ac2a7e58d742`, gated `401`), `ai4bharat/indic-conformer-600m-multilingual` (file listing), `facebook/mms-1b-all` (`3d33597edbdaaba14a8e858e2c8caa76e3cec0cd`), `openai/whisper-small`, `Systran/faster-whisper-small` (`536b0662742c02347bc0e980a01041f333bce120`).

### GitHub Repositories
- `ARTPARK-Speech-Models/SraVaani` (`main`: `README.md`, `requirements.txt`, `finetune.py`, `resume_finetune_from_ckpt.py`) & `ARTPARK-Speech-Models/SraVaani-live` (`main`).
- `AI4Bharat/IndicConformerASR` (`master`: `README.md`) & `AI4Bharat/NeMo` (`nemo-v2`: `reinstall.sh`, `requirements/requirements_asr.txt`, `requirements/requirements_common.txt`, `setup.py`).
- `AI4Bharat/indicConformer-finetuning` (`master`: `README.md`) & `AI4Bharat/IndicWav2Vec` (`main`: `readme.md`).

### PyPI & PyTorch Package Metadata (No Installation / Execution)
- `ada-speech==0.2.0` (statically extracted `.py` files from `ada_speech-0.2.0-py3-none-any.whl`, SHA-256 `79fcec36045bad154b2006a28b56e8ea8808df5e511fcfd5053c9efd046d2646`, inside scratch folder only: `ada/stt/inference.py`, `ada/stt/cli.py`, `ada/stt/__init__.py`, `ada/text.py`), `faster-whisper==1.2.1`, `ctranslate2==4.9.3`, `onnxruntime==1.32.0`, `av==19.1.0`/`18.1.0`/`18.1.1`, `nemo-toolkit==3.1.0`, `sentencepiece==0.2.3`, `transformers==5.27.1`/`4.57.6`, `torch==2.16.0`, `torchaudio==2.11.1`/`2.8.0+cpu`, `huggingface-hub==2.8.0`, `safetensors==0.8.0`, `tokenizers==1.0.0`, `soundfile==0.14.0`, `numpy==2.5.5`, `scipy==1.18.1`, `librosa==1.1.0`, `hydra-core==1.3.8`, `lightning==2.6.6`, `pytorch-lightning==2.6.6`, `lhotse==2.0.1`, `youtokentome==1.0.6`, `pynini==2.1.7`, `texterrors==1.1.9`, `kaldifeat==1.24`, `cuda-bindings==13.5.1`, `kaldialign==0.12.0`, `text-unidecode==1.3`, `whisper-normalizer==1.0.1`, `aistore==2.2.0`, `smart-open==10.0.5`, `omegaconf==2.4.0`, `antlr4-python3-runtime==4.13.2`.

### Local Project Files Referenced
- [MILESTONE_6_STEP_4A_STT_REFERENCE_PARITY_AUDIT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4A_STT_REFERENCE_PARITY_AUDIT.md)
- [MILESTONE_6_STEP_4D_1_DEPENDENCY_COMPATIBILITY_REPORT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4D_1_DEPENDENCY_COMPATIBILITY_REPORT.md)

---

## 12. Clean-Environment Confirmation

Explicitly confirmed:
- **Zero production source code, Rust modules, TypeScript/React components, Cargo manifests, `package.json`, Tauri configuration files, STT engine definitions, or dependency pins were modified.**
- **Zero Python packages were installed (`pip install` never executed); host Python `site-packages` remains untouched.**
- **Zero model weight files or `.pt`/`.pth`/`.ckpt`/`.nemo`/`.onnx`/`.safetensors`/`.bin` weight artifacts were downloaded or loaded.**
- **Zero Hugging Face credentials, tokens, logins, or gated access requests were created or used.**
- **Zero Windows registry, PATH, ACL, or system configuration changes occurred.**

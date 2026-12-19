# MILESTONE 6 – STEP 4D.5
## Tamil Multilingual STT Product Readiness & Gap Mitigation Audit

**Date:** 2026-12-18  
**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Audit Posture:** Strictly **READ-ONLY** inspection of repository boundaries, prior validation reports, public Hugging Face APIs/model cards, PyPI JSON/PEP 740 endpoints, and source code metadata. Zero production code, dependencies, configurations, credentials, environments, or weights were modified, downloaded, installed, or executed.

---

## 1. Executive Summary

Evaluating all candidates against the four mandatory Flex Product Manager requirements—**(1) Tamil speech recognition, (2) Tamil-English code-switching (Tanglish), (3) Latin-script English word preservation, and (4) exact numeric digit output (dates, currency, decimals, percentages, phone sequences)**—plus punctuation and long-form CPU reliability leads to a clear product finding:

1. **No candidate currently qualifies as `RuntimeValidationCandidate` across all four mandatory requirements.** We must not lower product requirements to make an existing monolingual model appear acceptable.
2. **Existing baseline (`abishek-aiml/ada-stt-tamil-74m`) is a `ConditionalCandidate` for monolingual Tamil only** and **fails Requirements 2, 3, 4, and punctuation**: in Step 4D.4 isolated testing it achieved `5.41%` CER on OpenSLR 65 and `9.17%` CER on single-take FLEURS, **but** scored **`0.0%` (`0/84`)** exact Latin-script English preservation, **`0.0%` (`0/199`)** exact numeric digit output, **`0.0%`** punctuation, **`96.96%` CER** on Indian-English forced to `ta`, **`44.35%` CER** on Tamil+English switch probes (often dropping trailing English segments), and **`100%` (`32/32`)** non-speech hallucinations whenever Silero VAD is disabled.
3. **New Phase B candidates do not provide an unblocked turnkey replacement:**
   - **`Dhanush66-rv/whisper-small-tanglish-lora` → `Reject`:** Trained on only `1,500` IndicVoices samples; own synthetic evaluation reports **`68.2%` overall WER** (`76.9%` Tamil, `56.4%` code-switched, `41%` language confusion), lacks ITN/digits, includes a pickle `training_args.bin`, and requires `torch` + `peft` + `967 MB` `openai/whisper-small`.
   - **`spark-ux/indic-transcribe-flex` & `bodhan-ai/indic-transcribe-flex` → `Blocked`:** `spark-ux` is an unofficial mirror that stripped `Bodhan_AI_Open_Model_License.md` and `indic-open-license.md` (empty license link, contradictory `CC-BY-4.0` badge vs `license: other`). Official `bodhan-ai/indic-transcribe-flex` is **`gated: auto` (`HTTP 401`)**, carries Bodhan AI Open Model License commercial hosted-API restrictions + `nvidia/canary-1b-v2` `CC BY 4.0` attribution, relies on `custom_code` (`trust_remote_code` violation), ships **`4.89 GB` `float32`** PyTorch weights targeting Linux NVIDIA GPUs (hard-capped at `45s` in `indic_transcribe.py`), and scored **`46.5%–50.5%` WER** on conversational Tamil `SPRING-INX` in third-party benchmarks despite `10.8%` claims on unreleased "Voice of India" data.
   - **`TriLinSL/nemotron-3.5-asr-streaming-si-ta-en-480h` → `Blocked`:** Target repo returns **`HTTP 401: Unauthorized`**. Public `165h` sibling uses `license: other`, `2.50 GB` `.nemo` tar/pickle + `2.50 GB` `weights.pt`, `WindowsUnsupported` `nemo-toolkit`, and `33.79%` (`wer_np`) / `47.58%` (`wer`) internal Tamil validation WER.
   - **`AI4Bharat IndicConformer` → `Blocked`:** Both `indicconformer_stt_ta_hybrid_ctc_rnnt_large` and `indic-conformer-600m-multilingual` remain **`gated: auto` (`HTTP 401`)**, lack English code-switching and digit ITN, and rely on Linux NeMo or gated `trust_remote_code=True` `model_onnx.py`.
4. **Best Conditional Path Forward:** **`Prahaladha/hima-asr-ONNX` (`int8` / `q4`)** (`ConditionalCandidate`) is the only inspected pure-CPU ONNX architecture (`win_amd64`, zero PyTorch/NeMo) with documented `style="mixed"` Tamil-English Latin preservation and digit retention (`clean_text` keeps Unicode `LMN`), **contingent on Gemma Terms of Use legal clearance** (`apache-2.0-and-gemma`), external punctuation restoration, Silero VAD `<=30s` chunking, and independent Tanglish/ITN benchmarking. Regardless of ASR backbone, **deterministic pure-Python Tamil/English Inverse Text Normalization (ITN)** (non-generative, zero `pynini` build dependency) is required to satisfy Requirement 4 reliably.

---

## 2. Mandatory Product Output Contract

| Requirement | Contract Definition | Normalization / Pass Criteria |
|---|---|---|
| **A. Tamil Speech → Tamil Unicode** | Monolingual Tamil utterances emitted in NFC Tamil Unicode (`U+0B80–U+0BFF`). | Preserve all vowel signs (*uyirmei*) and *pulli* (`்`), canonicalize `ஶ்ரீ` → `ஸ்ரீ`. No English-normalizer diacritic stripping. |
| **B. Tanglish Code-Switched Speech → Mixed Script** | Tamil morphemes/words in Tamil Unicode; spoken English words in Latin ASCII (`[A-Za-z]`). | Intra-sentential and intra-word switches must NOT transliterate English words into Tamil script (`"meeting-ல"` or `"meeting la"`, never `"மீட்டிங்"` unless explicitly allowed by an agreed loanword table). |
| **C. Embedded English-Only Phrases** | English acronyms, brands, technical terms, and clauses inside Tamil speech (`USOC's`, `API`, `PDF`, `Zoom`, `M16`) preserved verbatim in Latin script. | Exact case-insensitive Latin token recall & precision; zero translation into Tamil and zero phonetic Tamilization. |
| **D. Numeric Speech → Exact Numeric Digits** | Spoken numbers converted to exact Arabic digits across **8 required sub-classes**: integers (`36`, `10,000`), currency (`₹1,500`, `$50`), decimals (`3.14`), percentages (`12.5%`), dates (`18/12/2026`, `2005`), times (`10:30 AM`), phone-like digit sequences (`98765 43210` preserved digit-by-digit, not as cardinals), and mixed Tamil-English numerals (`"five point two லட்சம்"`, `"M16"`). | Evaluated strictly on **exact formatted digit/symbol output** separately from spoken-word equivalence. Idiomatic non-numeric `"ஒரு"` (*"a/an"*, e.g., `"ஒரு நிமிடம்"`) must not be over-normalized to `"1 நிமிடம்"`. |
| **E. Punctuation & Segmentation** | Sentence-ending `.` / `?`, clause commas, proper Latin casing, chronological timestamps across >3 min audio. | Punctuation F1 / boundary accuracy; `0` dropped or looped segments under VAD. |
| **F. Romanized Tanglish Output *(Distinct & Unresolved)*** | **Strictly separate from Requirement B.** Requirement F outputs *Tamil words themselves* in Latin/ASCII (`"naan nalaiku varuven"`), whereas Requirement B outputs *Tamil in Tamil script + English in Latin* (`"நான் நாளைக்கு varuven"`). | Support for B does **not** imply support for F (nor vice versa). **Unresolved Product-Policy Decisions:** (1) Whether F is required at MVP or optional mode; (2) serialization of English-root + Tamil-suffix agglutinations (`"upload பண்ணுங்க"` vs `"upload-பண்ணுங்க"`); (3) Indian (`1,00,000`) vs international (`100,000`) grouping and date format (`DD/MM/YYYY` vs ISO). |

---

## 3. Existing ADA-STT (`74M`) Gap Analysis

From verified Step 4D.4 local measurements (`MILESTONE_6_STEP_4D_4_ADA_TAMIL_RUNTIME_VALIDATION_REPORT.md`):

| Area | Measured Result (Step 4D.4) | Product Requirement Gap |
|---|---|---|
| **Clean Tamil (Req 1)** | `5.41%` CER (OpenSLR 65, `n=100`); `9.17%` CER (single-take FLEURS `n=553`, `5.99%` no-digits); `3.66%` Kathbath unseen; `4.02%` MILE unseen. | Meets monolingual read-Tamil baseline, but regional dialects & conversational Tamil remain unverified. |
| **Tanglish / Code-Switching (Req 2 & 3)** | **`0.0%` (`0/84`)** Latin tokens preserved in FLEURS; **`96.96%` CER** on `en_svarah` in `ta` mode; **`44.35%` CER** on concatenated Tamil+English (trailing English frequently dropped or phonetically Tamilized). | **Critical Failure.** Cannot output mixed Tamil+English script. |
| **Numeric Output (Req 4)** | **`0.0%` (`0/199`)** exact numeric digits on FLEURS; emits spoken Tamil words (`36` → `முப்பத்தி ஆறு`). | **Critical Failure** without downstream deterministic ITN. |
| **Punctuation & Long-Form VAD (Req E)** | **`0%`** punctuation; **`100%` (`32/32`)** non-speech hallucinations without VAD (`0%` with Silero VAD ON); default `min_silence_duration_ms=2000` dropped ~15 words on `1.2s` pauses (`12.63%` → `8.70%` CER at `500ms`). | Requires mandatory Silero VAD `<=15s` chunking + tuned silence thresholds + external punctuation. |
| **CPU, Memory & Supply Chain** | Warm RTF `0.155` (74.5s) / `0.202` (7.8s); Peak Working Set `768.8 MB`; **Peak Private Bytes `1,553.4 MB` (`1.52 GiB`)**; `10/24` wheels missing PEP 740; `ctranslate2` unconditionally `ctypes.CDLL`-loads bundled `cudnn64_9.dll`. | Exceeds `256 MB` memory claim; requires `~1.5 GiB` commit budget, `av==19.1.0` upgrade, and PEP 740 risk acceptance. |

---

## 4. Candidate Comparison Matrix

| Candidate | Arch / Params | Artifact Size | Tamil | Tanglish Mixed | English Preserved | Digits / ITN | Punct. | Romanized | License / Access | Windows CPU Viability |
|---|---|---|---|---|---|---|---|---|---|---|
| **`abishek-aiml/ada-stt-tamil-74m`** (`96cbf94d...`) | Whisper-base CT2 `int8` (`74M`) | `76.4 MB` (`model.bin`) | **Verified** (`3.7–9.2%` CER) | **Fail** (`44.4%` CER) | **Fail** (`0/84`) | **Fail** (`0/199`) | **No** (`0%`) | No | `MIT` / Public | **Verified** (RTF `0.155–0.202`, `1.52 GiB` commit) |
| **`abishek-aiml/ada-stt-tamil-244m`** (`4a07d42b...`) | Whisper-small CT2 `int8` (`244M`) | `248.2 MB` (`model.bin`) | Claimed (`4.0–9.6%` CER) | **Untested** | Unverified mixed (`8.99%` mono EN WER) | **No** (Tamil words) | **No** (`0%`) | No | `MIT` / Public | High (CT2 `int8`, `0.40` RTF / `528 MB` RAM claimed) |
| **`Dhanush66-rv/whisper-small-tanglish-lora`** (`3a8a4e18...`) | Whisper-small + PEFT LoRA (`244M` + `r=32`) | `967 MB` base + `14.2 MB` LoRA | **Poor** (`76.9%` synth WER) | **Poor** (`56.4%` synth WER; `41%` lang conf.) | Unverified | **No** | Unverified | Partial / noisy | `MIT` / Public | Low-Med (PyTorch + PEFT + `training_args.bin` pickle) |
| **`spark-ux/indic-transcribe-flex`** (`573df64f...`) / **`bodhan-ai/indic-transcribe-flex`** (`ecba9bac...`) | Canary-1B-v2 FastConformer-Transformer (`1.2B`) | **`4.89 GB`** (`float32` safetensors) | Claimed `10.8%` VOI; **3rd-party `20.9%` (`46.5–50.5%` conv.)** | Claimed (`mixed` mode) | Claimed (`mixed` mode) | Claimed (`itn=True`), **card warns errors** | Yes (`<\|pnc\|>`) | Yes (`romanised`) | `spark-ux`: **Unverified/stripped**; `bodhan-ai`: **`gated: auto` (`401`)**, Bodhan License (no hosted API) + CC BY 4.0 | **Very Low** (`4.89 GB` fp32 PyTorch, Linux/NVIDIA GPU target, `45s` cap, `custom_code`) |
| **`TriLinSL/nemotron-3.5-asr-streaming-si-ta-en-480h`** (`165h` sibling `7f8159e1...`) | FastConformer-RNNT (`~0.6B`) | `480h`: `401`; `165h`: `2.50 GB` `.nemo` | `165h`: `33.79%` `wer_np` / `47.58%` `wer` | Claimed (`si`/`ta`/`en` modes) | Unverified | **No** (`wer_np` eval) | Unverified | No | `480h`: **`401` blocked**; `165h`: `other` (OpenMDW-1.1 upstream) | **Incompatible** (`NeMo` Linux-only, `.nemo` tar/pickle) |
| **`AI4Bharat IndicConformer`** (`ta` `.nemo` `8c31aa8d...` / `600m` `2a77d305...`) | Conformer CTC+RNNT (`120M` / `600M`) | `523 MB` `.nemo` / multi-ONNX (`600M`) | Claimed (`ta`) | **No** (`ta` monolingual / per-lang net) | **No** | **No** | **No** | No | `MIT` / **`gated: auto` (`401`)** | `.nemo` incompatible; `600M` ONNX blocked (`401` + `trust_remote_code`) |
| **`Prahaladha/hima-asr-ONNX`** (`18fa854f...`) | Qwen3-ASR enc + Gemma-3 270M dec (`0.46B`) | `487 MB` `int8` / `360 MB` `q4` (+`114 MB`) | Claimed `17.4%` (`36.4–37.5%` SPRING-INX) | **Documented** (`style="mixed"`) | **Documented** (`mixed` Latin letters) | **Preserved** (`clean_text` keeps `LMN`), accuracy unverified | **Stripped** (`clean_text` removes `P*`) | No | `apache-2.0-and-gemma` (**Gemma ToU**) / Public | **High** (`onnxruntime` CPU, zero PyTorch; Windows x64 RTF/RAM unverified) |
| **`Badri0510/thedal-tamil-lora`** (`2bdca7db...`) | Whisper-base + PEFT LoRA | `652 MB` adapter (+ base) | **Unverified** ("unknown dataset") | Unverified | Unverified | No | No | Unverified | `Apache-2.0` / Public | Low (PyTorch + PEFT + pickle checkpoints, 0 benchmarks) |

---

## 5. Model and License Findings

1. **`spark-ux/indic-transcribe-flex` vs `bodhan-ai/indic-transcribe-flex`:**
   - Official `bodhan-ai/indic-transcribe-flex` (`ecba9bac9013c0340fe814b336897ee51ed80be9`, `6,477` downloads) is **`gated: auto` (`HTTP 401`)** and ships **`Bodhan_AI_Open_Model_License.md`** (`25,546` B) + **`indic-open-license.md`** (`3,565` B). Public Bodhan AI / Indic Open Model License v1.0 terms permit internal/self-hosted commercial use with mandatory attribution (*"Built with ... from Bodhan AI / AI4Bharat"*), **but prohibit offering the model/derivative as a hosted commercial API or managed service without prior written approval**, plus flow-down `CC BY 4.0` from `nvidia/canary-1b-v2` (`d4557063...`).
   - `spark-ux/indic-transcribe-flex` (`573df64f...`, `96` downloads) is an **unofficial third-party re-upload** of identical `4,890,451,120`-byte `model.safetensors` that **omits both license files**, leaves an empty `[BODHAN AI OPEN MODEL LICENSE 1.0]()` link, mixes a `CC-BY-4.0` badge with `license: other` YAML and `TODO` citation, and links temporary `ngrok-free.dev` / `trycloudflare.com` URLs. Furthermore, its claimed `10.8%` Tamil WER is on an unreleased "Voice of India" benchmark, whereas `Prahaladha/hima-asr` independently evaluated `bodhan-ai/indic-transcribe-flex` at **`20.9%` overall Tamil WER** (`14.1%` Kathbath, `18.8%` MILE, **`46.5%–50.5%` conversational SPRING-INX**), and `indic_transcribe.py` caps audio at `45s` because whole-file decoding dropped 301/450 words on a `221s` clip.
2. **`Dhanush66-rv/whisper-small-tanglish-lora` (`3a8a4e18...`, `MIT`):**
   - `PEFT` LoRA (`r=32, alpha=64`) over `openai/whisper-small` (`Apache-2.0`, `967.0 MB` `model.safetensors`). Trained on only **`1,500` stratified `IndicVoices Tamil` clips**.
   - Own evaluation on a **synthetic** corpus shows **`68.2%` overall WER**, `76.9%` Tamil WER, `56.4%` code-switched WER, `58%` switch-boundary substitutions, and `41%` language confusion. Includes `training_args.bin` (`5,265` B pickle). Zero numeric ITN or Windows CPU benchmarks.
3. **`TriLinSL/nemotron-3.5-asr-streaming-si-ta-en-480h`:**
   - Returns **`HTTP 401: Unauthorized`** (inaccessible). Sibling `...-165h-modes-mwer` (`7f8159e1...`) reveals `TriLingDATA/si-ta-en-asr` (`25h` Tamil from Common Voice + IndicTTS), `2.50 GB` `model.nemo` + `2.50 GB` `weights.pt` pickle, **`33.79%` beam `wer_np`** (`47.58%` `wer` with punctuation) on Tamil validation, and `license: other` inheriting NVIDIA `nemotron-3.5-asr-streaming-0.6b` (`OpenMDW-1.1`, whose base `32` supported locales exclude Tamil `ta`).
4. **`Prahaladha/hima-asr-ONNX` (`18fa854f...`, `apache-2.0-and-gemma`):**
   - Text decoder is a Gemma 3 270M derivative under **Gemma Terms of Use** (`ai.google.dev/gemma/terms`, Section 3.2 Prohibited Use Policy + derivative flow-down). `17.4%` Tamil WER (`36.4%–37.5%` SPRING-INX), `style="mixed"`, `clean_text()` preserves `LMN` (including digits) while stripping `P*` punctuation. CPU benchmarks (`31×–35×` real-time) measured only on Apple M4 Pro.

---

## 6. Windows CPU Compatibility Analysis

Consistent with the production **`SttTorchPolicy::CpuOnlyBaseline`** constraint (`src-tauri/src/stt_provisioning.rs`):

- **CTranslate2 (`faster-whisper`):** Proven Windows x64 `cp312-win_amd64` CPU runtime (`ada-stt-tamil-74m`), zero PyTorch, requires host VC++ 2015–2022 x64 (`MSVCP140.dll`), `~1.52 GiB` peak commit bytes, and loads wheel-bundled `cudnn64_9.dll` via `ctranslate2/__init__.py` `glob('*.dll')`.
- **Pure ONNX Runtime (`Prahaladha/hima-asr-ONNX`):** High Windows x64 Python 3.12 compatibility (`onnxruntime`, `numpy`, `tokenizers`, `soundfile`; zero PyTorch, zero NeMo, zero CUDA). `int8` (`~601 MB` total) and `q4` (`~474 MB` total) fit consumer desktops; Windows x86_64 AVX2 latency/RAM remains unmeasured.
- **PyTorch + `transformers` / `peft` (`indic-transcribe-flex`, `whisper-small-tanglish-lora`):** Requires `https://download.pytorch.org/whl/cpu` (`torch+cpu` + `torchaudio+cpu`). While `whisper-small` (`~967 MB`) is borderline slow on CPU, **`indic-transcribe-flex`'s `4.89 GB` `float32` `model.safetensors`** demands `>6–8 GB` RAM in CPU `float32` and severe latency on desktop CPUs without `int8`/`q4` quantization (`hari31416/indic-transcribe-onnx-int8` is `gated: auto` and derived from `core`, not `flex`).
- **NeMo (`TriLinSL`, `IndicConformer` `.nemo`):** **`WindowsUnsupported`** natively (`nemo-toolkit==3.1.0` requires `cuda-bindings` on Windows; ASR/ITN tooling depends on `sdist`-only `pynini`, `youtokentome`, `kaldifeat`, `kaldialign` requiring POSIX/OpenFST).

---

## 7. Security and Supply-Chain Findings

| Control / Risk Area | Audit Finding & Evidence | Status / Blocker |
|---|---|---|
| **PyPI PEP 740 Provenance** | `transformers==5.27.1`, `numpy==2.5.5`, `tokenizers==0.23.3`, `huggingface-hub==2.8.0`, `av==19.1.0` carry PEP 740 (`200`). However, **`ctranslate2`, `faster-whisper`, `onnxruntime`, `peft==0.22.0`, `sentencepiece==0.2.3`, `soundfile==0.14.0`, `nemo-toolkit==3.1.0`, `av==18.1.1`** all return **`HTTP 404`** on PEP 740 provenance. | **Blocker / Risk Acceptance Required** alongside `--require-hashes` + `--only-binary=:all:`. |
| **Model Revision & SHA-256** | All public HF LFS artifacts expose SHA-256 via `?blobs=true`, enabling `WinHttpStreamTransport` streaming SHA-256 verification. Unofficial mirrors (`spark-ux`) and `401` repos (`TriLinSL 480h`, `bodhan-ai`, `IndicConformer`) break verifiable provenance. | **Blocker** for `401` / unofficial mirror repos. |
| **Remote / `custom_code` (`trust_remote_code`)** | Production `stt_provisioning.rs` enforces **`FPM_TRUST_REMOTE_CODE=0`**. `indic-transcribe-flex` (`custom_code`, `auto_map`), `Hima-ASR` PyTorch, `IndicConformer` ONNX (`model_onnx.py`), and `SraVaani` require `trust_remote_code=True` via standard `transformers`. (Static scan of `spark-ux` `.py` files showed no `pickle`/`subprocess`/network, and `Hima-ASR-ONNX` `.transcribe()` avoids `head_np.py` dynamic `importlib`.) | **Blocker** unless a vetted local driver replaces `AutoModel(..., trust_remote_code=True)`. |
| **Pickle / Unsafe Deserialization** | `.nemo` tar/pickle (`TriLinSL`, `IndicConformer`), `weights.pt` (`2.50 GB`, `TriLinSL 165h`), and `training_args.bin` (`whisper-small-tanglish-lora`, `thedal`) use pickle. Only `safetensors`, `model.bin` (CTranslate2), and `.onnx` are pickle-free. | **Blocker** for `.nemo` / `.pt` / `.bin` PyTorch pickle artifacts. |
| **Native DLLs & Subprocesses** | `ctranslate2==4.9.4` bundles and unconditionally `CDLL`-loads `cudnn64_9.dll` on Windows; `ctranslate2.dll`, `onnxruntime`, and `libsndfile` depend on system `MSVCP140.dll`. Python `platform.system()` invokes `cmd.exe /c ver`; no STT candidate requires external FFmpeg/SoX executables (`PyAV`/`soundfile` bundle codecs). | Preflight VC++ x64 check required; document `cudnn64_9.dll` harmless import-time load. |
| **Offline, Telemetry, Paths & DoS** | `HF_HUB_OFFLINE=1` alone does not block non-HF calls; `HimaONNX(HubID)` calls `snapshot_download` unless given a verified local folder. Existing `stt_provisioning.rs` enforces `SttRunnerMode::OfflineVerification`, reparse-point checks, and canonical containment. Non-ASCII Windows paths remain a known risk in C/C++ tokenizers (`nagisa`/`DyNet38`, SentencePiece C++ open on Windows without UTF-8 `wfopen`). Malicious/long audio (`>30s` or `0 Hz` / malformed containers) must enforce hard byte/duration caps, VAD `<=15s` chunking, and per-job timeouts/cancellation (`~1.5 GiB` commit budget per process). | Must enforce strict audio duration/size limits, local-dir-only calls, and ASCII-safe/UTF-8 path validation. |

---

## 8. Reproducible Benchmark Design

- **Licensing & Disjointness:** Only `CC0` / `CC BY` / `CC BY-SA` public datasets with verifiable licenses and strict **speaker + sentence disjointness** against training sets (e.g., excluding Kathbath/MILE train overlap sentences; treating `indicVoices` splits carefully so `Dhanush66-rv` training samples never leak into test). Zero downloads/execution performed in Step 4D.5.
- **Required Evaluation Categories (Same Corpus & Scorer for All Candidates):**
  1. Clean conversational & read Tamil (real conversational vs read kept separate).
  2. Tamil with English nouns & technical terms (`API`, `server`, `PDF`, `invoice`).
  3. Sentence-level and intra-word Tamil-English code-switching (`"meeting-ல join பண்ணுங்க"`).
  4. English-only phrases embedded inside Tamil sentences.
  5. Romanized Tanglish output *(scored ONLY for models/modes claiming Requirement F, kept strictly separate from B)*.
  6. Tamil personal/place/brand names and technical jargon.
  7. Numerals (8 sub-classes: integers, currency `₹`/`$`, decimals, percentages, dates, times, phone-like digit sequences, mixed Tamil-English numbers).
  8. Fast vs slow speech; Male vs Female speakers; Regional accents (Sri Lankan, Chennai, Madurai, Kongu — only where metadata exists) & colloquial speech.
  9. Background noise (`10 dB`/`5 dB` SNR) & telephony (`8 kHz` `300–3400 Hz`, clearly labeled real vs derived).
  10. Long-form speech (`3–15 min` with pauses), plus silence & non-speech (`32+` clips).
- **Required Metrics:** NFC Tamil CER & WER (diacritics/pulli preserved), **English-token exact Latin accuracy**, **code-switch boundary accuracy** (accuracy on `[Tamil↔English]` transition tokens), **numeric exact-match accuracy** (per sub-class, never merged with spoken-word equivalence), date & currency formatting accuracy, punctuation F1, empty-audio hallucination rate, long-form omission/repetition rate, cold-start time, warm RTF (median & range across `>=5` reps), Peak Working Set, and Peak Private Bytes.

---

## 9. Gap Mitigation Architecture Alternatives (Design-Only)

Respecting all existing `stt_provisioning.rs` / `python_manager.rs` boundaries (`SttTorchPolicy::CpuOnlyBaseline`, `FPM_TRUST_REMOTE_CODE=0`, `DisabledSttCredentialProvider`, per-engine isolated venvs, atomic SHA-256 staging):

| Architecture | Tamil Acc. | English Pres. | Switch Boundary | Numeric Digits | Punctuation | Latency & RAM (CPU) | Offline / Win x64 / Security | Maintenance & Fallback |
|---|---|---|---|---|---|---|---|---|
| **1. Single Multilingual ASR Model** (e.g., `Hima-ASR-ONNX` or future non-Gemma ONNX Canary/Whisper) | Medium (`14–37%` WER) | Medium–High if `mixed` works | Dependent on training data | Weak–Medium unless trained (`indic-transcribe` warns ITN errors) | Often stripped (`hima_onnx`) or partial | Low–Med (`0.5–1.5 GB` RAM; ONNX `int8`/`q4`) | High if ONNX + pure Python; **blocked** if Gemma ToU / `custom_code` / `4.9 GB` | Low complexity; fallback to native-script if mixed fails |
| **2. Tamil-Specialized ASR + Code-Switch-Aware Model** (Dual-model ensemble) | High (`ada-stt` 3.7–9.2% CER) | High (via 2nd model) | Hard to merge two ASR decoders cleanly | Still requires ITN | Still requires punct. | **High** (2× model RAM >`2–3 GB`, 2× CPU latency) | Higher supply-chain surface (2 closures) | **High** complexity; poor boundary reconciliation |
| **3. ASR + Deterministic Text Normalization (Pure-Python ITN)** | Unchanged from ASR | **Does not fix transliterated English** | Does not fix | **High** for spoken Tamil/English numbers, currency, dates, phones (zero hallucination!) | Rule-based sentence/question heuristics limited | **Negligible** (`<2 ms`, `<5 MB` RAM) | **100% offline, zero `pynini`, zero pickle/DLLs** | Low complexity; non-matching idioms pass through untouched (never invents digits) |
| **4. ASR + Script/LID Classification & Selective Correction** | High if Tamil preserved | Medium (can detect English spans for re-decoding, **cannot** reliably un-transliterate corrupted acronyms via regex) | Vulnerable to short-span LID errors | Needs ITN | Needs punct. | Medium–High (2nd-pass audio re-decode on flagged spans) | Offline; moderate code complexity | Medium–High complexity; fallback to 1st-pass transcript |
| **5. Multi-Model Cascade w/ Confidence Routing + Deterministic ITN** | High (Tamil leg `ada-stt` on high-conf monolingual; code-switch leg on low-conf/LID-mixed) | Medium–High (routed to mixed-capable model) | **Best** if Silero VAD + acoustic LID segments phrases cleanly | **High** via deterministic pure-Python ITN stage | Optional lightweight ONNX punctuation model | **High RAM** (`2+` models unless lazy-loaded) | Higher dependency/disk footprint | High orchestration complexity; graceful fallback to single-model + ITN |

**Deterministic Normalization vs. Generative Correction (Critical Safety Distinction):**
- **Recommended:** **Deterministic rule-based / pure-Python semiotic ITN** (without `pynini`/OpenFST, which lacks Windows wheels). Converts unambiguous spoken Tamil & English numeric phrases (`"முப்பத்தி ஆறு"` → `"36"`, `"பத்து சதவீதம்"` → `"10%"`, `"ரூபாய் ஆயிரத்து ஐநூறு"` → `"₹1,500"`, spoken phone-digit strings → `"9876543210"`) with **zero risk of inventing numbers absent from the audio**.
- **Not Recommended as Primary ITN:** Local generative LLM post-correction (e.g., Qwen/Gemma text rewrite), which risks **silently altering or fabricating amounts, dates, or names**, adds `1–3 GB` RAM and seconds of latency, and reintroduces LLM licensing/prompt-injection complexity.

---

## 10. Product Decision & Candidate Classifications

| Candidate | Classification | Rationale |
|---|---|---|
| **`abishek-aiml/ada-stt-tamil-74m`** | **`ConditionalCandidate`** | Verified offline CPU runtime (`0.155–0.202` RTF) & strong monolingual read Tamil (`3.7–9.2%` CER), **but fails Requirements 2, 3, 4, and punctuation**. Usable only for monolingual Tamil or as the Tamil leg of a hybrid pipeline + deterministic ITN. |
| **`Prahaladha/hima-asr-ONNX`** (`int8` / `q4`) | **`ConditionalCandidate`** | Only PyTorch-free Windows-compatible ONNX candidate supporting `ta` + `mixed` Latin + numeric preservation (`LMN`). Not yet `RuntimeValidationCandidate` due to **Gemma Terms of Use** legal block, stripped punctuation, 30s cap, and unverified Windows CPU / Tanglish / numeric metrics. |
| **`Dhanush66-rv/whisper-small-tanglish-lora`** | **`Reject`** | Undertrained (`1,500` clips), `68.2%` synthetic WER (`76.9%` Tamil, `41%` language confusion), no ITN/digits, pickle `training_args.bin`, PyTorch+PEFT overhead. |
| **`abishek-aiml/ada-stt-tamil-244m`** | **`Reject`** | Fails Requirements 2 (intra-sentence Tanglish untested), 4 (words instead of digits), and E (`0%` punctuation). |
| **`Badri0510/thedal-tamil-lora`** | **`Reject`** | Unknown dataset, zero published evaluations, `training_args.bin` pickle, PyTorch+PEFT overhead. |
| **`spark-ux/indic-transcribe-flex` & `bodhan-ai/indic-transcribe-flex`** | **`Blocked`** | Unofficial `spark-ux` strips license files; official `bodhan-ai` is `gated: auto` (`401`), Bodhan License restricts hosted APIs, `custom_code` violates `FPM_TRUST_REMOTE_CODE=0`, `4.89 GB` `float32` PyTorch infeasible for desktop CPU. |
| **`TriLinSL/nemotron-3.5-asr-streaming-si-ta-en-480h`** | **`Blocked`** | Returns `HTTP 401: Unauthorized`; sibling `165h` uses `license: other`, `.nemo` tar/pickle + `weights.pt`, `WindowsUnsupported` NeMo, and `33.79%–47.58%` internal Tamil WER. |
| **`AI4Bharat IndicConformer`** (`ta` & `600M`) | **`Blocked`** | `gated: auto` (`HTTP 401`), `trust_remote_code=True` / Linux NeMo incompatibility, lacks English code-switching and digit ITN. |

---

## 11. Recommended Next Step & Conditions Before Future Validation

**Recommended Architecture:** **Hybrid Modular Pipeline** — **(1) Silero VAD (`<=15s`–`30s` chunking)** → **(2) Mixed-Script Code-Switch-Capable ONNX ASR** (evaluating `Prahaladha/hima-asr-ONNX` if Gemma ToU clears, *or* a clean-room quantized ONNX export of an appropriately licensed mixed-script model if cleared, *or* staged fine-tuning of an open Apache-2.0/MIT Whisper/Conformer model on real Tanglish+English+ITN corpora) → **(3) Pure-Python Deterministic Tamil+English ITN** (numbers, currency, decimals, percentages, dates, times, phone sequences) → **(4) Optional lightweight ONNX punctuation restoration**.

**Mandatory Conditions Before Any Step 4D.6 / Future Runtime Validation:**
1. **Product Policy Sign-Off (Phase A.F):** Maintainer decides whether Romanized Tanglish (Req F) is in-scope alongside Mixed Script (Req B), plus Indian/ISO numeral and agglutinative hyphenation conventions.
2. **Legal Clearance:** Maintainer/legal approves or rejects `google/gemma-3-270m` **Gemma Terms of Use** for `Prahaladha/hima-asr-ONNX` (or `Bodhan AI Open Model License` + gated access for `bodhan-ai/indic-transcribe-flex` if an official ONNX/quantized path is ever built).
3. **Security Compliance:** Eliminate `trust_remote_code=True` (`FPM_TRUST_REMOTE_CODE=0`), ban `.nemo`/`.pt`/`.bin` pickle artifacts, lock all Windows x64 wheels with `--require-hashes` (preferring PEP-740-signed wheels where available and explicitly documenting exceptions), and build the Phase D speaker-disjoint Tamil+Tanglish+ITN evaluation suite first.
4. **Data Collection Strategy (if Gemma ToU is rejected):** Because no unencumbered MIT/Apache-2.0 open-weights model currently passes all four requirements, curate/license a speaker-disjoint Tamil + Tanglish + English + numeric evaluation & fine-tuning benchmark (e.g., IndicVoices Tamil + Svarah + Common Voice + recorded code-switched/numeric probes) before training or adopting a custom CTranslate2/ONNX checkpoint.

---

## 12. Explicit Blockers and Unresolved Questions

- **BL-01 (No Universal `RuntimeValidationCandidate`):** Zero inspected open-weights models pass Tamil + Tanglish + Latin English + Digits + Punctuation out-of-the-box on Windows CPU without legal/security blockers or missing capabilities.
- **BL-02 (Gated / Unavailable Repos):** `TriLinSL/...-480h`, `bodhan-ai/indic-transcribe-flex`, `ai4bharat/indicconformer_*`, and `ARTPARK-IISc/SraVaani-1.0` all return `HTTP 401` unauthenticated (`DisabledSttCredentialProvider` remains fail-closed).
- **BL-03 (Gemma & Bodhan Custom Licenses):** `Prahaladha/hima-asr-ONNX` requires Gemma Terms of Use clearance; `bodhan-ai/indic-transcribe-flex` restricts hosted commercial APIs; `spark-ux` stripped upstream licenses.
- **BL-04 (`FPM_TRUST_REMOTE_CODE=0` & NeMo Windows Incompatibility):** Blocks `indic-transcribe-flex` `AutoModel`, `IndicConformer` ONNX `model_onnx.py`, and all `.nemo` checkpoints (`TriLinSL`, `IndicConformer`).
- **BL-05 (PEP 740 Provenance Gaps):** Core Python inference wheels (`ctranslate2`, `faster-whisper`, `onnxruntime`, `peft`, `sentencepiece`, `soundfile`) still lack PyPI PEP 740 attestations.
- **BL-06 (Product Policy Decisions):** Requirement F (Romanized Tanglish) scope, Tamil+English suffix spacing/hyphenation, and currency/date formatting conventions remain open.

---

## 13. Files Inspected and External Source References

### Local Workspace Files Inspected (Read-Only)
- [MILESTONE_6_STEP_4B_REPORT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4B_REPORT.md)
- [MILESTONE_6_STEP_4C_REPORT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4C_REPORT.md)
- [MILESTONE_6_STEP_4D_1_DEPENDENCY_COMPATIBILITY_REPORT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4D_1_DEPENDENCY_COMPATIBILITY_REPORT.md)
- [MILESTONE_6_STEP_4D_3_TAMIL_STT_FEASIBILITY_AUDIT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4D_3_TAMIL_STT_FEASIBILITY_AUDIT.md)
- [MILESTONE_6_STEP_4D_4_ADA_TAMIL_RUNTIME_VALIDATION_REPORT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4D_4_ADA_TAMIL_RUNTIME_VALIDATION_REPORT.md)

### External Read-Only APIs & Text Files Inspected (Zero Weight Downloads / Zero Execution)
- Hugging Face API & raw text/JSON (`?blobs=true`):
  - `Dhanush66-rv/whisper-small-tanglish-lora` (`3a8a4e18c92e080ff908bb3cad098b0a40a33330`: `README.md`, `adapter_config.json`)
  - `openai/whisper-small` (`973afd24965f72e36ca33b3055d56a652f456b4d`: metadata)
  - `spark-ux/indic-transcribe-flex` (`573df64fcee9b0c0f1ff0d7f3e9a793a44eadc38`: `README.md`, `requirements.txt`, `config.json`, `generation_config.json`, `tokenizer_config.json`, `configuration_indic_canary.py`, `feature_extraction_indic_canary.py`, `tokenization_indic_canary.py`, `indic_transcribe.py`, `lid.py`, `modeling_indic_canary.py`)
  - `bodhan-ai/indic-transcribe-flex` (`ecba9bac9013c0340fe814b336897ee51ed80be9`: API metadata; raw files `HTTP 401`)
  - `nvidia/canary-1b-v2` (`d455706339a6b32e1aa40f82c713a482a0c938e2`: API metadata)
  - `TriLinSL/nemotron-3.5-asr-streaming-si-ta-en-480h` (`HTTP 401`) & `TriLinSL/nemotron-3.5-asr-streaming-si-ta-en-165h-modes-mwer` (`7f8159e11567fdc3866d669e07e9a43ff86d1f5d`: `README.md`, `run_config.json`, `best_model/best_metrics.json`, `data_info/revision.json`)
  - `nvidia/nemotron-3.5-asr-streaming-0.6b` (`ea30d66debe3740a08b573244286791d423d6b3e`: API metadata & `README.md`)
  - `ai4bharat/indicconformer_stt_ta_hybrid_ctc_rnnt_large` (`8c31aa8d04964b8fc87e4eaaee7916f7d2c024da`) & `ai4bharat/indic-conformer-600m-multilingual` (`2a77d305038dfc502fd9464e7d028b90381976cb`)
  - `abishek-aiml/ada-stt-tamil-244m` (`4a07d42b6904a06fa9c25aa27c8d29772fc19bb3`: `README.md`)
  - `Prahaladha/hima-asr` (`7f7fd3034a7fed7fdd1c752e3d83251ce0a7dd7b`: `README.md`) & `Prahaladha/hima-asr-ONNX` (`18fa854f8ecaf2f48fe7416035643f86da3834d8`: `README.md`, `hima_onnx.py`)
  - `Badri0510/thedal-tamil-lora` (`2bdca7db53ac7ace99990d1e2696fcab9e5d450d`: `README.md`) & `Badri0510/thedal-whisper-final-stable` (`7731cc7b402eaf138196f03d17552eb1fab1a9c2`)
- Official PyPI JSON & PEP 740 provenance endpoints: `peft==0.22.0`, `sentencepiece==0.2.3`, `soundfile==0.14.0`, `transformers==5.27.1`, `nemo-toolkit==3.1.0`.

---

## 14. Clean-Environment & Non-Modification Confirmation

Explicitly verified and confirmed:
- **Zero files under `src/`, `src-tauri/`, or `tests/` were modified.**
- **Zero `package.json`, lockfiles, `Cargo.toml`, `Cargo.lock`, Python dependency specifications, STT readiness states, IPC commands, UI, Python Manager, or configuration files were modified.**
- **Zero packages were installed into host Python or Flex-PM managed Python environments; zero `pip install` commands were run.**
- **Zero model weights, datasets, checkpoints, or runtime wheels were downloaded in Step 4D.5; zero inference, training, or fine-tuning was executed.**
- **Zero credentials, registry entries, ACLs, environment variables, or prior milestone reports were modified.**
- **The sole file created in this task is:** [MILESTONE_6_STEP_4D_5_STT_PRODUCT_READINESS_AUDIT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4D_5_STT_PRODUCT_READINESS_AUDIT.md).

# MILESTONE 6 – STEP 4D.4
## Isolated ADA-STT Tamil CPU Runtime & Quality Validation Report

**Date:** 2026-12-18  
**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Target Model:** `abishek-aiml/ada-stt-tamil-74m` (revision `96cbf94dada11368f3639ca93cc52d2f0d36ee4b`, MIT)  
**Scratch Isolation Root:** `%TEMP%\flex-pm-step-4d4-ada-tamil\` (`C:\Users\Admin\AppData\Local\Temp\flex-pm-step-4d4-ada-tamil\`)  
**Final Candidate Classification:** **`ConditionalCandidate`**

---

## 1. Executive Summary

Independent isolated validation of **`abishek-aiml/ada-stt-tamil-74m`** on Windows 11 x64 (`Python 3.12.10` x64, CPU-only `int8` via `faster-whisper==1.2.1` + `ctranslate2==4.9.4` + `onnxruntime==1.32.0` + `av==18.1.1`) demonstrates reliable offline CPU initialization, verified model integrity, fast-than-real-time transcription (`0.155` median RTF on 74.5s speech), and strong accuracy on clean monolingual Tamil speech—**subject to mandatory operational, functional, and supply-chain conditions**:

- **Model Integrity & Offline Runtime:** Exact SHA-256 (`cc46f3279ae0d6ba5c64dadfcdbfdddfb50115f9e2ada0d290607bbb5e5c03b5`) and size (`76,396,677` bytes) verified for `model.bin`, plus all 6 companion config/tokenizer files. Bundled Silero VAD (`silero_vad_v6.onnx`, `1,245,151` bytes) initializes strictly via local `CPUExecutionProvider` with `HF_HUB_OFFLINE=1` and process-level outbound socket denial (`0` cache files written, `0` outbound socket connections, `0` pickle calls, `0` PyTorch imports).
- **Monolingual Tamil Quality (NFC-preserving, diacritics/pulli kept):**
  - **Independent OpenSLR 65 Female (`n=100`, `620.6s`, CC BY-SA 4.0):** **`5.41%` CER** / **`26.21%` WER** (`0%` empty outputs).
  - **Google FLEURS `ta_in` Test (`n=591`, `2.13h`, CC BY 4.0):** **`14.56%` CER** / **`36.18%` WER** overall (`10.75%` CER on `n=464` non-digit clips). Excluding `38` FLEURS multi-take outlier clips where speakers read sentences 2–3× vs a single-take TSV label, single-take FLEURS (`n=553`) achieves **`9.17%` CER** / **`31.00%` WER** (`5.99%` CER on `n=439` non-digit clips).
  - **Kathbath Unseen (`n=50`, CC BY 4.0):** **`3.66%` CER** clean, **`4.53%` CER** 8 kHz phone, **`5.36%` CER** 10 dB noise (`ada-tamil-asr-bench` slices).
  - **IISc-MILE Unseen (`n=50`, CC BY 2.0):** **`4.02%` CER** / **`20.47%` WER** (`ada-tamil-asr-bench` slice).
- **Critical Functional & Safety Findings Preventing Unconditional `VerifiedCandidate`:**
  1. **Silero VAD is mandatory against silence hallucinations:** With Silero VAD ON (`BatchedInferencePipeline`), non-speech hallucination rate was **`0.0%` (`0/32`)**. With `vad_filter=False`, the model hallucinated Tamil text on **`100.0%` (`32/32`)** of non-speech/silence clips.
  2. **Long-form VAD chunking & silence-threshold sensitivity:** Unchunked (`30s`) decoding dropped 33%–53% of content (`34.65%–53.06%` CER on 3-minute audio). `BatchedInferencePipeline(..., chunk_length=15)` kept 3-minute CER at **`7.77%`** (`2.2s` gaps), whereas `1.2s` pauses triggered Silero VAD's default `min_silence_duration_ms=2000` merging and raised CER to `12.63%`—recovering to **`8.70%` CER** (`23.70%` WER) when tuned to `min_silence_duration_ms=500`.
  3. **No punctuation, no digit formatting, and no Tamil-English code-switching:** `0%` punctuation emitted; **`0.0%` (`0/199`)** exact numeric digits emitted (all numbers spelled as Tamil words); **`0.0%` (`0/84`)** exact Latin-script tokens preserved in FLEURS; **`96.96%` CER** on pure Indian-English (`en_svarah`, `n=15`) forced to `ta`; **`44.35%` CER** on synthetic Tamil+English concatenated speech (trailing English clauses frequently dropped or phonetically transliterated).
  4. **CPU & Memory vs Published Claims:** Warm 74.5s median RTF was **`0.1550`** (`0.1542–0.1722`, ~6.45× real-time) and warm 7.8s short-clip median RTF was **`0.2020`** (`0.1987–0.2067`)—slower than the `0.13` published claim. Steady working set was `223–240 MB`, **but Peak Working Set reached `768.83 MB` and Peak Private Bytes reached `1,553.38 MB` (`1.52 GiB`)**, far exceeding the `~256 MB` claim.
  5. **Supply-Chain & DLL Findings:** `10/24` installed wheels lack PyPI PEP 740 attestations (including `ctranslate2==4.9.4`, `faster-whisper==1.2.1`, `onnxruntime==1.32.0`, `av==18.1.1`; note `av==19.1.0` *has* PEP 740 and should replace `18.1.1`). Additionally, `ctranslate2==4.9.4` bundles `cudnn64_9.dll` (`266,288` bytes) and `ctranslate2/__init__.py` unconditionally calls `ctypes.CDLL()` on every `*.dll` in its directory even for CPU execution, though `ctranslate2.dll` PE imports show zero CUDA runtime/driver dependencies.

---

## 2. Approval and Scope

- **Authorized:** Scratch-only Python 3.12 x64 dependency lock/install, `abishek-aiml/ada-stt-tamil-74m` download & SHA-256 verification, public appropriately licensed Tamil dataset downloads, offline CPU inference quality/latency/memory/VAD/negative testing, and creation of this Markdown report.
- **Strictly Prohibited & Unaltered:** Zero production integration, zero Rust/TypeScript/React/Cargo/`package.json`/Tauri/IPC/UI/readiness-state edits, zero host Python or Flex-PM managed venv mutations, zero prior report edits, zero Windows registry/PATH/ACL/firewall modifications.

---

## 3. Hardware and Operating System Details

Recorded during preflight (`manifests\runtime-environment.json` and direct OS/Python verification):

| Parameter | Verified Value |
|---|---|
| **OS / Build** | Windows 10 Pro / Windows-11-10.0.26300-SP0 (`26H2`, Build `26300.10251`, x64) |
| **CPU** | `Intel(R) Core(TM) i5-10400F CPU @ 2.90GHz` (`6` physical cores, `12` logical processors) |
| **Physical RAM** | `34,250,797,056` bytes (`31.90 GiB` total; `18.84 GiB` available at session start) |
| **Disk Free (`C:\`)** | `502,471,974,912` bytes (`467.96 GiB` free of `930.40 GiB`) |
| **Host Python 3.12** | `C:\Users\Admin\AppData\Local\Programs\Python\Python312\python.exe` — `3.12.10` `[MSC v.1943 64 bit (AMD64)]` (64-bit pointers) |
| **VC++ x64 Runtime** | `HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64` Installed (`v14.52.37029.00`) |
| **Scratch Directory** | `C:\Users\Admin\AppData\Local\Temp\flex-pm-step-4d4-ada-tamil` (verified outside project root) |
| **Host Python Baseline** | `13` pre-existing packages unchanged before and after testing (`flatbuffers`, `networkx`, `numpy`, `onnxruntime`, `packaging`, `pip`, `protobuf`, `psutil`, `pymupdf*`, `PyYAML`, `tabulate`) |

*(Note: The scratch directory already existed from an interrupted pre-run at `14:15–14:42`; all existing wheels, lockfiles, model artifacts, and datasets were inspected and cryptographically re-verified before use, and a corrupted partial-resume `openslr_65\ta_in_female.zip` was detected via MD5 mismatch, quarantined, and replaced with a clean verified download.)*

---

## 4. Dependency Lock and Installation Results

- **Wrapper Policy:** `ada-speech` was **not** installed; direct `faster-whisper` (`WhisperModel` + `BatchedInferencePipeline`) integration was used.
- **Closure & Constraints:** `24` Windows x64 / `py3-none-any` wheels (`0` sdists, `0` PyTorch packages, `0` CUDA/NVIDIA PyPI packages).
- **Offline Hash-Enforced Install Verification:** `pip check` inside `venv\` exited `0` (`No broken requirements found.`), and `pip list` confirmed exact parity with the 24 locked packages plus `pip 25.0.1`.
- **Important Version Note (`av`):** The scratch `dependency-lock.txt` pinned `av==18.1.1` (missing PEP 740). Independent PyPI check confirmed `av==19.1.0` (`av-19.1.0-cp312-abi3-win_amd64.whl`) is valid for Python 3.12 (`>=3.12`, not yanked) and **has PEP 740 attestation (`HTTP 200`, 1 GitHub bundle)**; `faster-whisper==1.2.1` only requires `av>=11`, so production locking should prefer `av==19.1.0`.

---

## 5. Wheel Provenance and Hash Verification

All `24` wheels in `wheelhouse\` were verified byte-for-byte against `manifests\wheel-hashes.sha256` and `manifests\dependency-lock.txt` (`14/24` PEP 740 Present; `10/24` PEP 740 Missing `HTTP 404`, obtained directly from `https://files.pythonhosted.org/`):

| Package | Version | Wheel Filename | Size (Bytes) | Verified SHA-256 | PEP 740 Attestation |
|---|---|---|---:|---|---|
| `anyio` | `4.16.0` | `anyio-4.16.0-py3-none-any.whl` | 134,521 | `c66ae634e0b8228396b801741beb3294326d4b6102f7bba4041c0dfb58c29026` | Present (`agronholm/anyio`) |
| `av` | `18.1.1` | `av-18.1.1-cp311-abi3-win_amd64.whl` | 28,970,805 | `2f93f859e0705abe2958889ef08699db44a3ff11964e1bbe2a6beb95a680e248` | **Missing (`404`)** |
| `click` | `8.5.1` | `click-8.5.1-py3-none-any.whl` | 126,163 | `8bb5376d2006950386f8c6427613334a2acadc5f559cb80e638d00b4df957e37` | Present (`pallets/click`) |
| `colorama` | `0.4.6` | `colorama-0.4.6-py2.py3-none-any.whl` | 25,335 | `4f1d9991f5acc0ca119f9d443620b77f9d6b33703e51011c16baf57afb285fc6` | **Missing (`404`)** |
| `ctranslate2` | `4.9.4` | `ctranslate2-4.9.4-cp312-cp312-win_amd64.whl` | 23,574,107 | `df1bec3e2f3d675e1e3606bbc6be12f69bfb0c060a9c583227758ad2b364f8b0` | **Missing (`404`)** |
| `faster-whisper` | `1.2.1` | `faster_whisper-1.2.1-py3-none-any.whl` | 1,118,909 | `79a66ad50688c0b794dd501dc340a736992a6342f7f95e5811be60b5224a26a7` | **Missing (`404`)** |
| `filelock` | `4.6.2` | `filelock-4.6.2-py3-none-any.whl` | 250,162 | `115d34506566898db8d5ff1e2a09a7a5714442ba3e85c9865bd8fa77d7ce3a05` | Present (`tox-dev/filelock`) |
| `flatbuffers` | `26.12.11` | `flatbuffers-26.12.11-py3-none-any.whl` | 30,962 | `d66fbef33012bcb895eed8254f91ced8c3d5ef4ed6019ae3fe96195edd53e6b3` | **Missing (`404`)** |
| `fsspec` | `2026.9.0` | `fsspec-2026.9.0-py3-none-any.whl` | 221,738 | `8dd6e646e99ea382bd85f97a45e6b526a442d79423a7dc673f1e2756d05fcb5f` | **Missing (`404`)** |
| `h11` | `0.16.0` | `h11-0.16.0-py3-none-any.whl` | 37,515 | `63cf8bbe7522de3bf65932fda1d9c2772064ffb3dae62d55932da54b31cb6c86` | **Missing (`404`)** |
| `hf-xet` | `1.8.2` | `hf_xet-1.8.2-cp38-abi3-win_amd64.whl` | 4,147,924 | `314b8ad7f03acfa754cbe42f4e3776da9b5f5e53ee833a5de529ed098cceaaa2` | Present (`huggingface/xet-core`) |
| `httpcore2` | `2.18.1` | `httpcore2-2.18.1-py3-none-any.whl` | 87,299 | `7efa2a2bb6ee1c499859276252e65083b7ac434f9781a96c9a6d7178b9eec252` | Present (`pydantic/httpx2`) |
| `httpx2` | `2.18.1` | `httpx2-2.18.1-py3-none-any.whl` | 99,428 | `72412b3d2491b60287ed0d261b197e3b1b884212a2054925cc486a8f3d878372` | Present (`pydantic/httpx2`) |
| `huggingface_hub` | `2.8.0` | `huggingface_hub-2.8.0-py3-none-any.whl` | 874,943 | `e70940e7dda7b2c49d5bfe521d380501322ba9b96c33745318ffd902793c5ad6` | Present (`huggingface/huggingface_hub`) |
| `idna` | `3.22` | `idna-3.22-py3-none-any.whl` | 70,668 | `31a31af1332d71003834bba75d6ace36b5c68932a27e803d745d3fb0e78988e4` | Present (`kjd/idna`) |
| `numpy` | `2.5.5` | `numpy-2.5.5-cp312-cp312-win_amd64.whl` | 12,580,189 | `919eb420662b0b4ba34889df503f3d5329775b0c1d5f7e5f5af4fba8315b1e30` | Present (`numpy/numpy-release`) |
| `onnxruntime` | `1.32.0` | `onnxruntime-1.32.0-cp312-cp312-win_amd64.whl` | 16,698,767 | `efe7456952c243a05a53d5b8732953625144642c2f3989094277f6217f0c0c40` | **Missing (`404`)** |
| `packaging` | `26.4` | `packaging-26.4-py3-none-any.whl` | 140,049 | `81383611a09c1bc0b08b76e0fd5829d7c6824c65b27a6aee339da133f4233ea2` | Present (`pypa/packaging`) |
| `protobuf` | `7.37.0` | `protobuf-7.37.0-cp310-abi3-win_amd64.whl` | 473,735 | `ede61b5c93df06bbb412067ea5b07cd150e1eddafe368a4434186947a4ae4522` | **Missing (`404`)** |
| `PyYAML` | `6.0.5` | `pyyaml-6.0.5-cp312-cp312-win_amd64.whl` | 154,977 | `f570b8a68c24563f835c398a63114daabc93edac6d96500018bf944ebe6b3e17` | **Missing (`404`)** |
| `tokenizers` | `0.23.3` | `tokenizers-0.23.3-cp310-abi3-win_amd64.whl` | 2,872,101 | `1f0823bb00c5fdc98e487354d54dd55a03848d61a1a0bf29a68c77f24f3b26c3` | Present (`huggingface/tokenizers`) |
| `tqdm` | `4.70.2` | `tqdm-4.70.2-py3-none-any.whl` | 80,326 | `5420da0446299e28e4ffacbf567e78f76c304202c830ce2d8333284137ec592e` | Present (`tqdm/tqdm`) |
| `truststore` | `0.10.5` | `truststore-0.10.5-py3-none-any.whl` | 19,017 | `9aaaedaefaf06d8b206278cf8b5012bc897f485a874503501e12d776df78951c` | Present (`sethmlarson/truststore`) |
| `typing_extensions` | `4.16.0` | `typing_extensions-4.16.0-py3-none-any.whl` | 45,571 | `481caa481374e813c1b176ada14e97f1f67a4539ce9cfeb3f350d78d6370c2e8` | Present (`python/typing_extensions`) |

**Supply-chain limitation:** For the `10` packages without PEP 740 provenance, wheels were obtained from official PyPI (`files.pythonhosted.org`) and verified by SHA-256 against PyPI JSON API metadata (`wheel-provenance.json`), which protects against mirror tampering but **does not** independently attest publisher build provenance.

---

## 6. Model Revision and Integrity Verification

Target repository: `https://huggingface.co/abishek-aiml/ada-stt-tamil-74m` (`gated: false`, `license: mit`), pinned revision **`96cbf94dada11368f3639ca93cc52d2f0d36ee4b`**. Every downloaded inference file in `model\` was verified before loading:

| File | Size (Bytes) | Verified SHA-256 | Match Expected |
|---|---:|---|---|
| `model.bin` | `76,396,677` | `cc46f3279ae0d6ba5c64dadfcdbfdddfb50115f9e2ada0d290607bbb5e5c03b5` | **Yes (exact)** |
| `config.json` | `2,540` | `d01989ec688fe3508788cdee0dd4f6b2de5ce354b2c0b5f585d713fc19fab81f` | Yes |
| `generation_config.json` | `4,793` | `2ae5bb7761253e1727c2ff23819a21d3b645d360cd32a64c9fd1cc329cb01f9f` | Yes |
| `preprocessor_config.json` | `327` | `22f1f9b49a5a2f1fc1f61b7aaae8e0df65bc536cd223db18a952de5dea2d3a58` | Yes |
| `tokenizer.json` | `3,931,230` | `30d854fb083a3457a45cfb7ad20be5e865f4cde099406c11ed0b98cf0378c744` | Yes |
| `tokenizer_config.json` | `2,250` | `07b1b0ff7f9c0eb8f1405f609a49e47598f847a4255e8686b299cc92d74e22dd` | Yes |
| `vocabulary.json` | `1,119,969` | `aa4e6188766a36f6a7f3e44db3f74823c6fee0bf33a9559247e18fedb3bc8d55` | Yes |

*(Download time recorded in `model-manifest.json`: `8.194s` total across the 7 files.)*

---

## 7. Offline Runtime Verification

Verified inside the network-disabled Windows sandbox with `HF_HUB_OFFLINE=1`, `TRANSFORMERS_OFFLINE=1`, `HF_HOME=<scratch>\hf_cache_fresh_verify`, and a process-level `socket.socket.connect` blocker + `sys.addaudithook`:

- **Silero VAD Asset:** Bundled inside `faster-whisper==1.2.1` at `venv\Lib\site-packages\faster_whisper\assets\silero_vad_v6.onnx` (`1,245,151` bytes, SHA-256 `4cbf549b8326f60f80f2536d9eefeb450a9abe83365a098031c89719f1be17d2`).
- **VAD Initialization (`get_vad_model()`):** `0.0123s`, `onnxruntime.InferenceSession` initialized strictly with `providers=['CPUExecutionProvider']`.
- **WhisperModel & BatchedInferencePipeline Initialization (`device="cpu", compute_type="int8", local_files_only=True`):** `0.3916s` (cold runtime test) / `0.2679s` (benchmark run).
- **Offline Integrity:** `hf_cache_fresh_verify\` remained **100% empty** (`0` files written), **`0` `socket.connect` calls**, **`0` `pickle` calls**, **`0` `os.system` calls**, and `torch` was never installed or imported (`False`).
- **Subprocess Audit:** Exactly `1` `subprocess.Popen` call occurred during package import (`C:\WINDOWS\system32\cmd.exe /c "ver"`), traced via stack inspection directly to Python 3.12 stdlib `platform.py:987` (`platform.system()` -> `win32_ver()` -> `_syscmd_ver()`), not to `faster-whisper` or model code.

---

## 8. Native DLL Inventory

Enumerated via Windows `EnumProcessModulesEx` after import, model initialization, and transcription (`results\runtime_security_negative_v2.json`), plus PE Import Address Table (IAT) inspection:

| Native Module / DLL | Source | Size (Bytes) | SHA-256 | Load Stage |
|---|---|---:|---|---|
| `ctranslate2.dll` | `ctranslate2==4.9.4` wheel | 66,382,336 | `fb99f5ae84ede59e62cff80b0e75f77dd65a56606557b7abd60b9f952d7728a8` | `at_import` |
| `libiomp5md.dll` | `ctranslate2==4.9.4` wheel | 1,614,192 | `982233366b0afcda1e0f55a0b134097e35b779613f54ddb69e685e6cd06b755f` | `at_import` |
| `cudnn64_9.dll` | `ctranslate2==4.9.4` wheel | 266,288 | `9edbcdff73b0af070eb160b2ce66e59feca04aa017351d8eedcc5e8e149967d2` | `at_import` |
| `_ext.cp312-win_amd64.pyd` | `ctranslate2==4.9.4` wheel | 814,080 | `d6e24f10b7c5b651f529af9356a12c43b14dacdd19d1e3e5682466d9f36ece28` | `at_import` |
| `onnxruntime_pybind11_state.pyd` | `onnxruntime==1.32.0` wheel | 23,516,512 | `d4d9df764064dee9216dfa9a3933beaefc480b9c421a62d3f681168cec90c23c` | `at_import` |
| `onnxruntime_providers_shared.dll` | `onnxruntime==1.32.0` wheel | 21,816 | `b7ce00a1246473401b9b7fed2816852c1f9ecd70f2e68a136761c40d6523b712` | `at_import` |
| `tokenizers.pyd` | `tokenizers==0.23.3` wheel | 7,860,736 | `cef9accc734aed0f2095ba7c073a48f90cb2f6dfd50e02b22f9f7d75727aadd9` | `at_import` |
| `_multiarray_umath.cp312-win_amd64.pyd` | `numpy==2.5.5` wheel | 3,855,872 | `50fee2706de28b9bc1d10f8bdbd198668f5a0ddfa8830a4074e7638db8fcccd2` | `at_import` |
| `libscipy_openblas64_-*.dll` | `numpy==2.5.5` wheel | 20,589,568 | `4e39871015dc1470c682dc512497ee22cc0dd189fc35aac1d6767605843f2a7a` | `at_import` |
| `msvcp140-*.dll` (NumPy private) | `numpy==2.5.5` wheel | 575,056 | `a4c2229bdc2a2a630acdc095b4d86008e5c3e3bc7773174354f3da4f5beb9cde` | `at_import` |
| `av.libs\avcodec-62-*.dll` (+22 FFmpeg/av `.dll`s & `.pyd`s) | `av==18.1.1` wheel | 19,565,568 (`avcodec`) | `6414cb870eb65ac89e0d693f1fa2c952a516614318c8cb2d7cb5d8e7f78b035c` | `at_import` (`subtitles\stream.pyd` `at_infer`) |
| `VCRUNTIME140.dll` / `VCRUNTIME140_1.dll` | Host Python 3.12 dir | 120,400 / 49,776 | `052ad6a2...` / `6a99bc01...` | `before_import` / `at_import` |
| `MSVCP140.dll` / `MSVCP140_1.dll` | Host `C:\WINDOWS\SYSTEM32` | 652,136 / 35,696 | `59d32522...` / `1c6522f4...` | `at_import` |
| `ucrtbase.dll` / `msvcp_win.dll` | Host `C:\WINDOWS\System32` | 1,399,664 / 657,792 | `451c8106...` / `d22385d1...` | `before_import` |

**CUDA DLL Finding:** `ctranslate2.dll` PE IAT imports **zero** CUDA/cuDNN DLLs (`libiomp5md.dll`, `KERNEL32.dll`, `MSVCP140.dll`, `VCRUNTIME140*.dll`, `api-ms-win-crt-*` only). However, `ctranslate2\__init__.py` lines 28–29 unconditionally load every `*.dll` in its package folder via `ctypes.CDLL()`, which loads the wheel-bundled `cudnn64_9.dll` even on CPU-only runs. No `nvcuda.dll`, `cublas*.dll`, or `cudart*.dll` were loaded.

---

## 9. Tamil Dataset and Licence Details

Every dataset used was verified publicly before evaluation (`manifests\dataset-hashes.sha256`, `manifests\evaluation-manifest.json`):

| Dataset | Source & Revision | Licence | Evaluated Subset & Audio | Verification / Notes |
|---|---|---|---|---|
| **Google FLEURS (`ta_in`)** | `google/fleurs` rev `70bb2e84b976b7e960aa89f1c648e09c59f894dd` | `CC BY 4.0` | Full `test` split: `591` clips (`2.13h`, `317 F / 272 M / 2 UNK`) | `test.tar.gz` (`406,616,353` B) matched official HF LFS SHA-256 `244344ef4ca6ee0d9a0a4815686ab633ec2e8d0b70dcb7f63d53033266b99d6e`. |
| **OpenSLR 65 (`ta_in_female`)** | `openslr.org/65/` (`openslr.trmal.net` EU mirror) | `CC BY-SA 4.0` | First `100` female clips (`620.63s`) | `ta_in_female.zip` (`769,504,014` B) matched `checksum.md5` (`7387cf3a90a82c4e7579fc0f2efe685d`), SHA-256 `fe00da10ae12ecd6dbe1afcc5abe365d44ad9036fb017cbd73bcfed71e0f8c81`. |
| **Kathbath Unseen / Phone / Noise10** | `abishek-aiml/ada-tamil-asr-bench` rev `5cdda7c5...` (source: AI4Bharat Kathbath) | `CC BY 4.0` | `50` paired clips each (`338.22s` per set) | Direct HF `ai4bharat/Kathbath` (`5b9e9284...`) returned `HTTP 401` (`gated: auto`) and was excluded; CC BY 4.0 clips evaluated via `ada-tamil-asr-bench`. |
| **IISc-MILE Tamil Unseen** | `abishek-aiml/ada-tamil-asr-bench` rev `5cdda7c5...` (source: OpenSLR 127) | `CC BY 2.0` | `50` clips (`518.57s`) | Official OpenSLR 127 (`openslr.org/127/`) has verifiable `CC BY 2.0` but ships only as a 13 GB archive; `SPRINGLab/IISc-MILE-Tamil` returned `HTTP 401`. |
| **Non-Speech / Indian English (`en_svarah`)** | `abishek-aiml/ada-tamil-asr-bench` rev `5cdda7c5...` | `CC BY 4.0` | `32` nonspeech clips + `15` `en_svarah` (`71.25s`) | Used for silence hallucination testing and code-switch probing. |
| **Excluded Dataset** | `Venujan007/tamil-english-code-switching-asr-dataset` | Unspecified (`cardData: None`) | `0` | Excluded per policy because licence/access rights could not be verified. |

**Regional Dialect & Colloquial Coverage Limitation:** None of FLEURS `ta_in`, OpenSLR 65, Kathbath, or IISc-MILE provide regional dialect labels (Sri Lankan, Kongu, Madurai, Chennai colloquial) and all are primarily read/prompted speech; therefore regional dialect and spontaneous conversational Tamil accuracy remain unverified.

---

## 10. Evaluation Methodology

- **Inference Settings:** `WhisperModel(local_model_dir, device="cpu", compute_type="int8", cpu_threads=4, local_files_only=True)` + `BatchedInferencePipeline` (`language="ta"`, `chunk_length=15`, `beam_size=5`, `vad_filter=True`, `without_timestamps=True`).
- **Tamil Unicode Normalization (preserving vowel signs & pulli `்`):**
  1. `unicodedata.normalize("NFC", text)`.
  2. Strip Unicode category `Cf`; map `NBSP` (`\u00A0`) to ASCII space.
  3. Canonicalize Grantha Sri `ஶ்ரீ` (`U+0BB6 U+0BCD U+0BB0 U+0BC0`) → `ஸ்ரீ` (`U+0BB8 U+0BCD U+0BB0 U+0BC0`).
  4. **Separate punctuation/whitespace step:** Map Unicode `P*` and `S*` characters to spaces, collapse whitespace, lowercase ASCII Latin letters (`A-Z`).
- **Metrics:** Corpus-level CER and WER via exact Levenshtein distance (`cer-wer-results.json`), plus utterance-mean CER (`± 95%` normal CI), empty-output rate, silence hallucination rate, raw numeric digit exact-match vs spoken-number equivalence (reported separately), and exact Latin-token preservation rate.

---

## 11. CER / WER Results

### 11.1 Primary Corpus & Category Results (`BatchedInferencePipeline`, `chunk_length=15`, `beam_size=5`, `vad_filter=True`)

| Dataset / Slice | Origin | Samples (`n`) | Audio (s) | CER (%) | WER (%) | Utt Mean CER ± 95% CI | Empty (%) | RTF |
|---|---|---:|---:|---:|---:|---|---:|---:|
| **OpenSLR 65 Female** | Independent (`CC BY-SA 4.0`) | 100 | 620.63 | **5.41** | **26.21** | `3.66 ± 0.71%` | 0.0 | 0.1897 |
| **Google FLEURS `ta_in` (All)** | Independent (`CC BY 4.0`) | 591 | 7,672.32 | **14.56** | **36.18** | `15.12 ± 2.72%` | 0.0 | 0.1708 |
| ↳ *FLEURS Single-Take (`ex. 38 multi-take`)* | Derived filter on FLEURS | 553 | — | **9.17** | **31.00** | — | 0.0 | — |
| ↳ FLEURS No Digits (All / Single-Take) | Independent | 464 / 439 | 5,798.82 / — | **10.75** / **5.99** | **31.83** / **26.98** | `11.21 ± 2.86%` | 0.0 | 0.1705 |
| ↳ FLEURS Female (All / Single-Take) | Independent | 317 / 281 | 4,739.28 / — | 18.31 / **8.12** | 39.76 / **30.22** | `19.33 ± 4.89%` | 0.0 | 0.1545 |
| ↳ FLEURS Male (All / Single-Take) | Independent | 272 / 270 | 2,907.54 / — | 10.26 / **10.28** | 32.05 / **31.86** | `10.29 ± 1.31%` | 0.0 | 0.1978 |
| ↳ FLEURS Fast Speech (`>=14.26 ch/s`) | Independent | 148 | 1,477.92 | **9.13** | **31.40** | `8.97 ± 1.35%` | 0.0 | 0.2217 |
| ↳ FLEURS Slow Speech (`<=10.14 ch/s`)* | Independent | 148 | 2,658.26 | 33.11 | 54.47 | `33.95 ± 9.96%` | 0.0 | 0.1386 |
| **Kathbath Unseen (Clean)** | `ada-tamil-asr-bench` (`CC BY 4.0`) | 50 | 338.22 | **3.66** | **26.13** | `3.66 ± 0.87%` | 0.0 | 0.2217 |
| **Kathbath Unseen (8 kHz Phone)** | `ada-tamil-asr-bench` (`CC BY 4.0`) | 50 | 338.22 | **4.53** | **28.83** | `4.57 ± 0.99%` | 0.0 | 0.2191 |
| **Kathbath Unseen (10 dB Noise)** | `ada-tamil-asr-bench` (`CC BY 4.0`) | 50 | 338.22 | **5.36** | **29.55** | `5.34 ± 1.20%` | 0.0 | 0.2206 |
| **IISc-MILE Unseen (Clean)** | `ada-tamil-asr-bench` (`CC BY 2.0`) | 50 | 518.57 | **4.02** | **20.47** | `4.35 ± 2.95%` | 0.0 | 0.1495 |
| **FLEURS Stratified 50 (Clean Baseline)** | Independent | 50 | 582.48 | **12.77** | **33.63** | `14.24 ± 6.51%` | 0.0 | 0.1742 |
| ↳ *Derived Telephony (300–3400 Hz, 8 kHz μ-law)* | Synthetic derived from FLEURS | 50 | 582.48 | **19.71** | **45.52** | `21.94 ± 8.51%` | 0.0 | 0.1804 |
| ↳ *Derived Background Noise (10 dB SNR)* | Synthetic derived from FLEURS | 50 | 582.48 | **18.33** | **46.29** | `20.04 ± 6.37%` | 0.0 | 0.1833 |

*\*Note: `38` FLEURS `ta_in` clips (mostly female and classified in the lowest `char_rate` quartile) contain 2–3 spoken takes in the `.wav` audio for a single-take TSV transcript, inflating raw FLEURS Female (`18.31%`) and Slow Speech (`33.11%`) CER.*

### 11.2 Numeric Expressions, Currency/Percentages, Proper Nouns & Code-Switching (Reported Separately)

| Slice | Sample Count | Raw Exact Metric | Spoken / Normal Form Metric | Observed Behaviour |
|---|---:|---|---|---|
| **FLEURS Digit Clips** | `127` clips (`199` digit tokens) | **`0.0%` (`0/199`)** exact digits; **`27.53%` CER** / `49.57%` WER | **`18.19%` CER** / `45.42%` WER *(Tamil integer-to-words rule)* | Digits always spelled as Tamil words (`36` → `முப்பத்தி ஆறு`, `10,000` → `பத்தாயிரம்`). |
| **FLEURS Currency / `%` Slice** | `5` clips *(low-n)* | **`66.70%` CER** / `87.39%` WER | N/A | Small sample (`n=5`, skewed by 1 multi-take clip); `$5/$100` → `ஐந்து டாலர் / நூறு டாலர்`, `330,000` → `மூன்று இலட்சத்தி முப்பது ஆயிரம்`. |
| **FLEURS Latin-Containing Clips** | `51` clips (`84` Latin tokens) | **`0.0%` (`0/84`)** Latin preserved; **`21.86%` CER** / `46.22%` WER | N/A | Acronyms/names phonetically Tamilized (`USOC's` → `யூஎஸ் யோசிஸ்`, `FBI` → `எஃபிஐ`, `M16` → `டெம் பதினாறு`). |
| **Indian-English (`en_svarah` forced `ta`)** | `15` clips (`71.25s`) | **`96.96%` CER** / `100.65%` WER | N/A | Pure phonetic Tamil transliteration (`"what time is it in dubai"` → `"ஓட்டாய்ம் இதுடின் துபாய்"`). |
| **Synthetic Tamil + English Switch** | `15` clips (`300.42s`) | **`44.35%` CER** / `57.04%` WER | N/A | Trailing English clause frequently **dropped completely** or transliterated into Tamil script. |
| **Non-Speech Hallucination (`nonspeech`)** | `32` clips | **`0.0%` (`0/32`)** w/ VAD ON | **`100.0%` (`32/32`)** w/ VAD OFF | Silero VAD completely prevents silence/noise hallucinations. |

---

## 12. Long-Form VAD Evaluation

Evaluated on real concatenated FLEURS Tamil audio (preserving chronological timestamps, `beam_size=5`):

1. **Initial 74.46s (`5` clips, `1.2s` gaps) & 180.12s (`10` clips, included multi-take outlier):**
   - On `74.46s`: `batched_vad_chunk15` achieved **`4.52%` CER** (`14.15%` WER, `6` chronological segments, matching short-clip `4.62%` CER), vs `batched_vad_chunk30` **`31.14%` CER**, `WhisperModel`+VAD-15s **`41.62%` CER** (concatenated back into 30s windows), and `WhisperModel` no-VAD **`50.15%` CER**.
2. **Clean Single-Take 3-Minute Tests (`long_180s_clean_gap1200ms`, `183.42s`, `18` utterances; `long_180s_clean_gap2200ms`, `186.92s`, `17` utterances):**

| Configuration | `1.2s` Gaps CER (%) | `1.2s` Gaps WER (%) | `1.2s` Words (Ref 211) | `2.2s` Gaps CER (%) | `2.2s` Gaps WER (%) | `2.2s` Words (Ref 194) | RTF |
|---|---:|---:|---:|---:|---:|---:|---:|
| **Short-clip Concat Baseline** | 5.37 | 26.07 | 217 | 5.69 | 27.32 | 201 | — |
| **`BatchedInferencePipeline` (`chunk_length=15`, default `min_silence=2000ms`)** | **12.63** | 28.91 | 196 *(dropped ~15w)* | **7.77** | **24.74** | 196 | 0.127–0.136 |
| **`BatchedInferencePipeline` (`chunk_length=15`, `min_silence_duration_ms=500`)** | **8.70** | **23.70** | 203 | **8.25** | 26.29 | 195 | 0.135 |
| **`BatchedInferencePipeline` (`chunk_length=30`)** | 36.80 | 50.24 | 142 *(dropped ~33%)* | 34.65 | 47.42 | 136 *(dropped ~30%)* | 0.099–0.103 |
| **`WhisperModel.transcribe` (`vad_filter=False`, 30s)** | 44.36 | 50.71 | 127 *(dropped ~40%)* | 53.06 | 63.40 | 96 *(dropped ~50%)* | 0.313–0.576 |

- **Key VAD Finding:** Every `BatchedInferencePipeline` run preserved chronological order and produced zero boundary repetition loops (`direct_novad_30s` produced repetition loops on `180.12s`). However, Silero VAD's default `min_silence_duration_ms=2000` merges speech separated by `<2.0s` pauses until the `15s` hard limit forces an aggressive mid-utterance split—causing `~15` dropped words (`12.63%` CER) on `1.2s` pauses. Lowering `min_silence_duration_ms=500` resolved the merge and reduced CER to **`8.70%`**.

---

## 13. CPU and Memory Benchmarks

Measured in isolated offline subprocesses (`scripts\bench_worker.py`, `5` warm repetitions, `Intel Core i5-10400F @ 2.90GHz`, `12` logical CPUs, `31.90 GiB` RAM, Windows 26H2):

| Metric | `cpu_threads=4` | `cpu_threads=0` *(defaults to 4 threads)* |
|---|---|---|
| **Import Duration (`faster_whisper`)** | `0.4638s` *(warm OS cache; `3.04s` cold)* | `0.4465s` |
| **Model Init (`WhisperModel` `int8`)** | `0.2679s` | `0.2796s` |
| **Cold 1st Transcription (`74.46s` audio)** | `11.8836s` (`RTF 0.1596`, `31.6%` sys CPU) | `11.9967s` (`RTF 0.1611`, `31.6%` sys CPU) |
| **Warm `74.46s` Median (Range, 5 reps)** | **`11.5401s`** (`11.484–12.821s`), **RTF `0.1550`** (`0.1542–0.1722`) | **`11.5007s`** (`11.404–12.489s`), **RTF `0.1545`** (`0.1531–0.1677`) |
| **Warm `7.80s` Short Clip Median (Range, 5 reps)** | **`1.5752s`** (`1.550–1.613s`), **RTF `0.2020`** (`0.1987–0.2067`) | **`1.5493s`** (`1.512–1.836s`), **RTF `0.1986`** (`0.1938–0.2353`) |
| **CPU Utilization (Median % of 12 logical)** | `32.9%` (`~3.95` cores) | `32.9%` (`~3.95` cores) |
| **Steady Working Set (Post-inference)** | `223.0–239.9 MB` | `221.5–223.0 MB` |
| **Peak Working Set** | **`768.83 MB`** | **`766.75 MB`** |
| **Peak Private Bytes / Peak Pagefile** | **`1,553.38 MB` (`1.52 GiB`)** / `2,035.50 MB` | **`1,554.09 MB` (`1.52 GiB`)** / `2,032.16 MB` |

---

## 14. Negative and Failure Test Results

All `19` negative/boundary checks (`results\runtime_security_negative_v2.json`) ran offline using scratch copies (verified `model\` untouched):

| Test Case | Outcome | Observed Result / Exception |
|---|---|---|
| Missing `model.bin` | Fail-closed (`RuntimeError`) | `Unable to open file 'model.bin' in model '...'` |
| Corrupted `model.bin` (header flipped) | Fail-closed (`RuntimeError`) | `Unsupported model binary version... binary version v4294967289` |
| Empty model directory | Fail-closed (`RuntimeError`) | `Unable to open file 'model.bin' in model '...'` |
| Non-existent model dir (`local_files_only=True`) | Fail-closed (`ValueError`) | Treated Windows backslash path as invalid Whisper size name |
| Missing `silero_vad_v6.onnx` | Fail-closed (`NoSuchFile`) | `[ONNXRuntimeError] : 3 : NO_SUCHFILE : Load model ... failed` |
| Empty audio (`0` bytes) / Invalid garbage bytes | Fail-closed (`InvalidDataError`) | `[Errno 1094995529] Invalid data found when processing input` |
| Empty WAV (`44`-byte header, `0` samples) | Clean return | Returned `duration=0.0`, `text=""` without crash |
| Unsupported / non-16k rates (`8k`, `44.1k` stereo, `11.025k`) | Clean resample via PyAV | Decoded and transcribed (`2.0s`, `""` on 440 Hz tone) |
| Malformed `0 Hz` WAV header | Fail-closed (`InvalidDataError`) | `[Errno 1094995529] Invalid data found when processing input` |
| `10s` Digital Silence (`VAD ON` vs `VAD OFF`) | Safe ON / Hallucinates OFF | `""` (`dur_vad=0.0`) with VAD ON; `"இன்னும் திருமணத்தையும் கூறுகிறார்"` with VAD OFF |
| `10s` Synthetic Noise/Hum (`VAD ON` vs `VAD OFF`) | Safe ON / Hallucinates OFF | `""` (`dur_vad=0.0`) with VAD ON; `"இன்னும் விரும்புகிறார்கள்"` with VAD OFF |
| Invalid `compute_type="bfloat16"` / `device="mps"` | Fail-closed (`ValueError`) | Clear unsupported backend/device error |
| Interrupted inference (`gen.close()` after 1st segment) | Clean stop | Generator closed cleanly without crash or resource leak |

---

## 15. Known Limitations (Step 4D.3 Open Items Resolved)

1. **No punctuation generation:** Confirmed (`0%` punctuation across all 591 FLEURS and 100 OpenSLR 65 outputs).
2. **Numbers converted to spoken Tamil words:** Confirmed (`0/199` exact digits on FLEURS).
3. **Tamil-English code-switching on 74M:** Confirmed unsupported (`0/84` Latin tokens preserved; `96.96%` CER on `en_svarah`; `44.35%` CER on Tamil+English switch with dropped English segments).
4. **Long audio `<=15s` VAD chunking:** Confirmed mandatory, **plus** default `min_silence_duration_ms=2000` causes word drops (`12.63%` CER) on `1.2s` natural pauses unless tuned (e.g. `500 ms` → `8.70%` CER).
5. **Missing PEP 740 provenance:** Confirmed on `10/24` wheels (`ctranslate2`, `faster-whisper`, `onnxruntime`, `av==18.1.1`, etc.); `av==19.1.0` fixes `av`.
6. **Silero VAD offline asset loading:** Verified local `silero_vad_v6.onnx` (`1,245,151` B) loads offline via `CPUExecutionProvider` with zero network traffic.
7. **Published RAM & RTF claims:** Local i5-10400F measured `0.155–0.202` median RTF (vs `0.13` claim) and `768.8 MB` Peak Working Set / `1,553.4 MB` Peak Private Bytes (vs `~256 MB` steady working set claim).

---

## 16. Security Findings

- **No remote code / pickle / PyTorch / outbound network:** `0` `trust_remote_code`, `0` `pickle` calls, `0` `socket.connect` attempts, `0` PyTorch dependencies.
- **Unconditional `cudnn64_9.dll` load in `ctranslate2==4.9.4`:** Wheel bundles `cudnn64_9.dll` (`266,288` B) and `ctranslate2/__init__.py` calls `ctypes.CDLL` on all `*.dll` files in its directory at import, even for CPU inference (no `nvcuda.dll` or CUDA runtime loaded).
- **Host VC++ Dependency:** `ctranslate2.dll`, `onnxruntime_pybind11_state.pyd`, and NumPy rely on `MSVCP140.dll` / `MSVCP140_1.dll` from `C:\WINDOWS\SYSTEM32`; production preflight must verify VC++ 2015–2022 x64 Redistributable presence.
- **Sanitized Logging:** Captured in `logs\sanitized-runtime-logs.txt` with user paths redacted (`<USERPROFILE>`); no secrets or personal data exposed in runtime errors.

---

## 17. Reproducibility Instructions

All manifests and scripts remain in `%TEMP%\flex-pm-step-4d4-ada-tamil\`:
1. Verify wheel hashes (`manifests\wheel-hashes.sha256`) and install offline into an isolated Python 3.12 x64 venv via `pip install --require-hashes --only-binary=:all: --no-deps --no-index --find-links wheelhouse -r manifests\dependency-lock.txt` (prefer `av==19.1.0` for PEP 740).
2. Verify `model\` against `manifests\model-hashes.sha256` (`model.bin` SHA-256 `cc46f3279ae0d6ba5c64dadfcdbfdddfb50115f9e2ada0d290607bbb5e5c03b5`).
3. Verify datasets against `manifests\dataset-hashes.sha256` (`google/fleurs` `ta_in`, `OpenSLR 65`, `ada-tamil-asr-bench` subsets).
4. Execute with `HF_HUB_OFFLINE=1` using `BatchedInferencePipeline(WhisperModel(model_dir, device="cpu", compute_type="int8", local_files_only=True))` and `chunk_length=15, vad_filter=True, without_timestamps=True`.

---

## 18. Final Candidate Classification

**Classification:** **`ConditionalCandidate`**

`abishek-aiml/ada-stt-tamil-74m` passed model integrity, offline Silero VAD initialization, Windows x64 CPU execution, fail-closed negative testing, and clean monolingual read Tamil accuracy (`3.66%–5.41%` CER on OpenSLR 65 / Kathbath / MILE; `9.17%` CER on single-take FLEURS). Production adoption remains **conditional** on: (1) product acceptance of zero punctuation, spoken-Tamil numbers, and no English/Latin code-switching; (2) mandatory `BatchedInferencePipeline` with Silero VAD `chunk_length<=15` and tuned `min_silence_duration_ms`; (3) maintainer risk acceptance for missing PEP 740 attestations on `ctranslate2`/`faster-whisper`/`onnxruntime` (upgrading `av` to PEP-740-signed `19.1.0`); and (4) host VC++ x64 preflight and `~1.5 GiB` peak commit-memory budget.

---

## 19. Explicit Production Non-Modification Confirmation

Explicitly confirmed:
- **Zero production Rust, React, TypeScript, Cargo (`Cargo.toml` / `Cargo.lock`), `package.json`, Tauri configuration, IPC commands, STT engine definitions, dependency pins, UI, or readiness states were modified.**
- **Zero host Python packages or Flex-PM managed Python environments (`%LOCALAPPDATA%\com.independent.flexproductmanager\python_envs` / `stt_models`) were created or modified.**
- **Zero prior milestone reports were modified.**
- **Zero Windows registry, PATH, ACL, or firewall rules were modified.**
- The sole file created in `C:\Users\Admin\Downloads\flex-product-manager` is this report: [MILESTONE_6_STEP_4D_4_ADA_TAMIL_RUNTIME_VALIDATION_REPORT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4D_4_ADA_TAMIL_RUNTIME_VALIDATION_REPORT.md).

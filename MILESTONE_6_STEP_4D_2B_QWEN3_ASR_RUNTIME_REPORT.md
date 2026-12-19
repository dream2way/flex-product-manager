# MILESTONE 6 – STEP 4D.2B
# Qwen3-ASR Isolated Windows Runtime Validation Report

**Date:** 2026-12-18  
**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Target:** `qwen-asr==0.0.6` (Transformers backend only, CPU-only baseline, Windows x64 Python 3.12)  
**Production Impact:** Zero production code, configuration, dependency specification, UI, IPC, readiness state, host Python, or model weight changes performed.  

---

## 1. Executive Summary

An isolated, offline-verified Windows x64 Python 3.12.10 validation of `qwen-asr==0.0.6` and `torch==2.8.0+cpu` was conducted inside the disposable scratch environment `C:\Users\Admin\.gemini\antigravity-cli\brain\9e1cd902-4913-4b72-b685-db4a23271e7e\scratch\qwen_4d2b_test\venv`.

### Verification Classification Summary

| Area | Status | Summary |
|---|---|---|
| Python 3.12.10 AMD64 isolated venv creation | **Verified** | Clean `venv` created outside production & host site-packages (`MSC v.1943 64 bit (AMD64)`). |
| Complete dependency resolution (`--only-binary=:all:`) | **Verified** | Resolved 94 wheels with 0 sdists and 0 missing SHA-256 digests (`gradio==6.17.3`, `transformers==4.57.6`, `torch==2.8.0+cpu`). |
| Offline wheelhouse install (`--require-hashes --only-binary=:all: --no-index`) & `pip check` | **Verified** | 94/94 wheels SHA-256 verified and installed offline (`rc=0`); `pip check` reported `No broken requirements found.` (`rc=0`). |
| Negative policy enforcement (`sox==1.5.0` sdist & `gradio==6.34.0` conflict) | **Verified** | Both rejected cleanly with `rc=1` under `--only-binary=:all:` / resolver rules. |
| PyTorch `2.8.0+cpu` CPU-only execution & zero CUDA packages | **Verified** | `torch.cuda.is_available() == False`, `torch.version.cuda is None`, 256×256 `matmul` + `softmax` passed offline (`185.56 MB` WS / `577.09 MB` private). |
| Headless API import (`qwen_asr`, `Qwen3ASRModel`, `transformers`, `accelerate`, `librosa`, `soundfile`, `av`, `nagisa`, `soynlp`) | **Verified** | Imported cleanly offline without starting `gradio`/`flask`/`vllm` or writing any files into `HF_HOME`. |
| `sox==1.4.1` import hygiene on Windows | **Partially verified** | Module imported (`1.4.1`), but spawns external CLI check on import printing `'sox' is not recognized... SoX could not be found!` to stderr/console because `sox.exe` is absent. |
| `qwen-omni-utils==0.0.9` import | **Failed** | `ModuleNotFoundError: No module named 'audioread'` because `librosa==1.0.1` dropped `audioread` and `qwen-omni-utils==0.0.9` omits it from `Requires-Dist` despite top-level `import audioread`. (`qwen_asr` headless ASR does not import `qwen_omni_utils`.) |
| `DyNet38==2.2` / `nagisa==0.2.11` Windows ASCII path behavior | **Verified** | Imports and tags text reliably when model paths and save/load targets are pure ASCII (`226.22 MB` WS). |
| `DyNet38==2.2` / `nagisa==0.2.11` non-ASCII file path behavior | **Failed** | `_dynet.ParameterCollection.populate(...)` throws `RuntimeError` when reading model files from a non-ASCII directory, and `_dynet.ParameterCollection.save(...)` aborts the process with `0xC0000409` (`-1073740791` / `3221226505`) when saving to a non-ASCII path. |
| Tamil transcription / forced alignment suitability | **Failed (Unsupported)** | Confirmed in both `Qwen/Qwen3-ASR-0.6B` / `Qwen/Qwen3-ForcedAligner-0.6B` model cards and `qwen_asr.inference.utils.SUPPORTED_LANGUAGES` (30 languages: Hindi present, **Tamil absent**). |
| Actual CPU ASR audio transcription inference (with weights) | **Not tested** | Strictly excluded by Step 4D.2B boundary (no multi-GB model weight downloads permitted). |
| Production readiness for `qwen3-asr` | **Blocked** | Blocked on (1) unverified upstream `sox`/`librosa`/`gradio`/`qwen-omni-utils` pin closure in production Rust specs, (2) missing PEP 740 provenance on 44/91 PyPI wheels (including `qwen-asr`, `transformers`, `nagisa`, `dyNET38`), (3) DyNet non-ASCII path crash risk under localized `%LOCALAPPDATA%` usernames, and (4) lack of Step 4D.3 real CPU inference benchmarks with `Qwen3-ASR-0.6B`. |

---

## 2. Python Environment and Architecture

All tests ran inside an isolated virtual environment created from the host Python 3.12 x64 interpreter, while keeping host `site-packages` untouched:

- **Disposable venv Python:** `C:\Users\Admin\.gemini\antigravity-cli\brain\9e1cd902-4913-4b72-b685-db4a23271e7e\scratch\qwen_4d2b_test\venv\Scripts\python.exe`
- **`sys.version`:** `3.12.10 (tags/v3.12.10:0cc8128, Apr  8 2025, 12:21:36) [MSC v.1943 64 bit (AMD64)]`
- **`platform.machine()`:** `AMD64`
- **Pointer width:** `64`-bit
- **System MSVC Runtime (`C:\Windows\System32`):**
  - `vcruntime140.dll`: `14.52.37029.0`
  - `vcruntime140_1.dll`: `14.52.37029.0`
  - `msvcp140.dll`: `14.52.37029.0`
- **Host Python isolation check (`C:\Users\Admin\AppData\Local\Programs\Python\Python312\python.exe -m pip list`):** Remained unchanged at the 13 baseline packages (`flatbuffers==26.12.11`, `networkx==3.7`, `numpy==2.5.5`, `onnxruntime==1.32.0`, `packaging==26.4`, `pip==25.0.1`, `protobuf==7.37.0`, `psutil==7.2.2`, `pymupdf==2.2`, `pymupdf_layout==2.2`, `pymupdf4llm==2.2`, `PyYAML==6.0.4`, `tabulate==0.10.0`).
- **Scratch vs. `C:\FPM_Test\` note:** Because terminal sandbox rules restrict workspace/brain writes outside the repo and scratch tree, ASCII and non-ASCII path tests (`ascii_test` and `non_ascii_тест_日本語`) were executed inside `scratch\qwen_4d2b_test\` rather than creating directories under `C:\FPM_Test\`.

---

## 3. Exact Dependency Lock & Upstream Import Graph

### 3.1 `qwen-asr==0.0.6` Metadata (`Requires-Dist`) vs. Actual Headless Imports

Inspected installed files under `venv\Lib\site-packages\qwen_asr\` and `QwenLM/Qwen3-ASR` (`pyproject.toml`, `__init__.py`, `inference/qwen3_asr.py`, `inference/qwen3_forced_aligner.py`, `inference/utils.py`, `cli/demo.py`, `cli/demo_streaming.py`, `cli/serve.py`):

Declared `Requires-Dist` in `qwen_asr-0.0.6`:
`transformers==4.57.6`, `nagisa==0.2.11`, `soynlp==0.0.493`, `accelerate==1.12.0`, `qwen-omni-utils`, `librosa`, `soundfile`, `sox`, `gradio`, `flask`, `pytz`, and extra `vllm==0.14.0; extra == "vllm"`.

Actual static & runtime import graph:
1. **`qwen_asr/__init__.py` (eager top-level):** Imports `Qwen3ASRModel` (`inference/qwen3_asr.py`), `Qwen3ForcedAligner` (`inference/qwen3_forced_aligner.py`), and `parse_asr_output` (`inference/utils.py`).
2. **`nagisa==0.2.11` (`-> DyNet38==2.2`) is imported eagerly on every `import qwen_asr`:** `qwen3_asr.py` imports `Qwen3ForcedAligner` at module level (line 32), and `qwen3_forced_aligner.py` imports `nagisa` at module level (line 21). Therefore, a headless ASR-only import of `qwen_asr` or `Qwen3ASRModel` **cannot bypass `nagisa` / `DyNet38`** without patching upstream source.
3. **`soynlp==0.0.493` is lazy at method level:** Imported inside a `Qwen3ForcedAligner` method (`qwen3_forced_aligner.py:243`, `from soynlp.tokenizer import LTokenizer`), though `__init__` loads `assets/korean_dict_jieba.dict`.
4. **`librosa` & `soundfile` are eager:** Imported at top-level of `inference/utils.py` (`import librosa`, `import soundfile as sf`). Note: with `Requires-Python: >=3.9` on `qwen-asr==0.0.6`, PyPI's `librosa==1.0.1` (`Requires-Python: >=3.12`) resolved cleanly on Python 3.12.
5. **`gradio` & `flask` are CLI-only:** Imported exclusively in `cli/demo.py:27` (`import gradio as gr`) and `cli/demo_streaming.py:34` (`from flask import Flask, Response, jsonify, request`), never during headless `qwen_asr` / `Qwen3ASRModel` import.
6. **`sox`, `pytz`, `qwen-omni-utils`:** Zero imports anywhere in headless `qwen_asr` core modules (`__init__.py`, `inference/*`, `core/transformers_backend/*`, `cli/demo.py`, `cli/demo_streaming.py`, `cli/serve.py`). `vllm` is imported lazily only when instantiating `backend='vllm'` or calling `qwen-asr-serve`.

### 3.2 Exact Resolution & Offline Install Commands and Exit Codes

1. **Resolution dry-run (`pip 25.0.1` with `--only-binary=:all:` and PyTorch CPU index):**
   - Command (`dryrun1`): `pip install --dry-run --ignore-installed --only-binary=:all: --report dryrun_unpinned.json --extra-index-url https://download.pytorch.org/whl/cpu qwen-asr==0.0.6 torch==2.8.0+cpu`
   - Exit code: `0` (resolved **94 packages**; **0** non-wheel artifacts; **0** missing SHA-256 digests).
   - Comparison run (`dryrun2` with `gradio==5.50.0` explicitly pinned): resolved **97 packages** (`gradio==5.50.0`, `gradio_client==1.14.0`, plus `aiofiles`, `ffmpy`, `ruff`, `websockets`, without `hf-gradio`). Unpinned resolution selected `gradio==6.17.3` (`94` packages, avoiding `ruff`/`ffmpy`), so the `94`-package resolution was locked in `qwen_4d2b_lock.txt`.

2. **Wheelhouse SHA-256 population & filename normalization note:**
   - All 94 `.whl` files were downloaded from their exact resolved URLs and verified byte-for-byte against their JSON `sha256` digests (`Wheelhouse verified: 94/94`, exit code `0`).
   - Initially, offline `pip install` failed (`INSTALL_RC=1`, `Could not find a version that satisfies the requirement torch==2.8.0+cpu`) because the R2 URL basename `torch-2.8.0%2Bcpu-cp312-cp312-win_amd64.whl` retained URL-encoded `%2B`. Renaming the cached file to `torch-2.8.0+cpu-cp312-cp312-win_amd64.whl` (keeping the identical verified SHA-256 `2be20b2c05a0cce10430cc25f32b689259640d273232b2de357c35729132256d`) resolved `pip --find-links` filename parsing. Production Rust download code must decode `+` cleanly in local wheelhouse filenames.

3. **Offline locked install & dependency integrity verification (inside sandbox, no `--no-deps`):**
   - Command:
     ```powershell
     venv\Scripts\python.exe -m pip install --require-hashes --only-binary=:all: --no-index --find-links scratch\qwen_4d2b_test\wheelhouse -r scratch\qwen_4d2b_test\qwen_4d2b_lock.txt
     ```
   - Exit code (`INSTALL_RC`): `0`
   - Verification command: `venv\Scripts\python.exe -m pip check`
   - Output: `No broken requirements found.` (`PIP_CHECK_RC=0`)

4. **Negative policy rejection tests:**
   - `pip install --dry-run --only-binary=:all: sox==1.5.0` → Exit code `1`:
     `ERROR: Could not find a version that satisfies the requirement sox==1.5.0 (from versions: 1.1.2, ..., 1.4.1)` (`sox==1.5.0` is sdist-only with no wheel; `--only-binary=:all:` falls back to `sox==1.4.1`).
   - `pip install --dry-run --only-binary=:all: gradio==6.34.0 transformers==4.57.6` → Exit code `1`:
     `gradio 6.34.0 depends on huggingface-hub<3.0 and >=1.16.0` / `transformers 4.57.6 depends on huggingface-hub<1.0 and >=0.34.0` / `ERROR: ResolutionImpossible`.

### 3.3 Exact 94-Package Lock (`qwen_4d2b_lock.txt`)

`qwen_4d2b_lock.txt` pins all 94 packages with `--hash=sha256:<digest>` corresponding 1:1 to Section 4 below (`accelerate==1.12.0` through `Werkzeug==3.1.9`).

---

## 4. Wheel Availability, SHA-256, and PEP 740 Provenance Table (All 94 Resolved Packages)

Summary counts across the 94 resolved packages:
- **Total packages:** `94` (`26` Windows x64 `win_amd64` native/platform wheels + `68` pure-Python `-none-any.whl`; `0` source distributions; `0` CUDA/vision/audio-torch wheels)
- **PEP 740 Attestation Check (`https://pypi.org/integrity/<name>/<ver>/<filename>/provenance`):**
  - **Present (1 bundle):** `47` packages
  - **Missing (HTTP 404):** `44` packages (notably including `qwen-asr`, `transformers`, `accelerate`, `huggingface_hub`, `tokenizers`, `safetensors`, `nagisa`, `dyNET38`, `soynlp`, `qwen-omni-utils`, `soundfile`, `sox`)
  - **N/A (pulled from external PyTorch CPU index):** `3` packages (`torch`, `colorama`, `jinja2` — see Section 13)

| Package | Version | Role | Requires-Python | Wheel Filename | SHA-256 | PEP 740 Provenance | License |
|---|---|---|---|---|---|---|---|
| accelerate | 1.12.0 | Direct (`qwen-asr`) | `>=3.10.0` | `accelerate-1.12.0-py3-none-any.whl` | `3e2091cd341423207e2f084a6654b1efcd250dc326f2a37d6dde446e07cabb11` | Missing (404) | Apache |
| annotated-doc | 0.0.7 | Transitive | `>=3.11` | `annotated_doc-0.0.7-py3-none-any.whl` | `6bc31bbbec6dfaaedc1676dbc11dbda96fe22a2b5c400e9ebad113fec44a9dc6` | Missing (404) | MIT |
| annotated-types | 0.8.0 | Transitive | `>=3.10` | `annotated_types-0.8.0-py3-none-any.whl` | `f072f4d804ea359e4eaf198b1af7a8b0943881a87f31bb764f8bf219bb9419e0` | Missing (404) | MIT |
| anyio | 4.16.0 | Transitive | `>=3.10` | `anyio-4.16.0-py3-none-any.whl` | `c66ae634e0b8228396b801741beb3294326d4b6102f7bba4041c0dfb58c29026` | Present (1 bundle(s)) (GitHub: agronholm/anyio) | MIT |
| av | 19.1.0 | Transitive | `>=3.12` | `av-19.1.0-cp312-abi3-win_amd64.whl` | `08f65c244f6101d295d0562d7fccec842322c6835559054408d5a07a47b85bd7` | Present (1 bundle(s)) (GitHub: PyAV-Org/PyAV) | BSD-3-Clause |
| blinker | 1.9.0 | Transitive | `>=3.9` | `blinker-1.9.0-py3-none-any.whl` | `ba0efaa9080b619ff2f3459d1d500c57bddea4a6b424b60a91141db6fd2f08bc` | Present (1 bundle(s)) (GitHub: pallets-eco/blinker) | Unspecified |
| brotli | 1.2.1 | Transitive | `None` | `brotli-1.2.1-cp312-cp312-win_amd64.whl` | `f5342b8256476554b4045db8b7bf4dc4044d0405485f220f0cd80764bc0d7faf` | Missing (404) | MIT |
| certifi | 2026.11.20 | Transitive | `>=3.7` | `certifi-2026.11.20-py3-none-any.whl` | `7422df25243767b9877031a2248cb14d09ddac9beee846f4cef3d5c9191d488f` | Present (1 bundle(s)) (GitHub: certifi/python-certifi) | MPL-2.0 |
| cffi | 2.1.1 | Transitive | `>=3.10` | `cffi-2.1.1-cp312-cp312-win_amd64.whl` | `f53e442b08449d42821fa4a4fba000095af9f62742a500f978a9f557ec44339a` | Missing (404) | MIT-0 |
| charset-normalizer | 3.5.3 | Transitive | `>=3.7` | `charset_normalizer-3.5.3-cp312-cp312-win_amd64.whl` | `40b2ba91f0851aa864994b3c7022e4d96d09026717e6a72e44410d6fb3a74a13` | Present (1 bundle(s)) (GitHub: jawah/charset_normalizer) | MIT |
| click | 8.5.1 | Transitive | `>=3.10` | `click-8.5.1-py3-none-any.whl` | `8bb5376d2006950386f8c6427613334a2acadc5f559cb80e638d00b4df957e37` | Present (1 bundle(s)) (GitHub: pallets/click) | BSD-3-Clause |
| cloudpickle | 3.1.3 | Transitive | `>=3.8` | `cloudpickle-3.1.3-py3-none-any.whl` | `1654f4f18e416447210a63c5c25a135d65a292156aa5fa519dfa4baf7726dddb` | Present (1 bundle(s)) (GitHub: cloudpipe/cloudpickle) | BSD-3-Clause |
| colorama | 0.4.6 | Transitive | `!=3.0.*,!=3.1.*,!=3.2.*,!=3.3.*,!=3.4.*,!=3.5.*,!=3.6.*,>=2.7` | `colorama-0.4.6-py2.py3-none-any.whl` | `4f1d9991f5acc0ca119f9d443620b77f9d6b33703e51011c16baf57afb285fc6` | N/A (external PyTorch CPU wheel index) | Unspecified |
| Cython | 3.3.2 | Transitive | `>=3.9` | `cython-3.3.2-cp312-cp312-win_amd64.whl` | `1fdb32187141db8bdbe172636d4892187b9115ccba425a39cf1fa5d9575ac86e` | Missing (404) | Apache-2.0 |
| decorator | 5.3.2 | Transitive | `>=3.8` | `decorator-5.3.2-py3-none-any.whl` | `d3fb2a434ac31e231d14175ecbda823d83f26b7e45270cd7cd4d0350264b79e2` | Missing (404) | BSD-2-Clause |
| dyNET38 | 2.2 | Transitive | `None` | `dynet38-2.2-cp312-cp312-win_amd64.whl` | `fd9967ed3ec071cc4c0c084d758ab44dac34cb37beb625ea9fcf2221c2085975` | Missing (404) | Apache 2.0 |
| fastapi | 0.168.3 | Transitive | `>=3.11` | `fastapi-0.168.3-py3-none-any.whl` | `8e53f25ff06f116f30b2478938bce798b8456b2c0ae0d3ef91939ae423226fcb` | Missing (404) | MIT |
| filelock | 4.6.2 | Transitive | `>=3.11` | `filelock-4.6.2-py3-none-any.whl` | `115d34506566898db8d5ff1e2a09a7a5714442ba3e85c9865bd8fa77d7ce3a05` | Present (1 bundle(s)) (GitHub: tox-dev/filelock) | MIT |
| Flask | 3.1.3 | Direct (`qwen-asr`) | `>=3.9` | `flask-3.1.3-py3-none-any.whl` | `f4bcbefc124291925f1a26446da31a5178f9483862233b23c0c96a20701f670c` | Present (1 bundle(s)) (GitHub: pallets/flask) | BSD-3-Clause |
| fsspec | 2026.9.0 | Transitive | `>=3.10` | `fsspec-2026.9.0-py3-none-any.whl` | `8dd6e646e99ea382bd85f97a45e6b526a442d79423a7dc673f1e2756d05fcb5f` | Missing (404) | BSD-3-Clause |
| gradio | 6.17.3 | Direct (`qwen-asr`) | `>=3.10` | `gradio-6.17.3-py3-none-any.whl` | `7e52c65bfbb7bd75ac1c28cb38f93b01e5f6a2ff013224e6213533451bfee517` | Present (1 bundle(s)) (GitHub: gradio-app/gradio) | Apache-2.0 |
| gradio_client | 2.5.0 | Transitive | `>=3.10` | `gradio_client-2.5.0-py3-none-any.whl` | `d43e2179c29076292a76485ad7ed2e6eaa19d14ac58283bd7f5beabfe4ca958c` | Present (1 bundle(s)) (GitHub: gradio-app/gradio) | Apache-2.0 |
| groovy | 0.1.2 | Transitive | `>3.9` | `groovy-0.1.2-py3-none-any.whl` | `7f7975bab18c729a257a8b1ae9dcd70b7cafb1720481beae47719af57c35fa64` | Missing (404) | Unspecified |
| h11 | 0.16.0 | Transitive | `>=3.8` | `h11-0.16.0-py3-none-any.whl` | `63cf8bbe7522de3bf65932fda1d9c2772064ffb3dae62d55932da54b31cb6c86` | Missing (404) | MIT |
| hf-gradio | 0.4.1 | Transitive | `>=3.10` | `hf_gradio-0.4.1-py3-none-any.whl` | `76b8cb8be6abe62d74c1ad2d35b42f0629db89aa9e1a8d033cecfe7c856eeab3` | Missing (404) | MIT |
| httpcore | 1.0.9 | Transitive | `>=3.8` | `httpcore-1.0.9-py3-none-any.whl` | `2d400746a40668fc9dec9810239072b40b4484b640a8c38fd54a024c7a1bf55` | Missing (404) | BSD-3-Clause |
| httpx | 0.29.0 | Transitive | `>=3.10` | `httpx-0.29.0-py3-none-any.whl` | `6734dcf742ced6e8018e45d3f9f7728975b6b3e1085a24f3e2c056069d858bd1` | Missing (404) | BSD-3-Clause |
| huggingface_hub | 0.36.2 | Transitive | `>=3.8.0` | `huggingface_hub-0.36.2-py3-none-any.whl` | `48f0c8eac16145dfce371e9d2d7772854a4f591bcb56c9cf548accf531d54270` | Missing (404) | Apache |
| idna | 3.22 | Transitive | `>=3.10` | `idna-3.22-py3-none-any.whl` | `31a31af1332d71003834bba75d6ace36b5c68932a27e803d745d3fb0e78988e4` | Present (1 bundle(s)) (GitHub: kjd/idna) | BSD-3-Clause |
| itsdangerous | 2.2.0 | Transitive | `>=3.8` | `itsdangerous-2.2.0-py3-none-any.whl` | `c6242fc49e35958c8b15141343aa660db5fc54d4f13a1db01a3f5891b98700ef` | Missing (404) | Unspecified |
| Jinja2 | 3.1.6 | Transitive | `>=3.7` | `jinja2-3.1.6-py3-none-any.whl` | `85ece4451f492d0c13c5dd7c13a64681a86afae63a5f347908daf103ce6d2f67` | N/A (external PyTorch CPU wheel index) | Unspecified |
| joblib | 1.6.0 | Transitive | `>=3.10` | `joblib-1.6.0-py3-none-any.whl` | `3dbbf9f6e4b592a2357b854608e980fe6390d131d7a82f011a377ef2ebef7aba` | Present (1 bundle(s)) (GitHub: joblib/joblib) | BSD-3-Clause |
| lazy-loader | 0.6 | Transitive | `>=3.9` | `lazy_loader-0.6-py3-none-any.whl` | `77253be3391b06124a0e16105bd663b6c54470af1a9ca8e1cf026f38d58ed056` | Present (1 bundle(s)) (GitHub: scientific-python/lazy-loader) | BSD-3-Clause |
| librosa | 1.0.1 | Direct (`qwen-asr`) | `>=3.12` | `librosa-1.0.1-py3-none-any.whl` | `bc26f947ca08307c5ff116b219560372aa340213d7f3cc2cf1f3f02b4e251147` | Present (1 bundle(s)) (GitHub: librosa/librosa) | ISC |
| llvmlite | 0.50.0 | Transitive | `>=3.10` | `llvmlite-0.50.0-cp312-cp312-win_amd64.whl` | `c20595cc3a76e3c85140fdafbf9246c732ddf8e0e646ba2f4e4881f87567300d` | Present (1 bundle(s)) (GitHub: numba/llvmlite) | BSD-2-Clause AND Apache-2.0 WITH LLVM-exce... |
| markdown-it-py | 4.4.0 | Transitive | `>=3.10` | `markdown_it_py-4.4.0-py3-none-any.whl` | `54aabf22be5c222fb6267aa11bed4c616658c7cee1ba0dc9bd87a1e3258395ad` | Present (1 bundle(s)) (GitHub: executablebooks/markdown-it-py) | Unspecified |
| MarkupSafe | 3.0.4 | Transitive | `>=3.9` | `markupsafe-3.0.4-cp312-cp312-win_amd64.whl` | `11935df9bf455ed0c04eb87bcd720f02b1fe5e02128a9430f23aed6f93336fc7` | Present (1 bundle(s)) (GitHub: pallets/markupsafe) | BSD-3-Clause |
| mdurl | 0.1.2 | Transitive | `>=3.7` | `mdurl-0.1.2-py3-none-any.whl` | `84008a41e51615a49fc9966191ff91509e3c40b939176e643fd50a5c2196b8f8` | Missing (404) | Unspecified |
| mpmath | 1.3.0 | Transitive | `None` | `mpmath-1.3.0-py3-none-any.whl` | `a0b2b9fe80bbcd81a6647ff13108738cfb482d481d826cc0e02f5b35e5c88d2c` | Missing (404) | BSD |
| msgpack | 1.2.4 | Transitive | `>=3.10` | `msgpack-1.2.4-cp312-cp312-win_amd64.whl` | `6e38b123681df22373d545520f54bbeddc4706d9235a1161061f12bd6648497d` | Present (1 bundle(s)) (GitHub: msgpack/msgpack-python) | Apache-2.0 |
| nagisa | 0.2.11 | Direct (`qwen-asr`) | `None` | `nagisa-0.2.11-cp312-cp312-win_amd64.whl` | `6d68ee11ee6e82a37e54ad10885c120ac5e69446fe635d65327c4931b281d996` | Missing (404) | MIT License |
| narwhals | 2.31.0 | Transitive | `>=3.11` | `narwhals-2.31.0-py3-none-any.whl` | `0c24d825592f8dee23e9fc869d7a129456481f6e7708def3091d04f68efafde6` | Present (1 bundle(s)) (GitHub: narwhals-dev/narwhals) | MIT |
| networkx | 3.7 | Transitive | `!=3.14.1,>=3.12` | `networkx-3.7-py3-none-any.whl` | `e3fd2c13a7814cee3746340d8d7f8598a67f16a58bf47fb7f8793fab6efca1b0` | Present (1 bundle(s)) (GitHub: networkx/networkx) | BSD-3-Clause |
| numba | 0.68.1 | Transitive | `>=3.10` | `numba-0.68.1-cp312-cp312-win_amd64.whl` | `6d115039768cc2eb3cc99b32355ca507e1bbc653eca5492c83ab6399f218df27` | Present (1 bundle(s)) (GitHub: numba/numba) | BSD |
| numpy | 2.5.5 | Transitive | `>=3.12` | `numpy-2.5.5-cp312-cp312-win_amd64.whl` | `919eb420662b0b4ba34889df503f3d5329775b0c1d5f7e5f5af4fba8315b1e30` | Present (1 bundle(s)) (GitHub: numpy/numpy-release) | BSD-3-Clause AND 0BSD AND MIT AND Zlib AND... |
| opentelemetry-api | 1.46.2 | Transitive | `>=3.10` | `opentelemetry_api-1.46.2-py3-none-any.whl` | `fabde235081afc2c5a5203d5df75e15297720295c423a6258ac729b60d6ac15e` | Missing (404) | Apache-2.0 |
| orjson | 3.13.0 | Transitive | `>=3.10` | `orjson-3.13.0-cp312-cp312-win_amd64.whl` | `b571236d8393edcd3236e07423f762bfcf571f852aad667a3bce9e7b755e0790` | Present (1 bundle(s)) (GitHub: ijl/orjson) | MPL-2.0 AND (Apache-2.0 OR MIT) |
| packaging | 26.4 | Transitive | `>=3.10` | `packaging-26.4-py3-none-any.whl` | `81383611a09c1bc0b08b76e0fd5829d7c6824c65b27a6aee339da133f4233ea2` | Present (1 bundle(s)) (GitHub: pypa/packaging) | Apache-2.0 OR BSD-2-Clause |
| pandas | 3.1.2 | Transitive | `>=3.11` | `pandas-3.1.2-cp312-cp312-win_amd64.whl` | `32a1b598e148b8c1ea028f3dc1324dd0d8f4d2850e968151638edf6efd31c276` | Present (1 bundle(s)) (GitHub: pandas-dev/pandas) | BSD-3-Clause |
| pillow | 12.3.0 | Transitive | `>=3.10` | `pillow-12.3.0-cp312-cp312-win_amd64.whl` | `a2b55dd6b2a4c4b7d87ffa56bdb33fdc5fdb9a462173861a7bc097f17d91cb09` | Present (1 bundle(s)) (GitHub: python-pillow/Pillow) | MIT-CMU |
| platformdirs | 4.16.0 | Transitive | `>=3.11` | `platformdirs-4.16.0-py3-none-any.whl` | `b1e850499b77dd0c1d949a34c72f54efa964c59e66eb94bcc9ea05ceeb33dc18` | Present (1 bundle(s)) (GitHub: tox-dev/platformdirs) | MIT |
| pooch | 1.9.0 | Transitive | `>=3.9` | `pooch-1.9.0-py3-none-any.whl` | `f265597baa9f760d25ceb29d0beb8186c243d6607b0f60b83ecf14078dbc703b` | Present (1 bundle(s)) (GitHub: fatiando/pooch) | BSD-3-Clause |
| psutil | 7.2.2 | Transitive | `>=3.6` | `psutil-7.2.2-cp37-abi3-win_amd64.whl` | `eb7e81434c8d223ec4a219b5fc1c47d0417b12be7ea866e24fb5ad6e84b3d988` | Missing (404) | BSD-3-Clause |
| pycparser | 3.12 | Transitive | `>=3.11` | `pycparser-3.12-py3-none-any.whl` | `a076f3f489b39b43ed13563a1dafe42447445bec2e294154ec5c57fcdda4c85e` | Missing (404) | BSD-3-Clause |
| pydantic | 2.14.4 | Transitive | `>=3.10` | `pydantic-2.14.4-py3-none-any.whl` | `653a2ad9f6d8858529c77c72717d0ea991d6c6837fe683246b2f4b2bbfc3fadc` | Present (1 bundle(s)) (GitHub: pydantic/pydantic) | MIT |
| pydantic_core | 2.50.5 | Transitive | `>=3.10` | `pydantic_core-2.50.5-cp312-cp312-win_amd64.whl` | `baa107902f8e38011a5f79836d905eb6bfaac1d4b0bd09fc86509b711d0b09c8` | Missing (404) | MIT |
| pydub | 0.25.1 | Transitive | `None` | `pydub-0.25.1-py2.py3-none-any.whl` | `65617e33033874b59d87db603aa1ed450633288aefead953b30bded59cb599a6` | Missing (404) | MIT |
| Pygments | 2.21.0 | Transitive | `>=3.9` | `pygments-2.21.0-py3-none-any.whl` | `2363c69b61c4a97c838da3b130dcd6468f4848992b21a82f2a63ec34377137d9` | Missing (404) | BSD-2-Clause |
| python-dateutil | 4.0.0 | Transitive | `>=3.11` | `python_dateutil-4.0.0-py3-none-any.whl` | `a5e246f79eb80475e691bf93862cead98decd8a498cf53ba0516fcdc0f50dc1c` | Present (1 bundle(s)) (GitHub: dateutil/dateutil) | BSD-3-Clause |
| python-multipart | 0.0.36 | Transitive | `>=3.11` | `python_multipart-0.0.36-py3-none-any.whl` | `e6d7a974551954caacf5ac128d33f7908a36c75e703eeb532a2a65184ed17e80` | Present (1 bundle(s)) (GitHub: Kludex/python-multipart) | Apache-2.0 |
| pytz | 2026.6 | Direct (`qwen-asr`) | `None` | `pytz-2026.6-py2.py3-none-any.whl` | `7fed3fee8fd6bd4a2b7b75a8d56021d0624127bf69bd5691f115db929ac570b3` | Present (1 bundle(s)) (GitHub: stub42/pytz) | MIT |
| PyYAML | 6.0.5 | Transitive | `>=3.10` | `pyyaml-6.0.5-cp312-cp312-win_amd64.whl` | `f570b8a68c24563f835c398a63114daabc93edac6d96500018bf944ebe6b3e17` | Missing (404) | MIT |
| qwen-asr | 0.0.6 | Requested | `>=3.9` | `qwen_asr-0.0.6-py3-none-any.whl` | `b9c55a38413298f3a990a4475467399daec6e8f4172363053fc42e2166c2dfd3` | Missing (404) | Apache-2.0 |
| qwen-omni-utils | 0.0.9 | Direct (`qwen-asr`) | `>=3.8` | `qwen_omni_utils-0.0.9-py3-none-any.whl` | `f111db07af669c83333411c5177131e18e831fe666d6a55a1af263952ada8939` | Missing (404) | Apache-2.0 |
| regex | 2026.12.10 | Transitive | `>=3.11` | `regex-2026.12.10-cp312-cp312-win_amd64.whl` | `9c62b0cedc9fbb00e25db50576b3ed85e867eaad02c2f1ffad87e1f889b9aa85` | Missing (404) | Apache-2.0 AND CNRI-Python |
| requests | 2.34.2 | Transitive | `>=3.10` | `requests-2.34.2-py3-none-any.whl` | `2a0d60c172f83ac6ab31e4554906c0f3b3588d37b5cb939b1c061f4907e278e0` | Present (1 bundle(s)) (GitHub: psf/requests) | Apache-2.0 |
| rich | 15.0.0 | Transitive | `>=3.9.0` | `rich-15.0.0-py3-none-any.whl` | `33bd4ef74232fb73fe9279a257718407f169c09b78a87ad3d296f548e27de0bb` | Missing (404) | MIT |
| safehttpx | 0.1.9 | Transitive | `>3.9` | `safehttpx-0.1.9-py3-none-any.whl` | `5332ca32a4dcfd816ef4ec7934b5664dcbaebc11ba154108f24466a9cda6ac2b` | Missing (404) | Unspecified |
| safetensors | 0.8.0 | Transitive | `>=3.10` | `safetensors-0.8.0-cp310-abi3-win_amd64.whl` | `096ec1a98435df7beb08853bb5aa9081a84f23d0adc67ed1a0a10550f608373f` | Missing (404) | Unspecified |
| scikit-learn | 1.10.0 | Transitive | `>=3.12` | `scikit_learn-1.10.0-cp312-cp312-win_amd64.whl` | `3b5d917bf6bb63e5734b090b9a6b24ff686d04a220888c8de9e0dcf4c9af956e` | Present (1 bundle(s)) (GitHub: scikit-learn/scikit-learn-release) | BSD-3-Clause |
| scipy | 1.18.1 | Transitive | `>=3.12` | `scipy-1.18.1-cp312-cp312-win_amd64.whl` | `5e4d44984abc0020154ea81b247adeddcc3ac5527b975ff798bd1ba0adc513c2` | Present (1 bundle(s)) (GitHub: scipy/scipy-release) | Copyright (c) 2001-2002 Enthought, Inc. 20... |
| semantic-version | 2.10.0 | Transitive | `>=2.7` | `semantic_version-2.10.0-py2.py3-none-any.whl` | `de78a3b8e0feda74cabc54aab2da702113e33ac9d9eb9d2389bcf1f58b7d9177` | Missing (404) | BSD |
| setuptools | 84.2.1 | Transitive | `>=3.10` | `setuptools-84.2.1-py3-none-any.whl` | `ca140b45d5325a9478f880e351484f62fef15f336462e449ca0c03c873d589c2` | Missing (404) | MIT |
| shellingham | 1.5.4 | Transitive | `>=3.7` | `shellingham-1.5.4-py2.py3-none-any.whl` | `7ecfff8f2fd72616f7481040475a65b2bf8af90a56c89140852d1120324e8686` | Missing (404) | ISC License |
| six | 1.17.0 | Transitive | `>=2.7, !=3.0.*, !=3.1.*, !=3.2.*` | `six-1.17.0-py2.py3-none-any.whl` | `4721f391ed90541fddacab5acf947aa0d3dc7d27b2e1e8eda2be8970586c3274` | Missing (404) | MIT |
| soundfile | 0.14.0 | Direct (`qwen-asr`) | `>=3.10` | `soundfile-0.14.0-py2.py3-none-win_amd64.whl` | `299491d3499460fb1b74bb4bd78b57ffc2d243a5fafa7b6ec1b264875c78453e` | Missing (404) | BSD 3-Clause License |
| sox | 1.4.1 | Direct (`qwen-asr`) | `None` | `sox-1.4.1-py2.py3-none-any.whl` | `2458c8e71e229e7fb1a088874ad07906e0aedfb2874a6c4f0430efd6e7587129` | Missing (404) | BSD-3-Clause |
| soxr | 1.2.0 | Transitive | `>=3.9` | `soxr-1.2.0-cp312-abi3-win_amd64.whl` | `a1e43e0fef9b87e58eddf4b760b0b3d5c23a58e29bf2a16b72f6b0b8880ec02c` | Present (1 bundle(s)) (GitHub: dofuuz/python-soxr) | LGPL-2.1-or-later |
| soynlp | 0.0.493 | Direct (`qwen-asr`) | `None` | `soynlp-0.0.493-py3-none-any.whl` | `2aed0ced1f0f74f7bdd0bdc24a979c5cb9ee4a28393642db52a83d174ed65b7a` | Missing (404) | UNKNOWN |
| starlette | 1.10.0 | Transitive | `>=3.11` | `starlette-1.10.0-py3-none-any.whl` | `478c0ab3b4ced6e82719849c118fa406f0278a3499c1a898cd15cd31bdc38ce4` | Present (1 bundle(s)) (GitHub: Kludex/starlette) | BSD-3-Clause |
| sympy | 1.14.0 | Transitive | `>=3.9` | `sympy-1.14.0-py3-none-any.whl` | `e091cc3e99d2141a0ba2847328f5479b05d94a6635cb96148ccb3f34671bd8f5` | Present (1 bundle(s)) (GitHub: sympy/sympy) | BSD |
| threadpoolctl | 3.8.0 | Transitive | `>=3.10` | `threadpoolctl-3.8.0-py3-none-any.whl` | `f1b49c82704d50f13ffae019c727b0fa4f6791a58f48f06a09c45face1be66da` | Present (1 bundle(s)) (GitHub: joblib/threadpoolctl) | BSD-3-Clause |
| tokenizers | 0.22.2 | Transitive | `>=3.9` | `tokenizers-0.22.2-cp39-abi3-win_amd64.whl` | `c9ea31edff2968b44a88f97d784c2f16dc0729b8b143ed004699ebca91f05c48` | Missing (404) | Unspecified |
| tomlkit | 0.14.0 | Transitive | `>=3.9` | `tomlkit-0.14.0-py3-none-any.whl` | `592064ed85b40fa213469f81ac584f67a4f2992509a7c3ea2d632208623a3680` | Missing (404) | MIT |
| torch | 2.8.0+cpu | Requested | `>=3.9.0` | `torch-2.8.0+cpu-cp312-cp312-win_amd64.whl` (URL-encoded `%2B` at R2 origin) | `2be20b2c05a0cce10430cc25f32b689259640d273232b2de357c35729132256d` | N/A (external PyTorch CPU wheel index) | BSD-3-Clause |
| tqdm | 4.70.2 | Transitive | `>=3.10` | `tqdm-4.70.2-py3-none-any.whl` | `5420da0446299e28e4ffacbf567e78f76c304202c830ce2d8333284137ec592e` | Present (1 bundle(s)) (GitHub: tqdm/tqdm) | MPL-2.0 AND MIT |
| transformers | 4.57.6 | Direct (`qwen-asr`) | `>=3.9.0` | `transformers-4.57.6-py3-none-any.whl` | `4c9e9de11333ddfe5114bc872c9f370509198acf0b87a832a0ab9458e2bd0550` | Missing (404) | Apache 2.0 License |
| typer | 0.29.4 | Transitive | `>=3.11` | `typer-0.29.4-py3-none-any.whl` | `263ada9e3ccb6a12d5d40daaf0d1e7410d8fc34d1db6866fe75b3aecccb5e2de` | Missing (404) | MIT |
| typing-inspection | 0.4.5 | Transitive | `>=3.10` | `typing_inspection-0.4.5-py3-none-any.whl` | `bc210535442b39e1bf2805e0c7a17dfd6a4ace760c84c7f7d16245d23a6b1c39` | Present (1 bundle(s)) (GitHub: pydantic/typing-inspection) | MIT |
| typing_extensions | 4.16.0 | Transitive | `>=3.9` | `typing_extensions-4.16.0-py3-none-any.whl` | `481caa481374e813c1b176ada14e97f1f67a4539ce9cfeb3f350d78d6370c2e8` | Present (1 bundle(s)) (GitHub: python/typing_extensions) | PSF-2.0 |
| tzdata | 2026.6 | Transitive | `>=2` | `tzdata-2026.6-py2.py3-none-any.whl` | `0a10eec6e13ef16b627fabed9a5f2ba61a62b1c67f327305f4e7e412a70b4aec` | Present (1 bundle(s)) (GitHub: python/tzdata) | Apache-2.0 |
| urllib3 | 2.8.1 | Transitive | `>=3.10` | `urllib3-2.8.1-py3-none-any.whl` | `12e17a1ecf5a4b92c85b50e43c624b039033bf0ffadb98f77cd8e53fa57b0435` | Present (1 bundle(s)) (GitHub: urllib3/urllib3) | MIT |
| uvicorn | 0.58.0 | Transitive | `>=3.11` | `uvicorn-0.58.0-py3-none-any.whl` | `438461e63406d4d7688c70cfe5b83ac9bbb3dae0554e653fe4d154c64665603e` | Present (1 bundle(s)) (GitHub: Kludex/uvicorn) | BSD-3-Clause |
| Werkzeug | 3.1.9 | Transitive | `>=3.9` | `werkzeug-3.1.9-py3-none-any.whl` | `6392e50c78460ba618e5b21f08a71f59c99ce99cdc6cf6e3dd7e6ccca8754fab` | Present (1 bundle(s)) (GitHub: pallets/werkzeug) | BSD-3-Clause |

---

## 5. PEP 740 Provenance Results

Of the 94 resolved wheels:
- **47 packages (PyPI)** returned valid PEP 740 attestation bundles (`Present (1 bundle(s))`) signed via GitHub Trusted Publishers (including `gradio`, `gradio_client`, `Flask`, `librosa`, `numpy`, `scipy`, `scikit-learn`, `numba`, `llvmlite`, `av`, `soxr`, `pydantic`, `starlette`, `uvicorn`, `requests`, `httpx` missing/`anyio`, `filelock`, `pytz`).
- **44 packages (PyPI)** returned HTTP `404` on `/integrity/<pkg>/<ver>/<whl>/provenance` — critically including the core inference chain `qwen-asr==0.0.6`, `transformers==4.57.6`, `accelerate==1.12.0`, `huggingface_hub==0.36.2`, `tokenizers==0.22.2`, `safetensors==0.8.0`, `nagisa==0.2.11`, `dyNET38==2.2`, `soynlp==0.0.493`, `soundfile==0.14.0`, and `qwen-omni-utils==0.0.9`.
- **3 packages** were resolved from `download-r2.pytorch.org/whl/cpu/` (`torch==2.8.0+cpu`, `colorama==0.4.6`, `jinja2==3.1.6`), which does not serve PEP 740 JSON endpoints.

---

## 6. Gradio / Hugging Face Hub Compatibility

Empirically verified via PyPI JSON metadata and `pip 25.0.1` resolution:

| `gradio` Version | `gradio-client` Pin | `huggingface-hub` Constraint | Compatible with `transformers==4.57.6` (`huggingface-hub<1.0,>=0.34.0`)? |
|---|---|---|---|
| `5.50.0` (2025 pinned candidate) | `==1.14.0` | `<2.0,>=0.33.5` | **Yes** (`dryrun2` resolved 97 pkgs, `huggingface_hub==0.36.2`, `rc=0`) |
| `6.17.3` (2026 highest compatible) | `==2.5.0` | `<2.0,>=0.33.5` | **Yes** (`dryrun1` resolved 94 pkgs, `huggingface_hub==0.36.2`, `rc=0`) |
| `6.18.0` | `==2.5.0` | `<2.0,>=1.2.0` | **No** (conflict below `1.0`) |
| `6.34.0` (latest on PyPI) | `==2.7.2` | `<3.0,>=1.16.0` | **No** (`rc=1`, `ResolutionImpossible`) |

Without an explicit upper pin on `gradio`, `pip` backtracks through 17+ newer `gradio` releases before finding `gradio==6.17.3`. Both `gradio==6.17.3` (94 packages) and `gradio==5.50.0` (97 packages) satisfy `pip check` (`rc=0`), and **`gradio==6.17.3` produces a smaller transitive closure** (omits `aiofiles`, `ffmpy`, `ruff`, `websockets` present in `5.50.0`, while adding `hf-gradio==0.4.1`). Because `qwen_asr`'s headless API never imports `gradio`, any approved lockfile should explicitly pin `gradio==6.17.3` (or `5.50.0`) rather than leaving `gradio` floating.

---

## 7. PyTorch CPU Compatibility

- **Wheel:** `torch-2.8.0+cpu-cp312-cp312-win_amd64.whl` (`619,352,539` bytes), SHA-256 `2be20b2c05a0cce10430cc25f32b689259640d273232b2de357c35729132256d`, `Requires-Python: >=3.9.0`.
- **Dependencies verified:** Neither `torchvision` nor `torchaudio` was required or installed; `0` CUDA / `nvidia-*` / `cublas` / `cudnn` / `nccl` / `triton` distributions exist in the venv.
- **Offline validation (`validate_qwen_runtime.py` mode `torch_cpu`):**
  - `torch.__version__ == "2.8.0+cpu"` (`rc=0`)
  - `torch.cuda.is_available() == False`
  - `torch.version.cuda is None`
  - `256×256` `torch.matmul` + `torch.softmax` completed cleanly (`tensor_shape=[256, 256]`, `tensor_sum=256.0`).

---

## 8. DyNet38 / nagisa Windows Compatibility (ASCII vs. Non-ASCII Path Tests)

All probes ran under the isolated Windows x64 Python 3.12 venv with system VC++ `14.52.37029.0`:

| Test Probe | Result | Exit Code | Details |
|---|---|---|---|
| `nagisa_standalone` (venv at ASCII-only `AppData`/brain path, default `cwd`) | **Verified** | `0` | Loaded `_dynet.cp312-win_amd64.pyd` + `nagisa_utils.cp312-win_amd64.pyd`; `nagisa.tagging("Pythonのテストです")` → `['Python', 'の', 'テスト', 'です']`. |
| `ascii_cwd_dynet_save` (`cwd` & `_dynet.ParameterCollection.save/populate` in ASCII `ascii_test\`) | **Verified** | `0` | Tagged Japanese text and saved + reloaded `dynet_model.bin` without error. |
| Probe A: `import nagisa; nagisa.tagging('テスト')` with `cwd` = `non_ascii_тест_日本語` | **Verified** | `0` | Works if `nagisa`'s installed `nagisa/data/` path itself is ASCII. |
| Probe B2: `nagisa` initialized + `_dynet.ParameterCollection().save(r'...\non_ascii_тест_日本語\dynet_test2.bin')` | **Failed** | `-1073740791` (`3221226505` / `0xC0000409`) | Hard native C++ abort (`STATUS_STACK_BUFFER_OVERRUN`, empty stdout/stderr) inside `_dynet` when opening non-ASCII file path. |
| Probe C3: `nagisa.Tagger(vocabs=..., params=..., hp=...)` loading `nagisa_v001.*` from `non_ascii_тест_日本語\nagisa_data2\` | **Failed** | `1` | Python `gzip.open` succeeded for `.dict`/`.hp`, then `_dynet.ParameterCollection.populate_from_textfile` raised `RuntimeError: Could not read model from ...\non_ascii_тест_日本語\nagisa_data2\nagisa_v001.model`. |

**Critical implication for Windows desktop deployment:** `import qwen_asr` eagerly imports `nagisa`, which immediately loads `nagisa_v001.model` via `_dynet.ParameterCollection.populate(...)`. If the managed Python environment is installed under a non-ASCII `%LOCALAPPDATA%` username (e.g., `C:\Users\<NonAsciiUser>\AppData\Local\...`), **`import qwen_asr` will fail completely unless an ASCII path (or verified Windows short path / ASCII root) is enforced**.

---

## 9. Headless Import Results

Executed offline inside sandbox (`HF_HOME` redirected to empty `scratch\qwen_4d2b_test\hf_empty_cache`, `validate_qwen_runtime.py` mode `headless_full`, overall process exit code `0`):

| Step | Status | Result / Error |
|---|---|---|
| `import torch` + CPU `matmul` | **Verified** | `2.8.0+cpu`, `cuda=False`, `mean=64.0` |
| `import transformers` | **Verified** | `4.57.6` (emits `FutureWarning` only because probe also set deprecated `TRANSFORMERS_CACHE` alongside `HF_HOME`) |
| `import accelerate` | **Verified** | `1.12.0` |
| `import qwen_asr` | **Verified** | Loaded cleanly (`site-packages/qwen_asr/__init__.py`) |
| `from qwen_asr import Qwen3ASRModel` | **Verified** | `<class 'qwen_asr.inference.qwen3_asr.Qwen3ASRModel'>` |
| `import librosa` | **Verified** | `1.0.1` |
| `import soundfile` | **Verified** | `0.14.0` (bundled `libsndfile_x64.dll`) |
| `import sox` | **Partially verified** | Version `1.4.1`, but invokes shell `sox` probe on import printing `'sox' is not recognized as an internal or external command... SoX could not be found!` |
| `import qwen_omni_utils` | **Failed** | `ModuleNotFoundError: No module named 'audioread'` (missing declared dep in `qwen-omni-utils==0.0.9`; not imported by `qwen_asr` ASR runtime) |
| `import av` | **Verified** | `19.1.0` |
| `import nagisa` & `nagisa.tagging("テスト")` | **Verified** | `0.2.11`, `['テスト']` |
| `import soynlp` | **Verified** | `0.0.493` |
| Side-effect checks (`sys.modules` & disk) | **Verified** | `gradio_loaded=False`, `flask_loaded=False`, `vllm_loaded=False`, `hf_cache_files_after=[]` (0 files downloaded/cached) |

---

## 10. DLL Loading Results

Observed via Win32 `EnumProcessModulesEx` / `GetModuleFileNameExW` inside the live Python 3.12 process:

- **`torch_cpu` probe (`73` DLLs loaded):**
  - System/CRT: `ucrtbase.dll`, `msvcp_win.dll`, `msvcp140.dll`, `VCRUNTIME140.dll`, `VCRUNTIME140_1.dll`
  - PyTorch CPU runtime: `torch_cpu.dll`, `torch.dll`, `torch_python.dll`, `torch_global_deps.dll`, `c10.dll`, `asmjit.dll`, `fbgemm.dll`, `libiomp5md.dll`, `libiompstubs5md.dll`, `shm.dll`, `uv.dll`, `_C.cp312-win_amd64.pyd`
  - NumPy: `_multiarray_umath.cp312-win_amd64.pyd`, `_umath_linalg.cp312-win_amd64.pyd`, `numpy.libs\msvcp140-*.dll`, `numpy.libs\libscipy_openblas64_-*.dll`
- **`nagisa_standalone` probe (`44` DLLs loaded):**
  - `_dynet.cp312-win_amd64.pyd`, `nagisa_utils.cp312-win_amd64.pyd`, `MSVCP140.dll`, `VCRUNTIME140.dll`, `VCRUNTIME140_1.dll`
- **`headless_full` probe (`245` DLLs loaded across all modules):**
  - Added `safetensors\_safetensors_rust.pyd`, `tokenizers\tokenizers.pyd`, `soundfile` `_soundfile_data\libsndfile_x64.dll`, `soxr\soxr_ext.pyd`, `scipy.libs\libscipy_openblas-*.dll`, `sklearn\.libs\vcomp140.dll`, `yaml\_yaml.cp312-win_amd64.pyd`, `regex\_regex.cp312-win_amd64.pyd`, `PIL\_imaging.cp312-win_amd64.pyd`, and `av.libs\avcodec-63-*.dll` / `avformat-63-*.dll` / `avutil-61-*.dll` / `libstdc++-6-*.dll` (PyAV FFmpeg LGPL/GPL-adjacent codecs).

---

## 11. Memory and Import Latency Measurements

Measured via `time.perf_counter()` and Win32 `GetProcessMemoryInfo` (`PROCESS_MEMORY_COUNTERS_EX`):

### Standalone Subprocesses (Fresh Interpreter Baseline ~`21.1 MB` WS / `13.6 MB` Private)

| Probe | Duration (ms) | Working Set (MB) | Peak Working Set (MB) | Private Bytes (MB) | Loaded DLLs |
|---|---|---|---|---|---|
| `torch_cpu` (import + 256×256 `matmul`/`softmax`) | `4110.54` | `185.56` | `185.56` | `577.09` | `73` |
| `nagisa_standalone` (import + `tagging`) | `2480.78` | `226.38` | `270.75` | `569.29` | `44` |
| `soynlp_standalone` (import + `LTokenizer`) | `4688.76` | `111.91` | `111.91` | `795.41` | `178` |
| `transformers_standalone` | `5066.24` | `202.93` | `202.93` | `540.81` | `82` |

### Cumulative Headless Sequence (`headless_full`, Baseline `21.10 MB` WS / `13.60 MB` Private)

| Cumulative Step | Step Time (ms) | Working Set (MB) | Peak WS (MB) | Private Bytes (MB) |
|---|---|---|---|---|
| `import torch` | `2739.45` | `181.99` | `181.99` | `518.70` |
| `torch` CPU op | `1.65` | `183.71` | `183.71` | `550.96` |
| `import transformers` | `2086.24` | `204.82` | `204.82` | `573.61` |
| `import accelerate` | `125.18` | `206.38` | `206.38` | `574.61` |
| `import qwen_asr` (pulls `qwen3_forced_aligner`, `nagisa`, `dyNET38`, `librosa`, `numba`, `scipy`, `sklearn`, `soundfile`) | `7830.61` | `537.39` | `582.18` | `1245.36` |
| `from qwen_asr import Qwen3ASRModel` | `0.00` (already cached by `qwen_asr`) | `537.39` | `582.18` | `1245.36` |
| `import librosa` / `soundfile` | `0.00` (already loaded) | `537.39` | `582.18` | `1245.36` |
| `import sox` | `56.83` | `537.45` | `582.18` | `1245.36` |
| `import qwen_omni_utils` (failed) | `6.36` | `537.47` | `582.18` | `1245.36` |
| `import av` | `562.88` | `544.17` | `582.18` | `1257.17` |
| `import nagisa` + tag / `import soynlp` | `0.64` / `58.60` | `545.25` | `582.18` | `1258.17` |

Notice that importing `qwen_asr` alone consumes **~1.25 GB committed private virtual memory** and **~582 MB peak working set** BEFORE loading any multi-GB model weights.

---

## 12. Tamil Language Support Verification

- **Empirical verification (`qwen_asr.inference.utils.SUPPORTED_LANGUAGES`):**
  Inspected installed `qwen-asr==0.0.6` list (30 languages verbatim):
  `['Chinese', 'English', 'Cantonese', 'Arabic', 'German', 'French', 'Spanish', 'Portuguese', 'Indonesian', 'Italian', 'Korean', 'Russian', 'Thai', 'Vietnamese', 'Japanese', 'Turkish', 'Hindi', 'Malay', 'Dutch', 'Swedish', 'Danish', 'Finnish', 'Polish', 'Czech', 'Filipino', 'Persian', 'Greek', 'Romanian', 'Hungarian', 'Macedonian']`
- **Official Hugging Face model metadata (public unauthenticated API, no weights downloaded):**
  - `Qwen/Qwen3-ASR-0.6B`: commit `5eb144179a02acc5e5ba31e748d22b0cf3e303b0`, `gated=False`, 10 files totaling `1,880,619,678` bytes (`1.751 GiB`), main checkpoint `model.safetensors` = `1,876,091,704` bytes (`SHA-256: 79d6cbd4c98c7bbffe9db2edac07f56cd6637d0d5944b27f6c2b8353840323ea`). README lists the same 30 languages + 22 Chinese dialects (**Hindi (`hi`) listed; Tamil absent**).
  - `Qwen/Qwen3-ForcedAligner-0.6B`: commit `c7cbfc2048c462b0d63a45797104fc9db3ad62b7`, `gated=False`, 10 files totaling `1,840,072,459` bytes (`1.714 GiB`), main checkpoint `model.safetensors` = `1,835,544,544` bytes (`SHA-256: 47831d0e82f96b20e9034dba01a075ee06436654719f6a68289e49f1b65ce0e7`). README lists 11 aligner languages (**Tamil absent**).
- **Conclusion:** **Tamil is NOT supported by `qwen3-asr`** (`Qwen/Qwen3-ASR-0.6B`, `1.7B`, or `ForcedAligner-0.6B`).

---

## 13. Security & Supply-Chain Concerns

1. **Missing PEP 740 provenance on core AI & native wheels:** 44/91 PyPI wheels—including `qwen-asr`, `transformers`, `accelerate`, `huggingface_hub`, `nagisa` (`21.35 MB` native binaries), `dyNET38` (`1.30 MB` native binary), and `soundfile` (`1.02 MB` `libsndfile_x64.dll`)—lack PEP 740 Trusted Publisher attestations on PyPI. Strict SHA-256 hash pinning mitigates mirror tampering but not compromised upstream maintainer accounts.
2. **Extra-index package shadowing risk:** Supplying `--extra-index-url https://download.pytorch.org/whl/cpu` caused `pip` to download `colorama==0.4.6` and `jinja2==3.1.6` from PyTorch's R2 bucket rather than PyPI. Production installers must isolate the PyTorch index strictly to PyTorch artifacts (or download pre-hashed locked wheels explicitly by curated URL).
3. **Unintended web/server stack & LGPL/GPL-adjacent native codecs:** `qwen-asr==0.0.6` drags in `gradio`, `fastapi`, `starlette`, `uvicorn`, `Flask`, `Werkzeug`, and `av` (bundling FFmpeg codecs like `libx264`) even though none are needed for headless ASR inference.
4. **URL-encoded `+` in wheelhouse filenames:** `%2B` in PyTorch CPU wheel filenames breaks `pip --no-index --find-links` unless unquoted cleanly.
5. **Broken `qwen-omni-utils==0.0.9` dependency metadata:** Ships top-level `import audioread` without listing `audioread` in `Requires-Dist`.
6. **External CLI spawning on `import sox`:** Executing `sox` inside `PATH` upon Python import creates unnecessary process-spawn surface and pollutes stderr when `sox.exe` is absent.

---

## 14. Blockers

1. **Dependency closure divergence vs. production Rust baseline:** Step 4B/4C currently fail-closed `qwen3-asr` pending verified pins. Full installation pulls 94 packages (`torch==2.8.0+cpu`, `gradio==6.17.3` or `5.50.0`, `librosa==1.0.1`, `sox==1.4.1`), whereas a leaner headless spec cannot be achieved via standard `pip install qwen-asr==0.0.6` without maintaining an explicit verified lockfile (and `audioread` if `qwen_omni_utils` is ever invoked).
2. **`DyNet38` non-ASCII Windows path crash (`0xC0000409` / `RuntimeError`):** Because `import qwen_asr` eagerly loads `nagisa` -> `DyNet38`, any managed venv beneath a non-ASCII `%LOCALAPPDATA%` user profile path will crash on import unless mitigated (e.g., ASCII-safe environment root or junction/8.3 path guarantee).
3. **Missing end-to-end CPU inference latency/memory benchmark (`Not tested` in 4D.2B):** Pre-weight memory footprint already reaches `~1.25 GB` private / `582 MB` peak WS at import; adding `Qwen/Qwen3-ASR-0.6B` (`1.75 GiB` `safetensors`) CPU inference requires Step 4D.3 validation to determine viable Windows desktop CPU inference speed and RAM budget.
4. **No Tamil support:** Cannot satisfy Tamil STT requirements (`Step 4D.2B` confirmation).

---

## 15. Production-Readiness Recommendation

- **Classification for `qwen3-asr`:** **`Blocked` / `CandidateNeedsRuntimeTest`** (Package/import runtime layer **Verified** under ASCII Windows x64 Python 3.12 CPU-only constraints, **with `qwen-omni-utils` Failed due to missing `audioread` and `DyNet38` Failed on non-ASCII paths**, and **Full CPU inference Not Tested**).
- **Recommendation:**
  1. **Keep `qwen3-asr` fail-closed (`DependencyUnverified`) in production** after Step 4D.2B; make **no** changes to production code or readiness states now.
  2. Before considering production enablement (in Step 4D.3+ if approved by maintainer):
     - Require an explicit full 94+1 (`audioread` if needed) SHA-256 lockfile OR evaluate whether upstream `nagisa`/`gradio`/`flask`/`sox` bloat requires alternative handling.
     - Require ASCII-only path enforcement for any environment running `DyNet38`/`nagisa`.
     - Benchmark actual `Qwen/Qwen3-ASR-0.6B` CPU inference RTF, peak RAM (`>3 GB` expected), and audio preprocessing (without `sox.exe`) on Windows x64 using synthetic/local audio.
     - Explicitly label `qwen3-asr` as **not supporting Tamil**.

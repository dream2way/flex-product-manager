# Milestone 6 – Step 4D.2A: Moonshine Isolated Windows Runtime Validation Report

**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Validation Date:** 2026-12-18  
**Engine Audited:** `moonshine` (`moonshine-voice==0.1.6`) on Windows x64 Python 3.12 CPU-only baseline  
**Scope & Boundaries Preserved:** Disposable isolated test environment under scratch storage only (`...\scratch\moonshine_4d2a_test\venv`); zero production code, dependency spec, readiness flag, or settings files modified; zero packages installed into host Python or `%LOCALAPPDATA%\com.independent.flexproductmanager`; zero production model weights downloaded; zero Hugging Face credentials or GPU/CUDA components used.

---

## 1. Executive Summary

- **`moonshine-voice==0.1.6` binary dependency installation, native Windows x64 DLL loading, `sounddevice` audio initialization, synthetic WAV decoding, and `MOONSHINE_VOICE_CACHE` isolation all succeeded** in a disposable Python 3.12.10 x64 CPU-only environment.
- **Confirmed runtime telemetry before model load:**
  - `import moonshine_voice`: **97.09 ms**
  - `_MoonshineLib()` + `moonshine_get_version()`: **5.79 ms** (C header version `30000`)
  - `import sounddevice`: **74.32 ms** (`0.5.6`, 8 enumerated audio endpoints, no capture microphone required)
  - `load_wav_file()` on synthetic 2.0 s 16 kHz WAV: **8.99 ms** (`32,000` samples decoded)
  - Process memory delta across DLL + C-catalog + WAV checks: **`21.95 MB` → `36.52 MB` working set** (`+14.57 MB`); **`11.24 MB` → `21.48 MB` private bytes** (`+10.24 MB`).
- **Two confirmed architectural/runtime blockers prevent marking `moonshine` production-ready after Step 4D.2A:**
  1. **No approved local `.ort` test fixture:** The `moonshine-voice==0.1.6` wheel contains **zero `.ort` / `.onnx` model weight files** (`bundled_ort_weights_found = []`), only WAV samples and `assets\tiny-en\tokenizer.bin`. Per Step 4D.2A rules prohibiting production model downloads, validation stopped cleanly before downloading weights; therefore **`.ort` forward-pass CPU transcription inference remains untested**.
  2. **Upstream Integrity & Cache Divergence:**
     - Native DLL manifest (`moonshine_get_stt_dependencies_string`) relies on **base64 CRC32C** digests (`download.moonshine.ai`) rather than SHA-256 or publisher signatures, and `moonshine-voice==0.1.6`, `cffi==2.1.1`, `colorama==0.4.6`, and `pycparser==3.12` lack PEP 740 PyPI attestations.
     - Upstream reads **`MOONSHINE_VOICE_CACHE`** (`get_cache_dir()`), completely ignoring the reference binary's `FLEX_MOONSHINE_CACHE`.
     - `moonshine.dll` and `onnxruntime.dll` dynamically depend on system **`MSVCP140.dll`** / **`MSVCP140_1.dll`** (`C:\WINDOWS\SYSTEM32`), meaning hosts without Visual C++ 2015–2022 Redistributable (x64) must be preflight-checked.

---

## 2. Environment & Isolation Verification

- **Host Interpreter:** `C:\Users\Admin\AppData\Local\Programs\Python\Python312\python.exe`
  - **Version:** `3.12.10 (tags/v3.12.10:0cc8128, Apr  8 2025, 12:21:36) [MSC v.1943 64 bit (AMD64)]`
  - **Architecture:** `AMD64` (`64`-bit pointers)
- **Disposable Test Venv (`sys.prefix != sys.base_prefix`):**
  - `C:\Users\Admin\.gemini\antigravity-cli\brain\9e1cd902-4913-4b72-b685-db4a23271e7e\scratch\moonshine_4d2a_test\venv\Scripts\python.exe`
- **Zero Side-Effects Confirmed:**
  - Host `python -m pip list` before and after testing remained identical (`13` baseline packages; neither `moonshine-voice` nor any test dependency touched the host Python environment).
  - `%LOCALAPPDATA%\moonshine_voice`: **does not exist (`False`)**.
  - `%LOCALAPPDATA%\com.independent.flexproductmanager\stt_models`: **does not exist (`False`)**.
  - `%LOCALAPPDATA%\com.independent.flexproductmanager\python_envs`: **does not exist (`False`)**.

---

## 3. Exact Locked Dependencies, Wheel Checksums & Rejection Enforcement

Before installation, PyPI JSON metadata and PEP 740 provenance endpoints were inspected for the complete non-extra dependency graph of `moonshine-voice==0.1.6`. Optional `[lora]` and `[finetune]` extras (`torch`, `transformers>=5.15`, `onnx`, `onnxscript`, `scipy`, etc.) were explicitly excluded, and any source distribution (`.tar.gz` / sdist) was disallowed.

All 15 `.whl` files were fetched from `https://files.pythonhosted.org/`, SHA-256 verified before entering the disposable wheelhouse, and installed completely offline inside the sandbox via:
`pip install --require-hashes --only-binary=:all: --no-deps --no-index --find-links <wheelhouse> -r moonshine_4d2a_lock.txt`

| Package | Exact Version | Relation | `requires_python` | Wheel Filename | Size (Bytes) | Verified SHA-256 | PyPI PEP 740 Provenance |
|---|---|---|---|---|---:|---|---|
| `moonshine-voice` | `0.1.6` | Direct | `>=3.8` | `moonshine_voice-0.1.6-py3-none-win_amd64.whl` | 16,616,460 | `29a54f9249d41735db62b1f97272905cf114554f293c166f0f4f81655a4a2cfc` | `none (HTTP 404)` |
| `numpy` | `2.5.5` | Direct (`moonshine-voice`) | `>=3.12` | `numpy-2.5.5-cp312-cp312-win_amd64.whl` | 12,580,189 | `919eb420662b0b4ba34889df503f3d5329775b0c1d5f7e5f5af4fba8315b1e30` | `present (GitHub)` |
| `sounddevice` | `0.5.6` | Direct (`moonshine-voice`) | `>=3.7` | `sounddevice-0.5.6-py3-none-win_amd64.whl` | 1,009,630 | `7f4162f514f007b0bf25a3ccfed3f1705bc2ec311888a90232729eec4f57a4f4` | `present (GitHub)` |
| `requests` | `2.34.2` | Direct (`moonshine-voice`) | `>=3.10` | `requests-2.34.2-py3-none-any.whl` | 73,075 | `2a0d60c172f83ac6ab31e4554906c0f3b3588d37b5cb939b1c061f4907e278e0` | `present (GitHub)` |
| `tqdm` | `4.70.2` | Direct (`moonshine-voice`) | `>=3.8` | `tqdm-4.70.2-py3-none-any.whl` | 80,326 | `5420da0446299e28e4ffacbf567e78f76c304202c830ce2d8333284137ec592e` | `present (GitHub)` |
| `filelock` | `4.6.2` | Direct (`moonshine-voice`) | `>=3.10` | `filelock-4.6.2-py3-none-any.whl` | 250,162 | `115d34506566898db8d5ff1e2a09a7a5714442ba3e85c9865bd8fa77d7ce3a05` | `present (GitHub)` |
| `platformdirs` | `4.16.0` | Direct (`moonshine-voice`) | `>=3.10` | `platformdirs-4.16.0-py3-none-any.whl` | 95,660 | `b1e850499b77dd0c1d949a34c72f54efa964c59e66eb94bcc9ea05ceeb33dc18` | `present (GitHub)` |
| `google-crc32c` | `1.9.1` | Direct (`moonshine-voice`) | `>=3.10` | `google_crc32c-1.9.1-cp312-cp312-win_amd64.whl` | 35,834 | `0064698c7e3610f6ddbe957095891bea4b17cc74a72fa0f080c91938eb823f90` | `present (Google)` |
| `cffi` | `2.1.1` | Transitive (`sounddevice`) | `>=3.10` | `cffi-2.1.1-cp312-cp312-win_amd64.whl` | 185,919 | `f53e442b08449d42821fa4a4fba000095af9f62742a500f978a9f557ec44339a` | `none (HTTP 404)` |
| `charset-normalizer` | `3.5.3` | Transitive (`requests`) | `>=3.10` | `charset_normalizer-3.5.3-cp312-cp312-win_amd64.whl` | 214,472 | `40b2ba91f0851aa864994b3c7022e4d96d09026717e6a72e44410d6fb3a74a13` | `present (GitHub)` |
| `idna` | `3.22` | Transitive (`requests`) | `>=3.10` | `idna-3.22-py3-none-any.whl` | 70,668 | `31a31af1332d71003834bba75d6ace36b5c68932a27e803d745d3fb0e78988e4` | `present (GitHub)` |
| `urllib3` | `2.8.1` | Transitive (`requests`) | `>=3.10` | `urllib3-2.8.1-py3-none-any.whl` | 137,362 | `12e17a1ecf5a4b92c85b50e43c624b039033bf0ffadb98f77cd8e53fa57b0435` | `present (GitHub)` |
| `certifi` | `2026.11.20` | Transitive (`requests`) | `>=3.7` | `certifi-2026.11.20-py3-none-any.whl` | 127,913 | `7422df25243767b9877031a2248cb14d09ddac9beee846f4cef3d5c9191d488f` | `present (GitHub)` |
| `colorama` | `0.4.6` | Transitive (`tqdm`) | `>=2.7,!=3.0..3.6` | `colorama-0.4.6-py2.py3-none-any.whl` | 25,335 | `4f1d9991f5acc0ca119f9d443620b77f9d6b33703e51011c16baf57afb285fc6` | `none (HTTP 404)` |
| `pycparser` | `3.12` | Transitive (`cffi`) | `>=3.11` | `pycparser-3.12-py3-none-any.whl` | 62,600 | `a076f3f489b39b43ed13563a1dafe42447445bec2e294154ec5c57fcdda4c85e` | `none (HTTP 404)` |

- **Post-install integrity:** `pip check` exited `0` (`No broken requirements found.`), and `pip list` confirmed only the 15 locked packages plus `pip 25.0.1` inside the venv.
- **Unapproved package rejection test:** `pip install --dry-run --only-binary=:all: --no-index --find-links <wheelhouse> torch` exited `1` (`No matching distribution found for torch`).

---

## 4. Native DLL Loading & VC++ Runtime Verification

### Loaded Native Modules & SHA-256 Hashes (`EnumProcessModulesEx`)

| Artifact / DLL | Load Source | Size (Bytes) | SHA-256 |
|---|---|---:|---|
| `moonshine_voice\moonshine.dll` | Bundled inside `moonshine-voice` wheel | 9,746,944 | `1d40372b2822b66367ba5fd269fd50ac23d70c145a401960b49e81718f230d24` |
| `moonshine_voice\onnxruntime.dll` | Bundled inside `moonshine-voice` wheel | 14,186,016 | `dec964ab1ee36cc9b0ae247d13b376627992fc57dec0454354017ab8fd84f1ea` |
| `_sounddevice_data\portaudio-binaries\libportaudio64bit.dll` | Bundled inside `sounddevice` wheel | 307,712 | `ec080194f01e4095c7fb43dbd7ed05af922c5b34295056a9ff56782741d65481` |
| `google_crc32c\_crc32c.cp312-win_amd64.pyd` | Bundled inside `google-crc32c` wheel | 11,776 | `8716605f671989e567bf805d1bc66004d7f8454f5ff34715c48b7b08f5e5d45a` |
| `google_crc32c\extra-dll\crc32c.dll` | Bundled inside `google-crc32c` wheel | 50,688 | `01906c92f03e1c408df8d6f3f211f628d1f787d1fcf3b32d3d789748c9764ae5` |
| `VCRUNTIME140.dll` | Loaded from Python 3.12 runtime dir | 120,400 | `052ad6a20d375957e82aa6a3c441ea548d89be0981516ca7eb306e063d5027f4` |
| `VCRUNTIME140_1.dll` | Loaded from Python 3.12 runtime dir | 49,776 | `6a99bc0128e0c7d6cbbf615fcc26909565e17d4ca3451b97f8987f9c6acbc6c8` |
| `C:\WINDOWS\SYSTEM32\MSVCP140.dll` | Host OS VC++ Redistributable (`14.52.37029.0`) | 652,136 | `59d325227321d52b9a523ea401ce6787a5d59f78229a0ff3a6f124e5d3445685` |
| `C:\WINDOWS\SYSTEM32\MSVCP140_1.dll` | Host OS VC++ Redistributable (`14.52.37029.0`) | 35,696 | `1c6522f4d005539109aa040f063659704bfda94a224142f50942573cfbcf7ec9` |
| `C:\WINDOWS\SYSTEM32\msvcp_win.dll` | Host OS | 657,792 | `d22385d1f536586558bccd7bdbe5e1360fee2ced0d2f49d1b2187c0a182e61bc` |

### VC++ Runtime Availability Findings
- System `C:\Windows\System32` has Microsoft Visual C++ 14.52.37029.0 (`vcruntime140.dll` `176,488` B, `vcruntime140_1.dll` `50,544` B, `msvcp140.dll` `652,136` B).
- **Important deployment note:** Python 3.12 provides `VCRUNTIME140.dll` and `VCRUNTIME140_1.dll` alongside `python.exe`, **not** `MSVCP140.dll` or `MSVCP140_1.dll`. Because `moonshine.dll` / `onnxruntime.dll` dynamically loaded `MSVCP140.dll` and `MSVCP140_1.dll` from `C:\WINDOWS\SYSTEM32`, a fresh Windows machine missing the Microsoft VC++ 2015–2022 Redistributable (x64) would fail to load `moonshine.dll` unless preflight checks detect/require VC++ runtime presence.

---

## 5. Audio Subsystem (`sounddevice`) Test Results

- `import sounddevice` (`0.5.6`) succeeded cleanly inside the offline sandbox (**74.32 ms**), loading bundled `libportaudio64bit.dll`.
- `sounddevice.query_devices()` returned **8 enumerated endpoints** without requiring a live microphone capture device (`max_input_channels: 0` on output-only mapper/HDMI/digital devices). Importing `moonshine_voice` and querying audio subsystems works cleanly in headless/no-mic desktop sessions.

---

## 6. Model Cache Isolation & Upstream Manifest Behavior

- **Environment Variable Behavior:**
  - Setting `MOONSHINE_VOICE_CACHE` to `...\scratch\moonshine_4d2a_test\isolated_cache` caused `moonshine_voice.download_file.get_cache_dir()` to resolve **identically** to the isolated directory (`redirected_to_isolated_dir: true`).
  - Setting `FLEX_MOONSHINE_CACHE` simultaneously had **no effect** (`flex_env_var_ignored_by_upstream: true`): upstream `moonshine-voice==0.1.6` ignores `FLEX_MOONSHINE_CACHE` and reads `MOONSHINE_VOICE_CACHE`.
  - After all checks, `isolated_cache` remained **empty** (`[]`) and `%LOCALAPPDATA%\moonshine_voice` was never touched.
- **Offline C Catalog Extracted from `moonshine.dll`:**
  - `moonshine_get_stt_catalog_string()` enumerated **10 languages**: `ar`, `es`, `de`, `en`, `ja`, `ko`, `vi`, `uk`, `zh`, `tl` (confirming **no Tamil (`ta`)** support).
  - Enum `ModelArch` maps `TINY=0`, `BASE=1`, `TINY_STREAMING=2`, `BASE_STREAMING=3`, `SMALL_STREAMING=4`, `MEDIUM_STREAMING=5`.
  - English (`en`) models embedded in `moonshine.dll` download manifests (`https://download.moonshine.ai/model/...`):
    - **`MEDIUM_STREAMING` (`arch=5`, default `en`):** 8 files (`adapter.ort`, `cross_kv.ort`, `decoder_kv.ort`, `encoder.ort`, `frontend.model.ort`, `frontend.weights.ort`, `streaming_config.json`, `tokenizer.bin`), totaling **`269,306,506` bytes (~256.8 MB)**, verified upstream **only by base64 CRC32C** (no SHA-256 hashes in the C manifest).
    - `SMALL_STREAMING` (`arch=4`): 8 files, **`142,465,868` bytes (~135.9 MB)**, CRC32C only.
    - `BASE` (`arch=1`): 3 files (`encoder_model.ort`, `decoder_model_merged.ort`, `tokenizer.bin`), **`141,001,190` bytes (~134.5 MB)**, CRC32C only.
    - `TINY_STREAMING` (`arch=2`): 8 files, **`45,398,523` bytes (~43.3 MB)**, CRC32C only.
    - `TINY` (`arch=0`): 3 files, **`43,943,830` bytes (~41.9 MB)**, CRC32C only.

---

## 7. Bundled Assets, Synthetic Audio & Inference Blocker Results

### Bundled Package Assets (SHA-256 Verified)
Inspection of `site-packages/moonshine_voice/` confirmed zero `.ort` or `.onnx` weights inside the wheel; only WAV sample fixtures and one tokenizer asset are bundled:
- `assets\tiny-en\tokenizer.bin`: `249,974` bytes, SHA-256 `6884b35fd6377d4c4d32336a0bc152f36b64d1e45b6503683cdc238250a8472d`
- `assets\beckett.wav`: `318,978` bytes, SHA-256 `e5a26b3d29e5b0bc8dbd72c11d16a3808a4ec0ac45b21f12a27d2a2fe5c5ae61`
- `assets\clone-test.wav`: `131,560` bytes, SHA-256 `ff0313f1b99468ac425304ba7f8deada003efbada014863a475cb8bda87a6191`
- `assets\endgame_nagg_nell.wav`: `1,357,352` bytes, SHA-256 `78f44dc6d3da32ecab0c37f391700f0569f4612b8e0be2ecbaf33e1d3d566474`
- `assets\error.wav`: `96,150` bytes, SHA-256 `4eea6f6ca9dd0aa80b42aeddb8fcb729ff1ac7d47a972f204ca26569beeb5c3f`
- `assets\success.wav`: `96,698` bytes, SHA-256 `63daf79c8c55c8601775d456aac9f949ab1930155454ab14286818e9d956db4b`
- `assets\two_cities.wav`: `4,260,326` bytes, SHA-256 `f3348494d77cb74a02862f5e685ed09faf3e75832c5cc5c80703282c2cd8b52e`

### Synthetic Local Audio & Offline Transcriber Check
- **Synthetic WAV:** Generated local 2.0 s, 16 kHz, 16-bit mono PCM WAV `synthetic_440hz_2s.wav` (`64,044` bytes, SHA-256 `a8a89c553812cab80a6dce472949aea6f67af7a496de1d731887e686a0c4cd1a`).
- **`load_wav_file()` Result:** Decoded `32,000` float samples at `16,000` Hz (`min = -0.318054`, `max = 0.318054`) in **8.99 ms**.
- **Inference Blocker & Fail-Closed Result:** Because no local `.ort` test fixture exists and production weight downloads are prohibited in Step 4D.2A, calling `Transcriber(model_path=<empty isolated dir>, model_arch=ModelArch.MEDIUM_STREAMING)` did **not** attempt any download and failed closed cleanly with:
  - `MoonshineError: Failed to load transcriber: Unknown error` (C layer stderr: `moonshine-c-api.cpp:310:moonshine_load_transcriber_from_files(): Failed to load transcriber: Model directory does not exist at path '...'`).
- **Process Memory Summary:** Before import `21.95 MB` WS / `11.24 MB` Private → After full DLL + `sounddevice` + WAV + C-catalog validation `36.52 MB` WS (`Peak = 36.52 MB`) / `21.48 MB` Private.

---

## 8. Unresolved Security & Policy Concerns

1. **Missing SHA-256 & Publisher Signatures for Model Artifacts:** Upstream `moonshine.dll` (`download.py` / `download_file.py`) provides CDN URLs (`download.moonshine.ai`) with byte sizes and **base64 CRC32C** digests (`google-crc32c`), not cryptographic SHA-256 manifests or publisher signatures. CRC32C is an error-detection checksum, **not** cryptographic integrity or publisher authenticity; integrating Moonshine downloads in production requires verified/pinned SHA-256 manifests transferred through `remote_acquisition.rs` / `WinHttpStreamTransport` rather than trusting `moonshine_voice.download_model` unverified.
2. **Missing PyPI PEP 740 Provenance on Core Package:** `moonshine-voice==0.1.6` (plus `cffi==2.1.1`, `colorama==0.4.6`, `pycparser==3.12`) has no PEP 740 PyPI attestation (`HTTP 404`). Hash-locked wheel verification (`--require-hashes --only-binary=:all:`) verifies wheel identity against the audited PyPI SHA-256, not publisher signing.
3. **Host VC++ 2015–2022 Redistributable Dependency (`MSVCP140.dll`):** Clean Windows installations lacking VC++ x64 redistributables will fail DLL load of `moonshine.dll` / `onnxruntime.dll` unless preflight-checked cleanly.
4. **Reference Cache Env Var Mismatch:** Upstream `moonshine-voice` honors `MOONSHINE_VOICE_CACHE` and ignores `FLEX_MOONSHINE_CACHE`; any future clean-room runner must set `MOONSHINE_VOICE_CACHE` (or pass explicit `cache_root` / explicit `model_path` to `Transcriber` with offline verification) instead of assuming `FLEX_MOONSHINE_CACHE` alone redirects `moonshine-voice`.
5. **No Forward-Pass Inference Telemetry Yet:** CPU `.ort` forward-pass latency, memory peak under `medium-streaming-en` (~256.8 MB weights), and transcription output accuracy remain unmeasured until an approved signed test fixture or approved Step 4D.2B+ weight test is authorized.

---

## 9. Recommended Next Steps (Stopping at Step 4D.2A)

- Keep **all five engines** in their current fail-closed state (`DependencyUnverified` / `GatedAccessUnavailable`); do not modify `stt_provisioning.rs` specs, UI readiness flags, or permissions yet.
- Maintain approval hold before starting **Step 4D.2B** (`qwen3-asr` isolated runtime test) or any approved model weight manifest creation/download for Moonshine forward-pass CPU benchmarking.

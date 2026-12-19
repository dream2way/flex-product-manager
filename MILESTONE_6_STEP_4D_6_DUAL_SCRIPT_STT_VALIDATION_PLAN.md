# MILESTONE 6 – STEP 4D.6
## Dual-Script Tamil STT Validation Planning & Legal Decision Audit

**Date:** 2026-12-18  
**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Audit Posture:** Strictly **READ-ONLY** technical planning and legal decision preparation. Zero production files, dependencies, configurations, environments, caches, credentials, or licenses were modified, downloaded, installed, accepted, or executed.

---

## 1. Executive Summary

Following maintainer confirmation that **both Mixed-Script Tamil-English AND Romanized Tanglish** STT outputs are mandatory—alongside Latin-script English preservation, exact numeric digit formatting, punctuation, and long-form CPU reliability—and with **`Prahaladha/hima-asr-ONNX` legal status UNDECIDED**, this plan establishes the technical validation blueprint and legal decision gates required before any future runtime validation:

1. **Dual-Output Contract:** Every eligible utterance must support two distinct, non-interchangeable representations:
   - **Mode 1 — Mixed-Script Tamil-English:** Tamil words in NFC Tamil Unicode (`U+0B80–U+0BFF`), spoken English words preserved in Latin script, approved numeric digit formatting, and punctuation.
   - **Mode 2 — Romanized Tanglish:** Spoken Tamil words transliterated into Romanized Tamil, spoken English words preserved in their **original English spelling** (never phonetically altered), and identical numeric digit & punctuation policy.
2. **Core Architectural Finding (Shared Internal Transcript + Selective Rendering):** Generating Romanized Tanglish directly via an unanchored end-to-end Tanglish ASR (e.g., `Dhanush66-rv` LoRA at `56.4%–68.2%` synthetic WER) or blindly transliterating mixed text corrupts English spellings and mixes spelling variants. Instead, **Approach 4 (Mixed-Script Canonical Transcript → Separate Output Rendering + Deterministic Pure-Python ITN)** cleanly separates Tamil-script spans (`U+0B80–U+0BFF`) for deterministic Tamil-only Romanization while keeping `[A-Za-z]` English tokens and `[0-9]` numeric expressions invariant across both views.
3. **Legal Status Separation:** `Prahaladha/hima-asr-ONNX` (`int8`/`q4`) remains **`Legally Undecided` / `Technically ConditionalCandidate`** because its decoder derives from `google/gemma-3-270m` under the **Gemma Terms of Use** and **Prohibited Use Policy** (`NOTICE`). No legal opinion is rendered here; an authorized decision checklist is provided in Section 4. **Until an authorized decision is recorded, Hima-ASR remains unavailable for runtime validation.**
4. **No Existing Candidate Passes Unblocked Today:** Even excluding legal blockers, **zero** inspected open-weights candidates currently satisfy Mixed-Script + Romanized Tanglish + Numeric ITN + Punctuation + Windows x64 CPU offline constraints out-of-the-box without additional pipeline components (deterministic ITN, Silero VAD, punctuation, or authorized legal/gated clearance).

---

## 2. Confirmed Dual-Output Product Contract

### 2.1 Behavior Matrix Across Speech & Lexical Categories

| Input Category | Mode 1: Mixed-Script Tamil-English (Expected) | Mode 2: Romanized Tanglish (Expected) | Contract Invariant |
|---|---|---|---|
| **Tamil-only speech** | `"நாளைக்கு காலை பத்து மணிக்கு சந்திப்போம்."` → with ITN: `"நாளைக்கு காலை 10:00-க்கு சந்திப்போம்."` *(policy-dependent)* | `"Naalaikku kaalai 10:00-kku sandhippom."` *(pending spelling standard)* | Zero English hallucination; Tamil vowel signs/pulli preserved in Mode 1. |
| **Tamil + English words (Tanglish)** | `"நான் link-அ WhatsApp-ல send பண்ணிட்டேன்."` *(suffix policy TBD)* | `"Naan link-a WhatsApp-la send pannitten."` | English words (`link`, `WhatsApp`, `send`) retain exact English spelling in **both** modes. |
| **English-only phrases embedded in Tamil** | `"அவங்க reportல please check the Q3 revenue என்று எழுதி இருந்தாங்க."` | `"Avanga report-la please check the Q3 revenue endru ezhuthi irundhaanga."` | Embedded English clauses must NOT be translated to Tamil or Tamilized (`"ப்ளீஸ் செக்"` fails). |
| **Romanized Tamil speech** *(speaker reads/speaks Tamil in casual style)* | Transcribed to Tamil Unicode + English Latin (e.g., `"எப்படி இருக்கீங்க bro?"`). | `"Eppadi irukkeenga bro?"` | Audio is spoken Tamil/Tanglish; output script follows selected Mode 1 or Mode 2. |
| **Mixed Tamil-English technical terms** | `"API timeout ஆகிடுச்சு, server log check பண்ணு."` | `"API timeout aagiduchu, server log check pannu."` | Technical tokens (`API`, `timeout`, `server`, `log`) remain exact Latin in both modes. |
| **Product names & brand names** | `"iPhone 16 Pro மற்றும் Adobe Premiere Pro"` | `"iPhone 16 Pro matrum Adobe Premiere Pro"` | Canonical brand casing/spelling preserved where supported; never Tamilized (`"ஐபோன்"` fails if brand policy requires Latin). |
| **Acronyms & abbreviations** | `"USOC, FBI, GST, PDF, Dr. மலர்"` | `"USOC, FBI, GST, PDF, Dr. Malar"` | Acronyms remain uppercase Latin (`USOC`, `FBI`, `PDF`), never `"யூஎஸ்ஓசி"` / `"எஃபிஐ"`. |
| **Numeric digits (integers)** | `"மொத்தம் 36 ரன்கள் மற்றும் 10,000 பேர்."` | `"Moththam 36 runs-um 10,000 per."` | Arabic digits in both modes; identical ITN output. |
| **Dates, times, amounts, %, decimals** | `"18/12/2026 அன்று காலை 10:30 AM-க்கு ₹1,500-ல் 12.5% தள்ளுபடி (3.5 kg)."` | `"18/12/2026 andru kaalai 10:30 AM-kku ₹1,500-la 12.5% thallubadi (3.5 kg)."` | Exact symbols (`₹`, `%`, `.`, `:`, `/`) and numeric equivalence across both modes. |
| **Punctuation & sentence boundaries** | Sentence-ending `.` / `?`, clause commas, proper Latin casing, coherent chronological segments across >3 min audio. | Identical sentence punctuation and segment boundaries across Mode 1 and Mode 2. | Long-form VAD must not drop or loop clauses across boundaries. |

*(Note: Romanized Tanglish spellings above illustrate colloquial Tanglish; exact Romanization scheme—ISO-15919 vs deterministic ASCII phonetic vs colloquial—is an explicit open policy decision in Section 3.)*

---

## 3. Open Product Policy Questions (Unresolved — Do Not Guess)

1. **Q1 — Romanization Orthography Standard (Mode 2):**
   - *Option A (Reversible ISO-15919 / Diacritic):* `nāḷaikku`, `tamiḻ` — 100% deterministic and lossless, but unfamiliar to everyday desktop/chat users.
   - *Option B (Lossless-to-ASCII Deterministic Phonetic Map):* `naalaikku`, `tamil` / `tamizh`, `sandhippom` — clean ASCII readable by Tanglish users, deterministic from Tamil script, though regional spoken variants (`எப்படி` vs `எப்டி` *epdi*, `பண்ணு` vs `pannu`) vary unless canonicalized.
   - *Option C (Colloquial Social-Media Tanglish):* `epdi`, `irukinga`, `bday` — ambiguous (`irukinga` vs `irukkeenga` vs `irukkeengala`) and non-deterministic.
   - **Decision needed:** Which Romanization standard(s) define the Mode 2 reference and acceptable spelling tolerance?
2. **Q2 — Tamil Agglutinative Suffixes Attached to English Roots:**
   - Spoken forms like *“meeting-la”*, *“file-a”*, *“server-oda”*:
   - Mode 1 candidates: `"meeting-ல"` vs `"meeting ல"` vs `"meetingல"` vs `"மீட்டிங்ல"`.
   - Mode 2 candidates: `"meeting-la"` vs `"meeting la"` vs `"meetingla"`.
   - **Decision needed:** Standard delimiter (`-` hyphen vs space vs attached) for English stem + Tamil case marker.
3. **Q3 — Numeral Grouping & Date Format Policy:**
   - Indian numbering system (`₹1,00,000` / `₹1.5 lakh`) vs International (`₹100,000`).
   - Date rendering (`18/12/2026` vs `2026-12-18` vs `18 Dec 2026`).
4. **Q4 — Spoken Idiomatic `"ஒரு"` / `"a"` Disambiguation:**
   - Should non-quantitative Tamil `"ஒரு"` (*"ஒரு நிமிடம்"*, *"ஒரு நண்பர்"*) remain `"ஒரு"` / `"oru"`, while quantitative `"ஒரு லட்சம்"` / `"ஒரு கிலோ"` becomes `"1 லட்சம்"` / `"1 kg"`?
5. **Q5 — Loanword Classification Boundary:**
   - Which common assimilated English loanwords (e.g., `"போலீஸ்"` vs `"police"`, `"டாக்டர்"` vs `"Dr."`, `"கிலோமீட்டர்"` vs `"km"`) must be Latin vs acceptable in Tamil Unicode?
6. **Q6 — UI Delivery Mode:**
   - Are Mode 1 and Mode 2 generated simultaneously (dual-tab/toggle from one transcription job) or selected pre-transcription? *(Note: Approach 4 supports simultaneous zero-extra-inference toggling!)*

---

## 4. Hima-ASR Legal Decision Preparation & Checklist

### 4.1 Verified Repository & Licensing Facts (Read-Only Inspection)

- **Target ONNX Repository:** `https://huggingface.co/Prahaladha/hima-asr-ONNX`
  - **Immutable Revision:** `18fa854f8ecaf2f48fe7416035643f86da3834d8` (`gated: false`, `license: other`, `license_name: apache-2.0-and-gemma`).
- **Upstream PyTorch Repository:** `https://huggingface.co/Prahaladha/hima-asr`
  - **Immutable Revision:** `7f7fd3034a7fed7fdd1c752e3d83251ce0a7dd7b`.
- **Gemma 3 270M Base Dependency:** `https://huggingface.co/google/gemma-3-270m`
  - **Immutable Revision:** `9b0cfec892e2bc2afd938c98eabe4e4a7b1e0ca1` (`gated: manual`, `tags: ['license:gemma']`).
- **Verbatim `NOTICE` Findings (in both `hima-asr-ONNX` and `hima-asr`):**
  - Hima's own code, bridge, decision head, and weight deltas are licensed under **Apache License 2.0** (`LICENSE`).
  - Audio encoder initializes from `Qwen/Qwen3-ASR-1.7B` (**Apache License 2.0**).
  - Text decoder initializes from **Gemma 3 270M**: *"Gemma is provided under and subject to the Gemma Terms of Use found at `ai.google.dev/gemma/terms`. The writer part of every checkpoint here is a Model Derivative under those terms. If you use or pass on a checkpoint, the use restrictions in Section 3.2 of those terms apply to you (the Gemma Prohibited Use Policy: `ai.google.dev/gemma/prohibited_use_policy`)."*

### 4.2 Desktop Distribution & Compliance Implications (Informational — Not Legal Advice)

If Flex Product Manager (a commercial or distributed Windows desktop application) downloads, bundles, invokes, or provisions `Prahaladha/hima-asr-ONNX` to end users:
1. **Model Derivative Status:** The ONNX decoder (`decoder_model*.onnx*`) and embedding assets (`embed.npy`) are explicitly classified by the Hima `NOTICE` as a Gemma **Model Derivative**.
2. **Redistribution / Pass-Through Terms:** Gemma Terms of Use generally require passing through a copy of the **Gemma Terms of Use** to downstream recipients, binding recipients to Section 3.2 (**Gemma Prohibited Use Policy**), and preserving `NOTICE` / Apache-2.0 `LICENSE` + modification notices. (Unlike `MIT`/`Apache-2.0`, users cannot simply accept MIT/Apache alone; an end-user UI/EULA flow or provisioning-consent gate may be required if weights are fetched or bundled.)
3. **Commercial Use & Prohibited Use Policy:** While Gemma Terms of Use do not impose a blanket ban on commercial software, Section 3.2 prohibits unlawful, harmful, deceptive, or unlicensed regulated-profession uses and imposes downstream compliance obligations that legal counsel / the rights-owner must evaluate against Flex Product Manager's distribution model (on-demand user download from HF vs installer bundling).
4. **No Definitive Legal Opinion:** Only authorized legal counsel / the maintainer can confirm whether Flex Product Manager's intended offline Windows desktop provisioning and UI exposure satisfy `ai.google.dev/gemma/terms`.

### 4.3 Hima-ASR Legal Decision Checklist

> **Gate Rule:** Until **Approved by authorized reviewer** is signed below, `Prahaladha/hima-asr` and `Prahaladha/hima-asr-ONNX` remain **legally undecided** and **strictly unavailable** for runtime validation, provisioning, or code integration.

- **Status (Select One Only by Authorized Reviewer):**
  - `[ ]` **Approved by authorized reviewer** *(specify conditions: e.g., user-initiated download only vs bundled; EULA/Gemma ToU consent prompt required; `NOTICE` + `LICENSE` surface in UI)*
  - `[ ]` **Rejected** *(exclude all Gemma-derived models permanently; pursue non-Gemma MIT/Apache-2.0 track)*
  - `[X]` **Pending clarification** *(current state — awaiting legal/maintainer review of `ai.google.dev/gemma/terms` & `ai.google.dev/gemma/prohibited_use_policy` for Windows desktop distribution)*
- **Required Review Verification Items:**
  - `[ ]` Confirmed whether on-demand user download into `%LOCALAPPDATA%` triggers Gemma redistribution flow-down obligations.
  - `[ ]` Confirmed UI/About/Add-ons legal notice requirements for Apache-2.0 (`LICENSE` + `NOTICE`) and Gemma Terms of Use (`ai.google.dev/gemma/terms`).
  - `[ ]` Confirmed whether `Prahaladha/hima-asr-ONNX` revision `18fa854f8ecaf2f48fe7416035643f86da3834d8` requires explicit user click-through acceptance before download.
  - `[ ]` Confirmed commercial-product compatibility under Gemma Prohibited Use Policy Section 3.2.

---

## 5. Romanization Alternatives Evaluation (No Execution)

| Criterion | 1. Direct Romanized Tanglish ASR | 2. Tamil ASR + Deterministic Tamil Transliteration | 3. Mixed-Script ASR + Selective Tamil-Only Transliteration | 4. Shared Internal Canonical Transcript → Dual Renderer |
|---|---|---|---|---|
| **Tamil word preservation** | **Poor** (`Dhanush66-rv` LoRA `76.9%` mono Tamil WER; high ambiguity) | **High** for Tamil words (`ada-stt` `3.7–9.2%` CER) | **High** if mixed ASR preserves Tamil Unicode cleanly | **Highest** (Mode 1 uses canonical transcript directly; Mode 2 transliterates `U+0B80–U+0BFF` runs only) |
| **English token preservation** | **Poor** (acoustic confusion corrupts English spellings; no anchor) | **Fails** if Tamil ASR Tamilizes English (`0/84` on `ada-stt`: `FBI`→`எஃபிஐ`→`ehpiyai`!) | **High** (`[A-Za-z]` tokens bypassed untouched in Mode 2) | **High** (English tokens stay identical Latin in both Mode 1 and Mode 2) |
| **Code-switch boundaries** | **Poor** (`58%` boundary errors reported in `Dhanush66-rv`) | **Fails** without English-preserving ASR | **High** (Unicode block boundary `U+0B80–U+0BFF` vs ASCII cleanly isolates switches) | **High** (single decode guarantees identical wording & boundaries across both outputs) |
| **Proper nouns** | **Weak** (inconsistent phonetic spellings) | Tamil names deterministic; English brands fail if Tamilized | Preserves English brands in original spelling; Tamil names transliterated deterministically | Preserves English brands; consistent Tamil proper-noun rendering |
| **Regional & colloquial Tamil** | Trained only if colloquial Tanglish audio exists (scarce) | Captures whatever colloquial Tamil the ASR emits | Captures whatever colloquial Tamil the mixed ASR emits | Captures colloquial forms; **caveat:** orthographic Tamil (`பண்ணுகிறேன்`) vs spoken (`பண்றேன்`) transliterates differently |
| **Multiple Romanization spellings** | Uncontrolled stochastic spelling drift per run | Configurable rule table (ISO-15919 or ASCII phonetic) | Configurable rule table per Tamil span | **Best:** same transcript can even switch Romanization profiles without re-running ASR |
| **Numeric & punctuation preservation** | Weak | Requires ITN before/alongside transliteration | Preserves ITN digits/punctuation untouched (`[0-9]`, `P*`) | **Identical** digits & punctuation guaranteed across Mode 1 and Mode 2 |
| **Determinism & reversibility** | **Non-deterministic** across beam/models; irreversible | Deterministic & reversible (if ISO-15919) | Deterministic on Tamil spans; **irreversible** if colloquial lossy map used | Deterministic mapping from shared internal transcript; zero extra ASR inference |
| **Windows offline feasibility** | Poor (requires PyTorch/PEFT or unbuilt model) | High (pure-Python table; PyPI `open-tamil` is sdist-only, `indic-transliteration` Linux-only, `aksharamukha` AGPL-3.0) | **High** (~200-line pure-Python stdlib transliterator, zero extra wheels/DLLs!) | **High** (~200-line pure-Python renderer + pure-Python ITN, `<2 ms`, zero extra deps) |
| **Security & maintenance** | High training/maintenance cost; pickle risks in LoRA repos | Low security risk; `1` model to maintain | Low security risk; zero AGPL/sdist deps | **Lowest complexity:** 1 ASR model, 1 ITN engine, 1 pure-Python Romanizer |

**Key Insight:** Approaches 2 and 3 **collapse** if the underlying ASR transliterates English into Tamil script (as observed in Step 4D.4 on `ada-stt-tamil-74m`). Therefore, **Approach 4 built atop a Mixed-Script-capable ASR (Approach 3)** is the only design that satisfies *both* Mode 1 and Mode 2 without corrupting original English spellings.

---

## 6. Numeric and Punctuation Contract (ASR vs Deterministic ITN)

**Core Design Rule:** Separate **Speech Recognition (ASR)** from **Deterministic Inverse Text Normalization (ITN)**. Never use generative LLM rewriting for numbers, and **never invent, round, or silently alter an uncertain numeric value**—if an expression fails deterministic parsing or has ambiguous boundary grammar, pass the ASR spoken text through unchanged and flag low-confidence ambiguity if needed.

### 6.1 Explicit Rules & Test Cases (All 11 Required Classes)

| Class | Spoken Input Example | Deterministic ITN Rule & Boundary Guard | Expected Mixed-Script / Romanized Output |
|---|---|---|---|
| **1. Integers** | `"முப்பத்தி ஆறு ரன்கள்"`, `"one hundred twenty"` | Parse Tamil/English additive-multiplicative number phrases (`ஒன்று..கோடி`, `zero..billion`) into Arabic digits. Guard: standalone `"ஒரு"` before non-unit noun stays word unless policy Q4 specifies. | `36`, `120` |
| **2. Decimals** | `"மூன்று புள்ளி ஒன்று நான்கு"`, `"three point one four"` | Trigger on `"புள்ளி"` / `"point"` / `"dot"` flanked by valid integer + digit sequence; emit digit-by-digit after `.`. | `3.14` |
| **3. Currency** | `"ரூபாய் ஆயிரத்து ஐநூறு"`, `"fifty dollars"`, `"இரண்டு லட்சம் ரூபாய்"` | Prefix symbol (`₹`, `$`) when currency head/tail (`ரூபாய்`, `rupees`, `dollars`) binds to validated numeric phrase. | `₹1,500` (or `₹1,50,000` per Q3), `$50`, `₹2,00,000` |
| **4. Dates** | `"பதினெட்டு டிசம்பர் இரண்டாயிரத்தி இருபத்தாறு"`, `"May fifth twenty twenty six"` | Only normalize explicit `[day + month + year]` or `[month + day + year]` structures matching valid calendar bounds (`1..31`, valid month, `1900..2100`); uncertain fragments stay raw. | `18/12/2026` (or `18 Dec 2026` per Q3), `05/05/2026` |
| **5. Times** | `"காலை பத்து முப்பது"`, `"ten thirty PM"` | Bind `"மணி"` / `"AM"` / `"PM"` / `"o'clock"` with valid `0..23` hour and `0..59` minute pairs. | `10:30 AM` / `10:30 PM` |
| **6. Percentages** | `"பன்னிரண்டு புள்ளி ஐந்து சதவீதம்"`, `"twenty percent"` | Bind `"சதவீதம்"` / `"percent"` / `"percentage"` immediately following parsed integer/decimal. | `12.5%`, `20%` |
| **7. Phone-like sequences** | `"ஒன்பது எட்டு ஏழு ஆறு ஐந்து நான்கு மூன்று இரண்டு ஒன்று பூஜ்ஜியம்"` / `"nine eight seven six..."` | **Digit-string mode:** Sequences of `>=6` consecutive single-digit tokens (`0–9` / `"double"` / `"triple"` in English) concatenate digit-by-digit (`9876543210`), NEVER summed as `"98765..."` cardinal! | `9876543210` |
| **8. Measurements & units** | `"எண்பது கிலோமீட்டர்"`, `"five point five kg"` | Normalize numeric value + canonical unit abbreviation (`km`, `kg`, `cm`, `ml`, `MB`, `GB`) only on explicit unit lexicon match. | `80 km`, `5.5 kg` |
| **9. Tamil number words** | `"நூற்று இருபத்தாறு"`, `"இருபத்தி நான்கு"` | Full Tamil compound numeral grammar (`ஒன்று`..`கோடி`, inflectional stems `ஆயிரத்து`, `நூற்று`, `இருபத்தி`, `முப்பத்தி`). | `126`, `24` |
| **10. English number words** | `"two thousand twenty four"`, `"fifteen"` | Standard English cardinal/decimal parser without altering surrounding English words (`"one of the"` → keep `"one"`). | `2024`, `15` |
| **11. Mixed Tamil-English numbers** | `"five point two லட்சம்"`, `"twenty five ரூபாய்"`, `"M sixteen"` | Cross-lingual multiplier composition (`<EN_num> + <TA_scale>` e.g. `5.2 * 100000` or `5.2 lakh`) + alphanumeric code guard (`M16` vs `"M 16"`). | `5.2 lakh` / `₹5,20,000`, `₹25`, `M16` |
| **Punctuation & Boundaries** | Long pause / rising WH-word (`என்ன`, `எப்படி`, `ஏன்`, `what`, `how`) | Prefer ASR native punctuation (`<\|pnc\|>`) if model produces it reliably; otherwise lightweight offline ONNX punctuation model or conservative boundary periods/question marks—never inject synthetic content words. | Proper `.` / `?` / `,` |

---

## 7. Unified Benchmark Design (Zero Execution / Zero Downloads Now)

### 7.1 Single Speaker-Disjoint Evaluation Corpus Specification

Every candidate must be evaluated on the **exact same audio clips** with **two parallel ground-truth references per eligible clip** (`ref_mixed` and `ref_romanized`):

- **Required Categories (13 Mandatory Slices):**
  1. Clean conversational Tamil *(real spontaneous dialogues, separated from read speech)*.
  2. Clean read Tamil *(FLEURS `ta_in`, OpenSLR 65, Kathbath unseen, IISc-MILE unseen — speaker & sentence disjoint from any candidate training data!)*.
  3. Tamil with English nouns & technical terms (`API`, `database`, `invoice`, `deploy`).
  4. Sentence-level and word-level Tamil-English code-switching (`"call பண்ணி update கொடுங்க"`).
  5. English-only phrases embedded inside Tamil sentences.
  6. **Romanized Tanglish reference slice** *(parallel `ref_romanized` annotation on all Tamil/Tanglish clips, plus native speaker colloquial Tanglish spelling acceptability set)*.
  7. Tamil personal/place/brand names and technical jargon.
  8. All 8 Numeric sub-classes (integers, currency, decimals, percentages, dates, times, phone-like digit sequences, measurements & mixed TA-EN numerals).
  9. Fast (`>75th` percentile chars/s) vs slow (`<25th` percentile) speech; Male vs Female balanced.
  10. Regional accents (Sri Lankan, Chennai, Madurai, Kongu — *only* where verified speaker-origin metadata exists) & colloquial Tamil.
  11. Background noise (`10 dB` / `5 dB` SNR) & telephony (`8 kHz`, `300–3400 Hz`), tagging real vs derived audio separately.
  12. Long-form audio (`3–15 min` continuous with `0.5s–3.0s` pauses).
  13. Silence & non-speech (`32+` clips: digital silence, HVAC hum, keyboard noise, music).

### 7.2 Required Metrics & Licensing / Privacy Rules

- **Accuracy Metrics (computed identically per slice with `n` and 95% CIs):**
  - **Mode 1:** NFC Tamil CER & WER (vowel signs + pulli kept), **English-token exact Latin accuracy** (case-insensitive & cased), **code-switch boundary accuracy** (accuracy at `[Tamil↔English]` transition tokens), **numeric exact-match accuracy** (per sub-class, kept separate from spoken-word equivalence), punctuation F1.
  - **Mode 2:** **Romanized Tamil CER/WER** against primary `ref_romanized` **AND** multi-variant / phonetic-normalized consistency score (to handle valid colloquial spelling variants fairly without hiding English corruption), plus **original-English-token exact preservation** and **numeric exact-match**.
  - **Robustness & Compute (future authorized runtime step):** Empty-output rate, silence hallucination rate, long-form omission/repetition rate, cold-start time, warm median/range RTF (5+ reps), Peak Working Set, Peak Private Bytes.
- **Dataset Licensing & Privacy:** Only public `CC0` / `CC BY` / `CC BY-SA` datasets (verifiable license headers + SHA-256 manifests) or consented studio test recordings with zero PII/secrets and zero third-party cloud uploads. Exclude any dataset with missing/unverified license (e.g., `Venujan007`) or unverified speaker overlap with model training data.

---

## 8. Candidate Comparison Matrix (Separate Technical vs. Legal Classifications)

| Candidate | Technical Capability | Mixed-Script | Romanized Tanglish | Numeric ITN | Licensing Status | Windows CPU Feasibility | Security Status | Technical Class. | Legal Class. | Remaining Validation Req. |
|---|---|---|---|---|---|---|---|---|---|---|
| **`abishek-aiml/ada-stt-tamil-74m`** | Verified mono Tamil (`3.7–9.2%` CER) | **Fails** (`44.4%` CER, `0/84` EN) | **No** | **Fails** (`0/199`) | **`MIT`** (Clear) | **Verified** (`0.155–0.202` RTF, `1.52 GiB` commit) | Passed w/ caveats (`10/24` no PEP 740; `cudnn64_9.dll` load; VAD mandatory) | **`TechnicalInsufficientStandalone`** *(Conditional mono-Tamil leg only)* | **`Cleared`** (`MIT`) | Cannot meet Req 2/3/4 standalone; needs ITN + mixed model. |
| **`Prahaladha/hima-asr-ONNX`** (`int8`/`q4`) | `0.46B` Qwen3+Gemma3 (`17.4%` claimed; `36.4–37.5%` SPRING-INX) | **Documented** (`style="mixed"`) | **No** (needs Mode 2 renderer) | **Partial** (`LMN` digits kept; accuracy unverified) | **`apache-2.0-and-gemma`** (**Gemma ToU** — *Undecided*) | **High** (ONNX Runtime CPU, no PyTorch; Mac M4 bench only) | Clean `.transcribe()` if local dir; `.head` uses dynamic `importlib` | **`TechnicalConditionalCandidate`** | **`LegallyUndecided`** *(Gemma ToU)* | Legal clearance; Win x64 CPU bench; Tanglish/ITN/long-form/punct tests. |
| **`Dhanush66-rv/whisper-small-tanglish-lora`** | Poor (`68.2%` synth WER on `1,500` clips) | Poor (`56.4%` synth WER, `41%` lang conf.) | Partial / noisy | **No** | **`MIT`** (Clear) | Low-Med (PyTorch + PEFT + `967 MB` base) | `training_args.bin` pickle; PEFT PEP 740 missing | **`Reject`** | **`Cleared`** (`MIT`) | Excluded on severe quality deficit. |
| **`spark-ux` / `bodhan-ai/indic-transcribe-flex`** | `1.2B` Canary (`10.8%` VOI claimed; **`46.5–50.5%` SPRING-INX**) | Claimed (`mixed`) | Claimed (`romanised`) | Claimed (`itn`), card warns errors | `spark-ux`: **Invalid/stripped**; `bodhan-ai`: **Gated `401` + Bodhan API restriction** | **Very Low** (`4.89 GB` `float32` PyTorch, `45s` cap, Linux/GPU target) | Violates `FPM_TRUST_REMOTE_CODE=0` (`custom_code`); `401` gated upstream | **`TechnicalBlocked`** *(Unquantized 4.9 GB fp32 / custom_code)* | **`LegallyBlocked`** *(Stripped mirror / Gated Bodhan License)* | Excluded unless official ONNX `int8` + license + `trust_remote_code`-free driver exist. |
| **`TriLinSL/nemotron-3.5-asr-streaming-si-ta-en-480h`** | `480h` inaccessible; `165h` `33.79–47.58%` Tamil WER | Unverified | **No** | **No** | **`401` Unauthorized** (`165h`: `other` / OpenMDW-1.1) | **Incompatible** (`NeMo` Linux-only) | `.nemo` pickle + `2.5 GB` `weights.pt` pickle | **`TechnicalBlocked`** *(NeMo Win incompatible)* | **`LegallyBlocked`** *(`401` / unspecified `other`)* | Excluded. |
| **`AI4Bharat IndicConformer`** | Monolingual `ta` (or per-lang ONNX `600M`) | **No** | **No** | **No** | **`MIT` / `gated: auto` (`401`)** | `.nemo` incompatible; `600M` ONNX unverified | `401` gated + `trust_remote_code=True` | **`TechnicalInsufficient`** *(No Tanglish/ITN)* | **`BlockedGated`** *(`401`)* | Excluded. |
| **`abishek-aiml/ada-stt-tamil-244m`** | Bilingual mono `ta`+`en` (`9.6%` CER / `9.0%` WER) | **Untested** | **No** | **No** (words) | **`MIT`** (Clear) | High (CT2 `int8`, `248 MB`) | Same CT2/FW PEP 740 caveats as 74M | **`Reject`** *(Fails Req 2/4/E)* | **`Cleared`** (`MIT`) | Lacks intra-sentence Tanglish & digits. |
| **`Badri0510/thedal-tamil-lora`** | Unknown dataset, 0 evals | Unverified | Unverified | **No** | **`Apache-2.0`** | Low (PyTorch + PEFT) | Pickle checkpoint files | **`Reject`** | **`Cleared`** | Excluded (undocumented/unverified). |

---

## 9. Recommended Architecture

### 9.1 Dual-Script Architecture (Design-Only)

```
Audio (16 kHz) ──▶ [1. Silero VAD (<=15s–30s chunks, min_silence tuned)]
                         │
                         ▼
               [2. Mixed-Script Code-Switch ASR Engine (ONNX CPU, offline)]
                   ├─ Track A (if Gemma ToU approved): Hima-ASR-ONNX (int8/q4, style="mixed")
                   └─ Track B (if Gemma ToU rejected): Clean-room MIT/Apache-2.0 mixed-script ONNX/CT2 model
                         │
                         ▼  (Canonical Mixed-Script Transcript: Tamil Unicode + Original English Latin)
               [3. Deterministic Pure-Python Tamil+English ITN (zero pynini, zero LLM hallucination)]
                         │
                         ├─▶ Output 1: Mixed-Script Tamil-English + Digits + Punctuation
                         └─▶ [4. Selective U+0B80–U+0BFF Tamil-Only Pure-Python Romanizer]
                                  └─▶ Output 2: Romanized Tanglish + Original English Spelling + Digits + Punctuation
```

- **Why this satisfies all constraints:**
  - Respects `SttTorchPolicy::CpuOnlyBaseline`, `FPM_TRUST_REMOTE_CODE=0` (if local driver wraps ONNX sessions directly), `DisabledSttCredentialProvider`, and `OfflineVerification`.
  - Guarantees **100% consistency** between Mixed-Script and Romanized outputs (same words, same exact English spellings, same ITN digits, zero second-pass ASR cost).
  - Eliminates sdist/Linux-only/AGPL transliteration dependencies (`open-tamil`, `indic-transliteration`, `aksharamukha`) and `pynini` build failures.

## 10. Runtime-Validation Prerequisites (Before Any Future Step 4D.7+)

1. **Maintainer Policy Sign-Off (Section 3):** Resolve Q1 (Romanization orthography), Q2 (agglutinative hyphenation), Q3 (numeral grouping/dates), Q4 (`ஒரு` rule), and Q5 (loanwords).
2. **Authorized Hima Legal Decision (Section 4.3):** Record explicit `Approved` or `Rejected` decision on Gemma Terms of Use (`Prahaladha/hima-asr-ONNX`).
3. **Speaker-Disjoint Dual-Reference Benchmark Construction (Section 7):** Assemble verified `CC0`/`CC BY` audio + dual `ref_mixed` & `ref_romanized` transcripts + numeric/code-switch test cases.
4. **Pure-Python Deterministic ITN & Selective Romanizer Spec:** Finalize and unit-test rules without touching production code until approved.
5. **Security Pinning & Local Driver Audit:** Lock all Windows x64 wheels with `--require-hashes` (preferring PEP-740-signed packages like `av==19.1.0`), verify local-folder-only ONNX execution (`hima_onnx.py` without `head_np.py`), and enforce hard audio duration/memory caps.

---

## 11. Security and Licensing Blockers

1. **Hima-ASR Gemma Terms of Use Pending:** `Prahaladha/hima-asr-ONNX` decoder derives from `google/gemma-3-270m` (`gated: manual`); legal decision is undecided (`Pending clarification`).
2. **No Unencumbered MIT/Apache-2.0 Mixed-Script Engine:** `ada-stt-tamil-74m/244m` fail English preservation and digits; `Dhanush66-rv` LoRA has `68.2%` synthetic WER and `training_args.bin` pickle.
3. **Gated / Custom-Code / NeMo Blockers:** `bodhan-ai/indic-transcribe-flex`, `TriLinSL/...-480h`, and `AI4Bharat IndicConformer` return `HTTP 401`, violate `FPM_TRUST_REMOTE_CODE=0` (`custom_code`), carry commercial API restrictions or unspecified `other` licenses, or rely on Linux-only NeMo / `.nemo` pickle deserialization (`spark-ux` stripped upstream license files).
4. **PyPI Transliteration Packaging & License Blockers:** `open-tamil==1.1` is sdist-only (violates `--only-binary=:all:`), `indic-transliteration==2.7.4` has only Linux wheels, and `aksharamukha==2.3` is GNU AGPL-3.0.
5. **Missing PEP 740 Provenance:** `onnxruntime`, `ctranslate2`, `faster-whisper`, `peft`, `sentencepiece`, and `soundfile` lack PyPI PEP 740 attestations.

---

## 12. Next-Step Recommendation

**STOP here.** Present Section 3 (Open Product Policy Questions) and Section 4.3 (Hima Legal Decision Checklist) to the maintainer/legal reviewer.
- **If Hima Legal = Approved:** Proceed (only upon explicit user authorization) to design the speaker-disjoint dual-reference benchmark and run an isolated Step 4D.7 Windows x64 CPU validation of `Prahaladha/hima-asr-ONNX` (`int8`/`q4`) + pure-Python ITN + selective Romanizer.
- **If Hima Legal = Rejected:** Do not attempt runtime validation of Hima; instead authorize a clean-room MIT/Apache-2.0 Tanglish data curation + Whisper/Conformer fine-tuning/ONNX-export plan.

---

## 13. Files Inspected and External Sources

- **Local Workspace Reports (Read-Only):**
  - [MILESTONE_6_STEP_4D_4_ADA_TAMIL_RUNTIME_VALIDATION_REPORT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4D_4_ADA_TAMIL_RUNTIME_VALIDATION_REPORT.md)
  - [MILESTONE_6_STEP_4D_5_STT_PRODUCT_READINESS_AUDIT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4D_5_STT_PRODUCT_READINESS_AUDIT.md)
  - [MILESTONE_6_STEP_4D_3_TAMIL_STT_FEASIBILITY_AUDIT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4D_3_TAMIL_STT_FEASIBILITY_AUDIT.md)
  - [MILESTONE_6_STEP_4B_REPORT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4B_REPORT.md), [MILESTONE_6_STEP_4C_REPORT.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4C_REPORT.md)
- **External Read-Only Text & APIs Inspected:**
  - `Prahaladha/hima-asr-ONNX` (`18fa854f8ecaf2f48fe7416035643f86da3834d8`: `NOTICE`, `LICENSE`, `README.md`, `hima_onnx.py`)
  - `Prahaladha/hima-asr` (`7f7fd3034a7fed7fdd1c752e3d83251ce0a7dd7b`: `NOTICE`, `README.md`)
  - `google/gemma-3-270m` (`9b0cfec892e2bc2afd938c98eabe4e4a7b1e0ca1`: HF API metadata `gated: manual`, `license: gemma`), plus Gemma Terms of Use (`ai.google.dev/gemma/terms`) & Prohibited Use Policy (`ai.google.dev/gemma/prohibited_use_policy`) documentation search
  - PyPI JSON & PEP 740 endpoints for `open-tamil==1.1`, `indic-transliteration==2.7.4`, `aksharamukha==2.3`
  - Step 4D.5 verified candidate metadata (`ada-stt-tamil-74m/244m`, `Dhanush66-rv/whisper-small-tanglish-lora`, `spark-ux` & `bodhan-ai/indic-transcribe-flex`, `TriLinSL/nemotron-3.5-asr-*`, `ai4bharat/indicconformer_*`, `Badri0510/thedal-tamil-lora`).

---

## 14. Explicit Read-Only Verification

Confirmed:
- **Zero production source files (`src/`, `src-tauri/`, `tests/`), dependencies, `Cargo.toml`/`Cargo.lock`, `package.json`/lockfiles, configurations, UI, IPC, or readiness states were modified.**
- **Zero packages, models, model weights, or datasets were downloaded; zero `pip install`, inference, training, or fine-tuning was executed.**
- **Zero host or managed Python environments (`%LOCALAPPDATA%\com.independent.flexproductmanager\python_envs`, `stt_models`) or model caches were modified.**
- **Zero license terms were accepted, zero gated models were enabled, and `FPM_TRUST_REMOTE_CODE` was not altered.**
- **Zero previous milestone reports were modified; only [MILESTONE_6_STEP_4D_6_DUAL_SCRIPT_STT_VALIDATION_PLAN.md](file:///C:/Users/Admin/Downloads/flex-product-manager/MILESTONE_6_STEP_4D_6_DUAL_SCRIPT_STT_VALIDATION_PLAN.md) was created.**

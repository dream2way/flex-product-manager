# Day 12 — Release Artifact Manifest

- **Scope:** Phase H verification of built standalone executable and Windows installer bundles.
- **Environment:** `Windows 10 Pro` `26H2` (`Build 26300.10251`, `x64`), `MSVC 19.52.37032`, `rustc 1.100.1`, `tauri-cli 2.13.1`, `vite 8.4.4`, `node v26.14.0`, `WebView2 159.0.4402.55`.
- **Commands Executed:** `npx.cmd tauri build --no-bundle` (`1m 22s`, exit `0`), `Get-FileHash`, `Get-AuthenticodeSignature`.

## 1. Current Day 12 Artifact

| Field | Exact Observed Value |
|---|---|
| **File Name** | `flex-product-manager.exe` |
| **Path** | `C:\Users\Admin\Downloads\flex-product-manager\src-tauri\target\release\flex-product-manager.exe` |
| **Size** | `17,110,528` bytes |
| **Version** | `0.1.0` (`Flex Product Manager`, `com.independent.flexproductmanager`) |
| **Architecture** | `x86_64` |
| **Build Timestamp** | `2026-12-19T12:41:02+05:30` |
| **SHA-256 (Day 12)** | `4CE58FCD9E64EA7A3CC2823D7B023B88DECCE664B80778B323E241CC3DF15A5D` |
| **Authenticode Status** | **`NotSigned`** (Signing cert unavailable) |
| **Validation Status** | Standalone build & host checks pass (`READY FOR LOCAL TESTING`); live VM runtime unverified |

## 2. Historical Binary SHA-256 Archive (Preserved)

| Day | Timestamp | Size | SHA-256 | Authenticode |
|---|---|---:|---|---|
| **Day 11** | `2026-12-19T12:30:15+05:30` | `17,110,528` | `C90617AEC13413E96F459934972221407C34D08F1FBC5C2B16F2BB724744870A` | `NotSigned` |
| **Day 10** | `2026-12-19T12:22:25+05:30` | `17,110,528` | `439021ED76B79025232AB4073C18F8EA9E8B062567B8F79EEE989D01570529D5` | `NotSigned` |
| **Day 9** | `2026-12-19T12:07:30+05:30` | `17,110,528` | `6121F30936FC57248EE9597489BB5B6C98A057E10C4A6CE592EFFB3F62D10993` | `NotSigned` |
| **Day 8** | `2026-12-19T11:52:55+05:30` | `17,110,528` | `A135434E7C218E69E56EF5DFA87FC577000ABEBF93F60B5603C7632AA8385568` | `NotSigned` |
| **Day 7** | `2026-12-19T11:44:13+05:30` | `17,110,528` | `ABC439651F300B1DB77584414FCAFE8B16287D4E396FE088C17CBA3452F73DF4` | `NotSigned` |

## 3. Installer Artifacts (`MSI` & `NSIS`)

- **Evidence Paths:** `src-tauri\target\release\bundle\` absent (`BundleDirExists: False`).
- **Results:** **MSI: NOT GENERATED**, **NSIS: NOT GENERATED**.
- **Blockers / Remediation / Remaining Risks:** WiX `3.14` and NSIS `3.13` missing on offline host; no installer artifacts generated or VM-tested (`INS-01`..`08` `NOT RUN`).

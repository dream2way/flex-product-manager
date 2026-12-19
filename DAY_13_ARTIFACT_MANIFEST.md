# Day 13 Release Artifact Manifest

**Date:** 2026-12-19  
**Application:** `Flex Product Manager` (`0.1.0`, `com.independent.flexproductmanager`)  
**Architecture:** `x86_64-pc-windows-msvc`

---

## 1. Current Local Release Artifact

| Artifact | Path | Size (bytes) | SHA-256 | Authenticode | Version | Status |
|---|---|---|---|---|---|---|
| **Standalone EXE** | `src-tauri\target\release\flex-product-manager.exe` | `17,110,528` | `1C1CA76B87F3FD88756AC1080286AA0E6C6012096C61D32245B5D6AF6ACBF7F7` | `NotSigned` | `0.1.0` | **GENERATED LOCALLY** (`2026-12-19T13:04:39.0388122+05:30`) |
| **MSI Installer** | `src-tauri\target\release\bundle\msi\...` | — | — | — | `0.1.0` | **NOT GENERATED** (`WiX missing locally`) |
| **NSIS Installer** | `src-tauri\target\release\bundle\nsis\...` | — | — | — | `0.1.0` | **NOT GENERATED** (`NSIS missing locally`) |

---

## 2. Historical Binary SHA-256 Chain

| Day | SHA-256 | Notes |
|---|---|---|
| **Day 7** | `ABC439651F300B1DB77584414FCAFE8B16287D4E396FE088C17CBA3452F73DF4` | Day 7 baseline rebuild |
| **Day 8** | `A135434E7C218E69E56EF5DFA87FC577000ABEBF93F60B5603C7632AA8385568` | Day 8 rebuild |
| **Day 9** | `6121F30936FC57248EE9597489BB5B6C98A057E10C4A6CE592EFFB3F62D10993` | Day 9 packaging readiness |
| **Day 10** | `439021ED76B79025232AB4073C18F8EA9E8B062567B8F79EEE989D01570529D5` | Day 10 reproducibility build |
| **Day 11** | `C90617AEC13413E96F459934972221407C34D08F1FBC5C2B16F2BB724744870A` | Day 11 rebuild |
| **Day 12** | `4CE58FCD9E64EA7A3CC2823D7B023B88DECCE664B80778B323E241CC3DF15A5D` | Day 12 rebuild |
| **Day 13** | `1C1CA76B87F3FD88756AC1080286AA0E6C6012096C61D32245B5D6AF6ACBF7F7` | Day 13 rebuild (`tauri build --no-bundle`) |

> Note: Identical `17,110,528`-byte PE size across Days 12–13 with distinct SHA-256 reflects non-deterministic compiler/build timestamps inside MSVC/Cargo release linking.

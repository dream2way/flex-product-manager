# Day 11 — Release Artifact Manifest

**Project:** `C:\Users\Admin\Downloads\flex-product-manager` (`v0.1.0`)  
**Audit Date:** 2026-12-19  
**Toolchain:** `rustc 1.100.1`, `MSVC 19.52.37032 x64`, `tauri-cli 2.13.1`, `vite 8.4.4`, `node v26.14.0`

---

## 1. Current Standalone Release Binary

| Field | Exact Observed Value |
|---|---|
| **Artifact Path** | `C:\Users\Admin\Downloads\flex-product-manager\src-tauri\target\release\flex-product-manager.exe` |
| **Build Command** | `npx.cmd tauri build --no-bundle` (exit `0`, `1m 23s`) |
| **File Size** | `17,110,528` bytes |
| **Product / File Version** | `0.1.0` (`Flex Product Manager`, `com.independent.flexproductmanager`) |
| **Architecture** | `x86_64` (`stable-x86_64-pc-windows-msvc`) |
| **Authenticode Status** | **`NotSigned`** |
| **Build Timestamp** | `2026-12-19T12:30:15+05:30` |
| **Current SHA-256 (Day 11)** | `C90617AEC13413E96F459934972221407C34D08F1FBC5C2B16F2BB724744870A` |

*(Reproducibility note: SHA-256 differs across rebuilds due to standard Windows PE/COFF timestamps & MSVC/LLVM link metadata; bit-for-bit reproducibility is NOT claimed.)*

## 2. Historical Binary SHA-256 Archive (Preserved)

| Phase | Build Timestamp | Size (Bytes) | SHA-256 | Authenticode |
|---|---|---:|---|---|
| **Day 10** | `2026-12-19T12:22:25+05:30` | `17,110,528` | `439021ED76B79025232AB4073C18F8EA9E8B062567B8F79EEE989D01570529D5` | `NotSigned` |
| **Day 9** | `2026-12-19T12:07:30+05:30` | `17,110,528` | `6121F30936FC57248EE9597489BB5B6C98A057E10C4A6CE592EFFB3F62D10993` | `NotSigned` |
| **Day 8** | `2026-12-19T11:52:55+05:30` | `17,110,528` | `A135434E7C218E69E56EF5DFA87FC577000ABEBF93F60B5603C7632AA8385568` | `NotSigned` |
| **Day 7** | `2026-12-19T11:44:13+05:30` | `17,110,528` | `ABC439651F300B1DB77584414FCAFE8B16287D4E396FE088C17CBA3452F73DF4` | `NotSigned` |

## 3. Installer Artifacts (`MSI` & `NSIS`)

| Target | Expected Path | Status | Reason |
|---|---|---|---|
| **MSI (`wix`)** | `src-tauri\target\release\bundle\msi\*.msi` | **NOT GENERATED** | `bundle\` absent; `candle.exe` / `light.exe` (WiX `3.14`) unavailable offline. |
| **NSIS (`nsis`)** | `src-tauri\target\release\bundle\nsis\*.exe` | **NOT GENERATED** | `bundle\` absent; `makensis.exe` (NSIS `3.13`) unavailable offline. |

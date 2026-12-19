# Day 9 — Release Artifact Manifest

**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Build Date:** 2026-12-19  
**Configured Product Version:** `0.1.0` (`Flex Product Manager`, `com.independent.flexproductmanager`)  
**Target Architecture:** `x86_64` (`stable-x86_64-pc-windows-msvc`)

---

## 1. Generated Artifacts

| Artifact Name | File Path | Size (Bytes) | SHA-256 | Version | Arch | Bundle Type | Authenticode Status | Build Timestamp |
|---|---|---|---|---|---|---|---|---|
| **flex-product-manager.exe** *(Current Day 9)* | `src-tauri\target\release\flex-product-manager.exe` | `17,110,528` | `6121F30936FC57248EE9597489BB5B6C98A057E10C4A6CE592EFFB3F62D10993` | `0.1.0` | `x86_64` | `--no-bundle` Win32 PE executable | **`NotSigned`** | `2026-12-19T12:07:30+05:30` |

### Historical Executable Record *(Superseded by Day 9 `tauri.conf.json` Rebuild)*
- **Day 8 EXE SHA-256:** `A135434E7C218E69E56EF5DFA87FC577000ABEBF93F60B5603C7632AA8385568` (`2026-12-19T11:52:55+05:30`, `17,110,528` bytes, `NotSigned`).
- **Day 7 EXE SHA-256:** `ABC439651F300B1DB77584414FCAFE8B16287D4E396FE088C17CBA3452F73DF4` (`2026-12-19T11:44:13+05:30`, `17,110,528` bytes, `NotSigned`).

---

## 2. Missing / Unbuilt Installer Bundles

| Bundle Target | Configured Path Expectation | Status | Exact Cause |
|---|---|---|---|
| **NSIS Installer (`nsis`)** | `src-tauri\target\release\bundle\nsis\*.exe` | **Not Generated** | Missing `makensis.exe` (`NSIS 3.13`); offline Tauri bundler download failed (`io: No such host is known. (os error 11001)`). |
| **MSI Installer (`msi`)** | `src-tauri\target\release\bundle\msi\*.msi` | **Not Generated** | Missing `candle.exe` / `light.exe` (`WiX Toolset v3.14`); offline Tauri bundler download failed (`io: No such host is known. (os error 11001)`). |

---

## 3. Embedded Executable Verification Status

- Standalone release binary `src-tauri\target\release\flex-product-manager.exe` built and verified (`17,110,528` bytes, `FileVersion: 0.1.0`, `ProductName: Flex Product Manager`, SHA-256 `6121F30936FC57248EE9597489BB5B6C98A057E10C4A6CE592EFFB3F62D10993`).
- Embedded installer payload verification (`INS-07`) remains **NOT RUN** because no `.msi` or NSIS installer container could be generated on the offline host without WiX/NSIS installed.

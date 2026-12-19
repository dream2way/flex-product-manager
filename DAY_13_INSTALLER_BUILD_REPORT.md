# Day 13 Installer Build Report

**Date:** 2026-12-19  
**Configuration Inspected:** `src-tauri\tauri.conf.json` (`0.1.0`, `com.independent.flexproductmanager`)  
**Installer Build Status:** **`NOT GENERATED LOCALLY`** *(CI build pending remote push & runner execution)*

---

## 1. Bundle Configuration Verified in `src-tauri\tauri.conf.json`

| Field | Configured Value |
|---|---|
| `productName` | `Flex Product Manager` |
| `version` | `0.1.0` |
| `identifier` | `com.independent.flexproductmanager` |
| `bundle.active` | `true` |
| `bundle.targets` | `["msi", "nsis"]` |
| `windows.digestAlgorithm` | `"sha256"` |
| `windows.allowDowngrades` | `false` |
| `windows.webviewInstallMode` | `{"type": "downloadBootstrapper", "silent": true}` |
| `windows.nsis` | `installMode: "currentUser"`, `installerTarget: "x86-unicode"`, `installerIcon: "icons/icon.ico"`, `startMenuFolder: "Flex Product Manager"`, `compression: "lzma"` |
| `windows.wix` | `language: "en-US"`, `upgradeCode: "e85be962-1f3b-5c73-9452-fc6e3fb58837"` (preserved unchanged) |

---

## 2. Local Toolchain & Bundle Directory Status

| Artifact / Tool | Observed State | Status |
|---|---|---|
| `candle.exe` (WiX) | `MISSING` on local PATH | **BLOCKED LOCALLY** |
| `light.exe` (WiX) | `MISSING` on local PATH | **BLOCKED LOCALLY** |
| `makensis.exe` (NSIS) | `MISSING` on local PATH | **BLOCKED LOCALLY** |
| `src-tauri\target\release\bundle` | `Test-Path == False` | **`MSI: NOT GENERATED`**, **`NSIS: NOT GENERATED`** |

---

## 3. CI Workflow Packaging Design & Installer Validation Plan

- `.github/workflows/day13-windows-release-validation.yml` checks for actual `candle.exe`, `light.exe`, and `makensis.exe` paths in `runner_env` and runs `npx.cmd tauri build --bundles <targets>` only for verified installed bundlers (logging `INSTALLER BUILD BLOCKED` if absent rather than downloading from unverified mirrors).
- Installer runtime scenarios **`INS-01` through `INS-08`** (`DAY_9_INSTALLER_TEST_PLAN.md`) remain **`NOT RUN`** until:
  1. `.msi` / `.exe` installers are produced cleanly on the Windows CI runner (or with approved local WiX 3.14 + NSIS 3.13), and
  2. A disposable Windows 10/11 x64 VM is available to execute interactive install, upgrade, uninstall, downgrade, and cleanup tests.

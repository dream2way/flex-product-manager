# PHASE 3A – Interactive UI & Persistence Audit Report

**Target Application**: `C:\Users\Admin\Downloads\flex-product-manager` (`flex-product-manager.exe` v0.1.0, Tauri v2 + Rust + React 19 + TypeScript + Vite 8)  
**Scope**: Interactive UI, navigation, controls, log drawer, window resizing, and local JSON settings persistence across restarts. Live authentication, real downloads, licensing, Adobe registry/filesystem writes, and external API integrations remain intentionally unimplemented/mocked.

---

## 1. Test Methodology & Environment

1. **Automated DOM & Layout Audit (Edge Headless CDP against Vite dev server `http://localhost:1420/`)**:
   - Verified all 7 screens (`Home`, `Panels`, `Add-ons`, `Fix`, `Permissions`, `Settings`, `Help`), Login Gate UI preview, sidebar badges, segmented controls, switches, inline input bars, modal/toast notifications, Technical Details drawer, and viewport resizing (`1120x740`, `900x620`, `760x580`, `1440x900`).
2. **Rust Backend Unit Tests (`cargo test`)**:
   - Verified `storage::tests::roundtrip_settings_json` including UTF-8 BOM tolerance in `settings.json`.
3. **Live Windows Desktop Executable Testing (`flex-product-manager.exe` + REA `observe_native_ui`)**:
   - Verified WebView2 window creation (`HWND`, `TITLE='Flex Product Manager'`), native UIA tree + pixel screenshots, and restart persistence via `%APPDATA%\com.independent.flexproductmanager\settings.json`.

---

## 2. Screen-by-Screen & Navigation Audit

| Screen / Element | Controls Tested | Result (Post-Fix) |
|---|---|---|
| **Sidebar Navigation** | All 7 items (`Home`, `Panels`, `Add-ons`, `Fix`, `Permissions`, `Settings`, `Help`), `aria-current="page"`, live badges (`home`, `addons`, `fix`, `permissions`) | **PASS** — Switches view, sets `aria-current="page"`, persists `last_page` to `settings.json`. |
| **Account Summary Card** | Clickable card at bottom of sidebar | **PASS** — Navigates to `Settings`. |
| **Home** | `Refresh`, `Check now`, `Refresh license`, `Update`, `Uninstall`, `Unlock with key` inline bar (`Unlock` empty validation + `Cancel`), `Get license`, 3 computer tiles (`Set up`, `Review`, `Manage`) | **PASS (Mock/Stub)** — Refresh animates status bar + toast; stubbed actions open informational modals; empty license key triggers validation toast. |
| **Panels** | `Refresh`, `Flex · 2` / `Other makers · 1` segmented tabs, `CEP Debug Mode` pill, `Uninstall` | **PASS (Mock/Stub)** — Tab switch updates list (`Sample Third-Party Panel` under Other makers); `CEP Debug Mode` pill reflects persisted setting. |
| **Add-ons** | `Refresh`, 5 filter tabs (`All`, `Local Models`, `Plug-ins`, `Flex Apps`, `Runtimes & Tools`), `Show all Whisper sizes` toggle, `Enter key` inline bar (`Cancel` + empty validation), `Save token` empty validation, `Open folder` / `Open Whisper cache` links, model/plugin/app/runtime buttons | **PASS (Mock/Stub)** — All 5 segmented filters isolate their matching sections; Whisper expansion reveals Medium/Small/Base/Tiny; Nemitrix & HF key inputs validate empty input. |
| **Fix** | `Check again`, `Fix everything`, dynamic `Adobe CEP PlayerDebugMode` check + `Enable Debug Mode`, `Review runtimes` navigation, Python interpreter `Use this` / `Reset to system default`, Desktop report / CEP logs links | **PASS (Mock/Stub)** — Disabling CEP Debug Mode in Settings updates Fix check to `Attention` with `Enable Debug Mode` button; clicking `Review runtimes` opens `Add-ons` on `Runtimes & Tools`; Python selection persists to `settings.json`. |
| **Permissions** | `Refresh`, `Grant access` inline guide toggle, `I switched it on` / `Mark unchecked`, `Close guide` | **PASS (Persisted)** — Inline guide opens smoothly without a blocking modal; confirming `flexwheel` updates pill to `Marked enabled`, decrements sidebar badge (`4 -> 3`), and persists to `settings.json`. |
| **Settings** | `Refresh`, `Sign out (Login preview)`, `CEP PlayerDebugMode` toggle switch, `Check for updates`, `Auto Captions STT Models Folder` (`Change` + `Save path`), cache `Open` buttons (`Whisper`, `Background Removal`, `AI Image`), `Reset JSON` | **PASS (Persisted/Stub)** — CEP switch, STT folder path, and `Reset JSON` update local `settings.json` and sync across screens. |
| **Help** | 4 static informational cards | **PASS** — Renders Phase 2 scope, deferred Phase 3 notice, AI models, and troubleshooting guide cleanly. |
| **Login Gate Preview** | `Continue with Google`, email input + `Send verification code`, 6-digit OTP step + `Change email`, `Return to Mock Workspace` | **PASS (Preview)** — Transition between email and OTP step works; auth buttons show Phase 2 disabled notice. |
| **Status Bar & Technical Details Drawer** | Status dot + text, progress bar during refresh, `Technical details` / `Hide technical details` toggle, `Copy log`, `Clear`, `Hide` | **PASS** — Drawer opens/closes cleanly, displays timestamped frontend + backend `pm-log` events, clears entries, and persists `technical_drawer_open`. |

---

## 3. Window Resizing & Layout Responsiveness

Tested viewports: `1120x740` (default), `900x620` (configured minimum window dimensions in `tauri.conf.json`), `760x580` (narrower than minimum), and `1440x900` (large).

- `docOverflowX`: `false` across all tested sizes.
- `mainOverflowX`: `false` across all tested sizes.
- `scrollOverflowX`: `false` across all tested sizes.
- `clippedButtons`: `[]` (0 clipped buttons across all screens and sizes).
- Below `860px` width, `.tiles` stacks into a single column (`grid-template-columns: 1fr`) and `.page-head` wraps cleanly.

---

## 4. Settings Persistence Verification Across Restarts

1. **Rust Unit Test (`cargo test`)**:
   - `storage::tests::roundtrip_settings_json` passed (`1 passed; 0 failed`), verifying write, reload, and UTF-8 BOM-prefixed `settings.json` parsing.
2. **Real Desktop App Restart (`flex-product-manager.exe`)**:
   - Seeded `%APPDATA%\com.independent.flexproductmanager\settings.json` with `cep_debug_mode: false`, `stt_models_dir: "C:\\Temp\\MockModels"`, `active_python_path: "C:\\Python311\\python.exe"`, `confirmed_permissions: {"flexwheel": true}`, `show_all_whisper: true`, `last_page: "settings"`, and `technical_drawer_open: true` (using PowerShell `Set-Content -Encoding UTF8`, which includes a UTF-8 BOM).
   - Launched `flex-product-manager.exe` and inspected the live window via `observe_native_ui` (`PID=2300`, `HWND=1903410`):
     - Opened directly to **Settings** (`last_page`).
     - `CEP PlayerDebugMode` switch rendered **OFF**; `Fix` badge automatically incremented to **`2`**; `Permissions` badge automatically decremented to **`3`**.
     - `Auto Captions STT Models Folder` displayed **`C:\Temp\MockModels`**.
     - `Technical details` drawer opened on startup showing `[INFO] Loaded local settings (existing JSON) from C:\Users\Admin\AppData\Roaming\com.independent.flexproductmanager\settings.json` and `Ready · phase2-mock-shell`.

---

## 5. Bugs Found & Fixed During Phase 3A

1. **UTF-8 BOM Crash / Startup Status Hang (`src-tauri/src/storage.rs`, `src/App.tsx`) — FIXED**:
   - *Symptom*: When `settings.json` contained a UTF-8 BOM (`\u{feff}`, e.g. from Windows PowerShell/Notepad), `serde_json::from_str` failed, and `Promise.all([getRuntimeEnv(), loadPersistedSettings()])` aborted before `setRuntimeEnv()`, leaving the status bar stuck on `Ready · initializing` and ignoring persisted settings.
   - *Fix*: Stripped leading `\u{feff}` in `storage::load_or_default` (with unit test coverage) and switched startup in `App.tsx` to `Promise.allSettled` so a corrupt `settings.json` logs an error toast and falls back to defaults without blocking `runtimeEnv`.
2. **`Fix` vs `Settings` CEP Debug Mode Desync (`src/App.tsx`, `src/screens/FixScreen.tsx`) — FIXED**:
   - *Symptom*: Toggling `CEP PlayerDebugMode` off in `Settings` did not update the `Adobe CEP PlayerDebugMode` diagnostic row on `Fix`.
   - *Fix*: Derived the `cep_debug` diagnostic check dynamically from `settings.cep_debug_mode` with a working `Enable Debug Mode` quick-fix button.
3. **`Fix` `"Review runtimes"` Target Tab (`src/screens/FixScreen.tsx`) — FIXED**:
   - *Symptom*: Clicking `Review runtimes` opened `Add-ons` on `All` instead of `Runtimes & Tools`.
   - *Fix*: Routed `onNavigate("addons", "runtimes")`.
4. **Blocking Modal on `Permissions > Grant access` (`src/screens/PermissionsScreen.tsx`, `src/App.tsx`) — FIXED**:
   - *Symptom*: Clicking `Grant access` opened a blocking modal over the newly revealed inline guide, preventing immediate access to `I switched it on`.
   - *Fix*: Replaced the blocking modal on `Grant access` with a non-blocking toast + log drawer entry while toggling the inline guide.
5. **Missing Documented Controls & Empty-Input Validation (`HomeScreen.tsx`, `AddonsScreen.tsx`, `SettingsScreen.tsx`) — FIXED**:
   - Added `Uninstall` stub button on owned installed products (`Home`), `Delete`/`Remove`/`Reinstall` stub buttons on ready models/binaries/plug-ins (`Add-ons`), `Open folder`/`Open Whisper cache` links (`Add-ons`), cache folder rows (`Settings`), `Refresh` + `Sign out` parity (`Settings`), `dirDraft` reset sync (`Settings`), empty-input toast validation (`Unlock`, `Save token`, `Activate`), and concurrent `Refresh` timer cleanup (`App.tsx`).
6. **Responsive & Accessibility Polish (`theme.css`, `Sidebar.tsx`) — FIXED**:
   - Added `aria-current="page"` on active sidebar buttons, `flex-wrap: wrap` on `.page-head`, and single-column `.tiles` stacking below `860px`.

---

## 6. Inventory of Mocked / Evidence-Needed Items (Deferred to Phase 3)

| Area | Current State | Required for Phase 3 |
|---|---|---|
| **Authentication** | `LoginPreviewScreen` UI preview only; workspace starts in `Mock session` | Google OAuth loopback & Email OTP integration + secure keyring session storage |
| **Product Catalog & Licensing** | Static `MOCK_PRODUCTS` (`Flex GUI Pro`, `Flex ULTIMATE`); `Unlock with key`, `Install`, `Update`, `Refresh license`, `Uninstall` open notice modals | Live `/api/pm?*` schemas, hardware `MachineGuid` registry query verification, bundle format/receipt handling |
| **Panels & Diagnostics** | Static `MOCK_PANELS`, `MOCK_FIX_CHECKS`, `MOCK_PYTHON_INTERPRETERS` | Real Adobe CEP `extensions/` XML scanner, `HKCU\Software\Adobe\CSXS.*` reader/writer, real Python probe, `flex.log` scanner |
| **Add-ons & Model Downloads** | Static catalog; `Download`, `Delete`, `Install`, `Open`, `Save token`, `Activate` open notice modals | Resumable HTTP downloader with SHA-256 verification, venv/pip runner, Hugging Face gated token handling |
| **Permissions & Self-Update** | Confirmation state persists to `settings.json`; OS privacy launch & ACL script stubbed; update check stubbed | Windows `icacls` elevation helper, `ms-settings:privacy` launcher, Tauri updater / signed release feed |

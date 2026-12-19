# PHASE 4B – Reference Feature Parity Audit & Implementation Roadmap

**Project**: `C:\Users\Admin\Downloads\flex-product-manager` (v0.1.0, Tauri v2 + Rust + React 19 + TypeScript + Vite 8)  
**Reference Target**: `Flex Product Manager 3.0.4` (`C:\Users\Admin\Downloads\Flex-Product-Manager-3.0.4-Windows-x64 (1).exe`)  
**Evidence Sources Reviewed**:
- Phase 1 Static Analysis & Architecture Report (`architecture_report.md`)
- Phase 3A Interactive UI & Persistence Audit (`PHASE_3A_AUDIT.md`)
- Phase 3B Session Handoff (`PHASE_3B_HANDOFF.md`)
- Phase 4A Security Audit (`PHASE_4A_SECURITY_AUDIT.md`)
- Current source code (`src/` and `src-tauri/src/`)

> [!IMPORTANT]
> **Parity Baseline**: During Phase 3B, mocked reference buttons and proprietary catalog entries were intentionally replaced with a clean-room local subset (`catalog.json`, local `.zip` package manager, read-only CEP/diagnostics/permissions). Reaching **1:1 functional parity** with the reference therefore requires restoring the full reference feature surface, adding missing Rust backend subsystems, and resolving external API & reference-evidence dependencies without inventing undocumented endpoints or copying proprietary code/assets.

---

## 1. Reference Feature Inventory & Parity Comparison (Steps 1 & 2)

Classification legend:
1. **Fully implemented and verified**
2. **Partially implemented**
3. **UI only**
4. **Mock implementation**
5. **Not implemented**
6. **Requires external API**
7. **Requires reference evidence**

| Feature Area | Reference Capability (`Flex Product Manager 3.0.4`) | Current Implementation (`flex-product-manager`) | Classification |
|---|---|---|---|
| **Login Gate Shell** | Full-screen `#login-view` startup gate blocking workspace until authenticated or session restored (`boot`). | `LoginPreviewScreen.tsx` reachable only via Settings `Login UI Preview`; workspace boots directly into local mode. | **UI only** |
| **Google OAuth (`auth_google`)** | Loopback HTTP listener `127.0.0.1:0/callback`, state nonce, `/api/auth/google/url`, browser launch, `session.json` token storage. | Shows modal `"Google OAuth loopback authentication is disabled in Phase 2."` | **Requires external API** *(also Not implemented in Rust)* |
| **Email OTP (`auth_email_send_otp`, `auth_email_verify_otp`)** | 2-step email + 6-digit OTP against `/api/auth/email/*` + `session.json` + account state hydration. | Local React state toggles OTP input step; verify button shows stub modal. | **Requires external API** *(UI only)* |
| **Sign Out & Account Refresh (`auth_sign_out`, `account_refresh`)** | Clears session, refreshes `/api/pm?action=me`, updates email, AI credits, entitlements, and `boot.products`. | No live account state, no `auth_sign_out`, no AI credits display in Sidebar/Settings. | **Requires external API** *(Not implemented)* |
| **Home — Product Catalog & Detection** | Dynamic server `boot.products` (`Flex GUI Pro`, `Flex ULTIMATE`, etc.), live install/version/receipt/lease status. | Local `catalog.json` (`ProductRegistryBackend` + `LocalCatalogService`), SemVer `is_version_newer`, CEP/local-pkg detection; `RemoteCatalogAdapter` is fail-closed. | **Partially implemented** *(local CRUD/detection works; remote `Requires external API`)* |
| **Home — License Activation & Offline Lease (`product_activate`)** | License key (`FLEX-XXXX-XXXX-XXXX-XXXX`) activation, `Refresh license`, offline 30-day `state/lease.json` + `lockout.json` bound to `MachineGuid`. | Removed in Phase 3B (previously stubbed in Phase 2); no license key bar, lease verification, or hardware ID binding. | **Requires external API** + **Requires reference evidence** |
| **Home — Product Install / Update / Repair / Uninstall (`product_install`, `product_uninstall`)** | `.flexbundle` (`FXB2` ChaCha20-Poly1305) download, ECDSA P-256 signature verification, `robocopy` elevated CEP install (`fpm_install.ps1`), `/api/pm?action=sign_receipt`, `.flex_pm_receipt.json`, uninstall. | `HomeScreen` has metadata edit/remove only (`catalog.json`); local `.zip` install exists under `Add-ons` (`app_local_data_dir/packages/`), not Adobe CEP deployment. | **Not implemented** *(CEP install/uninstall)* + **Requires external API** |
| **Home — 3 Computer Summary Tiles** | `Python Runtime` (`Set up` -> Fix), `Permissions` (`Review` -> Permissions), `Local AI Models` (`Set up`/`Manage` -> Add-ons > Local Models). | 3 tiles exist (`Adobe CEP Extensions` -> Panels, `Python Runtime & Fix` -> Fix, `Permissions & Packages` -> Add-ons) — labels/targets differ slightly. | **Partially implemented** |
| **Panels — CEP Discovery & Debug Pill (`panels_scan`)** | Scans User & Shared Adobe CEP `extensions/`, parses `CSXS/manifest.xml`, checks `CSXS.9..14` `PlayerDebugMode`, detects `.bak`/backup folders. | Implemented read-only in `panels.rs` (`quick-xml`, HKCU `CSXS.9..14`, `client/index.html`, backup tag). | **Fully implemented and verified** *(for read-only scan)* |
| **Panels — Maker Tabs, Receipt Verification & Uninstall (`panel_uninstall`)** | `Flex · N` vs `Other makers · N` tabs, `.flex_pm_receipt.json` `Verified`/`Unverified` badge, and panel `Uninstall` button (with UAC if shared). | Tabs are `All / User CEP / Shared CEP` instead of `Flex / Other makers`; no receipt verification; no `panel_uninstall` action (`Details` modal only). | **Partially implemented** |
| **Add-ons — Local `.zip` Package Manager** | Reference installs server-distributed `.aex` plug-ins, companion `.exe` apps, and model downloads. | Independently implemented local `.zip` SHA-256/zip-slip/stream-bounded validator, staging installer, removal, and cache folder inspector (`addons.rs`). | **Fully implemented and verified** *(independent Phase 3B capability)* |
| **Add-ons — 5 STT Engines (`stt_scan`, `stt_install`, `stt_remove`, `stt_save_token`, `stt_clear_token`, `stt_choose_folder`)** | Manages `qwen3-asr`, `moonshine`, `canary`, `indicconformer` (gated), `sravaani` (gated); creates per-engine Python venvs, installs packages, runs `--prefetch` mirror/HF downloads, manages HF token (`hf_token.txt`) & `stt_engines.json`. | Phase 3B shows `Cache Directories` and a notice that external downloads are disabled; no STT engine rows, no venv creation, no HF token UI/storage, no download engine. | **Not implemented** *(HF/GitHub mirror downloads & venv provisioning)* |
| **Add-ons — Whisper (10), Rembg ONNX (4), Diffusion (2), Helper Binaries (3)** | Resumable HTTP downloader (`Range`, SHA-256, `cancel_job`) for 10 Whisper `.pt`, 4 `rembg` `.onnx`, 2 SD models, `ffmpeg`/`yt-dlp`/`deno`, `Show all Whisper sizes`, per-row `Download`/`Resume`/`Delete`/`Cancel`. | Only inspects cache directory sizes/sample files on disk (`packages`, `stt_models`, `whisper`, `.u2net`, `huggingface`); no catalog rows, downloader, or `cancel_job`. | **Not implemented** |
| **Add-ons — 12 Adobe Native Plug-ins & 12 Companion Flex Apps (`addons_scan`, `app_install`, `app_open`, `plugin_install`, `plugin_remove`, `nemitrix_activate`)** | Installs/updates/removes 12 `.aex` plug-ins in MediaCore (`Flex Plugins`), launches/installs 12 Flex desktop apps, activates `Flex Nemitrix` (`NMX-XXXX-XXXX-XXXX`). | Shows notice `"External companion application downloads are not configured"`. | **Not implemented** + **Requires external API** |
| **Add-ons — 4 Python Feature Groups (`python_install_group`)** | `captions`, `bgremove`, `imagen`, `colour` dependency groups with missing-package inspection and `pip install` runner. | `Add-ons > Python & Runtimes` redirects to `Fix`; `diagnostics.rs` only probes `pip` and `ssl` (not `whisper`, `torch`, `moviepy`, `rembg`, `PIL`, `onnxruntime`, `diffusers`, `transformers`, `accelerate`, `numpy`, `cv2`). | **Partially implemented** *(basic Python discovery only)* |
| **Fix — System Diagnostics (`fix_scan`, `fix_apply`)** | Checks CSXS debug mode, duplicate panels, broken bundles/receipts/`secure_core.bin`, Python + feature modules, and `flex.log` crash signatures; per-check fix buttons + `Fix everything` (`fix_apply`). | Checks CSXS debug mode, duplicate CEP IDs, `CSXS/manifest.xml` + `client/index.html`, Python 3 (`pip`/`ssl`), CEP logs count, and models dir; **read-only only** (no `Fix everything`, no `Remove extra copies`, no `flex.log` error parsing). | **Partially implemented** |
| **Fix — Python Interpreter Discovery & Selection (`python_scan`, `python_choose`, `python_clear`)** | Discovers Python 3 interpreters, probes feature packages + SSL CA count, persists selection, resets to default. | Discovers via `where.exe`/`py.exe`/`%LOCALAPPDATA%\Programs\Python`, probes `pip`/`ssl`, persists `active_python_path` securely, and resets to default. Missing feature-module probing. | **Partially implemented** |
| **Fix — Support Report & Log Folder (`fix_support_report`, `fix_open_logs`)** | Saves `Desktop\Flex_Support_Report.txt`, opens Adobe CEP logs folder, `Contact support` (`mailto:support@captureflex.in`). | Exports report to `app_config_dir()/reports/` with preview & copy (`Help` screen); `Fix` screen has `Open CEP Logs` button; no Desktop export option or `mailto:` support link on `Fix`. | **Partially implemented** |
| **Permissions — Folder Writability & UAC ACL (`perm_scan`, `perm_grant_shared`)** | Checks shared Adobe CEP & MediaCore folders; requests UAC `icacls` elevation behind explicit confirmation. | Implemented in `permissions.rs` + `PermissionsScreen.tsx` + confirmation modal (live UAC execution deferred to VM). | **Fully implemented and verified** *(except live VM UAC run)* |
| **Permissions — CSXS Registry Control (`cep_debug_set`)** | Toggles `HKCU\Software\Adobe\CSXS.9..14` `PlayerDebugMode`. | Implemented in `permissions.rs` behind explicit modal confirmation (live write deferred to VM). | **Fully implemented and verified** *(code & unit-tested; live write deferred to VM)* |
| **Permissions — Windows ConsentStore & Tool Guides (`perm_open_pane`, `perm_confirm`)** | Reads `ConsentStore`, launches Windows Privacy panes, AND displays the 5 companion Flex tools (`Flex Wheel`, `FlexHelper`, `Flex Dial`, `Flex Dynamic Notch`, `Flex AI`) with inline step-by-step guides + `I switched it on` confirmation. | Reads `microphone`/`webcam` `ConsentStore` and launches `ms-settings:privacy-*` behind modal confirmation; **removed** the 5 companion Flex tool guides from `PermissionsScreen.tsx` in Phase 3B. | **Partially implemented** *(OS ConsentStore works; 5 tool guides removed)* |
| **Settings — Persistence, Validation & Backup/Restore** | Persists `stt_engines.json` (`models_dir`), `chosen_python.txt`, `permissions_confirmed.json`, `hf_token.txt`. | Persists `settings.json` with strict path validation (`validate_directory_path`), Windows folder picker, and schema-v1 backup/restore + pre-restore snapshots. | **Fully implemented and verified** *(surpasses reference in backup/restore)* |
| **Settings — Account Card, Hardware ID & Cache Open Links** | Account card (`name`, `email`, `credits`, `Refresh`, `Sign out`), `Hardware Device ID` (`Verified` pill), cache `Open` buttons (`Whisper`, `Background Removal`, `AI Image`). | Account card replaced by `Local Mode & Future Server Adapter`; no `Hardware Device ID` / `MachineGuid` display; cache `Open` buttons moved to `Add-ons`. | **Not implemented** *(Account/Device ID)* + **Requires reference evidence** *(exact `reg.exe` MachineGuid key)* |
| **Settings & Home — Self-Update (`pm_check_update`, `pm_self_update`)** | Queries `/api/updates` (fallback GitHub `installer.json`), validates host allowlist & SHA-256, downloads installer, relaunches with `--wait-pid`, shows Home update banner & Settings badge. | Not implemented (`badgeKey: "settings"` hardcoded `0` in `App.tsx`). | **Not implemented** + **Requires external API** |
| **Help — Documentation & Environment Info** | 4 static informational cards (Direct Installation, Panel Troubleshooting, Local AI Models, Support contact). | Richer than reference: live Windows OS/build info, inventory counts, diagnostic report preview/export, workflow docs (omits CaptureFlex support links). | **Fully implemented and verified** *(clean-room variant)* |
| **Status Bar & Technical Log Drawer** | 30px status bar (`sdot`, stage text, `sprog`, `%`, `Technical details` toggle) + 165px collapsible drawer (`Copy log`, `Clear`, `Hide`, max 400 lines). | `StatusBar.tsx` + `LogDrawer.tsx` match exact heights (`30px` / `165px`), 400-line cap, `pm-log` event stream, and persistent open state. Missing live job progress events (`progress` / byte counts) from Rust jobs. | **Partially implemented** *(UI & logs complete; byte-level job progress events missing)* |
| **Panel-to-PM Local Relay (`relay/alive.json`, `relay/res_req_*`)** | Background relay allowing installed Adobe CEP panels to request STT/resource resolution from running PM. | Not implemented. | **Not implemented** + **Requires reference evidence** |
| **Two-Stage Self-Installer & Uninstaller (`--wait-pid`, ARP, Start Menu)** | Custom Rust stub extracts `FlexProductManager.exe` + `WebView2Loader.dll` to `%LOCALAPPDATA%\Programs\`, registers ARP uninstall entry, creates shortcut. | Standard Tauri build (`--no-bundle`); MSI/NSIS bundler disabled (`bundle.active: false`). | **Not implemented** |

---

## 2. Visual Parity Evaluation (Step 3)

### Reference Screenshot Availability
- **Unavailable Reference Evidence**: Actual screenshots of the running `Flex-Product-Manager-3.0.4-Windows-x64 (1).exe` UI have **not been captured or supplied** (Phase 1 static analysis did not execute the reference binary and requested screenshots of populated `Home`, `Panels`, `Fix`, `Permissions`, and native window chrome).
- **What IS Verified from Phase 1 Static Analysis** (`architecture_report.md` against extracted `index.html`, `/inter.woff2`, `/icon.png`, `/wordmark.png`) vs Current `src/styles/theme.css` & `tauri.conf.json`:

| Visual Dimension | Reference (Observed in Static Assets) | Current App (`flex-product-manager`) | Gap / Notes |
|---|---|---|---|
| **Window Dimensions** | Unknown statically (defined in `main.rs` machine code; not decompiled). | `1120x740`, `minWidth: 900`, `minHeight: 620`, `resizable: true`, standard native Windows titlebar (`tauri.conf.json`). | **Requires reference screenshot** to confirm exact default window size & custom/native titlebar chrome. |
| **Sidebar Width** | `208px` fixed (`architecture_report.md` §3.2). | `212px` fixed (`.sidebar` in `theme.css`). | **4px difference** (trivial CSS alignment). |
| **Color Palette** | Background `#0e0e11`, neon-green accent `#00ff55` (`architecture_report.md` §3). | `--bg: #0e0e11`, `--accent: #00ff55`, `--panel: #15151a`, `--panel2: #1b1b22`, `--line: #26262f`, `--ok: #4ecd8a`, `--warn: #e8a840`, `--bad: #e8575a`. | **Core palette matches**; secondary surface shades need screenshot verification. |
| **Typography** | Embedded `/inter.woff2` (`Inter`, 48,432 bytes). | `"Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif` (system fallback used because `inter.woff2` is not bundled locally). | **Missing bundled `Inter` font** (uses `Segoe UI` fallback on Windows). |
| **Brand / Icons** | Embedded `/icon.png` (13,976 B) + `/wordmark.png` (13,432 B) + inline SVG nav icons. | Clean-room geometric `F` `.brand-mark` + inline SVG icons (`Sidebar.tsx`). | Keep independent clean-room brand mark unless you supply your own non-proprietary logo. |
| **Spacing & Cards** | Card-based dark layout with flush item rows, status pills, tags, and hero banners. | `.page` (`24px 26px 14px`), `.card` (`15px 16px`), `.item-row` (`12px 15px`), `.hero` (`15px 16px`). | Visually audited at `1120x740`, `900x620`, `760x580`, `1440x900` in Phase 3A with 0 overflows. |
| **Buttons, Inputs, Modals, Dropdowns** | Primary `#00ff55` CTA, secondary `.sm`/`.xs`, `.link-btn`, `.switch` toggle, inline key inputs, segmented tabs, modals. | All implemented in `theme.css`, `Toast.tsx`, `ToggleSwitch.tsx`, `SegmentedControl.tsx` (`select` styling exists in `HomeScreen` form). | Need reference screenshots to verify exact button labels, badge positions, and Login Gate layout. |
| **Progress Indicators** | Bottom bar `#sprog` + `#spct` + per-row download progress bar (`.row-prog`, `.pbar`, byte counters). | `StatusBar` has `.sprog` + `%`; `theme.css` already defines `.row-prog`, `.pbar`, `.pbar.ind`, `.pmeta`, **but no screen currently renders per-row download progress**. | CSS exists; runtime wiring for per-row download/install progress is missing. |
| **Status Bar & Log Drawer** | `30px` bottom status bar + `165px` collapsible Technical Details drawer (400-line cap, `Copy log`, `Clear`, `Hide`). | `.statusbar` (`height: 30px`) + `.drawer` (`height: 165px`), 400-line cap, `Copy log`, `Clear`, `Hide`. | **Exact structural parity**; needs byte/stage progress events from backend tasks. |
| **Responsive Behavior** | Not statically verified in reference. | Single-column `.tiles` below `860px`, `flex-wrap: wrap` on `.page-head` & `.item-row`, `0` horizontal overflow down to `760x580`. | Verified in Phase 3A CDP audit. |

---

## 3. Functional Parity Specification — Buttons & Interactions (Step 4)

Every documented screen interaction, comparing **Expected (Reference)** vs **Current**, with backend requirements, missing implementation, required tests, and dependencies:

### 3.1 Login Gate (`LoginPreviewScreen.tsx`)
| Control / Interaction | Expected Behavior | Current Behavior | Backend Req & Missing Impl | Required Tests & Dependencies |
|---|---|---|---|---|
| **Startup Gate (`boot`)** | Restores `session.json` on boot; blocks workspace on `#login-view` if unauthenticated. | Boots straight into `Home`; Login screen is an optional preview. | `auth` module, `keyring` / encrypted session store, `boot` IPC command. | Unit tests for token load/expiry/fail-closed invalid session. Depends on backend auth API contract. |
| **`Continue with Google`** | Opens browser to OAuth URL, binds `127.0.0.1:0/callback`, validates `pm_nonce`, saves session. | Modal stub notice. | Local loopback HTTP listener (`tiny_http`/`tokio`), CSRF nonce check, browser launch, timeout/cancel handling. | Loopback callback integration test (nonce mismatch, timeout, valid code). Depends on external OAuth endpoints. |
| **`Send verification code`** | Calls `POST /api/auth/email/send-otp` with validated email, switches to OTP step. | Switches `otpStep` locally without API call. | HTTP client (`reqwest` + `rustls`), email validation, rate-limit/error surfacing. | Mocked HTTP client tests (200/400/429/network error). Depends on external OTP API. |
| **`Verify and sign in` / `Resend` / `Change email`** | Calls `POST /api/auth/email/verify-otp`, saves session, fetches user & product entitlements. | Modal stub notice (`Resend` missing). | OTP format validation (6 digits), session persistence, account bootstrap. | Negative tests (expired/wrong OTP), state reset on `Change email`. |

### 3.2 Sidebar & Global Shell (`Sidebar.tsx`, `StatusBar.tsx`, `LogDrawer.tsx`)
| Control / Interaction | Expected Behavior | Current Behavior | Backend Req & Missing Impl | Required Tests & Dependencies |
|---|---|---|---|---|
| **7 Nav Items + Badges** | Switches screens, shows live counts (`home` updates, `addons` updates, `fix` issues, `permissions` warnings, `settings` self-update). | Works for `home`, `fix`, `permissions`; `addons` & `settings` badges hardcoded `0`. | Wire `addons` update badge & `settings` self-update badge once update checks exist. | UI state tests for badge derivation. |
| **Bottom Account Card** | Shows `Signed in`, user email, AI credits; clicks to `Settings`. | Shows `Local Mode`, `phase3b-local`, `local-only` status; clicks to `Settings`. | Bind to authenticated `AccountState` (`email`, `credits`). | Render tests for signed-in vs local-only states. |
| **Status Bar & Progress (`sprog`, `spct`)** | Shows live backend task stage, `%`, byte progress, and `Technical details` toggle. | Shows stage/`%` during scan IPC calls; no streaming download progress events (`pm-progress`). | Add `pm-progress` event channel from Rust background jobs (downloads, venv pip installs, bundle installs). | Event emission & cancellation tests. |
| **Log Drawer (`Copy log`, `Clear`, `Hide`)** | Displays up to 400 lines (`[time] [LEVEL] msg`), copies, clears, persists open/closed. | Fully working. | None (preserve as-is). | Already verified in Phase 3A. |

### 3.3 Home (`HomeScreen.tsx`)
| Control / Interaction | Expected Behavior | Current Behavior | Backend Req & Missing Impl | Required Tests & Dependencies |
|---|---|---|---|---|
| **`Refresh` / `Check now`** | Refreshes account entitlements, catalog, and local CEP/package status. | Refreshes `catalog.json` + CEP scan; `Remote backend status` triggers fail-closed error modal. | Connect `RemoteCatalogAdapter` to live catalog/entitlement endpoint. | Adapter integration tests (valid JSON, 401, malformed JSON, timeout). Depends on external API. |
| **Self-Update Banner (`Update now`)** | Appears when newer PM release is available; triggers `pm_self_update`. | Not present. | `updater` module checking update feed + SHA-256 + `--wait-pid` relaunch. | Version compare, hash mismatch rejection, host allowlist tests. |
| **`+ Add catalog entry` / `Edit` / `Remove`** | N/A (clean-room Phase 3B local feature). | Fully implemented (`catalog.json`). | Preserve alongside remote catalog sync as local-override/offline support. | Verified in Phase 3B & 4A. |
| **Owned Product Actions (`Unlock`/`Refresh license`, `Install`/`Update`/`Repair`, `Uninstall`)** | Activates/refreshes offline lease (`lease.json`), downloads/verifies/installs `.flexbundle` to CEP (with UAC if shared), signs receipt, or uninstalls panel. | Not present on `HomeScreen`. | `activator` (lease verification + `MachineGuid`), `installer` (`.flexbundle` unpack + CEP install + receipt), `panel_uninstall`. | Cryptographic signature/decrypt tests, zip-slip/staging rollback tests, lease expiry tests. Requires external API + `.flexbundle`/receipt spec. |
| **Unowned Product Actions (`Unlock with key`, `Get license`)** | Inline `FLEX-XXXX-XXXX-XXXX-XXXX` validation -> `product_activate`; `Get license` opens store URL. | Not present on `HomeScreen`. | Key format validation, activation API call, allowlisted `open_url`. | Key format & rejected-URL tests. |
| **3 Computer Summary Tiles** | `Python Runtime` -> Fix, `Permissions` -> Permissions, `Local AI Models` -> Add-ons (`models`). | 3 tiles link to `panels`, `fix`, `addons`. | Align tile status copy & navigation targets once STT/models & permissions parity is restored. | UI routing check. |

### 3.4 Panels (`PanelsScreen.tsx`)
| Control / Interaction | Expected Behavior | Current Behavior | Backend Req & Missing Impl | Required Tests & Dependencies |
|---|---|---|---|---|
| **Segmented Filter (`Flex · N` / `Other makers · N`)** | Separates maker-owned panels from third-party panels. | Separates `All` / `User CEP` / `Shared CEP`. | Maker classification rule (bundle ID prefix / receipt presence) + keep User/Shared tag. | Unit tests classifying Flex vs third-party CEP manifests. |
| **Receipt Verification Pill (`Verified` / `Unverified`)** | Validates `.flex_pm_receipt.json` signature & hardware binding. | Shows `Manifest valid` / `No manifest.xml` / `Missing client/index.html` / `Manifest issue`. | Receipt schema + ECDSA P-256 verification helper. | Valid/tampered/expired receipt unit tests. Requires reference receipt format/public key. |
| **`Uninstall` (`panel_uninstall`)** | Removes selected CEP extension folder (confirmed; UAC if in `Program Files (x86)`). | Only `Details` modal (read-only). | Confirmed `uninstall_cep_panel` restricted strictly to canonicalized CEP root children (never arbitrary paths). | Traversal/symlink/confirmation failure tests; live shared uninstall tested in VM. |

### 3.5 Add-ons (`AddonsScreen.tsx`)
| Control / Interaction | Expected Behavior | Current Behavior | Backend Req & Missing Impl | Required Tests & Dependencies |
|---|---|---|---|---|
| **Filter Tabs (`All`, `Local Models`, `Plug-ins`, `Flex Apps`, `Runtimes & Tools`)** | Isolates matching sections. | Same 5 tab values; `apps` & `models` show local notice/caches instead of download catalogs. | Populate real section components backed by local/remote manifests. | Filter routing & state tests. |
| **Local `.zip` Validator & Installer** | N/A (Phase 3B clean-room feature). | Fully implemented & hardened in Phase 4A. | Preserve as-is for custom/offline bundles. | Verified in Phase 3B & 4A. |
| **STT Engines (5), Whisper (10), Rembg (4), Diffusion (2), Helpers (3)** | Scan disk readiness, resumable HTTP `Range` download with SHA-256 + `cancel_job`, `Delete`, HF token (`hf_token.txt` / keyring) for gated models, `Show all Whisper sizes`, per-engine Python venv + `--prefetch`. | Only `Cache Directories` inspection + `Create folder` + `Open folder`. | Resumable download manager (`reqwest` + `tokio` + `CancellationToken`), SHA-256 verifier, `keyring` token storage, venv/pip runner, catalog definitions. | Partial-download resume test, SHA-256 mismatch cleanup, cancellation cleanup, gated 401/403 handling. Requires verified download URLs/manifests. |
| **12 Native Plug-ins & 12 Companion Apps** | Scan MediaCore `.aex` & installed apps; `Install`/`Update`/`Remove`, `Open` app, `Flex Nemitrix` `NMX-...` activation. | Notice only. | Local `.aex`/app scanner (`Program Files\Adobe\Common\Plug-ins\7.0\MediaCore\Flex Plugins` & install paths), confirmed install/remove, `open_app` allowlist. | Scanner unit tests, path/ID allowlist tests. Requires external distribution API & Nemitrix spec. |
| **4 Python Feature Groups (`captions`, `bgremove`, `imagen`, `colour`)** | Inspect missing Python modules per group; `Install`/`Update` via `pip` with streamed output. | Redirects to `Fix`. | Extend `diagnostics.rs` Python probe to inspect feature packages; add confirmed `python_install_group` subprocess streamer. | Module-probe parsing test, pip failure/cancellation test. |

### 3.6 Fix (`FixScreen.tsx`)
| Control / Interaction | Expected Behavior | Current Behavior | Backend Req & Missing Impl | Required Tests & Dependencies |
|---|---|---|---|---|
| **`Check again`** | Scans CSXS debug, duplicates, bundle integrity + receipts, Python + feature modules, `flex.log`. | Scans CSXS debug, duplicates, `manifest.xml` + `client/index.html`, Python (`pip`/`ssl`), log count. | Add `flex.log` crash signature scanner + feature-module readiness check + optional `secure_core.bin`/receipt check. | Log parser tests (sample crash signatures, missing log dir). |
| **Per-check Fixes & `Fix everything` (`fix_apply`)** | `Enable Debug Mode`, `Remove extra copies`, `Open Python Download`, or batch `Fix everything`. | Read-only items; links to `Permissions` / `Settings`. | Confirmed remediation actions (`Enable Debug Mode` reusing `apply_csxs_debug_registry`, confirmed duplicate backup/removal, allowlisted Python download URL). | Fail-closed confirmation tests + duplicate removal safety tests (never delete outside CEP roots). |
| **Python Interpreter `Use this` / `Reset selection`** | Persists selected Python interpreter and re-scans. | Fully implemented & hardened in Phase 4A. | Extend probe JSON with feature module flags + SSL CA count. | Verified in Phase 4A. |
| **`Save support report to Desktop` / `Open Adobe CEP logs` / `Contact support`** | Writes `Desktop\Flex_Support_Report.txt`, opens CEP logs, opens `mailto:`. | Report export is on `Help` (`app_config_dir/reports/`); `Fix` has `Open CEP Logs`. | Add optional Desktop export action (validated local Desktop path, collision-safe) + `mailto:` support action. | Path validation & collision-safe write tests. |

### 3.7 Permissions (`PermissionsScreen.tsx`)
| Control / Interaction | Expected Behavior | Current Behavior | Backend Req & Missing Impl | Required Tests & Dependencies |
|---|---|---|---|---|
| **Shared Folders & `Grant ACL (UAC)…`** | Probes shared CEP & MediaCore; launches confirmed `icacls` via UAC. | Implemented (`permissions.rs`); live UAC/ACL deferred to VM. | Preserve; test live in disposable VM. | Phase 4A unit tests pass; VM test pending. |
| **CSXS Registry Toggle** | Confirmed HKCU `CSXS.9..14` `PlayerDebugMode` `"1"`/`"0"`. | Implemented (`permissions.rs`); live write deferred to VM. | Preserve; test live in disposable VM. | Phase 4A unit tests pass; VM test pending. |
| **Windows Privacy ConsentStore & Launch** | Reads `microphone`/`webcam` ConsentStore; confirmed launch of `ms-settings:privacy-*`. | Implemented & live-verified on host (read-only + launch/close). | Preserve. | Verified in Phase 4A. |
| **5 Companion Tool Guides (`Flex Wheel`, `FlexHelper`, `Flex Dial`, `Flex Dynamic Notch`, `Flex AI`)** | Displays capability needs, inline OS setup steps, and `I switched it on` confirmation persistence. | Removed in Phase 3B (previously present in Phase 2/3A). | Restore tool permission guide cards backed by `confirmed_permissions` in `settings.json` (plus `macOS only` tagging for `Flex Dial`). | UI guide toggle & persistence tests. |

### 3.8 Settings (`SettingsScreen.tsx`) & Help (`HelpScreen.tsx`)
| Control / Interaction | Expected Behavior | Current Behavior | Backend Req & Missing Impl | Required Tests & Dependencies |
|---|---|---|---|---|
| **Account Card, `Refresh`, `Sign out`, `Hardware Device ID`** | Displays signed-in account, credits, `Hardware Device ID` (`Verified` pill), `Refresh`, `Sign out`. | Shows local-only adapter status + `Login UI Preview` button. | Add `machine_guid` reader (exact registry key requires reference evidence or documented Windows `HKLM\SOFTWARE\Microsoft\Cryptography\MachineGuid` confirmation) + account state wiring. | Read-only MachineGuid test + signed-out state reset test. |
| **CEP Toggle, `Check for updates` / `Update now`** | Toggles preference (or confirmed registry) + checks `/api/updates` / update feed. | Toggles `settings.cep_debug_mode`; no self-update check. | Add `updater` module (`pm_check_update`, `pm_self_update`) behind allowlisted HTTPS hosts & SHA-256 verification. | Update manifest parser, host allowlist, SHA-256 mismatch tests. |
| **Directories, Cache `Open`, Backup & Restore** | Change/open STT models dir + open Whisper/Rembg/SD caches. | Validated STT dir picker + backup/restore (`settings.json` + `catalog.json`) + `Open config folder`. | Add quick `Open` buttons for model sub-caches if desired (reusing `open_existing_folder`). | Verified in Phase 3B & 4A. |
| **Help Cards & Diagnostics** | 4 static help cards. | Live OS/inventory info + `.txt` diagnostic preview/export + workflow docs. | Optionally add support contact links alongside existing live Help diagnostics. | Verified in Phase 3B. |

---

## 4. Implementation Roadmap (Step 5)

Each milestone below preserves existing Phase 3B/4A security invariants and requires unit + integration verification before moving to the next:

### Milestone 1 — Core UI & Visual Parity Alignment
- **Scope**:
  - Obtain reference screenshots from user (or confirm clean-room defaults where unavailable) and reconcile window defaults, `208px` vs `212px` sidebar, bundled `Inter` font (`@fontsource/inter` or local WOFF2), 3 Home computer tile labels, `Panels` maker tabs (`Flex` vs `Other makers`), `Permissions` 5 companion tool guides, and per-row `.row-prog` progress bar rendering.
  - Add Rust `pm-progress` event emitter for long-running background jobs with `cancel_job` support.
- **Dependencies**: User-supplied reference screenshots for pixel/chrome confirmation.

### Milestone 2 — Authentication & Session Security (`auth` + `keyring`)
- **Scope**:
  - Implement `src-tauri/src/auth.rs`: `boot`, Google OAuth loopback listener (`127.0.0.1:0/callback`, state nonce, 5-minute timeout), Email OTP send/verify, `auth_sign_out`, `account_refresh`.
  - Store session tokens in **Windows Credential Manager** (`keyring` crate) instead of plaintext `session.json` (or encrypted local fallback only if explicitly consented).
  - Activate `LoginPreviewScreen` as a real `LoginGate` when unauthenticated (while retaining an explicit offline/local mode option if configured).
- **Dependencies**: External auth API contract (`/api/auth/*`, `/api/pm?action=me`).

### Milestone 3 — Product Catalog, Licensing & Bundle Installation
- **Scope**:
  - Implement `RemoteCatalogAdapter` against verified catalog/entitlement API.
  - Add `Hardware Device ID` inspection + `product_activate` offline lease manager (`lease.json`) + `product_uninstall`.
  - Implement `.flexbundle` downloader/verifier/installer into User/Shared CEP directories (with confirmed UAC helper when targeting `Program Files (x86)`), plus `.flex_pm_receipt.json` verification on `Home` & `Panels`.
- **Dependencies**: External catalog/ticket/receipt APIs, bundle format/public key specification, and `MachineGuid` registry confirmation.

### Milestone 4 — Adobe CEP Management & Remediation (`Panels` & `Fix`)
- **Scope**:
  - Restore `Panels` `Flex` vs `Other makers` segmentation, receipt status pill, and confirmed `panel_uninstall`.
  - Extend `Fix` diagnostics with `flex.log` crash-signature scanning and confirmed `fix_apply` remediation (`Enable Debug Mode`, confirmed duplicate extension cleanup), plus optional Desktop support-report export.
- **Dependencies**: Disposable Windows VM for testing shared-folder uninstall/remediation.

### Milestone 5 — Python Management (`Fix` & `Add-ons > Runtimes`)
- **Scope**:
  - Extend `diagnostics.rs` Python probe to check the 11 feature modules (`whisper`, `torch`, `moviepy`, `rembg`, `PIL`, `onnxruntime`, `diffusers`, `transformers`, `accelerate`, `numpy`, `cv2`) and SSL CA store count.
  - Implement confirmed `python_install_group` (`captions`, `bgremove`, `imagen`, `colour`) with streamed `pip` logs and cancellation.
- **Dependencies**: Local Python 3 interpreter(s) + PyPI network access (or offline wheelhouse for testing).

### Milestone 6 — AI Model, Plug-in & Companion App Management (`Add-ons`)
- **Scope**:
  - Build a resumable HTTPS download manager (`reqwest` + `tokio`, `Range` resume, strict host allowlist, SHA-256 verification, `cancel_job`, `.row-prog` events).
  - Add catalog UI & management for the 5 STT engines (isolated venvs + `--prefetch`), 10 Whisper models, 4 `rembg` ONNX models, 2 SD models, 3 helper binaries (`ffmpeg`, `yt-dlp`, `deno`), 12 `.aex` MediaCore plug-ins (`Flex Nemitrix` key activation), and 12 companion Flex apps (`app_install`, `app_open`).
  - Store Hugging Face tokens securely via `keyring` (`stt_save_token`, `stt_clear_token`).
- **Dependencies**: Verified release/mirror URLs, manifest checksums, plug-in/app distribution API, and Nemitrix activation spec.

### Milestone 7 — Permissions, Relay IPC & Self-Update (`Permissions`, `Settings`, `Help`, Bundling)
- **Scope**:
  - Restore the 5 companion tool permission cards (`PermissionsScreen.tsx`), execute deferred VM tests for HKCU `CSXS.9..14` writes and `icacls` UAC elevation/rollback.
  - Implement panel-to-PM local relay service (`relay/alive.json`, `relay/res_req_*`) if CEP panel integration is required.
  - Implement `updater` (`pm_check_update`, `pm_self_update` with host allowlist + SHA-256 + relaunch) and enable Tauri MSI/NSIS installer bundling (`bundle.active: true`, real app icons).
- **Dependencies**: Verified update feed schema, Authenticode signing certificate (for public release), and disposable Windows VM.

---

## 5. Unavailable Reference Evidence & Open Decisions Needed Before Starting

Before beginning Milestone 1 / Milestone 2 implementation, please clarify or provide:
1. **Reference Screenshots**: Screenshots of the original `Flex Product Manager 3.0.4` across **Login Gate**, **Home** (populated), **Panels**, **Add-ons**, **Fix**, **Permissions**, **Settings**, and the **native window frame/titlebar** so Step 3 visual parity can be verified pixel-for-pixel.
2. **Backend API & Auth Authority**: Are you targeting your own new backend server (in which case we will design and implement your API contract), or do you have documented schemas/endpoints for `/api/auth/*`, `/api/pm?*`, `/api/updates`, `.flexbundle`, and Nemitrix activation?
3. **Distribution & Relay Scope**: Do you need the custom single-EXE self-extracting installer + Adobe panel `relay/` IPC, or standard Tauri MSI/NSIS installers (`npx tauri build`)?

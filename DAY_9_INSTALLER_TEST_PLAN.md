# Day 9 — Install, Upgrade & Uninstall Test Plan (`INS-01` .. `INS-08`)

**Project:** `C:\Users\Admin\Downloads\flex-product-manager` (`v0.1.0`)  
**Target Environment:** Clean Disposable Windows 10/11 x64 VM (`WINDOWS_VM_SETUP_GUIDE.md`)  
**Current Execution Status:** **`INSTALLER VALIDATION BLOCKED` — All 8 scenarios `NOT RUN` (Installer generation blocked by offline sandbox missing WiX/NSIS + no disposable Windows VM available).**

*(Notice: Zero installer scenarios are claimed passed prior to actual execution on a disposable Windows VM.)*

---

## `INS-01` — Fresh Installation (Per-User Default)

- **Preconditions:**
  - Clean disposable VM snapshot (`Baseline-Clean-StdUser-WebView2`), standard non-admin user (`vm-tester`).
  - Built NSIS/MSI installer verified against SHA-256 manifest.
- **Steps:**
  1. Copy installer into `C:\VMTestArtifacts\` inside VM and run without elevating to Administrator.
  2. Accept default per-user install location (`%LOCALAPPDATA%\Programs\Flex Product Manager\`).
  3. Inspect Start Menu folder (`Flex Product Manager`) and Add/Remove Programs (`HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\...`).
  4. Launch installed app from Start Menu and inspect `Help -> Version & Environment Information`.
  5. Confirm WebView2 Evergreen detection/bootstrapper behavior.
- **Expected Result:** Install finishes under standard user without UAC elevation; files owned by `vm-tester`; Start Menu shortcut launches v0.1.0 cleanly; WebView2 opens main UI with zero errors.
- **Actual Status:** **NOT RUN** (Missing NSIS/WiX build + Disposable VM unavailable).
- **Evidence Requirements:** Pre/post directory listing, `HKCU` uninstall key dump, Start Menu screenshot, launched app screenshot.

---

## `INS-02` — Existing Version Upgrade

- **Preconditions:** `INS-01` (`v0.1.0`) installed cleanly; user modified `settings.json` (`stt_models_dir`, `technical_drawer_open = true`, backup snapshot exported) in `%LOCALAPPDATA%\com.independent.flexproductmanager\`.
- **Steps:**
  1. Note existing settings & sibling files on Desktop and `%APPDATA%\Adobe\CEP\extensions\`.
  2. Run higher-version test installer (`0.1.1` test build or rebuild with identical WiX `upgradeCode` `e85be962-1f3b-5c73-9452-fc6e3fb58837`).
  3. Relaunch app and inspect Settings, Add/Remove Programs entry count (ensure no duplicate ARP entries), and sibling Adobe extensions.
- **Expected Result:** Application binaries updated in-place cleanly; single ARP entry present; `settings.json` & user backups preserved; unmanaged Adobe files untouched.
- **Actual Status:** **NOT RUN**.
- **Evidence Requirements:** `settings.json` hash before/after upgrade, ARP entry count capture, sibling CEP folder hash list.

---

## `INS-03` — Uninstall

- **Preconditions:** Application installed via `INS-01` / `INS-02`; app closed cleanly (zero background processes).
- **Steps:**
  1. Trigger uninstall via Windows Settings -> Installed Apps (`HKCU` uninstaller).
  2. Inspect `%LOCALAPPDATA%\Programs\Flex Product Manager\`, Start Menu folder, `HKCU` uninstall registry key.
  3. Inspect `%APPDATA%\Adobe\CEP\extensions\` and `%LOCALAPPDATA%\com.independent.flexproductmanager\`.
- **Expected Result:** Application-owned executable, shortcuts, and installer ARP registration are cleanly removed; unmanaged Adobe CEP extensions and third-party apps remain 100% untouched; user config retention matches configured installer policy cleanly.
- **Actual Status:** **NOT RUN**.
- **Evidence Requirements:** Post-uninstall `dir` capture of install target & Start Menu; `reg query` confirming ARP key removed; Adobe CEP verification.

---

## `INS-04` — Interrupted Installation

- **Preconditions:** Clean VM snapshot `Baseline-Clean-StdUser-WebView2`.
- **Steps:**
  1. Start installer inside VM.
  2. Cancel / terminate mid-copy before completion.
  3. Inspect `%LOCALAPPDATA%\Programs\` and ARP entries; test re-running clean install afterward.
- **Expected Result:** Installer reports cancellation/failure honestly; does not register a broken ARP entry or half-working Start Menu entry claiming success; clean retry succeeds afterward.
- **Actual Status:** **NOT RUN**.
- **Evidence Requirements:** Cancellation UI screenshot + disk/ARP inspection + retry log.

---

## `INS-05` — Installation Without Administrator Privileges

- **Preconditions:** Logged in as standard non-admin user (`vm-tester`) without Administrator password entry.
- **Steps:**
  1. Run NSIS (`installMode: "currentUser"`) installer without UAC elevation.
  2. Verify installer succeeds in `%LOCALAPPDATA%\Programs\`.
  3. If testing MSI per-machine or custom `Program Files` destination while declining UAC, verify installer fails cleanly without silent UAC bypass.
- **Expected Result:** Per-user NSIS succeeds without elevation; protected machine-wide targets reject standard user cleanly when UAC is declined.
- **Actual Status:** **NOT RUN**.
- **Evidence Requirements:** Standard-user `whoami /groups` output + installer completion / UAC refusal screenshots.

---

## `INS-06` — Reinstallation

- **Preconditions:** Completed `INS-03` clean uninstall.
- **Steps:**
  1. Re-run installer on the same VM user profile.
  2. Launch application and inspect `settings.json`, catalog, and environment discovery.
- **Expected Result:** Reinstall restores binaries & Start Menu shortcut cleanly without duplicate ARP entries or corrupted config loading.
- **Actual Status:** **NOT RUN**.
- **Evidence Requirements:** Post-reinstall launch screenshot & ARP entry verification.

---

## `INS-07` — Installer Integrity & Embedded Binary Verification

- **Preconditions:** Generated `.msi` / `.exe` installer artifact on host/VM.
- **Steps:**
  1. Compute SHA-256 of installer artifact and match against `DAY_9_RELEASE_ARTIFACT_MANIFEST.md`.
  2. Inspect Authenticode signature (`Get-AuthenticodeSignature` + `signtool verify /pa /v`).
  3. Extract or install inside VM and verify installed `flex-product-manager.exe` SHA-256 and `FileVersion` (`0.1.0`) match Day 9 build output.
- **Expected Result:** Installer hash matches manifest; embedded/installed `flex-product-manager.exe` hash and version match exactly; Authenticode status accurately reflects signed vs `NotSigned` state.
- **Actual Status:** **NOT RUN** (No `.msi`/`.exe` installer artifact generated yet due to missing WiX/NSIS on offline host).
- **Evidence Requirements:** `Get-FileHash` & `signtool verify` outputs for installer + extracted binary.

---

## `INS-08` — Upgrade Failure Recovery

- **Preconditions:** Prior version (`0.1.0`) installed and verified working in VM.
- **Steps:**
  1. Trigger controlled upgrade failure (e.g., locked executable file handle during upgrade or canceled UAC if elevated).
  2. Verify installer rollback restores or preserves `0.1.0` runnable state.
  3. Relaunch prior `0.1.0` binary and confirm settings remain intact.
- **Expected Result:** Upgrade fails safely without corrupting the existing installed binary or wiping `settings.json`.
- **Actual Status:** **NOT RUN**.
- **Evidence Requirements:** Installer rollback prompt/error capture + working relaunch check.

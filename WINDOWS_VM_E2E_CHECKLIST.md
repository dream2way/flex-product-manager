# Windows Disposable VM End-to-End Validation Checklist

**Target:** `flex-product-manager` (clean-room Tauri v2 desktop build)  
**Environment Requirement:** Disposable Windows 10/11 x64 VM (snapshot taken before testing).  
**WARNING:** Never run privileged HKCU registry writes, Shared Program Files writes, or UAC ACL tests on a developer primary workstation.

---

## Pre-Flight Setup (Disposable VM)

1. Restore clean VM snapshot with WebView2 Runtime installed and a standard (non-Administrator) test user account plus an Administrator password for UAC prompts.
2. Copy the built `flex-product-manager` binary/installer artifact and at least one signed/valid test `.zip` CEP package to `C:\VMTestArtifacts\`.
3. Record VM build (`winver` / `systeminfo`), user privilege (`whoami /groups`), and initial `%LOCALAPPDATA%\com.independent.flexproductmanager\` state.

---

## 1. HKCU CSXS Debug Mode Testing (CSXS.9–CSXS.14)

- **Preconditions:** Clean VM snapshot; `HKCU\Software\Adobe\CSXS.9` through `CSXS.14` either absent or set to `PlayerDebugMode = 0`.
- **Steps:**
  1. Launch Flex Product Manager and navigate to **Permissions**.
  2. Inspect `Adobe CSXS Registry Debug Permission (HKCU)` and verify badge state (`Disabled` or `Unknown`).
  3. Click **Enable with confirmation…**, review the modal specifying `CSXS.9–CSXS.14` and `PlayerDebugMode = "1"`, and click **Confirm Enable**.
  4. In PowerShell on the VM, query `HKCU\Software\Adobe\CSXS.9` through `CSXS.14`.
  5. Repeat from **Panels** screen quick control to verify state stays synchronized across screens.
- **Expected Result:** All 6 HKCU keys (`CSXS.9`–`CSXS.14`) have `PlayerDebugMode = "1"` (`REG_SZ`); Permissions, Panels, and Fix reflect `Enabled`.
- **Evidence to Collect:** Screenshot of modal + Powershell `reg query` output for `CSXS.9`–`CSXS.14`.
- **Status:** `[ ] PASS  [ ] FAIL`

---

## 2. Enable / Disable Confirmation Behavior

- **Preconditions:** Test #1 completed (`PlayerDebugMode = 1`).
- **Steps:**
  1. On **Permissions** (and again on **Panels**), click **Disable with confirmation…**.
  2. On the confirmation modal, click **Cancel** (or close modal).
  3. Query `HKCU\Software\Adobe\CSXS.*` to verify zero changes occurred on cancel.
  4. Re-open **Disable with confirmation…** and click **Confirm Disable**.
- **Expected Result:** Cancelling leaves registry keys untouched and shows no false success toast; confirming updates `PlayerDebugMode` to `"0"` and updates UI badge to `Disabled`.
- **Evidence to Collect:** Pre/post cancel `reg query` capture and post-confirm UI screenshot.
- **Status:** `[ ] PASS  [ ] FAIL`

---

## 3. User CEP Deployment and Rollback

- **Preconditions:** Test user CEP folder `%APPDATA%\Adobe\CEP\extensions\` exists (or parent `%APPDATA%\Adobe\CEP` writable); valid test `.zip` CEP package available.
- **Steps:**
  1. On **Home**, click **Deploy from local .zip…**, select the test `.zip`, confirm deployment.
  2. Navigate to **Panels** and verify the panel appears with receipt metadata under `user` scope.
  3. Deploy a newer version (v2) `.zip` or overwrite so rollback backup is created.
  4. Click **Rollback** inline on **Panels** for that panel and confirm.
- **Expected Result:** v1 installs cleanly under `%APPDATA%\Adobe\CEP\extensions\<bundle>` with receipt JSON; v2 upgrade creates rollback backup; inline rollback restores v1 files & receipt cleanly and refreshes **Panels**.
- **Evidence to Collect:** Directory listing + receipt JSON before/after rollback; **Panels** screenshot.
- **Status:** `[ ] PASS  [ ] FAIL`

---

## 4. Shared CEP Deployment and Rollback

- **Preconditions:** Shared CEP folder `C:\Program Files (x86)\Common Files\Adobe\CEP\extensions\` exists; ACL grants write access (see Test #5/#6).
- **Steps:**
  1. Switch target scope or deploy a shared-scope CEP extension in the VM.
  2. Verify deployment creates receipt and rollback state without touching unmanaged Adobe folders.
  3. Trigger **Rollback** on the shared panel from **Panels** and confirm.
- **Expected Result:** Only managed extension directory is replaced/restored; sibling unmanaged Adobe extensions remain unmodified.
- **Evidence to Collect:** Before/after hash list of sibling folders + target folder receipt JSON.
- **Status:** `[ ] PASS  [ ] FAIL`

---

## 5. Windows UAC Behavior

- **Preconditions:** Running Flex Product Manager as a non-elevated standard user; `C:\Program Files (x86)\Common Files\Adobe\CEP\extensions` is read-only to standard user (`requires_elevation = true`).
- **Steps:**
  1. Navigate to **Permissions** and confirm Shared CEP folder shows `Denied · UAC Required` and `Grant ACL (UAC)…`.
  2. Click `Grant ACL (UAC)…` and confirm in the app modal showing exact `icacls` command.
  3. Verify native Windows UAC consent prompt appears. Test BOTH clicking **No** (cancel) and clicking **Yes** (authorize with Admin credentials).
- **Expected Result:** App never auto-elevates silently. Cancelling UAC causes app to report `still reports read-only after UAC prompt (cancelled or denied)`. Authorizing UAC updates ACL and **Permissions** re-probes and displays `Writable`.
- **Evidence to Collect:** App modal screenshot, UAC dialog note, and post-UAC Permissions screen status.
- **Status:** `[ ] PASS  [ ] FAIL`

---

## 6. Shared Directory ACL and Write-Denied Behavior

- **Preconditions:** Standard user without write ACL on `C:\Program Files (x86)\Common Files\Adobe\CEP\extensions` or `MediaCore`.
- **Steps:**
  1. Inspect **Permissions** before UAC grant.
  2. Attempt an operation writing to shared CEP without ACL (if selectable).
  3. Verify no crash occurs and error/remediation explanation accurately identifies write denial and offers UAC prompt option without faking success.
- **Expected Result:** Honest `Denied · UAC Required` status pill, no silent failure, no fake `Writable` state, and clean error banner + log entry if write attempt is rejected.
- **Evidence to Collect:** Technical log drawer copy + error banner screenshot.
- **Status:** `[ ] PASS  [ ] FAIL`

---

## 7. Cancellation and Rollback Behavior

- **Preconditions:** Long-running operation (e.g., managed model download, Python package install, or companion/helper stage) or simulated slow local transfer in VM.
- **Steps:**
  1. Start an operation showing progress in **StatusBar** and row progress bars.
  2. Verify progress percentage increases monotonically (no backward jumps).
  3. Click **Cancel** mid-operation.
  4. Verify partial staging files are cleaned up or tracked cleanly without corrupting previously installed files.
- **Expected Result:** Operation stops promptly, StatusBar clears active progress without staying stuck, existing working install remains intact, and Technical details records cancellation cleanly.
- **Evidence to Collect:** Screen recording/screenshots during progress & post-cancel + staging dir listing.
- **Status:** `[ ] PASS  [ ] FAIL`

---

## 8. Application Restart and Persistence

- **Preconditions:** Modified `stt_models_dir`, `confirmed_permissions`, `technical_drawer_open`, and at least one config backup snapshot.
- **Steps:**
  1. Change settings in **Settings** (`stt_models_dir`, toggle Technical details drawer open, check a tool on **Permissions**).
  2. Close Flex Product Manager completely (verify no lingering background process).
  3. Relaunch Flex Product Manager.
- **Expected Result:** Active page, `stt_models_dir`, drawer open/closed state, confirmed tool checkmarks, and backup list match prior state; `Persisted` / `saved on disk` badge shown.
- **Evidence to Collect:** `settings.json` copy before restart + screenshot after relaunch.
- **Status:** `[ ] PASS  [ ] FAIL`

---

## 9. WebView2 Interaction Testing

- **Preconditions:** Built Tauri binary running in Windows VM with WebView2.
- **Steps:**
  1. Navigate across all 7 Sidebar tabs (`Home`, `Panels`, `Add-ons`, `Fix`, `Permissions`, `Settings`, `Help`).
  2. Resize window down to narrow width (`900px` and `720px`).
  3. Verify scrolling, modals, keyboard Escape/Tab focus, tooltips, and Sidebar footer button (clicking to `Settings`).
- **Expected Result:** No WebView2 console errors, zero clipped buttons, active Sidebar item highlighted accurately, badges show truthful counts (`Settings` badge absent).
- **Evidence to Collect:** Resized screenshots + DevTools console check (if debug build).
- **Status:** `[ ] PASS  [ ] FAIL`

---

## 10. Native OpenFileDialog Testing

- **Preconditions:** Valid `.zip` package, invalid `.txt`/`.flexbundle` file, and valid `backup-*.json` file on Desktop.
- **Steps:**
  1. On **Home**, click **Deploy from local .zip…** -> cancel native Windows OpenFileDialog -> verify idle recovery.
  2. Repeat and select invalid extension / malformed zip -> verify rejection before install.
  3. On **Settings**, click **Restore from File…** -> cancel dialog, then test with valid backup `.json`.
  4. On **Settings**, click **Browse folder…** for STT models directory -> select valid folder and cancel once.
- **Expected Result:** Native Windows file/folder pickers open cleanly without blocking WebView2 permanently; cancelling leaves state unchanged; invalid files/extensions fail closed with clear message.
- **Evidence to Collect:** Toast / modal / error screenshots for each picker flow.
- **Status:** `[ ] PASS  [ ] FAIL`

---

## 11. Safe Folder-Opening Actions

- **Preconditions:** Config dir and Packages dir exist; at least one cache dir (`rembg` / `.u2net`) is missing; optionally create a test NTFS junction symlink inside a scratch test folder (never production Adobe dirs).
- **Steps:**
  1. On **Settings -> Cache & Storage Directories**, click **Open** on an existing directory (`packages` / `config`). Verify Windows Explorer opens that exact folder.
  2. Verify missing directories (`rembg` when absent) have **Open** disabled (`Missing`).
  3. On **Help**, click **Open Config Dir** and **Open Packages Dir**.
  4. Verify symlink/junction target rejected cleanly if pointed at a reparse point.
- **Expected Result:** Explorer opens valid real directories only; disabled buttons prevent opening missing folders; reparse-point check rejects junctions without traversing them.
- **Evidence to Collect:** Explorer window screenshot + `LogDrawer` entries.
- **Status:** `[ ] PASS  [ ] FAIL`

---

## 12. LogDrawer Copy / Clear Behavior

- **Preconditions:** Generate >= 5 log events (including actions touching settings/permissions).
- **Steps:**
  1. Click **Technical details** in **StatusBar** to open **LogDrawer**.
  2. Click **Copy log**, paste into Notepad, verify formatting `[HH:MM:SS] [LEVEL] message` and verify no sensitive tokens/keys/GUIDs appear unredacted.
  3. Click **Clear** -> verify drawer displays `No log entries yet.` and `(0 entries)`.
  4. Click **Hide** -> restart app -> confirm drawer stayed hidden.
- **Expected Result:** Clipboard copy matches drawer entries without raw secrets, clear resets list cleanly, hide persists `technical_drawer_open = false`.
- **Evidence to Collect:** Pasted Notepad text snippet + drawer screenshots.
- **Status:** `[ ] PASS  [ ] FAIL`

---

## 13. Failure Recovery and Cleanup

- **Preconditions:** Create corrupted JSON test file / unreachable backup path / interrupted staging folder in VM test data dir.
- **Steps:**
  1. Trigger backup restore from corrupted JSON -> confirm app rejects with schema error and preserves `settings.json` + creates/keeps valid state.
  2. Trigger `Reset JSON` in **Settings** and confirm -> verify defaults restored cleanly and app continues working without restart crash.
  3. Inspect `%LOCALAPPDATA%\com.independent.flexproductmanager\` on disk after all tests for orphaned temp files or staging locks.
  4. Shut down cleanly and revert VM snapshot when complete.
- **Expected Result:** All error banners surface actionable messages without unhandled UI crashes; `pre-restore` backup protects valid settings; VM cleanup leaves no dangling locks.
- **Evidence to Collect:** Final directory listing of `%LOCALAPPDATA%\com.independent.flexproductmanager\` + diagnostic `.txt` report exported from **Help**.
- **Status:** `[ ] PASS  [ ] FAIL`

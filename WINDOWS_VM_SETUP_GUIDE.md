# Disposable Windows VM Setup Guide — Flex Product Manager E2E Validation

**Project:** `C:\Users\Admin\Downloads\flex-product-manager`  
**Target Checklist:** `WINDOWS_VM_E2E_CHECKLIST.md`  
**Status Notice:** The configuration values below are **recommended setup specifications** for a clean disposable Windows VM. They do **not** indicate that a VM has been provisioned on the current build host.

---

## 1. Recommended VM Hardware & OS Baseline

- **Operating System:** Windows 11 Pro/Enterprise x64 (or supported Windows 10 x64 22H2+)
  - Official Microsoft evaluation ISOs: <https://www.microsoft.com/evalcenter/>
- **Hypervisor Options (User-Installed / Approved Only):**
  - Windows built-in **Hyper-V** (`vmms`) on Pro/Enterprise editions with hardware virtualization (`VT-x` / `AMD-V`) enabled in host firmware, OR
  - **Oracle VirtualBox** for Windows hosts (<https://www.virtualbox.org/wiki/Downloads>), OR
  - VMware Workstation / Pro (where licensed)
- **Virtual CPU:** `4 vCPUs` (minimum 2 vCPUs)
- **Memory:** `8 GB RAM` recommended (minimum 4 GB)
- **Virtual Disk:** `64 GB` dynamically expanding VHDX / VDI
- **Network Adapter:** Optional / Isolated NAT or Host-Only (application E2E requires **zero** external production servers; offline/local-first mode is tested)

---

## 2. WebView2 Runtime Requirement

Flex Product Manager uses Tauri v2 with Microsoft Edge WebView2:

1. Windows 11 typically ships with WebView2 Evergreen preinstalled.
2. On Windows 10 or clean images lacking `C:\Program Files (x86)\Microsoft\EdgeWebView\Application`, install **Microsoft Edge WebView2 Evergreen Runtime (x64)**:
   - Official download portal: <https://developer.microsoft.com/en-us/microsoft-edge/webview2/#download-section>

---

## 3. User Accounts & Privilege Separation

To validate standard-user behavior, UAC consent cancellation, and ACL boundaries honestly:

1. **Administrator Account (`vm-admin`):** Created during OS install; used only to supply credentials at native Windows UAC prompts (`VM-E2E-05`, `VM-E2E-06`).
2. **Standard Non-Administrator Account (`vm-tester`):** Create via Windows Settings -> Accounts -> Other users (`Standard User`). Run **all** Day 8 launch and UI E2E scenarios logged in as `vm-tester`. Do **not** launch `flex-product-manager.exe` "As Administrator".

---

## 4. Pre-Test Snapshot Creation

1. Log in once as `vm-tester` to initialize `%APPDATA%` and `%LOCALAPPDATA%`.
2. Ensure simulated CEP test parent folder exists (if testing shared CEP without Adobe Creative Cloud installed, create `C:\Program Files (x86)\Common Files\Adobe\CEP\extensions\` as `vm-admin` leaving default read-only standard-user ACL intact).
3. Shut down or pause cleanly and capture VM checkpoint/snapshot named:
   `Baseline-Clean-StdUser-WebView2`
4. Capture initial state before testing:
   - `winver` build number
   - `whoami /groups` confirmation showing non-elevated Medium integrity level
   - `reg query HKCU\Software\Adobe` (confirm initial absent/disabled keys)

---

## 5. Safe Transfer of Release Executable & Synthetic Fixtures

Transfer **only** the verified build executable and clean-room fixtures into `C:\VMTestArtifacts\` inside the VM (via Shared Folder set read-only, ISO mount, or host-to-guest copy):

1. **Executable:**
   - Copy `src-tauri\target\release\flex-product-manager.exe` -> `C:\VMTestArtifacts\flex-product-manager.exe`
   - Verify SHA-256 inside VM (`Get-FileHash C:\VMTestArtifacts\flex-product-manager.exe -Algorithm SHA256`) matches the build metadata recorded in `artifacts\windows-vm-e2e\build-metadata\`.
   - Note: Executable is **unsigned (`NotSigned`)** for local/VM testing; click "More info -> Run anyway" on SmartScreen only after verifying the SHA-256 matches your local build.
2. **Synthetic Clean-Room Fixtures:**
   - Copy `tests/fixtures/windows-vm/*` -> `C:\VMTestArtifacts\fixtures\`
   - Verify hashes against `artifacts\windows-vm-e2e\fixture-hashes\`.
3. **Optional Local Scratch Junction (for `VM-E2E-11`):**
   Inside `C:\VMTestArtifacts\scratch\` (never inside `Program Files` or system dirs), run:
   ```powershell
   mkdir C:\VMTestArtifacts\scratch\real-target
   cmd /c mklink /J C:\VMTestArtifacts\scratch\junction-link C:\VMTestArtifacts\scratch\real-target
   ```

---

## 6. Test Execution Procedure

1. Execute `VM-E2E-01` through `VM-E2E-13` strictly in the order listed in `WINDOWS_VM_E2E_CHECKLIST.md`.
2. Never use developer host folders or real Adobe production licenses/extensions.
3. Capture evidence into `C:\VMTestArtifacts\evidence\` matching `artifacts/windows-vm-e2e/` folder names:
   - `screenshots/`
   - `registry/`
   - `acl/`
   - `logs/`
   - `diagnostic-reports/`
   - `test-results/`
4. Do not proceed past a destructive failure cleanly without first saving logs/screenshots and reverting snapshot if baseline state was corrupted.

---

## 7. Evidence Storage & Snapshot Restoration

1. Export the collected evidence folder (`C:\VMTestArtifacts\evidence\`, omitting any real OS user passwords or credentials) back to host `artifacts/windows-vm-e2e/`.
2. Record final PASS/FAIL/BLOCKED results per Test ID (`VM-E2E-01`..`VM-E2E-13`) in `DAY_8_E2E_RESULTS.md`.
3. Revert the VM to `Baseline-Clean-StdUser-WebView2` when testing completes so zero test files, HKCU keys, or temporary ACL changes persist.

# Day 8 — Windows Disposable VM E2E Results

**Execution Banner:** **`WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE`**  
**Target Build Path:** `C:\Users\Admin\Downloads\flex-product-manager\src-tauri\target\release\flex-product-manager.exe`  
**Target Build SHA-256:** `A135434E7C218E69E56EF5DFA87FC577000ABEBF93F60B5603C7632AA8385568`  
**Build Version / Authenticode:** `0.1.0` / `NotSigned` (`17,110,528` bytes)  
**Host Checked:** `Windows 10 Pro` Build `26300.10251`, user `DESKTOP-AUM1M0I\PC6` (`IsAdministrator: False`)  
**Summary Counts:** `PASS: 0` · `FAIL: 0` · `BLOCKED: 0` · `NOT RUN: 13`

*(Note: Unit/SSR tests cannot substitute for live VM execution. Every scenario below was left `NOT RUN` because Hyper-V, VirtualBox, VMware, QEMU, and Windows Sandbox are unavailable on this host.)*

---

| Test ID | VM Name | Windows Edition / Build | User Privilege Level | Executable SHA-256 | Preconditions | Exact Actions Performed | Expected Result | Actual Result | Status | Evidence File Path | Failure / Blocker Details |
|---|---|---|---|---|---|---|---|---|---|---|---|
| **VM-E2E-01** | None | N/A | N/A (Host user `PC6` std) | `A135434E...AA8385568` | Clean VM with `CSXS.9–14` unset or `0` | None executed in VM (`vmms`/hypervisor absent). | `HKCU\Software\Adobe\CSXS.9–14` `PlayerDebugMode = "1"` synced across UI. | Not executed; host registry untouched. | **NOT RUN** | `DAY_8_VM_SETUP_STATUS.md` | `WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE` |
| **VM-E2E-02** | None | N/A | N/A | `A135434E...AA8385568` | `PlayerDebugMode = "1"` in VM HKCU | None executed in VM. | Cancel makes 0 registry writes; Confirm sets `"0"`. | Not executed. | **NOT RUN** | `DAY_8_VM_SETUP_STATUS.md` | `WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE` |
| **VM-E2E-03** | None | N/A | N/A | `A135434E...AA8385568` | `%APPDATA%\Adobe\CEP\extensions\` + `v1.0.0`/`v2.0.0` zip fixtures | None executed in VM. | Deploy v1 -> upgrade v2 -> inline rollback restores v1 + verified receipt. | Not executed. | **NOT RUN** | `artifacts/windows-vm-e2e/fixture-hashes/fixture-checksums.json` | `WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE` |
| **VM-E2E-04** | None | N/A | N/A | `A135434E...AA8385568` | Shared CEP dir + `v1.0.0`/`v2.0.0` zip fixtures | None executed in VM (`Program Files` untouched on host). | Managed shared panel upgrades/rolls back; unmanaged siblings untouched. | Not executed. | **NOT RUN** | `DAY_8_VM_SETUP_STATUS.md` | `WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE` |
| **VM-E2E-05** | None | N/A | N/A | `A135434E...AA8385568` | Standard VM user + admin credentials + read-only shared CEP | None executed in VM. | Native UAC appears; Cancel keeps read-only; Approve grants ACL. | Not executed. | **NOT RUN** | `DAY_8_VM_SETUP_STATUS.md` | `WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE` |
| **VM-E2E-06** | None | N/A | N/A | `A135434E...AA8385568` | Shared CEP / MediaCore read-only under standard user | None executed in VM. | Displays `Denied · UAC Required`; write failures surface honestly. | Not executed. | **NOT RUN** | `DAY_8_VM_SETUP_STATUS.md` | `WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE` |
| **VM-E2E-07** | None | N/A | N/A | `A135434E...AA8385568` | Long-running operation in VM | None executed in VM. | Monotonic progress, prompt cancellation, staging cleaned, StatusBar resets. | Not executed. | **NOT RUN** | `DAY_8_VM_SETUP_STATUS.md` | `WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE` |
| **VM-E2E-08** | None | N/A | N/A | `A135434E...AA8385568` | Modified settings + `valid-settings-backup.json` | None executed in VM. | Full EXE quit + relaunch preserves persisted settings cleanly. | Not executed. | **NOT RUN** | `DAY_8_VM_SETUP_STATUS.md` | `WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE` |
| **VM-E2E-09** | None | N/A | N/A | `A135434E...AA8385568` | Running EXE inside VM WebView2 | None executed in VM. | All 7 screens navigate & resize cleanly down to `900x620`. | Not executed. | **NOT RUN** | `DAY_8_VM_SETUP_STATUS.md` | `WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE` |
| **VM-E2E-10** | None | N/A | N/A | `A135434E...AA8385568` | Synthetic `.zip`, `.flexbundle`, `malformed-archive.zip`, `valid-settings-backup.json` | None executed in VM. | Native dialogs open/cancel cleanly; `.flexbundle` & malformed zip rejected. | Not executed. | **NOT RUN** | `artifacts/windows-vm-e2e/fixture-hashes/fixture-checksums.json` | `WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE` |
| **VM-E2E-11** | None | N/A | N/A | `A135434E...AA8385568` | Valid config/packages dirs + scratch junction | None executed in VM. | Explorer opens valid real dirs only; missing disabled; junction rejected. | Not executed. | **NOT RUN** | `DAY_8_VM_SETUP_STATUS.md` | `WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE` |
| **VM-E2E-12** | None | N/A | N/A | `A135434E...AA8385568` | Live WebView2 LogDrawer + `dummy-log-redaction-sample.txt` | None executed in VM. | Copy pastes redacted lines; Clear empties drawer; Hide persists. | Not executed. | **NOT RUN** | `DAY_8_VM_SETUP_STATUS.md` | `WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE` |
| **VM-E2E-13** | None | N/A | N/A | `A135434E...AA8385568` | `corrupt-settings-backup.json` + `Reset JSON` in VM | None executed in VM. | Schema error rejected cleanly; settings intact; clean VM revert. | Not executed. | **NOT RUN** | `artifacts/windows-vm-e2e/fixture-hashes/fixture-checksums.json` | `WINDOWS E2E EXECUTION BLOCKED — DISPOSABLE VM UNAVAILABLE` |

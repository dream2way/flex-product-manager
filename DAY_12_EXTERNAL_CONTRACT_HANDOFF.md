# Day 12 — External Production Contract Handoff Checklist

- **Scope:** Phase F handoff inventory of external keys, hosts, manifests, Python pins, legal approvals, and excluded proprietary protocols.
- **Environment:** Clean-room desktop implementation (`src-tauri/src/{catalog,licensing,api_client,remote_acquisition,model_manager,native_plugins,companion_apps,helper_binaries,python_manager,python_packages,stt_provisioning,cep_deploy,diagnostics}.rs`).
- **Commands Executed:** Source & contract status cross-check (`110/110` IPC commands audited).
- **Results:** All unprovisioned external integrations remain strictly fail-closed.

| Contract / Dependency | Required Owner / Provider | Required Artifact / Deliverable | Verification Criteria | Current Status | Impact if Unavailable |
|---|---|---|---|---|---|
| **Remote Catalog & Licensing Keys** | Release Security / Platform Ops | Production SPKI ECDSA P-256 public verification key(s) & HTTPS endpoint | Signature verification succeeds with prod key; `PINNED_FALLBACK` placeholder fails closed | **BLOCKED (Missing Key/URL)** | Remote catalog sync & license activation stay fail-closed. |
| **Approved HTTPS Release Hosts** | Infrastructure / CDN Owner | Explicit `PRODUCTION_APPROVED_RELEASE_HOSTS` domain list | Host allowlist rejects all other domains & cross-host redirects | **BLOCKED (Not Provisioned)** | `remote_acquisition.rs` returns `DownloadUnavailable`. |
| **Signed `FPM-MANIFEST-V1` Manifests** | Packaging / Model Maintainers | Signed manifests + URLs + SHA-256s for 12 plugins, 12 apps, 3 helpers, 16 models | P-256 sig valid + streamed SHA-256 match + PE verification passes | **BLOCKED (Manifests Missing)** | Remote downloads/installs for helpers/plugins/apps/models disabled (`SignedManifestPending`). |
| **Python Feature Package Pins** | Python / AI Maintainers | Exact package mappings, pinned versions & `--require-hashes` digests for 4 groups (11 modules) | Isolated venv install + import check succeeds; `package_mappings_verified = true` | **BLOCKED (`package_mappings_verified: false`)** | Fix/Add-ons mark feature mappings `MappingUnverified`. |
| **`Hima-ASR-ONNX` Legal Clearance** | Legal / Compliance Counsel | Written Gemma ToU redistribution clearance + Step 4D.6 Q1–Q6 sign-off | Signed legal sign-off recorded in readiness docs | **BLOCKED (`Pending clarification`)** | All STT weights/runners remain non-provisionable. |
| **Code Signing & TSA** | Security / IT Ops | OV/EV Code Signing cert (EKU `1.3.6.1.5.5.7.3.3`) + `https://` RFC-3161 TSA | `scripts/sign-release.ps1` + `signtool verify /pa /v` exit `0` | **BLOCKED (No Cert)** | Binaries & installers remain `NotSigned`. |
| **Proprietary 3.0.4 Protocols** | Flex Product Owner | Authoritative specs for `.flexbundle` (FXB2), `NMX-`, `flex.log`, `secure_core.bin`, CEP relay, updater feed | Clean-room schema & security review | **OUT OF SCOPE / MISSING SPEC** | Explicitly blocked or omitted (`cep_deploy` rejects `.flexbundle`; `settings` badge `0`). |

- **Evidence Paths:** `DAY_11_EXTERNAL_CONTRACT_STATUS.md`, `remote_acquisition.rs`, `model_manager.rs`, `stt_provisioning.rs`, `python_manager.rs`.
- **Remediation & Remaining Risks:** Provision signed artifacts from respective owners incrementally; keep all unverified network paths fail-closed until each contract item reaches Verified.

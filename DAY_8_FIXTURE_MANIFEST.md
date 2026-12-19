# Day 8 Synthetic Fixture Manifest

**Location:** `tests/fixtures/windows-vm/`  
**Checksum Record:** `artifacts/windows-vm-e2e/fixture-hashes/fixture-checksums.json`  
**Classification:** **100% Synthetic / Clean-Room / Non-Production** (Zero real credentials, zero API keys, zero proprietary reference files, zero Adobe extensions, zero executable payloads, zero fake production signatures.)

---

| Fixture Name | Purpose | File Path | File Size (Bytes) | SHA-256 | Consuming Test ID(s) | Classification |
|---|---|---|---|---|---|---|
| `synthetic-cep-panel-v1.0.0.zip` | Clean-room `cep-panel` ZIP archive (`manifest.json`, `CSXS/manifest.xml`, offline `client/index.html`, `client/app.js`) at `1.0.0` | `tests/fixtures/windows-vm/synthetic-cep-panel-v1.0.0.zip` | `1094` | `AF87EFCC7714776F4AD591757B57921BBBCA027D3CE4D9711A016D555E3145EA` | `VM-E2E-03`, `VM-E2E-04`, `VM-E2E-10` | Synthetic / Non-Production |
| `synthetic-cep-panel-v2.0.0.zip` | Upgraded `2.0.0` clean-room `cep-panel` ZIP for testing overwrite upgrade + inline rollback back to `1.0.0` | `tests/fixtures/windows-vm/synthetic-cep-panel-v2.0.0.zip` | `1097` | `33FCAEFC69F21346A149E0ECFB2ED3290B0C629935EC952BFA13032A919E6D58` | `VM-E2E-03`, `VM-E2E-04` | Synthetic / Non-Production |
| `invalid-package-placeholder.flexbundle` | Harmless text placeholder with `.flexbundle` extension to verify explicit `FXB2` rejection in picker/deploy validation | `tests/fixtures/windows-vm/invalid-package-placeholder.flexbundle` | `207` | `0C7EB904F9C45CE0267F52663972F2FD2A956B01E174BC2BB6ED1C76E3C4A491` | `VM-E2E-10` | Synthetic / Non-Production |
| `malformed-archive.zip` | Truncated invalid `.zip` bytes to verify archive error handling without crash | `tests/fixtures/windows-vm/malformed-archive.zip` | `60` | `59D055833BD90B866EAC857D7F6037F97592E6F62F05AB4DFA5A17B9ECBADE4C` | `VM-E2E-10`, `VM-E2E-13` | Synthetic / Non-Production |
| `valid-settings-backup.json` | Schema v1 settings backup JSON matching `SettingsBackupBundle` (`schema_version: 1`) | `tests/fixtures/windows-vm/valid-settings-backup.json` | `471` | `C83A396DA4E27EF1529C62DA574C14365144CE7BCCADFD4D4B8E251EB963F470` | `VM-E2E-08`, `VM-E2E-10` | Synthetic / Non-Production |
| `corrupt-settings-backup.json` | Invalid schema (`schema_version: 999`, malformed `settings` string) to test failure recovery | `tests/fixtures/windows-vm/corrupt-settings-backup.json` | `167` | `72E281A9388F3209A853AA1F30378366BC413721B7EF96ADC0636FC70C2F0AA0` | `VM-E2E-13` | Synthetic / Non-Production |
| `dummy-log-redaction-sample.txt` | Harmless dummy token/key strings (`Bearer DUMMY_...`, `FLEX-TEST-...`, `HF_TOKEN=hf_Dummy...`, `password=Dummy...`) to verify redaction behavior | `tests/fixtures/windows-vm/dummy-log-redaction-sample.txt` | `569` | `0AF6BDC4FEAD9F087EC8D8153345036388A9D5B38EB7769095A91BCAC9CBB460` | `VM-E2E-12`, `VM-E2E-13` | Synthetic / Non-Production |
| `README.md` | Usage documentation and VM scratch-junction command notes (no symlinks/junctions checked into repo) | `tests/fixtures/windows-vm/README.md` | `1706` | `F7B8F432E57856D14C3C5756192C7789468525DB4A2469493B00952005E8BA29` | Reference | Documentation |

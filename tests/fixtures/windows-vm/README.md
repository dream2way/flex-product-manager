# Windows VM E2E Clean-Room Test Fixtures

All files in this directory are **100% synthetic clean-room test fixtures** containing **zero** proprietary reference assets, **zero** Adobe extensions, **zero** executable binaries, **zero** real credentials/keys, and **zero** forged production signatures.

## Fixture Inventory & Consuming Tests

| Fixture | Purpose | Consuming Test ID |
|---|---|---|
| `synthetic-cep-panel-v1.0.0.zip` | Clean-room `cep-panel` v1.0.0 ZIP package (`CSXS/manifest.xml` + static HTML/JS) | `VM-E2E-03`, `VM-E2E-04`, `VM-E2E-10` |
| `synthetic-cep-panel-v2.0.0.zip` | Clean-room `cep-panel` v2.0.0 ZIP package for upgrade overwrite + rollback back to `1.0.0` | `VM-E2E-03`, `VM-E2E-04` |
| `invalid-package-placeholder.flexbundle` | Plaintext `.flexbundle` extension test confirming clean rejection (`FXB2` unsupported) | `VM-E2E-10` |
| `malformed-archive.zip` | Intentionally corrupted `.zip` confirming bounded validation failure without crash | `VM-E2E-10`, `VM-E2E-13` |
| `valid-settings-backup.json` | Schema v1 settings backup JSON matching `SettingsBackupBundle` | `VM-E2E-08`, `VM-E2E-10` |
| `corrupt-settings-backup.json` | Unsupported schema version (`999`) / invalid `settings` type for failure-recovery validation | `VM-E2E-13` |
| `dummy-log-redaction-sample.txt` | Dummy token/key pattern strings for log/report redaction verification (`VM-E2E-12`, `VM-E2E-13`) | `VM-E2E-12`, `VM-E2E-13` |

## Scratch Junction Creation Inside VM (Do Not Run on Host Shared Folders)

Inside the disposable VM (`VM-E2E-11`), create an isolated local scratch junction under `C:\VMTestArtifacts\scratch\` as needed rather than storing OS symlinks/junctions inside the source repo.

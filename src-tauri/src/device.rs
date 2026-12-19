use serde::Serialize;
use sha2::{Digest, Sha256};
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
use winreg::RegKey;

const CRYPTOGRAPHY_SUBKEY: &str = "SOFTWARE\\Microsoft\\Cryptography";
const MACHINE_GUID_VALUE: &str = "MachineGuid";
const DEVICE_HASH_DOMAIN: &str = "fpm-device-v1:";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DeviceIdentityStatus {
    /// "verified" or "unavailable"
    pub status: String,
    pub device_id_masked: Option<String>,
    /// One-way SHA-256 binding hash (never raw MachineGuid).
    pub device_binding_hash: Option<String>,
    pub registry_source: String,
    pub privacy_explanation: String,
    pub error: Option<String>,
}

pub fn privacy_disclosure_text() -> String {
    "Reads only Windows HKLM\\SOFTWARE\\Microsoft\\Cryptography\\MachineGuid using read-only registry access. No registry writes occur, no additional hardware serials (disk, MAC, CPU, motherboard) are collected, and the raw MachineGuid is never logged, stored on disk, or transmitted—only a one-way SHA-256 binding hash is derived in memory for license slot limits and offline leases.".to_string()
}

/// Derives a one-way SHA-256 device binding identity from a raw MachineGuid in memory.
/// Never returns or stores the raw GUID.
pub fn derive_identity_from_raw_guid(raw_guid: &str) -> Result<DeviceIdentityStatus, String> {
    let normalized = raw_guid.trim().trim_matches(|c| c == '{' || c == '}').to_ascii_lowercase();
    if normalized.is_empty() || normalized.len() < 8 {
        return Err("Registry MachineGuid value is empty or malformed.".to_string());
    }
    if !normalized
        .chars()
        .all(|c| c.is_ascii_hexdigit() || c == '-')
    {
        return Err("Registry MachineGuid value contains invalid characters.".to_string());
    }

    let mut hasher = Sha256::new();
    hasher.update(DEVICE_HASH_DOMAIN.as_bytes());
    hasher.update(normalized.as_bytes());
    let digest_hex = hex::encode(hasher.finalize());
    let masked = format!(
        "FPM-{}-{}",
        digest_hex[..8].to_ascii_uppercase(),
        digest_hex[digest_hex.len() - 4..].to_ascii_uppercase()
    );

    Ok(DeviceIdentityStatus {
        status: "verified".to_string(),
        device_id_masked: Some(masked),
        device_binding_hash: Some(digest_hex),
        registry_source: "HKLM\\SOFTWARE\\Microsoft\\Cryptography\\MachineGuid (read-only)".to_string(),
        privacy_explanation: privacy_disclosure_text(),
        error: None,
    })
}

pub fn read_machine_guid_identity() -> DeviceIdentityStatus {
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let key = match hklm.open_subkey_with_flags(CRYPTOGRAPHY_SUBKEY, KEY_READ | KEY_WOW64_64KEY) {
        Ok(k) => k,
        Err(err) => {
            return DeviceIdentityStatus {
                status: "unavailable".to_string(),
                device_id_masked: None,
                device_binding_hash: None,
                registry_source: "HKLM\\SOFTWARE\\Microsoft\\Cryptography\\MachineGuid (read-only)".to_string(),
                privacy_explanation: privacy_disclosure_text(),
                error: Some(format!(
                    "Unable to open Windows Cryptography key read-only: {}",
                    err
                )),
            }
        }
    };

    let raw_guid = match key.get_value::<String, _>(MACHINE_GUID_VALUE) {
        Ok(val) => val,
        Err(err) => {
            return DeviceIdentityStatus {
                status: "unavailable".to_string(),
                device_id_masked: None,
                device_binding_hash: None,
                registry_source: "HKLM\\SOFTWARE\\Microsoft\\Cryptography\\MachineGuid (read-only)".to_string(),
                privacy_explanation: privacy_disclosure_text(),
                error: Some(format!(
                    "Windows MachineGuid registry value is missing or inaccessible: {}",
                    err
                )),
            }
        }
    };

    match derive_identity_from_raw_guid(&raw_guid) {
        Ok(status) => status,
        Err(err) => DeviceIdentityStatus {
            status: "unavailable".to_string(),
            device_id_masked: None,
            device_binding_hash: None,
            registry_source: "HKLM\\SOFTWARE\\Microsoft\\Cryptography\\MachineGuid (read-only)".to_string(),
            privacy_explanation: privacy_disclosure_text(),
            error: Some(err),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_one_way_hash_without_exposing_raw_guid() {
        let synthetic_raw = "A1B2C3D4-E5F6-4789-ABCD-0123456789EF";
        let id = derive_identity_from_raw_guid(synthetic_raw).expect("valid guid");
        assert_eq!(id.status, "verified");
        let hash = id.device_binding_hash.as_deref().unwrap();
        assert_eq!(hash.len(), 64);
        assert!(hash.chars().all(|c| c.is_ascii_hexdigit()));

        let serialized = serde_json::to_string(&id).unwrap().to_ascii_lowercase();
        let debug_str = format!("{:?}", id).to_ascii_lowercase();
        for leak_frag in ["a1b2c3d4", "e5f6", "0123456789ef"] {
            assert!(!serialized.contains(leak_frag), "raw GUID fragment leaked in JSON");
            assert!(!debug_str.contains(leak_frag), "raw GUID fragment leaked in Debug");
        }

        // Case-insensitive and brace-tolerant determinism
        let id_braced = derive_identity_from_raw_guid("{a1b2c3d4-e5f6-4789-abcd-0123456789ef}")
            .expect("valid braced guid");
        assert_eq!(id_braced.device_binding_hash, id.device_binding_hash);
    }

    #[test]
    fn rejects_empty_or_malformed_guid_and_reads_live_host_safely() {
        for bad in ["", "   ", "short", "bad!guid#value"] {
            assert!(derive_identity_from_raw_guid(bad).is_err());
        }

        let live = read_machine_guid_identity();
        assert_eq!(live.status, "verified");
        let hash = live.device_binding_hash.as_ref().unwrap();
        assert_eq!(hash.len(), 64);
        assert!(live.device_id_masked.as_deref().unwrap().starts_with("FPM-"));
    }
}

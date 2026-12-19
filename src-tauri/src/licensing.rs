use crate::addons::validate_package_id;
use crate::api_client;
use crate::crypto_p256;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const LEASE_SCHEMA_VERSION: u32 = 1;
const LEASE_FILENAME: &str = "lease.json";
const CLOCK_FILENAME: &str = "lease_clock.json";
const ALLOWED_CLOCK_SKEW_SECS: u64 = 300;

/// Pinned fallback ECDSA P-256 public verification key (SPKI DER base64).
/// No private key corresponds to this placeholder inside the desktop repo;
/// configure `trusted_public_key_b64` when connecting to your local dev or production issuer.
pub const PINNED_FALLBACK_PUBLIC_KEY_B64: &str =
    "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE1Q5fR6kQ7eW6t3X1o3xP6w0qV8v2v5P5qN6Y5F3v7h3gV5S4n7w6X1k8g7d6T5B4u2b8w9s0F2d3H5j6k7L8mA==";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OfflineLeaseRecord {
    pub schema_version: u32,
    pub lease_id: String,
    pub product_id: String,
    pub license_key_masked: String,
    pub device_binding_hash: String,
    pub issued_at_unix: u64,
    pub expires_at_unix: u64,
    pub revoked: bool,
    pub max_devices: u32,
    pub active_devices: u32,
    pub signature_alg: String,
    pub signature_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LeaseClockState {
    pub max_seen_unix: u64,
    #[serde(default)]
    pub rollback_detected: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LeaseVerificationView {
    pub product_id: String,
    pub lease_path: String,
    /// "active" | "missing" | "expired" | "revoked" | "invalid_signature" | "wrong_device" | "clock_rollback" | "invalid_schema"
    pub status: String,
    pub valid: bool,
    pub license_key_masked: Option<String>,
    pub lease_id: Option<String>,
    pub issued_at_unix: Option<u64>,
    pub expires_at_unix: Option<u64>,
    pub max_devices: Option<u32>,
    pub active_devices: Option<u32>,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize)]
struct DeactivateServerResponse {
    pub deactivated: bool,
    pub active_devices: u32,
    pub max_devices: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeactivateResult {
    pub product_id: String,
    pub server_deactivated: bool,
    pub local_removed: bool,
    pub message: String,
}

pub fn leases_root_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("leases")
}

pub fn product_lease_file_path(config_dir: &Path, product_id: &str) -> Result<PathBuf, String> {
    validate_package_id(product_id)?;
    Ok(leases_root_dir(config_dir).join(product_id).join(LEASE_FILENAME))
}

pub fn lease_clock_file_path(config_dir: &Path) -> PathBuf {
    leases_root_dir(config_dir).join(CLOCK_FILENAME)
}

pub fn canonical_lease_message(lease: &OfflineLeaseRecord) -> String {
    [
        "FPM-LEASE-V1".to_string(),
        lease.schema_version.to_string(),
        lease.lease_id.clone(),
        lease.product_id.clone(),
        lease.license_key_masked.clone(),
        lease.device_binding_hash.clone(),
        lease.issued_at_unix.to_string(),
        lease.expires_at_unix.to_string(),
        lease.revoked.to_string(),
        lease.max_devices.to_string(),
        lease.active_devices.to_string(),
    ]
    .join("\n")
}

pub fn validate_license_key_format(raw: &str) -> Result<String, String> {
    let normalized = raw.trim().to_ascii_uppercase();
    if normalized.len() < 8 || normalized.len() > 64 {
        return Err("License key must be 8-64 characters (e.g. FLEX-XXXX-XXXX-XXXX-XXXX).".to_string());
    }
    if !normalized
        .chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(
            "License key may contain only uppercase letters, digits, and hyphens.".to_string(),
        );
    }
    if normalized.starts_with('-') || normalized.ends_with('-') || normalized.contains("--") {
        return Err("License key contains malformed hyphen separators.".to_string());
    }
    Ok(normalized)
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_clock_state(config_dir: &Path) -> LeaseClockState {
    let path = lease_clock_file_path(config_dir);
    let Ok(raw) = fs::read_to_string(&path) else {
        return LeaseClockState::default();
    };
    serde_json::from_str::<LeaseClockState>(raw.trim_start_matches('\u{feff}')).unwrap_or_default()
}

fn save_clock_state(config_dir: &Path, state: &LeaseClockState) -> Result<(), String> {
    let dir = leases_root_dir(config_dir);
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed creating leases dir {}: {}", dir.display(), e))?;
    let path = lease_clock_file_path(config_dir);
    let tmp = dir.join("lease_clock.json.tmp");
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| format!("Failed serializing lease_clock.json: {}", e))?;
    fs::write(&tmp, json)
        .map_err(|e| format!("Failed writing temp clock state: {}", e))?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path)
        .map_err(|e| format!("Failed committing lease_clock.json: {}", e))?;
    Ok(())
}

/// Checks local monotonic clock state (`lease_clock.json`) and detects backward clock steps.
/// Note: pure-software monotonic tracking detects OS clock rewinds while `lease_clock.json`
/// persists, but cannot defend against a local administrator wiping both state and clock.
pub fn check_and_advance_monotonic_clock(
    config_dir: &Path,
    now_unix: u64,
    allow_online_reset: bool,
) -> Result<(), String> {
    let mut state = load_clock_state(config_dir);
    if !allow_online_reset {
        if state.rollback_detected {
            return Err(
                "Offline trust suspended due to prior clock rollback detection; refresh license online."
                    .to_string(),
            );
        }
        if state.max_seen_unix > 0
            && now_unix.saturating_add(ALLOWED_CLOCK_SKEW_SECS) < state.max_seen_unix
        {
            state.rollback_detected = true;
            let _ = save_clock_state(config_dir, &state);
            return Err(format!(
                "System clock appears rolled back ({} < high-water {}); offline lease suspended until online refresh.",
                now_unix, state.max_seen_unix
            ));
        }
    }

    state.rollback_detected = false;
    state.max_seen_unix = if allow_online_reset {
        now_unix.max(state.max_seen_unix)
    } else {
        state.max_seen_unix.max(now_unix)
    };
    save_clock_state(config_dir, &state)?;
    Ok(())
}

pub fn save_lease_record(config_dir: &Path, lease: &OfflineLeaseRecord) -> Result<PathBuf, String> {
    let path = product_lease_file_path(config_dir, &lease.product_id)?;
    let parent = path
        .parent()
        .ok_or_else(|| "Invalid lease parent directory.".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("Failed creating lease directory {}: {}", parent.display(), e))?;
    let tmp = parent.join("lease.json.tmp");
    let json = serde_json::to_string_pretty(lease)
        .map_err(|e| format!("Failed serializing lease.json: {}", e))?;
    fs::write(&tmp, json).map_err(|e| format!("Failed writing temp lease.json: {}", e))?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path)
        .map_err(|e| format!("Failed committing lease.json {}: {}", path.display(), e))?;
    Ok(path)
}

pub fn effective_public_key(custom_public_key_b64: Option<&str>) -> &str {
    custom_public_key_b64
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(PINNED_FALLBACK_PUBLIC_KEY_B64)
}

pub fn verify_lease_at_time(
    config_dir: &Path,
    product_id: &str,
    current_device_hash: Option<&str>,
    trusted_public_key_b64: &str,
    now_unix: u64,
) -> LeaseVerificationView {
    let lease_path = match product_lease_file_path(config_dir, product_id) {
        Ok(p) => p,
        Err(err) => {
            return LeaseVerificationView {
                product_id: product_id.to_string(),
                lease_path: String::new(),
                status: "invalid_schema".to_string(),
                valid: false,
                license_key_masked: None,
                lease_id: None,
                issued_at_unix: None,
                expires_at_unix: None,
                max_devices: None,
                active_devices: None,
                reason: err,
            };
        }
    };
    let lease_path_str = lease_path.to_string_lossy().to_string();

    if !lease_path.is_file() {
        return LeaseVerificationView {
            product_id: product_id.to_string(),
            lease_path: lease_path_str,
            status: "missing".to_string(),
            valid: false,
            license_key_masked: None,
            lease_id: None,
            issued_at_unix: None,
            expires_at_unix: None,
            max_devices: None,
            active_devices: None,
            reason: "No offline lease.json found for this product.".to_string(),
        };
    }

    let raw = match fs::read_to_string(&lease_path) {
        Ok(s) => s,
        Err(err) => {
            return LeaseVerificationView {
                product_id: product_id.to_string(),
                lease_path: lease_path_str,
                status: "invalid_schema".to_string(),
                valid: false,
                license_key_masked: None,
                lease_id: None,
                issued_at_unix: None,
                expires_at_unix: None,
                max_devices: None,
                active_devices: None,
                reason: format!("Unable to read lease.json: {}", err),
            };
        }
    };

    let lease: OfflineLeaseRecord = match serde_json::from_str(raw.trim_start_matches('\u{feff}')) {
        Ok(l) => l,
        Err(err) => {
            return LeaseVerificationView {
                product_id: product_id.to_string(),
                lease_path: lease_path_str,
                status: "invalid_schema".to_string(),
                valid: false,
                license_key_masked: None,
                lease_id: None,
                issued_at_unix: None,
                expires_at_unix: None,
                max_devices: None,
                active_devices: None,
                reason: format!("Malformed lease.json schema: {}", err),
            };
        }
    };

    if lease.schema_version != LEASE_SCHEMA_VERSION
        || lease.product_id != product_id
        || lease.signature_alg != "ECDSA-P256-SHA256"
        || lease.expires_at_unix < lease.issued_at_unix
    {
        return LeaseVerificationView {
            product_id: product_id.to_string(),
            lease_path: lease_path_str,
            status: "invalid_schema".to_string(),
            valid: false,
            license_key_masked: Some(lease.license_key_masked),
            lease_id: Some(lease.lease_id),
            issued_at_unix: Some(lease.issued_at_unix),
            expires_at_unix: Some(lease.expires_at_unix),
            max_devices: Some(lease.max_devices),
            active_devices: Some(lease.active_devices),
            reason: "Lease metadata failed schema or product binding validation.".to_string(),
        };
    }

    let msg = canonical_lease_message(&lease);
    match crypto_p256::verify_p256_sha256_signature(
        trusted_public_key_b64,
        msg.as_bytes(),
        &lease.signature_b64,
    ) {
        Ok(true) => {}
        Ok(false) => {
            return LeaseVerificationView {
                product_id: product_id.to_string(),
                lease_path: lease_path_str,
                status: "invalid_signature".to_string(),
                valid: false,
                license_key_masked: Some(lease.license_key_masked),
                lease_id: Some(lease.lease_id),
                issued_at_unix: Some(lease.issued_at_unix),
                expires_at_unix: Some(lease.expires_at_unix),
                max_devices: Some(lease.max_devices),
                active_devices: Some(lease.active_devices),
                reason: "ECDSA P-256 signature verification failed (tampered or untrusted key)."
                    .to_string(),
            };
        }
        Err(err) => {
            return LeaseVerificationView {
                product_id: product_id.to_string(),
                lease_path: lease_path_str,
                status: "invalid_signature".to_string(),
                valid: false,
                license_key_masked: Some(lease.license_key_masked),
                lease_id: Some(lease.lease_id),
                issued_at_unix: Some(lease.issued_at_unix),
                expires_at_unix: Some(lease.expires_at_unix),
                max_devices: Some(lease.max_devices),
                active_devices: Some(lease.active_devices),
                reason: format!("Signature verification error: {}", err),
            };
        }
    }

    let expected_device = match current_device_hash {
        Some(h) if !h.is_empty() => h,
        _ => {
            return LeaseVerificationView {
                product_id: product_id.to_string(),
                lease_path: lease_path_str,
                status: "wrong_device".to_string(),
                valid: false,
                license_key_masked: Some(lease.license_key_masked),
                lease_id: Some(lease.lease_id),
                issued_at_unix: Some(lease.issued_at_unix),
                expires_at_unix: Some(lease.expires_at_unix),
                max_devices: Some(lease.max_devices),
                active_devices: Some(lease.active_devices),
                reason: "Hardware device identity unavailable for offline lease verification."
                    .to_string(),
            };
        }
    };

    if !lease.device_binding_hash.eq_ignore_ascii_case(expected_device) {
        return LeaseVerificationView {
            product_id: product_id.to_string(),
            lease_path: lease_path_str,
            status: "wrong_device".to_string(),
            valid: false,
            license_key_masked: Some(lease.license_key_masked),
            lease_id: Some(lease.lease_id),
            issued_at_unix: Some(lease.issued_at_unix),
            expires_at_unix: Some(lease.expires_at_unix),
            max_devices: Some(lease.max_devices),
            active_devices: Some(lease.active_devices),
            reason: "Offline lease is bound to a different Windows installation.".to_string(),
        };
    }

    if lease.revoked {
        return LeaseVerificationView {
            product_id: product_id.to_string(),
            lease_path: lease_path_str,
            status: "revoked".to_string(),
            valid: false,
            license_key_masked: Some(lease.license_key_masked),
            lease_id: Some(lease.lease_id),
            issued_at_unix: Some(lease.issued_at_unix),
            expires_at_unix: Some(lease.expires_at_unix),
            max_devices: Some(lease.max_devices),
            active_devices: Some(lease.active_devices),
            reason: "License lease is marked revoked.".to_string(),
        };
    }

    if let Err(err) = check_and_advance_monotonic_clock(config_dir, now_unix, false) {
        return LeaseVerificationView {
            product_id: product_id.to_string(),
            lease_path: lease_path_str,
            status: "clock_rollback".to_string(),
            valid: false,
            license_key_masked: Some(lease.license_key_masked),
            lease_id: Some(lease.lease_id),
            issued_at_unix: Some(lease.issued_at_unix),
            expires_at_unix: Some(lease.expires_at_unix),
            max_devices: Some(lease.max_devices),
            active_devices: Some(lease.active_devices),
            reason: err,
        };
    }

    if now_unix.saturating_add(ALLOWED_CLOCK_SKEW_SECS) < lease.issued_at_unix {
        return LeaseVerificationView {
            product_id: product_id.to_string(),
            lease_path: lease_path_str,
            status: "clock_rollback".to_string(),
            valid: false,
            license_key_masked: Some(lease.license_key_masked),
            lease_id: Some(lease.lease_id),
            issued_at_unix: Some(lease.issued_at_unix),
            expires_at_unix: Some(lease.expires_at_unix),
            max_devices: Some(lease.max_devices),
            active_devices: Some(lease.active_devices),
            reason: "System clock is earlier than the signed lease issued timestamp.".to_string(),
        };
    }

    if now_unix > lease.expires_at_unix {
        return LeaseVerificationView {
            product_id: product_id.to_string(),
            lease_path: lease_path_str,
            status: "expired".to_string(),
            valid: false,
            license_key_masked: Some(lease.license_key_masked),
            lease_id: Some(lease.lease_id),
            issued_at_unix: Some(lease.issued_at_unix),
            expires_at_unix: Some(lease.expires_at_unix),
            max_devices: Some(lease.max_devices),
            active_devices: Some(lease.active_devices),
            reason: "Offline lease has expired; refresh online to renew.".to_string(),
        };
    }

    LeaseVerificationView {
        product_id: product_id.to_string(),
        lease_path: lease_path_str,
        status: "active".to_string(),
        valid: true,
        license_key_masked: Some(lease.license_key_masked),
        lease_id: Some(lease.lease_id),
        issued_at_unix: Some(lease.issued_at_unix),
        expires_at_unix: Some(lease.expires_at_unix),
        max_devices: Some(lease.max_devices),
        active_devices: Some(lease.active_devices),
        reason: "Offline ECDSA P-256 lease signature and device binding verified.".to_string(),
    }
}

pub fn verify_product_lease(
    config_dir: &Path,
    product_id: &str,
    current_device_hash: Option<&str>,
    custom_public_key_b64: Option<&str>,
) -> LeaseVerificationView {
    let key_b64 = effective_public_key(custom_public_key_b64);
    verify_lease_at_time(config_dir, product_id, current_device_hash, key_b64, unix_now())
}

pub fn activate_license_via_api(
    config_dir: &Path,
    server_url: &str,
    session_token: Option<&str>,
    trusted_public_key_b64: &str,
    product_id: &str,
    license_key: &str,
    device_binding_hash: &str,
) -> Result<LeaseVerificationView, String> {
    validate_package_id(product_id)?;
    let norm_key = validate_license_key_format(license_key)?;
    let endpoint = api_client::validate_api_base_url(server_url)?;
    let payload = serde_json::json!({
        "license_key": norm_key,
        "product_id": product_id,
        "device_binding_hash": device_binding_hash,
    })
    .to_string();

    let lease: OfflineLeaseRecord = api_client::http_post_json_value(
        &endpoint,
        "/v1/licenses/activate",
        &payload,
        session_token,
    )?;
    verify_and_store_online_lease(
        config_dir,
        product_id,
        device_binding_hash,
        trusted_public_key_b64,
        &lease,
    )
}

pub fn refresh_lease_via_api(
    config_dir: &Path,
    server_url: &str,
    session_token: Option<&str>,
    trusted_public_key_b64: &str,
    product_id: &str,
    license_key: &str,
    device_binding_hash: &str,
) -> Result<LeaseVerificationView, String> {
    validate_package_id(product_id)?;
    let norm_key = validate_license_key_format(license_key)?;
    let endpoint = api_client::validate_api_base_url(server_url)?;
    let lease_path = product_lease_file_path(config_dir, product_id)?;
    let existing_lease_id = fs::read_to_string(&lease_path)
        .ok()
        .and_then(|s| serde_json::from_str::<OfflineLeaseRecord>(s.trim_start_matches('\u{feff}')).ok())
        .map(|l| l.lease_id);

    let payload = serde_json::json!({
        "license_key": norm_key,
        "product_id": product_id,
        "device_binding_hash": device_binding_hash,
        "lease_id": existing_lease_id,
    })
    .to_string();

    match api_client::http_post_json_value::<OfflineLeaseRecord>(
        &endpoint,
        "/v1/licenses/refresh",
        &payload,
        session_token,
    ) {
        Ok(lease) => verify_and_store_online_lease(
            config_dir,
            product_id,
            device_binding_hash,
            trusted_public_key_b64,
            &lease,
        ),
        Err(err) => {
            if err.contains("HTTP 403") || err.contains("HTTP 404") {
                // Clear local lease fail-closed when server reports revocation/expiry/not-found
                if lease_path.is_file() {
                    let _ = fs::remove_file(&lease_path);
                }
            }
            Err(err)
        }
    }
}

fn verify_and_store_online_lease(
    config_dir: &Path,
    product_id: &str,
    device_binding_hash: &str,
    trusted_public_key_b64: &str,
    lease: &OfflineLeaseRecord,
) -> Result<LeaseVerificationView, String> {
    if lease.product_id != product_id {
        return Err("Server returned lease for a mismatched product_id.".to_string());
    }
    if !lease
        .device_binding_hash
        .eq_ignore_ascii_case(device_binding_hash)
    {
        return Err("Server returned lease bound to a different device hash.".to_string());
    }
    let msg = canonical_lease_message(lease);
    let sig_ok = crypto_p256::verify_p256_sha256_signature(
        trusted_public_key_b64,
        msg.as_bytes(),
        &lease.signature_b64,
    )?;
    if !sig_ok {
        return Err(
            "Server lease failed ECDSA P-256 verification against pinned public key."
                .to_string(),
        );
    }
    let now = unix_now();
    check_and_advance_monotonic_clock(config_dir, now.max(lease.issued_at_unix), true)?;
    save_lease_record(config_dir, lease)?;
    let view = verify_lease_at_time(
        config_dir,
        product_id,
        Some(device_binding_hash),
        trusted_public_key_b64,
        now.max(lease.issued_at_unix),
    );
    if !view.valid {
        return Err(view.reason);
    }
    Ok(view)
}

pub fn deactivate_lease(
    config_dir: &Path,
    server_url: Option<&str>,
    session_token: Option<&str>,
    product_id: &str,
    license_key: Option<&str>,
    device_binding_hash: Option<&str>,
    confirmed: bool,
) -> Result<DeactivateResult, String> {
    if !confirmed {
        return Err("Explicit confirmation is required before deactivating a license.".to_string());
    }
    validate_package_id(product_id)?;

    let mut server_deactivated = false;
    let mut slot_info: Option<(u32, u32)> = None;
    if let (Some(url), Some(raw_key), Some(dev_hash)) = (server_url, license_key, device_binding_hash)
    {
        let trimmed_key = raw_key.trim();
        if !url.trim().is_empty() && !trimmed_key.is_empty() {
            let norm_key = validate_license_key_format(trimmed_key)?;
            let endpoint = api_client::validate_api_base_url(url)?;
            let payload = serde_json::json!({
                "license_key": norm_key,
                "device_binding_hash": dev_hash,
            })
            .to_string();
            let resp: DeactivateServerResponse = api_client::http_post_json_value(
                &endpoint,
                "/v1/licenses/deactivate",
                &payload,
                session_token,
            )?;
            server_deactivated = resp.deactivated;
            slot_info = Some((resp.active_devices, resp.max_devices));
        }
    }

    let lease_path = product_lease_file_path(config_dir, product_id)?;
    let local_removed = if lease_path.is_file() {
        fs::remove_file(&lease_path)
            .map_err(|e| format!("Failed removing {}: {}", lease_path.display(), e))?;
        true
    } else {
        false
    };

    Ok(DeactivateResult {
        product_id: product_id.to_string(),
        server_deactivated,
        local_removed,
        message: if server_deactivated {
            match slot_info {
                Some((act, max)) => format!(
                    "Deactivated device slot on license server ({}/{} used) and removed local offline lease.",
                    act, max
                ),
                None => "Deactivated device slot on license server and removed local offline lease.".to_string(),
            }
        } else if local_removed {
            "Removed local offline lease.json (no server license key was submitted for slot release)."
                .to_string()
        } else {
            "No local offline lease was present.".to_string()
        },
    })
}

pub fn list_product_leases(
    config_dir: &Path,
    product_ids: &[String],
    current_device_hash: Option<&str>,
    custom_public_key_b64: Option<&str>,
) -> Vec<LeaseVerificationView> {
    product_ids
        .iter()
        .map(|id| {
            verify_product_lease(
                config_dir,
                id,
                current_device_hash,
                custom_public_key_b64,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto_p256::test_support::EphemeralP256TestKey;

    fn make_signed_lease(
        kp: &EphemeralP256TestKey,
        product_id: &str,
        device_hash: &str,
        issued: u64,
        expires: u64,
        revoked: bool,
    ) -> OfflineLeaseRecord {
        let mut rec = OfflineLeaseRecord {
            schema_version: LEASE_SCHEMA_VERSION,
            lease_id: "lease-test-001".to_string(),
            product_id: product_id.to_string(),
            license_key_masked: "FLEX-****-****-3333".to_string(),
            device_binding_hash: device_hash.to_string(),
            issued_at_unix: issued,
            expires_at_unix: expires,
            revoked,
            max_devices: 2,
            active_devices: 1,
            signature_alg: "ECDSA-P256-SHA256".to_string(),
            signature_b64: String::new(),
        };
        let msg = canonical_lease_message(&rec);
        rec.signature_b64 = kp.sign(msg.as_bytes());
        rec
    }

    #[test]
    fn offline_lease_covers_all_7_verification_scenarios() {
        let base = std::env::temp_dir().join(format!("fpm_lease_7tests_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let kp = EphemeralP256TestKey::generate();
        let kp_other = EphemeralP256TestKey::generate();
        let dev_a = "a".repeat(64);
        let dev_b = "b".repeat(64);
        let pid = "cep-sample-panel";

        // 1. Missing lease -> fails closed
        let missing = verify_lease_at_time(&base, pid, Some(&dev_a), &kp.public_spki_b64, 2_000_000);
        assert!(!missing.valid);
        assert_eq!(missing.status, "missing");

        // 2. Valid signed lease -> passes
        let valid_rec = make_signed_lease(&kp, pid, &dev_a, 1_990_000, 2_100_000, false);
        save_lease_record(&base, &valid_rec).unwrap();
        let valid_res =
            verify_lease_at_time(&base, pid, Some(&dev_a), &kp.public_spki_b64, 2_000_000);
        assert!(valid_res.valid);
        assert_eq!(valid_res.status, "active");

        // 3. Wrong device -> fails closed
        let wrong_dev =
            verify_lease_at_time(&base, pid, Some(&dev_b), &kp.public_spki_b64, 2_000_100);
        assert!(!wrong_dev.valid);
        assert_eq!(wrong_dev.status, "wrong_device");

        // 4. Invalid signature (wrong public verification key) -> fails closed
        let wrong_sig =
            verify_lease_at_time(&base, pid, Some(&dev_a), &kp_other.public_spki_b64, 2_000_100);
        assert!(!wrong_sig.valid);
        assert_eq!(wrong_sig.status, "invalid_signature");

        // 5. Modified payload -> fails signature verification
        let mut tampered = valid_rec.clone();
        tampered.expires_at_unix = 9_999_999;
        save_lease_record(&base, &tampered).unwrap();
        let mod_res =
            verify_lease_at_time(&base, pid, Some(&dev_a), &kp.public_spki_b64, 2_000_100);
        assert!(!mod_res.valid);
        assert_eq!(mod_res.status, "invalid_signature");

        // 6. Clock rollback -> fails closed & persists rollback flag until online reset
        save_lease_record(&base, &valid_rec).unwrap();
        let rollback =
            verify_lease_at_time(&base, pid, Some(&dev_a), &kp.public_spki_b64, 1_995_000);
        assert!(!rollback.valid);
        assert_eq!(rollback.status, "clock_rollback");

        // Even returning to 2_000_200 fails offline until an online refresh resets high-water clock
        let stuck = verify_lease_at_time(&base, pid, Some(&dev_a), &kp.public_spki_b64, 2_000_200);
        assert!(!stuck.valid);
        assert_eq!(stuck.status, "clock_rollback");
        check_and_advance_monotonic_clock(&base, 2_000_200, true).unwrap();

        // 7. Expired lease -> fails closed
        let expired =
            verify_lease_at_time(&base, pid, Some(&dev_a), &kp.public_spki_b64, 2_200_000);
        assert!(!expired.valid);
        assert_eq!(expired.status, "expired");

        // Unconfirmed deactivate fails closed; confirmed removes local lease.json
        assert!(deactivate_lease(&base, None, None, pid, None, None, false).is_err());
        let deact = deactivate_lease(&base, None, None, pid, None, None, true).unwrap();
        assert!(deact.local_removed);

        let _ = fs::remove_dir_all(&base);
    }
}

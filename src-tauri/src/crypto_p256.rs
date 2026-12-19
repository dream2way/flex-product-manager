use sha2::{Digest, Sha256};
use std::ffi::c_void;

// Uncompressed ECDSA P-256 SubjectPublicKeyInfo (91-byte DER: 27-byte header + 64-byte X||Y).
const P256_SPKI_PREFIX: [u8; 27] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00, 0x04,
];

const BCRYPT_ECDSA_PUBLIC_P256_MAGIC: u32 = 0x3153_4345; // "ECS1"
const BCRYPT_ECDSA_P256_ALGO: &str = "ECDSA_P256";
const BCRYPT_ECCPUBLIC_BLOB: &str = "ECCPUBLICBLOB";

#[link(name = "bcrypt")]
extern "system" {
    fn BCryptOpenAlgorithmProvider(
        ph_algorithm: *mut *mut c_void,
        psz_alg_id: *const u16,
        psz_implementation: *const u16,
        dw_flags: u32,
    ) -> i32;
    fn BCryptCloseAlgorithmProvider(h_algorithm: *mut c_void, dw_flags: u32) -> i32;
    fn BCryptImportKeyPair(
        h_algorithm: *mut c_void,
        h_import_key: *mut c_void,
        psz_blob_type: *const u16,
        ph_key: *mut *mut c_void,
        pb_input: *const u8,
        cb_input: u32,
        dw_flags: u32,
    ) -> i32;
    fn BCryptDestroyKey(h_key: *mut c_void) -> i32;
    fn BCryptVerifySignature(
        h_key: *mut c_void,
        p_padding_info: *const c_void,
        pb_hash: *const u8,
        cb_hash: u32,
        pb_signature: *const u8,
        cb_signature: u32,
        dw_flags: u32,
    ) -> i32;
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn decode_base64_strict(input: &str) -> Result<Vec<u8>, String> {
    let clean: String = input.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if clean.is_empty() || clean.len() % 4 != 0 {
        return Err("Invalid base64 length.".to_string());
    }
    let bytes = clean.as_bytes();
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    let decode_char = |b: u8| -> Result<Option<u8>, String> {
        match b {
            b'A'..=b'Z' => Ok(Some(b - b'A')),
            b'a'..=b'z' => Ok(Some(b - b'a' + 26)),
            b'0'..=b'9' => Ok(Some(b - b'0' + 52)),
            b'+' => Ok(Some(62)),
            b'/' => Ok(Some(63)),
            b'=' => Ok(None),
            _ => Err(format!("Invalid base64 character byte 0x{:02x}.", b)),
        }
    };

    for (idx, chunk) in bytes.chunks_exact(4).enumerate() {
        let is_last = idx == (bytes.len() / 4) - 1;
        let v0 = decode_char(chunk[0])?.ok_or_else(|| "Unexpected '=' padding.".to_string())?;
        let v1 = decode_char(chunk[1])?.ok_or_else(|| "Unexpected '=' padding.".to_string())?;
        let v2 = decode_char(chunk[2])?;
        let v3 = decode_char(chunk[3])?;

        match (v2, v3) {
            (Some(a2), Some(a3)) => {
                let n = ((v0 as u32) << 18) | ((v1 as u32) << 12) | ((a2 as u32) << 6) | (a3 as u32);
                out.push(((n >> 16) & 0xff) as u8);
                out.push(((n >> 8) & 0xff) as u8);
                out.push((n & 0xff) as u8);
            }
            (Some(a2), None) => {
                if !is_last {
                    return Err("Base64 padding is allowed only at the end.".to_string());
                }
                let n = ((v0 as u32) << 18) | ((v1 as u32) << 12) | ((a2 as u32) << 6);
                out.push(((n >> 16) & 0xff) as u8);
                out.push(((n >> 8) & 0xff) as u8);
            }
            (None, None) => {
                if !is_last {
                    return Err("Base64 padding is allowed only at the end.".to_string());
                }
                let n = ((v0 as u32) << 18) | ((v1 as u32) << 12);
                out.push(((n >> 16) & 0xff) as u8);
            }
            (None, Some(_)) => {
                return Err("Malformed base64 '=' padding sequence.".to_string());
            }
        }
    }

    Ok(out)
}

pub fn encode_base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((data.len() + 2) / 3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

pub fn parse_p256_spki_b64_to_xy(spki_b64: &str) -> Result<[u8; 64], String> {
    let spki = decode_base64_strict(spki_b64)?;
    if spki.len() != 91 || !spki.starts_with(&P256_SPKI_PREFIX) {
        return Err(
            "Invalid ECDSA P-256 SPKI public key (expected uncompressed 91-byte P-256 DER SPKI)."
                .to_string(),
        );
    }
    let mut xy = [0u8; 64];
    xy.copy_from_slice(&spki[27..91]);
    Ok(xy)
}

pub fn public_key_spki_fingerprint(spki_b64: &str) -> Result<String, String> {
    let spki = decode_base64_strict(spki_b64)?;
    let _ = parse_p256_spki_b64_to_xy(spki_b64)?;
    Ok(hex::encode(Sha256::digest(&spki)))
}

struct AlgGuard(*mut c_void);
impl Drop for AlgGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                BCryptCloseAlgorithmProvider(self.0, 0);
            }
        }
    }
}

struct KeyGuard(*mut c_void);
impl Drop for KeyGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                BCryptDestroyKey(self.0);
            }
        }
    }
}

/// Verifies a SHA-256 + ECDSA P-256 IEEE P1363 (64-byte r||s) detached signature
/// against an uncompressed SPKI public verification key using Windows CNG (bcrypt.dll).
pub fn verify_p256_sha256_signature(
    spki_b64: &str,
    message_bytes: &[u8],
    signature_b64: &str,
) -> Result<bool, String> {
    let xy = parse_p256_spki_b64_to_xy(spki_b64)?;
    let sig_raw = decode_base64_strict(signature_b64)?;
    if sig_raw.len() != 64 {
        return Ok(false);
    }

    let mut ecc_blob = [0u8; 72];
    ecc_blob[0..4].copy_from_slice(&BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
    ecc_blob[4..8].copy_from_slice(&32u32.to_le_bytes());
    ecc_blob[8..72].copy_from_slice(&xy);

    let digest = Sha256::digest(message_bytes);

    unsafe {
        let alg_w = to_wide(BCRYPT_ECDSA_P256_ALGO);
        let mut h_alg: *mut c_void = std::ptr::null_mut();
        let st = BCryptOpenAlgorithmProvider(&mut h_alg, alg_w.as_ptr(), std::ptr::null(), 0);
        if st != 0 || h_alg.is_null() {
            return Err(format!("BCryptOpenAlgorithmProvider failed (0x{:08x}).", st));
        }
        let _alg_guard = AlgGuard(h_alg);

        let blob_type_w = to_wide(BCRYPT_ECCPUBLIC_BLOB);
        let mut h_key: *mut c_void = std::ptr::null_mut();
        let st_imp = BCryptImportKeyPair(
            h_alg,
            std::ptr::null_mut(),
            blob_type_w.as_ptr(),
            &mut h_key,
            ecc_blob.as_ptr(),
            ecc_blob.len() as u32,
            0,
        );
        if st_imp != 0 || h_key.is_null() {
            return Err(format!("BCryptImportKeyPair failed (0x{:08x}).", st_imp));
        }
        let _key_guard = KeyGuard(h_key);

        let st_ver = BCryptVerifySignature(
            h_key,
            std::ptr::null(),
            digest.as_ptr(),
            digest.len() as u32,
            sig_raw.as_ptr(),
            sig_raw.len() as u32,
            0,
        );
        Ok(st_ver == 0)
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptGenerateKeyPair(
            h_algorithm: *mut c_void,
            ph_key: *mut *mut c_void,
            dw_length: u32,
            dw_flags: u32,
        ) -> i32;
        fn BCryptFinalizeKeyPair(h_key: *mut c_void, dw_flags: u32) -> i32;
        fn BCryptExportKey(
            h_key: *mut c_void,
            h_export_key: *mut c_void,
            psz_blob_type: *const u16,
            pb_output: *mut u8,
            cb_output: u32,
            pcb_result: *mut u32,
            dw_flags: u32,
        ) -> i32;
        fn BCryptSignHash(
            h_key: *mut c_void,
            p_padding_info: *const c_void,
            pb_input: *const u8,
            cb_input: u32,
            pb_output: *mut u8,
            cb_output: u32,
            pcb_result: *mut u32,
            dw_flags: u32,
        ) -> i32;
    }

    pub struct EphemeralP256TestKey {
        h_alg: *mut c_void,
        h_key: *mut c_void,
        pub public_spki_b64: String,
    }

    impl Drop for EphemeralP256TestKey {
        fn drop(&mut self) {
            unsafe {
                if !self.h_key.is_null() {
                    BCryptDestroyKey(self.h_key);
                }
                if !self.h_alg.is_null() {
                    BCryptCloseAlgorithmProvider(self.h_alg, 0);
                }
            }
        }
    }

    impl EphemeralP256TestKey {
        pub fn generate() -> Self {
            unsafe {
                let alg_w = to_wide(BCRYPT_ECDSA_P256_ALGO);
                let mut h_alg: *mut c_void = std::ptr::null_mut();
                assert_eq!(
                    BCryptOpenAlgorithmProvider(&mut h_alg, alg_w.as_ptr(), std::ptr::null(), 0),
                    0
                );
                let mut h_key: *mut c_void = std::ptr::null_mut();
                assert_eq!(BCryptGenerateKeyPair(h_alg, &mut h_key, 256, 0), 0);
                assert_eq!(BCryptFinalizeKeyPair(h_key, 0), 0);

                let blob_w = to_wide(BCRYPT_ECCPUBLIC_BLOB);
                let mut ecc_blob = [0u8; 72];
                let mut written: u32 = 0;
                assert_eq!(
                    BCryptExportKey(
                        h_key,
                        std::ptr::null_mut(),
                        blob_w.as_ptr(),
                        ecc_blob.as_mut_ptr(),
                        ecc_blob.len() as u32,
                        &mut written,
                        0,
                    ),
                    0
                );
                assert_eq!(written, 72);
                let mut spki = Vec::with_capacity(91);
                spki.extend_from_slice(&P256_SPKI_PREFIX);
                spki.extend_from_slice(&ecc_blob[8..72]);

                Self {
                    h_alg,
                    h_key,
                    public_spki_b64: encode_base64(&spki),
                }
            }
        }

        pub fn sign(&self, message: &[u8]) -> String {
            let digest = Sha256::digest(message);
            let mut sig = [0u8; 64];
            let mut sig_len: u32 = 0;
            unsafe {
                assert_eq!(
                    BCryptSignHash(
                        self.h_key,
                        std::ptr::null(),
                        digest.as_ptr(),
                        digest.len() as u32,
                        sig.as_mut_ptr(),
                        sig.len() as u32,
                        &mut sig_len,
                        0,
                    ),
                    0
                );
            }
            assert_eq!(sig_len, 64);
            encode_base64(&sig)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::test_support::EphemeralP256TestKey;

    #[test]
    fn base64_and_p256_signature_verification_work_and_fail_closed_on_tamper() {
        let kp = EphemeralP256TestKey::generate();
        let msg = b"FPM-LEASE-V1\n1\nlease-123\ncep-sample-panel";
        let sig_b64 = kp.sign(msg);

        assert!(verify_p256_sha256_signature(&kp.public_spki_b64, msg, &sig_b64).unwrap());
        assert!(!verify_p256_sha256_signature(&kp.public_spki_b64, b"tampered", &sig_b64).unwrap());

        let mut bad_sig = decode_base64_strict(&sig_b64).unwrap();
        bad_sig[0] ^= 0xff;
        assert!(!verify_p256_sha256_signature(&kp.public_spki_b64, msg, &encode_base64(&bad_sig)).unwrap());

        let kp2 = EphemeralP256TestKey::generate();
        assert!(!verify_p256_sha256_signature(&kp2.public_spki_b64, msg, &sig_b64).unwrap());

        assert!(parse_p256_spki_b64_to_xy("not-valid-key").is_err());
    }
}

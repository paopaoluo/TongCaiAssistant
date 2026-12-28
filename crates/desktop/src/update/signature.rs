use super::SIGNATURE_SIZE;
use base64::prelude::*;
use sha2::{Digest, Sha256};

fn component(xml: &str, tag: &str) -> Option<Vec<u8>> {
    let (_, value) = xml.split_once(&format!("<{tag}>"))?;
    let (value, _) = value.split_once(&format!("</{tag}>"))?;
    BASE64_STANDARD.decode(value.trim()).ok()
}

pub(super) fn verify(key: &str, version: &str, digest: &str, signature: &[u8]) -> bool {
    let (Some(modulus), Some(exponent)) = (component(key, "Modulus"), component(key, "Exponent"))
    else {
        return false;
    };
    if signature.len() != SIGNATURE_SIZE || modulus.len() != SIGNATURE_SIZE || exponent != [1, 0, 1]
    {
        return false;
    }
    // The .NET 2.2 signer used SignData over three ASCII lines, including the final LF.
    let message = format!("TongCaiAssistant\n{version}\n{digest}\n");
    let hash = Sha256::digest(message.as_bytes());
    verify_pkcs1(&modulus, &exponent, hash.as_slice(), signature)
}

#[cfg(windows)]
fn verify_pkcs1(modulus: &[u8], exponent: &[u8], hash: &[u8], signature: &[u8]) -> bool {
    use std::ptr::null_mut;
    use windows_sys::Win32::Security::Cryptography::*;

    // BCRYPT_RSAKEY_BLOB header (six little-endian ULONGs), followed by big-endian e and n.
    let mut blob = Vec::with_capacity(24 + exponent.len() + modulus.len());
    for field in [
        BCRYPT_RSAPUBLIC_MAGIC,
        modulus.len() as u32 * 8,
        exponent.len() as u32,
        modulus.len() as u32,
        0,
        0,
    ] {
        blob.extend_from_slice(&field.to_le_bytes());
    }
    blob.extend_from_slice(exponent);
    blob.extend_from_slice(modulus);
    let padding = BCRYPT_PKCS1_PADDING_INFO {
        pszAlgId: BCRYPT_SHA256_ALGORITHM,
    };
    let mut algorithm = null_mut();
    let mut public = null_mut();
    // SAFETY: all slices and the padding descriptor outlive the calls. Import only a public
    // blob and release each CNG handle exactly once, including on verification failure.
    unsafe {
        if BCryptOpenAlgorithmProvider(&mut algorithm, BCRYPT_RSA_ALGORITHM, std::ptr::null(), 0)
            != 0
        {
            return false;
        }
        let imported = BCryptImportKeyPair(
            algorithm,
            null_mut(),
            BCRYPT_RSAPUBLIC_BLOB,
            &mut public,
            blob.as_ptr(),
            blob.len() as u32,
            0,
        ) == 0;
        let valid = imported
            && BCryptVerifySignature(
                public,
                std::ptr::from_ref(&padding).cast(),
                hash.as_ptr(),
                hash.len() as u32,
                signature.as_ptr(),
                signature.len() as u32,
                BCRYPT_PAD_PKCS1,
            ) == 0;
        if imported {
            BCryptDestroyKey(public);
        }
        BCryptCloseAlgorithmProvider(algorithm, 0);
        valid
    }
}

#[cfg(not(windows))]
fn verify_pkcs1(_: &[u8], _: &[u8], _: &[u8], _: &[u8]) -> bool {
    false
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::update::{PUBLIC_KEY, fixture};

    #[test]
    fn dotnet_signature_binds_application_version_digest_and_key() {
        let mut sig = BASE64_STANDARD.decode(fixture::SIGNATURE).unwrap();
        let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify(fixture::KEY, "2.10.0", digest, &sig));
        assert!(!verify(PUBLIC_KEY, "2.10.0", digest, &sig));
        assert!(!verify(fixture::KEY, "2.10.1", digest, &sig));
        assert!(!verify(
            fixture::KEY,
            "2.10.0",
            &digest.to_uppercase(),
            &sig
        ));
        assert!(!verify(fixture::KEY, "2.10.0", digest, &sig[1..]));
        sig[0] ^= 1;
        assert!(!verify(fixture::KEY, "2.10.0", digest, &sig));
    }
}

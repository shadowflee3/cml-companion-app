//! Saves the Game Telemetry passphrase on this PC. Windows encrypts it for the signed-in Windows account (DPAPI), so
//! another account, or someone with a copy of the file, can't read it. It is only used to talk to the game on this PC.
//! It is deleted when the game refuses it, by "Forget saved passphrase" in the tray menu, and by Unpair.

use std::io;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use zeroize::{Zeroize, Zeroizing};

fn path() -> PathBuf {
    crate::config::path().with_file_name("passphrase.bin")
}

pub fn save(passphrase: &str) -> io::Result<()> {
    std::fs::write(path(), encrypt(passphrase.trim().as_bytes())?)
}

pub fn load() -> Option<Zeroizing<String>> {
    let bytes = decrypt(&std::fs::read(path()).ok()?).ok()?;
    std::str::from_utf8(&bytes).ok().map(|text| Zeroizing::new(text.to_owned()))
}

pub fn is_saved() -> bool {
    path().exists()
}

pub fn forget() {
    // The file may not be there, so an error here is normal.
    let _ = std::fs::remove_file(path());
}

fn encrypt(data: &[u8]) -> io::Result<Vec<u8>> {
    let input = blob(data)?;
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // SAFETY: `input` describes `data`, which outlives the call and is only read. The arguments that are null are
    // optional. Windows fills `output`, and `take` frees it.
    unsafe {
        let ok = CryptProtectData(
            &raw const input,
            null(),
            null(),
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut output,
        );
        take(ok, output)
    }
}

fn decrypt(data: &[u8]) -> io::Result<Zeroizing<Vec<u8>>> {
    let input = blob(data)?;
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // SAFETY: as in `encrypt`.
    let bytes = unsafe {
        let ok = CryptUnprotectData(
            &raw const input,
            null_mut(),
            null(),
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut output,
        );
        take(ok, output)
    };
    bytes.map(Zeroizing::new)
}

fn blob(data: &[u8]) -> io::Result<CRYPT_INTEGER_BLOB> {
    let length = u32::try_from(data.len()).map_err(io::Error::other)?;
    // The type has no read-only form. The calls above don't write to it.
    Ok(CRYPT_INTEGER_BLOB { cbData: length, pbData: data.as_ptr().cast_mut() })
}

/// Copies what Windows returned, then wipes and frees it.
///
/// # Safety
/// `output` must come from the call that returned `ok`.
unsafe fn take(ok: i32, output: CRYPT_INTEGER_BLOB) -> io::Result<Vec<u8>> {
    if ok == 0 || output.pbData.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: on success, Windows gives a buffer of `cbData` bytes that the caller must free with LocalFree.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let copy = bytes.to_vec();
        bytes.zeroize();
        LocalFree(output.pbData.cast());
        Ok(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_encrypts_and_decrypts() {
        let encrypted = encrypt(b"correct horse").unwrap();
        assert!(!encrypted.windows(7).any(|part| part == b"correct"));
        assert_eq!(*decrypt(&encrypted).unwrap(), b"correct horse");
        let mut damaged = encrypted;
        *damaged.last_mut().unwrap() ^= 1;
        assert!(decrypt(&damaged).is_err());
    }
}

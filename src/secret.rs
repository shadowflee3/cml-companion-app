//! The Game Telemetry passphrase, saved on this PC only (added in 0.5.0). Windows encrypts it for the signed-in
//! Windows account (DPAPI), so another account on the PC or a copied file can't read it. It is never sent to
//! CML.tools; it is only used to talk to the game on this PC. If the game refuses it (the member made a new one
//! in Star Citizen), the app forgets it and asks again. "Forget saved passphrase" in the tray menu deletes it.
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

fn path() -> PathBuf {
    crate::config_path().with_file_name("passphrase.bin")
}

fn run(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    let ok = unsafe {
        if protect {
            CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        }
    };
    if ok == 0 || out.pbData.is_null() {
        return None;
    }
    let v = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
    unsafe {
        std::ptr::write_bytes(out.pbData, 0, out.cbData as usize);
        LocalFree(out.pbData as _);
    }
    Some(v)
}

pub fn save(text: &str) -> bool {
    let Some(enc) = run(text.trim().as_bytes(), true) else { return false };
    if let Some(d) = path().parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(path(), enc).is_ok()
}

pub fn load() -> Option<String> {
    let enc = std::fs::read(path()).ok()?;
    String::from_utf8(run(&enc, false)?).ok()
}

pub fn forget() {
    let _ = std::fs::remove_file(path());
}

pub fn saved() -> bool {
    path().exists()
}

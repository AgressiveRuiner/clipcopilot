//! Файл журнала, зашифрованный DPAPI: прочитать его может только та же учётная запись Windows.

use std::{fs, io, path::Path, slice};

use textcopilot::i18n::tr;
use windows::Win32::{
    Foundation::{HLOCAL, LocalFree},
    Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
};

use crate::clip::Clip;

/// Меняется вместе с форматом `Clip`.
const VERSION: u8 = 1;

pub fn save(path: &Path, clips: &[&Clip]) -> io::Result<()> {
    let plain = postcard::to_allocvec(&(VERSION, clips)).map_err(io::Error::other)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, protect(&plain)?)?;
    fs::rename(&tmp, path)
}

/// Файла может не быть: это пустой журнал.
pub fn load(path: &Path) -> io::Result<Vec<Clip>> {
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let plain = unprotect(&data)?;
    let (version, rest) = postcard::take_from_bytes::<u8>(&plain).map_err(io::Error::other)?;
    if version != VERSION {
        return Err(io::Error::other(tr(
            "файл создан другой версией программы",
            "the file was created by another version of the program",
            "fișierul a fost creat de altă versiune a programului",
        )));
    }
    postcard::from_bytes(rest).map_err(io::Error::other)
}

fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() }
}

fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    unsafe {
        let data = slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        data
    }
}

pub fn protect(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe { CryptProtectData(&blob(data), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)? };
    Ok(take(out))
}

pub fn unprotect(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe { CryptUnprotectData(&blob(data), None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)? };
    Ok(take(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_is_encrypted() {
        let path = std::env::temp_dir().join(format!("clipcopilot-test-{}.bin", std::process::id()));
        assert!(load(&path).unwrap().is_empty());
        let clip = Clip::text("very secret text");
        save(&path, &[&clip]).unwrap();
        let raw = fs::read(&path).unwrap();
        assert!(!raw.windows(6).any(|w| w == b"secret"));
        assert_eq!(load(&path).unwrap(), [clip]);
        fs::write(&path, b"garbage").unwrap();
        assert!(load(&path).is_err());
        let _ = fs::remove_file(&path);
    }
}

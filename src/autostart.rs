//! Автозапуск через `HKCU\…\Run`: только для текущего пользователя, без прав администратора.

use textcopilot::trf;
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR},
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("ClipCopilot");

fn command() -> std::io::Result<String> {
    Ok(format!("\"{}\"", std::env::current_exe()?.display()))
}

fn check(result: WIN32_ERROR) -> Result<(), String> {
    result.ok().map_err(|e| {
        trf!(
            "Не удалось изменить автозапуск: {e}",
            "Could not change autostart: {e}",
            "Pornirea automată nu a putut fi modificată: {e}"
        )
    })
}

pub fn install() -> Result<(), String> {
    let command = HSTRING::from(command().map_err(|e| e.to_string())?);
    let bytes = (command.len() + 1) * 2;
    check(unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, KEY, NAME, REG_SZ.0, Some(command.as_ptr().cast()), bytes as u32)
    })
}

pub fn remove() -> Result<(), String> {
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        result => check(result),
    }
}

/// Включён ли автозапуск именно этого файла.
pub fn is_enabled() -> bool {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            KEY,
            NAME,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let value = String::from_utf16_lossy(&buffer[..(size as usize / 2).clamp(1, buffer.len()) - 1]);
    result.is_ok() && command().is_ok_and(|c| c.to_lowercase() == value.to_lowercase())
}

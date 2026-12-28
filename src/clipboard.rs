//! Чтение и запись буфера обмена, миниатюры картинок.

use std::{path::Path, slice, thread::sleep, time::Duration};

use textcopilot::foreground::Target;
use textcopilot::{i18n::tr, trf};
use windows::{
    Win32::{
        Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL, HWND},
        Graphics::Gdi::{
            BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
            GdiFlush, HALFTONE, SRCCOPY, SelectObject, SetStretchBltMode, StretchDIBits,
        },
        System::{
            DataExchange::{
                CloseClipboard, CountClipboardFormats, EmptyClipboard, GetClipboardData, GetClipboardOwner,
                IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Threading::{
                GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
        UI::{
            Shell::{DragQueryFileW, HDROP},
            WindowsAndMessaging::GetWindowThreadProcessId,
        },
    },
    core::{HSTRING, PWSTR},
};

use crate::{
    clip::{CF_DIB, CF_HDROP, CF_UNICODETEXT, Clip, Format, Formats, Kind, Origin, now},
    config::Config,
};

const TEXTCOPILOT: &str = "textcopilot.exe";
/// Форматы, которыми программы просят не запоминать скопированное.
const PRIVATE: [&str; 2] = ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"];
const HISTORY_FLAG: &str = "CanIncludeInClipboardHistory";

pub enum Captured {
    New(Clip),
    /// TextCopilot на время копировал выделенное и вернул прежнее содержимое.
    RestoredByTextCopilot,
    Nothing,
}

struct Opened;

impl Opened {
    fn new(window: HWND) -> Result<Self, String> {
        for _ in 0..30 {
            if unsafe { OpenClipboard(Some(window)) }.is_ok() {
                return Ok(Self);
            }
            sleep(Duration::from_millis(10));
        }
        Err(tr(
            "Буфер обмена занят другой программой, попробуйте ещё раз",
            "Another program is using the clipboard, try again",
            "Clipboardul este folosit de alt program, încercați din nou",
        )
        .into())
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

fn named(name: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) }
}

fn has(format: u32) -> bool {
    unsafe { IsClipboardFormatAvailable(format) }.is_ok()
}

/// Буфер должен быть открыт. Слишком большие данные не читаются.
fn read(format: u32, max_bytes: usize) -> Option<Vec<u8>> {
    if !has(format) {
        return None;
    }
    unsafe {
        let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
        let size = GlobalSize(memory);
        if size == 0 || size > max_bytes {
            return None;
        }
        let source = GlobalLock(memory);
        if source.is_null() {
            return None;
        }
        let data = slice::from_raw_parts(source.cast::<u8>(), size).to_vec();
        let _ = GlobalUnlock(memory);
        Some(data)
    }
}

/// Буфер должен быть открыт и очищен.
fn write(format: u32, data: &[u8]) -> bool {
    unsafe {
        let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)) else { return false };
        let target = GlobalLock(memory);
        if target.is_null() {
            let _ = GlobalFree(Some(memory));
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), target.cast::<u8>(), data.len());
        let _ = GlobalUnlock(memory);
        // При успехе памятью владеет Windows.
        let written = SetClipboardData(format, Some(HANDLE(memory.0))).is_ok();
        if !written {
            let _ = GlobalFree(Some(memory));
        }
        written
    }
}

/// Читает буфер обмена после его изменения.
pub fn capture(window: HWND, config: &Config) -> Result<Captured, String> {
    let owner = unsafe { GetClipboardOwner() }.ok().filter(|w| !w.is_invalid());
    let owner_pid = owner.map(pid_of);
    if owner_pid == Some(unsafe { GetCurrentProcessId() }) {
        return Ok(Captured::Nothing);
    }
    let owner_exe = owner_pid.and_then(exe_name);
    // Консольные программы и скрипты часто не указывают владельца.
    let exe = owner_exe.clone().or_else(|| Target::current()?.exe);
    let _open = Opened::new(window)?;

    let private = PRIVATE.iter().any(|name| has(named(name)));
    let empty = unsafe { CountClipboardFormats() } == 0;
    if (private || empty) && owner_exe.is_some_and(|e| e.eq_ignore_ascii_case(TEXTCOPILOT)) {
        return Ok(Captured::RestoredByTextCopilot);
    }
    let forbidden = read(named(HISTORY_FLAG), 64).is_some_and(|d| d.iter().take(4).all(|b| *b == 0));
    if private || forbidden || exe.as_deref().is_some_and(|e| config.is_excluded(e)) {
        return Ok(Captured::Nothing);
    }

    let max = config.history.max_item_mb * 1024 * 1024;
    let Some((kind, formats)) = contents(max) else { return Ok(Captured::Nothing) };
    let source = exe.map(|e| Path::new(&e).file_stem().map_or(e.clone(), |s| s.to_string_lossy().into_owned()));
    Ok(Captured::New(Clip { origin: Origin::Computer, kind, formats, source, at: now(), pinned: false }))
}

fn contents(max: usize) -> Option<(Kind, Formats)> {
    if let Some(data) = read(CF_HDROP, max) {
        let files = files()?;
        return Some((Kind::Files(files), vec![(Format::Standard(CF_HDROP), data)]));
    }
    // Excel кладёт и текст, и картинку: полезнее текст.
    if let Some(data) = read(CF_UNICODETEXT, max) {
        let units: Vec<u16> =
            data.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|u| *u != 0).collect();
        let text = String::from_utf16_lossy(&units);
        if !text.trim().is_empty() {
            let formats = ["HTML Format", "Rich Text Format"]
                .into_iter()
                .filter_map(|name| Some((Format::Named(name.into()), read(named(name), max)?)))
                .collect();
            return Some((Kind::Text(text), formats));
        }
    }
    let dib = read(CF_DIB, max)?;
    let (width, height) = Dib::parse(&dib).map(|d| (d.width, d.height))?;
    let mut formats = vec![(Format::Standard(CF_DIB), dib)];
    // PNG хранит прозрачность, которой нет в CF_DIB.
    formats.extend(read(named("PNG"), max).map(|png| (Format::Named("PNG".into()), png)));
    Some((Kind::Image { width, height }, formats))
}

fn files() -> Option<Vec<String>> {
    unsafe {
        let drop = HDROP(GetClipboardData(CF_HDROP).ok()?.0);
        let count = DragQueryFileW(drop, u32::MAX, None);
        let files: Vec<String> = (0..count)
            .map(|i| {
                let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let len = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                String::from_utf16_lossy(&name[..len])
            })
            .collect();
        (!files.is_empty()).then_some(files)
    }
}

/// Кладёт запись в буфер обмена. `plain` убирает оформление текста.
pub fn put(window: HWND, clip: &Clip, plain: bool) -> Result<(), String> {
    let _open = Opened::new(window)?;
    unsafe { EmptyClipboard() }.map_err(|e| {
        trf!(
            "Не удалось очистить буфер обмена: {e}",
            "Could not clear the clipboard: {e}",
            "Clipboardul nu a putut fi golit: {e}"
        )
    })?;
    let mut written = true;
    if let Kind::Text(text) = &clip.kind {
        let wide: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        written = write(CF_UNICODETEXT, &wide);
    }
    for (format, data) in &clip.formats {
        if plain && clip.as_text().is_some() {
            break;
        }
        written &= match format {
            Format::Standard(id) => write(*id, data),
            Format::Named(name) => write(named(name), data),
        };
    }
    if written {
        Ok(())
    } else {
        Err(tr(
            "Windows не приняла данные в буфер обмена",
            "Windows did not accept the data into the clipboard",
            "Windows nu a acceptat datele în clipboard",
        )
        .into())
    }
}

fn pid_of(window: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    pid
}

fn exe_name(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let result = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        result.ok()?;
        let path = String::from_utf16_lossy(&buffer[..len as usize]);
        Some(Path::new(&path).file_name()?.to_string_lossy().into_owned())
    }
}

/// Разобранный заголовок CF_DIB. Данные приходят из чужих программ, поэтому размеры проверяются.
struct Dib {
    width: u32,
    height: u32,
    pixels: usize,
}

impl Dib {
    fn parse(data: &[u8]) -> Option<Self> {
        let u32_at = |i: usize| Some(u32::from_le_bytes(*data.get(i..i + 4)?.as_array()?));
        let header = u32_at(0)? as usize;
        let (width, height) = (u32_at(4)? as i32, u32_at(8)? as i32);
        let bits = u32_at(12)? >> 16;
        let (compression, used) = (u32_at(16)?, u32_at(32)? as usize);
        if !(40..=124).contains(&header) || !(1..=65_535).contains(&width) || !matches!(bits, 1 | 4 | 8 | 16 | 24 | 32)
        {
            return None;
        }
        let height = height.unsigned_abs();
        if !(1..=65_535).contains(&height) {
            return None;
        }
        let masks = match compression {
            0 => 0,
            3 if header == 40 => 12,
            6 if header == 40 => 16,
            3 | 6 => 0,
            _ => return None, // RLE, JPEG и PNG внутри DIB
        };
        if used > 256 {
            return None;
        }
        let colors = if used == 0 && bits <= 8 { 1 << bits } else { used };
        let pixels = header + masks + colors * 4;
        let stride = (width as usize * bits as usize).div_ceil(32) * 4;
        (data.len() >= pixels + stride * height as usize).then_some(Self { width: width as u32, height, pixels })
    }
}

/// Уменьшенная картинка в BGRA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub fn thumbnail(clip: &Clip, max_width: u32, max_height: u32) -> Option<Thumbnail> {
    let (_, data) = clip.formats.iter().find(|(f, _)| *f == Format::Standard(CF_DIB))?;
    let dib = Dib::parse(data)?;
    let scale =
        (f64::from(max_width) / f64::from(dib.width)).min(f64::from(max_height) / f64::from(dib.height)).min(1.0);
    let fit = |side: u32| ((f64::from(side) * scale) as u32).max(1);
    let (width, height) = (fit(dib.width), fit(dib.height));
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    // Заголовок должен быть выровнен, а Vec<u8> этого не обещает.
    let header: Vec<u32> = data[..dib.pixels].as_chunks().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, bitmap.into());
        SetStretchBltMode(dc, HALFTONE);
        let lines = StretchDIBits(
            dc,
            0,
            0,
            width as i32,
            height as i32,
            0,
            0,
            dib.width as i32,
            dib.height as i32,
            Some(data[dib.pixels..].as_ptr().cast()),
            header.as_ptr().cast(),
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        let _ = GdiFlush();
        let mut pixels = slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize).to_vec();
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        pixels.iter_mut().skip(3).step_by(4).for_each(|alpha| *alpha = 0xFF);
        (lines > 0).then_some(Thumbnail { width, height, pixels })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dib(width: i32, height: i32, bits: u16, pixels: &[u8]) -> Vec<u8> {
        let mut data = vec![0; 40];
        data[0] = 40;
        data[4..8].copy_from_slice(&width.to_le_bytes());
        data[8..12].copy_from_slice(&height.to_le_bytes());
        data[12] = 1;
        data[14..16].copy_from_slice(&bits.to_le_bytes());
        data.extend(pixels);
        data
    }

    fn image(dib: Vec<u8>) -> Clip {
        let mut clip = Clip::text("");
        clip.kind = Kind::Image { width: 0, height: 0 };
        clip.formats = vec![(Format::Standard(CF_DIB), dib)];
        clip
    }

    #[test]
    fn thumbnail_is_scaled_and_opaque() {
        let red = [0u8, 0, 255, 0].repeat(400 * 100);
        let t = thumbnail(&image(dib(400, 100, 32, &red)), 200, 200).unwrap();
        assert_eq!((t.width, t.height), (200, 50));
        assert_eq!(t.pixels[..4], [0, 0, 255, 255]);
        assert_eq!(t.pixels.len(), 200 * 50 * 4);
    }

    #[test]
    fn broken_images_are_rejected() {
        for bad in [
            dib(400, 100, 32, &[0; 16]),
            dib(-5, 5, 32, &[0; 400]),
            dib(i32::MAX, i32::MIN, 32, &[]),
            dib(2, 2, 7, &[0; 400]),
            vec![40, 0, 0, 0],
            Vec::new(),
        ] {
            assert!(thumbnail(&image(bad), 100, 100).is_none());
        }
    }
}

//! Перехват Win+V. Обычная горячая клавиша не подходит: это сочетание уже занято Windows.
//!
//! Перехватчик живёт в своём потоке и только сравнивает код клавиши: нажатия не запоминаются.

use std::{
    sync::atomic::{AtomicBool, AtomicIsize, Ordering},
    thread,
};

use textcopilot::trf;
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST},
    },
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
            VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        },
        WindowsAndMessaging::{
            CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, MSG, PostMessageW, SetTimer, SetWindowsHookExW,
            UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN, WM_TIMER,
        },
    },
};

use crate::window::WM_OPEN;

const VK_V: u32 = b'V' as u32;
const RENEW_MS: u32 = 10_000;
/// Код, не назначенный ни одной клавише. Его же используют Windows и WinRust как знак «Win уже использована».
const VK_NONE: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

static ENABLED: AtomicBool = AtomicBool::new(false);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static SWALLOWED: AtomicBool = AtomicBool::new(false);

pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::SeqCst);
}

/// Запускает перехватчик. При нажатии Win+V окно получает `WM_OPEN`.
pub fn start(window: HWND) -> Result<(), String> {
    WINDOW.store(window.0 as isize, Ordering::SeqCst);
    let (sender, result) = std::sync::mpsc::channel();
    thread::spawn(move || unsafe {
        // Windows отключает перехватчики, которые отвечают медленно.
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let set = || {
            GetModuleHandleW(None)
                .and_then(|module| SetWindowsHookExW(WH_KEYBOARD_LL, Some(callback), Some(module.into()), 0))
        };
        let mut hook = match set() {
            Ok(hook) => hook,
            Err(e) => {
                let _ = sender.send(Err(trf!(
                    "Не удалось перехватить Win+V: {e}",
                    "Could not intercept Win+V: {e}",
                    "Win+V nu a putut fi interceptat: {e}"
                )));
                return;
            }
        };
        let _ = sender.send(Ok(()));
        // Windows молча отключает перехватчик, который однажды ответил слишком медленно, а последний
        // установленный получает клавиши первым (свой есть, например, у WinRust). Поэтому ставим его заново.
        SetTimer(None, 0, RENEW_MS, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if message.message == WM_TIMER
                && let Ok(new) = set()
            {
                let _ = UnhookWindowsHookEx(hook);
                hook = new;
            }
        }
    });
    result.recv().unwrap_or_else(|e| Err(e.to_string()))
}

unsafe extern "system" fn callback(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let key = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
        let down = matches!(message.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        if key.vkCode == VK_V && swallow(down) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, message, data) }
}

fn swallow(down: bool) -> bool {
    if !down {
        return SWALLOWED.swap(false, Ordering::SeqCst);
    }
    if SWALLOWED.load(Ordering::SeqCst) {
        return true; // автоповтор удерживаемой клавиши
    }
    let held = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0.into()) } < 0;
    if !ENABLED.load(Ordering::SeqCst)
        || !(held(VK_LWIN) || held(VK_RWIN))
        || held(VK_CONTROL)
        || held(VK_SHIFT)
        || held(VK_MENU)
    {
        return false;
    }
    SWALLOWED.store(true, Ordering::SeqCst);
    // Без другой клавиши отпущенная Win открыла бы меню «Пуск».
    press_nothing();
    unsafe {
        let _ = PostMessageW(Some(HWND(WINDOW.load(Ordering::SeqCst) as *mut _)), WM_OPEN, WPARAM(0), LPARAM(0));
    }
    true
}

/// Пустое нажатие. Заодно даёт программе право вывести своё окно на передний план.
pub fn press_nothing() {
    let input = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_NONE, dwFlags: flags, ..Default::default() } },
    };
    unsafe {
        SendInput(&[input(Default::default()), input(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
    }
}

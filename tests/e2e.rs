//! Сквозная проверка на настоящем рабочем столе: запускает программу, нажимает Win+V и другие клавиши,
//! вставляет в окно и сверяет текст. Во время проверки нельзя трогать мышь и клавиатуру, поэтому
//! по умолчанию она пропускается:
//!
//! `cargo test --test e2e -- --ignored`
//!
//! Если задана переменная `CLIPCOPILOT_SHOTS`, снимки окна сохраняются в эту папку.

use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    path::PathBuf,
    process::{Child, Command},
    sync::mpsc,
    thread::{self, sleep},
    time::{Duration, Instant},
};

use clipcopilot::{
    clip::{CF_DIB, Clip, Format, Kind},
    clipboard, phone,
    window::CLASS,
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        Graphics::Gdi::{
            BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
            DIB_RGB_COLORS, FONT_CHARSET, FONT_CLIP_PRECISION, FONT_OUTPUT_PRECISION, FONT_QUALITY, GetDC, GetDIBits,
            SRCCOPY, SelectObject,
        },
        System::Threading::GetCurrentProcessId,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, w},
};

const EN: &str = "Please send the report tomorrow, it is important.";
const RU: &str = "Пожалуйста, отправьте отчёт завтра, это важно.";
const RO: &str = "Vă rog să trimiteți raportul mâine, este important.";

struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Окно с полем ввода, куда программа должна вставлять.
#[derive(Clone, Copy)]
struct Target {
    frame: isize,
    edit: isize,
}

impl Target {
    fn open() -> Self {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || unsafe {
            let frame = CreateWindowExW(
                WS_EX_TOPMOST,
                w!("#32770"),
                w!("Письмо"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                40,
                40,
                900,
                660,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let mut area = RECT::default();
            GetClientRect(frame, &mut area).unwrap();
            let edit = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                None,
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL) as u32),
                0,
                0,
                area.right,
                area.bottom,
                Some(frame),
                None,
                None,
                None,
            )
            .unwrap();
            let font = CreateFontW(
                -20,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                FONT_CHARSET(1),
                FONT_OUTPUT_PRECISION(0),
                FONT_CLIP_PRECISION(0),
                FONT_QUALITY(5),
                0,
                w!("Segoe UI"),
            );
            SendMessageW(edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
            let _ = SetForegroundWindow(frame);
            let _ = SetFocus(Some(edit));
            sender.send(Target { frame: frame.0 as isize, edit: edit.0 as isize }).unwrap();
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                // Обычное окно возвращает фокус полю ввода само.
                if message.message == WM_APP {
                    let _ = SetFocus(Some(edit));
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        });
        receiver.recv().unwrap()
    }

    fn hwnd(self) -> HWND {
        HWND(self.frame as *mut _)
    }

    fn text(self) -> String {
        let mut buffer = [0u16; 4096];
        let len = unsafe {
            SendMessageW(
                HWND(self.edit as *mut _),
                WM_GETTEXT,
                Some(WPARAM(buffer.len())),
                Some(LPARAM(buffer.as_mut_ptr() as isize)),
            )
        };
        String::from_utf16_lossy(&buffer[..len.0 as usize])
    }

    fn set(self, text: &str) {
        let text = HSTRING::from(text);
        unsafe {
            SendMessageW(HWND(self.edit as *mut _), WM_SETTEXT, None, Some(LPARAM(text.as_ptr() as isize)));
            let _ = SetForegroundWindow(self.hwnd());
            let _ = PostMessageW(Some(self.hwnd()), WM_APP, WPARAM(0), LPARAM(0));
        }
        wait("окно с полем ввода впереди", || unsafe { GetForegroundWindow() } == self.hwnd());
    }

    /// Ждёт точный текст в поле.
    #[track_caller]
    fn expect(self, text: &str) {
        let end = Instant::now() + Duration::from_secs(4);
        while self.text() != text {
            assert!(Instant::now() < end, "в поле {:?}, а ожидалось {text:?}", self.text());
            sleep(Duration::from_millis(20));
        }
        // Ничего лишнего не должно прийти следом.
        sleep(Duration::from_millis(150));
        assert_eq!(self.text(), text);
    }
}

#[track_caller]
fn wait(what: &str, ready: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while !ready() {
        assert!(Instant::now() < end, "не дождались: {what}");
        sleep(Duration::from_millis(20));
    }
}

fn event(key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } },
    };
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    sleep(Duration::from_millis(15));
}

fn press(keys: &[VIRTUAL_KEY]) {
    for key in keys {
        event(*key, KEYBD_EVENT_FLAGS(0));
    }
    for key in keys.iter().rev() {
        event(*key, KEYEVENTF_KEYUP);
    }
    sleep(Duration::from_millis(120));
}

fn key(letter: u8) -> VIRTUAL_KEY {
    VIRTUAL_KEY(letter.into())
}

fn type_text(text: &str) {
    for unit in text.encode_utf16() {
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            let input = INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: unit, dwFlags: flags, ..Default::default() } },
            };
            unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
        }
    }
    sleep(Duration::from_millis(200));
}

fn journal() -> HWND {
    unsafe { FindWindowW(CLASS, None) }.unwrap_or_default()
}

fn is_open() -> bool {
    unsafe { IsWindowVisible(journal()).as_bool() && GetForegroundWindow() == journal() }
}

/// Нажимает Win+V и ждёт, пока окно получит фокус.
fn open() {
    press(&[VK_LWIN, key(b'V')]);
    wait("окно журнала", is_open);
    sleep(Duration::from_millis(150));
}

/// Копирует как посторонняя программа: владелец буфера — окно этого теста.
fn copy(target: Target, clip: &Clip) {
    clipboard::put(target.hwnd(), clip, false).unwrap();
    sleep(Duration::from_millis(250));
}

/// Снимок окна журнала.
fn shot(name: &str) {
    let Some(dir) = std::env::var_os("CLIPCOPILOT_SHOTS").map(PathBuf::from) else { return };
    sleep(Duration::from_millis(400));
    unsafe {
        let mut frame = RECT::default();
        let _ = GetWindowRect(journal(), &mut frame);
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        SelectObject(dc, bitmap.into());
        BitBlt(dc, 0, 0, width, height, Some(screen), frame.left, frame.top, SRCCOPY).unwrap();
        let header = BITMAPINFOHEADER {
            biSize: 40,
            biWidth: width,
            biHeight: height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        GetDIBits(dc, bitmap, 0, height as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let mut file = Vec::from(*b"BM");
        for part in [54 + pixels.len() as u32, 0, 54, 40, width as u32, height as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            file.extend(part.to_le_bytes());
        }
        file.extend(pixels);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{name}.bmp")), file).unwrap();
    }
}

/// Картинка 480×240 с плавным переходом цвета.
fn picture() -> Clip {
    let (width, height) = (480i32, 240i32);
    let mut dib: Vec<u8> = Vec::new();
    for part in [40, width as u32, height as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        dib.extend(part.to_le_bytes());
    }
    for y in 0..height {
        for x in 0..width {
            dib.extend([(200 - x / 4) as u8, (90 + y / 3) as u8, (40 + x / 3) as u8, 0]);
        }
    }
    let mut clip = Clip::text("");
    clip.kind = Kind::Image { width: width as u32, height: height as u32 };
    clip.formats = vec![(Format::Standard(CF_DIB), dib)];
    clip
}

/// Вместо Claude API: отвечает готовым переводом.
fn fake_api() -> String {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = format!("http://{}", server.server_addr());
    thread::spawn(move || {
        for request in server.incoming_requests() {
            let answer = serde_json::json!({
                "detected_lang": "en", "fixed": null, "en_to_ru": RU, "en_to_ro": RO
            });
            let body = serde_json::json!({
                "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-6",
                "content": [{ "type": "text", "text": answer.to_string() }],
                "stop_reason": "end_turn", "stop_sequence": null,
                "usage": { "input_tokens": 1, "output_tokens": 1 }
            });
            let kind = tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap();
            let _ = request.respond(tiny_http::Response::from_string(body.to_string()).with_header(kind));
        }
    });
    address
}

fn http(port: u16, method: &str, path: &str, body: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: pc\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

#[test]
#[ignore = "нажимает клавиши на настоящем рабочем столе"]
fn journal_works_end_to_end() {
    let home = std::env::temp_dir().join(format!("clipcopilot-e2e-{}", unsafe { GetCurrentProcessId() }));
    fs::create_dir_all(&home).unwrap();
    let port = 18765;
    // Проверка от языка не зависит, он нужен для снимков.
    let language = std::env::var("CLIPCOPILOT_LANGUAGE").unwrap_or_else(|_| "ru".into());
    let (code, address) = match language.as_str() {
        "en" => ("SMS code: 4821", "10 Main Street, entrance 2, door code 38"),
        "ro" => ("Cod din SMS: 4821", "str. Pușkin 10, scara 2, cod interfon 38"),
        _ => ("Код из СМС: 4821", "ул. Пушкина, 10, подъезд 2, код домофона 38"),
    };
    let json = |text: &str| serde_json::json!({ "text": text }).to_string();
    fs::write(home.join("config.toml"), format!("language = \"{language}\"\nphone_port = {port}\n")).unwrap();
    let launch = || {
        let app = Command::new(env!("CARGO_BIN_EXE_clipcopilot"))
            .env("CLIPCOPILOT_HOME", &home)
            .env("TEXTCOPILOT_HOME", home.join("TextCopilot"))
            .env("ANTHROPIC_API_KEY", "test")
            .env("ANTHROPIC_BASE_URL", fake_api())
            .spawn()
            .unwrap();
        wait("запуск программы", || !journal().is_invalid());
        sleep(Duration::from_millis(500));
        App(app)
    };
    let mut app = launch();
    let target = Target::open();

    // Win+V, Enter: вставляется последнее, а остальное доступно стрелками.
    copy(target, &Clip::text("Ghbdtn? rfr ltkf&"));
    copy(target, &picture());
    copy(target, &Clip::text("https://github.com/AgressiveRuiner/clipcopilot"));
    copy(target, &Clip::text(EN));
    target.set("");
    open();
    shot("journal");
    press(&[VK_RETURN]);
    target.expect(EN);

    // Второе нажатие Win+V закрывает окно и ничего не вставляет.
    open();
    press(&[VK_LWIN, key(b'V')]);
    wait("окно закрылось", || !is_open());
    target.expect(EN);

    // Поиск, другая раскладка.
    target.set("");
    open();
    type_text("ghb");
    press(&[VK_CONTROL, key(b'L')]);
    shot("layout");
    press(&[VK_RETURN]);
    target.expect("Привет, как дела?");

    // Перевод через TextCopilot: две карточки, вставляем вторую.
    target.set("");
    open();
    type_text("report");
    press(&[VK_CONTROL, key(b'T')]);
    sleep(Duration::from_millis(1500));
    shot("translate");
    press(&[VK_DOWN]);
    press(&[VK_RETURN]);
    target.expect(RO);

    // Удаление и закрепление.
    target.set("");
    open();
    type_text("github");
    press(&[VK_DELETE]);
    press(&[VK_BACK]); // «githu»: ничего не найдено
    press(&[VK_RETURN]);
    assert!(is_open(), "вставлять нечего");
    press(&[VK_ESCAPE]); // очищает поиск
    type_text("report");
    press(&[VK_CONTROL, key(b'P')]);
    press(&[VK_ESCAPE]);
    press(&[VK_ESCAPE]);
    wait("окно закрылось", || !is_open());

    // Вкладка телефона.
    open();
    press(&[VK_TAB]);
    shot("phone-off");
    press(&[VK_RETURN]);
    shot("phone-setup");
    let key_file = home.join("phone.key");
    wait("ключ телефона", || phone::load_key(&key_file).is_some());
    let path = format!("/{}", phone::load_key(&key_file).unwrap());
    assert!(http(port, "GET", &path, "").ends_with(RO), "телефон получает последний текст с компьютера");
    assert!(http(port, "POST", &path, &json(code)).starts_with("HTTP/1.1 200"));
    http(port, "POST", &path, &json(address));
    sleep(Duration::from_millis(300));
    shot("phone");
    press(&[VK_DOWN]);
    press(&[VK_RETURN]);
    target.expect(code);
    assert!(http(port, "GET", &path, "").ends_with(RO), "присланное с телефона обратно не уходит");

    // После перезапуска остаётся только закреплённое.
    sleep(Duration::from_millis(2500));
    drop(app);
    wait("программа завершилась", || journal().is_invalid());
    app = launch();
    target.set("");
    open();
    press(&[VK_DOWN]);
    press(&[VK_RETURN]);
    target.expect(EN);

    drop(app);
    let _ = fs::remove_dir_all(home);
}

//! Связывает всё вместе: цикл сообщений, журнал, окно и TextCopilot.

use std::{
    path::Path,
    rc::Rc,
    sync::{
        OnceLock,
        atomic::{AtomicIsize, Ordering},
        mpsc::{self, Sender},
    },
    time::{Duration, SystemTime},
};

use textcopilot::{
    foreground::{self, KEY_V, Target},
    i18n::{self, tr},
    trf,
};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, WPARAM},
        System::{DataExchange::AddClipboardFormatListener, Threading::CreateMutexW},
        UI::{
            Input::KeyboardAndMouse::{
                VIRTUAL_KEY, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_NEXT, VK_PRIOR, VK_RETURN,
                VK_TAB, VK_UP,
            },
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                ASFW_ANY, AllowSetForegroundWindow, DispatchMessageW, FindWindowW, GetMessageW, MB_ICONERROR, MB_OK,
                MSG, MessageBoxW, PostMessageW, PostQuitMessage, SW_SHOWNORMAL, SetTimer, TranslateMessage,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

use crate::{
    autostart,
    clip::{Clip, Origin},
    clipboard::{self, Captured},
    config::{Config, Paths},
    copilot::{Answer, Copilot, Variant, action_for},
    history::{History, Id},
    hook, layout,
    phone::{self, Phone},
    store,
    tray::{Command, Tray},
    window::{CLASS, Hit, Source, Status, View, WM_OPEN, WM_WAKE, Window},
};

const TIMER_CAPTURE: usize = 1;
const TIMER_TICK: usize = 2;
/// Программы кладут в буфер несколько форматов подряд: ждём, пока закончат.
const SETTLE_MS: u32 = 40;
/// TextCopilot на миг копирует выделенное и возвращает прежнее содержимое. За это время
/// он успевает закончить, и временная копия в журнал не попадает.
const SETTLE_WITH_TEXTCOPILOT_MS: u32 = 300;
const TEMPORARY_COPY: Duration = Duration::from_secs(3);

pub enum Event {
    Open,
    Tray(Command),
    ClipboardChanged,
    Paint,
    Key { key: u16, ctrl: bool, shift: bool },
    Char(u16),
    MouseMove(i32, i32),
    Click(i32, i32),
    Wheel(i32),
    Deactivated,
    Timer(usize),
    Answer(u64, Answer),
    PhoneText(String),
    Save,
}

static EVENTS: OnceLock<Sender<Event>> = OnceLock::new();
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Передаёт событие главному потоку из любого места программы.
pub fn post(event: Event) {
    if let Some(events) = EVENTS.get() {
        let _ = events.send(event);
        let window = HWND(WINDOW.load(Ordering::SeqCst) as *mut _);
        if !window.is_invalid() {
            unsafe {
                let _ = PostMessageW(Some(window), WM_WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Просит уже запущенную программу показать окно.
fn wake_running() {
    unsafe {
        if let Ok(window) = FindWindowW(CLASS, None) {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = PostMessageW(Some(window), WM_OPEN, WPARAM(0), LPARAM(0));
        }
    }
}

/// Запускает программу и возвращается после команды «Выход».
pub fn run() -> Result<(), String> {
    // Мьютекс живёт до конца процесса.
    let _mutex = unsafe { CreateMutexW(None, false, w!("Local\\ClipCopilot")) }.map_err(|e| e.to_string())?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        wake_running();
        return Ok(());
    }

    let paths = Paths::prepare().map_err(|e| {
        trf!(
            "Не удалось создать папку настроек: {e}",
            "Could not create the settings folder: {e}",
            "Folderul de setări nu a putut fi creat: {e}"
        )
    })?;
    let (events, inbox) = mpsc::channel();
    let _ = EVENTS.set(events);
    let window = Window::new().map_err(|e| {
        trf!("Не удалось создать окно: {e}", "Could not create the window: {e}", "Fereastra nu a putut fi creată: {e}")
    })?;
    WINDOW.store(window.hwnd.0 as isize, Ordering::SeqCst);

    let (config, config_error) = match Config::load(&paths.config) {
        Ok(config) => (config, None),
        Err(e) => (Config::default(), Some(e)),
    };
    i18n::set(config.language);
    let (saved, history_error) = match store::load(&paths.history) {
        Ok(clips) => (clips, None),
        Err(e) => {
            // Не затираем файл, который не смогли прочитать.
            let copy = paths.history.with_extension("damaged");
            let _ = std::fs::rename(&paths.history, &copy);
            let copy = copy.display();
            let error = trf!(
                "Не удалось прочитать закреплённые записи: {e}\nФайл сохранён как {copy}",
                "Could not read the pinned items: {e}\nThe file was kept as {copy}",
                "Elementele fixate nu au putut fi citite: {e}\nFișierul a fost păstrat ca {copy}"
            );
            (Vec::new(), Some(error))
        }
    };

    let tray = Tray::new(|command| post(Event::Tray(command)))?;
    tray.set_autostart(autostart::is_enabled());
    unsafe {
        AddClipboardFormatListener(window.hwnd).map_err(|e| {
            trf!(
                "Не удалось следить за буфером обмена: {e}",
                "Could not watch the clipboard: {e}",
                "Clipboardul nu a putut fi urmărit: {e}"
            )
        })?;
        SetTimer(Some(window.hwnd), TIMER_TICK, 2000, None);
    }
    hook::start(window.hwnd)?;
    hook::set_enabled(config.intercept_win_v);

    let mut app = App {
        config_time: modified(&paths.config),
        history: History::new(saved, config.history.max_items),
        paths,
        config,
        window,
        tray,
        copilot: Copilot::new(|id, answer| post(Event::Answer(id, answer))),
        request: 0,
        target: None,
        paused: false,
        dirty: false,
        surrogate: None,
        phone: None,
    };
    let phone_error = app.start_phone().err();
    for error in [config_error, history_error, phone_error].into_iter().flatten() {
        app.alert(&error);
    }

    let mut message = MSG::default();
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        while let Ok(event) = inbox.try_recv() {
            app.handle(event);
        }
    }
    app.save();
    Ok(())
}

struct App {
    paths: Paths,
    config: Config,
    config_time: Option<SystemTime>,
    history: History,
    window: Window,
    tray: Tray,
    copilot: Copilot,
    /// Номер последнего запроса к TextCopilot. Ответы на прежние запросы не нужны.
    request: u64,
    /// Окно, куда вставлять. `None`, если журнал открыт из трея.
    target: Option<Target>,
    paused: bool,
    dirty: bool,
    surrogate: Option<u16>,
    /// `None`, если обмен с телефоном выключен или программа на паузе.
    phone: Option<Phone>,
}

impl App {
    fn handle(&mut self, event: Event) {
        match event {
            Event::Open if self.window.visible => self.close(true),
            Event::Open => self.open(Target::current()),
            Event::Tray(command) => self.tray_command(command),
            Event::ClipboardChanged => {
                if !self.paused {
                    let delay = if textcopilot::app::is_running() { SETTLE_WITH_TEXTCOPILOT_MS } else { SETTLE_MS };
                    unsafe { SetTimer(Some(self.window.hwnd), TIMER_CAPTURE, delay, None) };
                }
            }
            Event::Timer(TIMER_CAPTURE) => {
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(Some(self.window.hwnd), TIMER_CAPTURE);
                }
                self.capture();
            }
            Event::Timer(_) => {
                self.reload_config();
                if self.dirty {
                    self.save();
                }
            }
            Event::Paint => self.window.paint(),
            Event::Save => self.save(),
            Event::Answer(id, answer) => self.answer(id, answer),
            Event::PhoneText(text) => {
                let mut clip = Clip::text(text);
                clip.origin = Origin::Phone;
                self.history.add(clip);
                self.history_changed();
                // Настройка закончена: вместо QR-кода показываем первый присланный текст.
                if matches!(self.window.view, View::PhoneSetup(_)) {
                    self.window.view = View::List;
                    self.refresh();
                }
            }
            // Окно уже скрыто, а сообщения ещё приходят.
            _ if !self.window.visible => {}
            Event::Key { key, ctrl, shift } => self.key(VIRTUAL_KEY(key), ctrl, shift),
            Event::Char(unit) => self.char(unit),
            Event::MouseMove(x, y) => {
                if let Some(index) = self.window.hover(x, y) {
                    self.window.select_hovered(index);
                    self.selection_changed();
                }
            }
            Event::Click(x, y) => self.click(self.window.hit(x, y)),
            Event::Wheel(delta) => {
                self.window.scroll_by(delta as f32 * -0.8);
                self.window.paint();
            }
            Event::Deactivated => self.close(false),
        }
    }

    fn open(&mut self, target: Option<Target>) {
        self.target = target;
        self.window.query.clear();
        self.window.only_pinned = false;
        self.window.tab = Origin::Computer;
        self.window.view = View::List;
        self.window.selected = 0;
        self.refresh();
        self.window.show();
        // DPI монитора известен только после показа, а от него зависят миниатюры.
        self.window.set_entries(Vec::new());
        self.refresh();
    }

    fn close(&mut self, return_focus: bool) {
        self.request += 1;
        self.window.hide();
        if let Some(target) = self.target.take()
            && return_focus
        {
            target.activate();
        }
    }

    /// Включает обмен с телефоном, если для него есть ключ.
    fn start_phone(&mut self) -> Result<(), String> {
        // Сначала закрываем прежний порт: новый может быть таким же.
        self.phone = None;
        if let Some(key) = phone::load_key(&self.paths.phone_key).filter(|_| !self.paused) {
            let phone = Phone::start(self.config.phone_port, key, |text| post(Event::PhoneText(text)))?;
            phone.set_latest(self.history.latest_text());
            self.phone = Some(phone);
        }
        Ok(())
    }

    fn enable_phone(&mut self) {
        let path = &self.paths.phone_key;
        // Ключ уже есть, если обмен остановлен паузой или занятым портом: команды на телефоне должны остаться рабочими.
        let result = match phone::load_key(path) {
            _ if self.paused => Err(tr(
                "Программа на паузе. Возобновите её в меню у часов",
                "The program is paused. Resume it from the menu near the clock",
                "Programul este în pauză. Reluați-l din meniul de lângă ceas",
            )
            .to_owned()),
            Some(_) => self.start_phone(),
            None => phone::create_key(path)
                .map_err(|e| {
                    trf!(
                        "Не удалось создать ключ: {e}",
                        "Could not create the key: {e}",
                        "Cheia nu a putut fi creată: {e}"
                    )
                })
                .and_then(|_| self.start_phone()),
        };
        match result {
            Ok(()) => self.show_setup(),
            Err(e) => {
                self.window.status = Status::Error(e);
                self.window.paint();
            }
        }
    }

    fn disable_phone(&mut self) {
        self.phone = None;
        let _ = std::fs::remove_file(&self.paths.phone_key);
        self.switch_tab(Origin::Phone);
    }

    fn show_setup(&mut self) {
        self.window.view = View::PhoneSetup(self.phone.as_ref().and_then(Phone::address));
        self.selection_changed();
    }

    fn switch_tab(&mut self, tab: Origin) {
        self.window.tab = tab;
        self.window.selected = 0;
        self.window.view = View::List;
        self.window.set_entries(Vec::new());
        if tab == Origin::Phone && self.phone.is_none() {
            self.window.view = View::PhoneOff;
        } else if tab == Origin::Phone && self.history.find(tab, "", false).is_empty() {
            self.window.view = View::PhoneSetup(self.phone.as_ref().and_then(Phone::address));
        }
        self.refresh();
    }

    /// Вызывается после каждого изменения журнала, кроме закрепления.
    fn history_changed(&mut self) {
        self.dirty |= self.config.history.keep_after_restart;
        if let Some(phone) = &self.phone {
            phone.set_latest(self.history.latest_text());
        }
        if self.window.visible && self.window.view == View::List {
            self.refresh();
        }
    }

    /// Обновляет список из журнала.
    fn refresh(&mut self) {
        self.window.set_entries(self.history.find(self.window.tab, &self.window.query, self.window.only_pinned));
        self.selection_changed();
    }

    fn selection_changed(&mut self) {
        let text = match self.window.source(self.window.selected) {
            Some(Source::History(_, clip)) => clip.as_text().map(str::to_owned),
            _ => None,
        };
        self.window.action = text.as_deref().and_then(action_for);
        self.window.can_swap = text.is_some_and(|t| layout::swap(&t).is_some());
        self.window.status = Status::Hint(match (self.window.view == View::Results, &self.target) {
            (_, None) => tr(
                "Enter: скопировать, затем вставьте через Ctrl+V",
                "Enter: copy, then paste with Ctrl+V",
                "Enter: copiază, apoi lipiți cu Ctrl+V",
            ),
            (true, _) => {
                tr("Enter: вставить    Esc: назад", "Enter: paste    Esc: back", "Enter: lipește    Esc: înapoi")
            }
            (false, _) => tr(
                "Enter: вставить    Shift+Enter: без оформления",
                "Enter: paste    Shift+Enter: plain text",
                "Enter: lipește    Shift+Enter: fără formatare",
            ),
        });
        self.window.paint();
    }

    fn selected(&self) -> Option<(Id, Rc<Clip>)> {
        match self.window.source(self.window.selected)? {
            Source::History(id, clip) => Some((*id, clip.clone())),
            Source::Variant(_) => None,
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        let selected = self.window.selected;
        let last = self.window.len().saturating_sub(1);
        match key {
            VK_ESCAPE if self.window.view == View::Results => self.back(),
            VK_ESCAPE if !self.window.query.is_empty() => self.search(String::new()),
            VK_ESCAPE => self.close(true),
            VK_TAB if self.window.view != View::Results => self.switch_tab(match self.window.tab {
                Origin::Computer => Origin::Phone,
                Origin::Phone => Origin::Computer,
            }),
            VK_RETURN if self.window.view == View::PhoneOff => self.enable_phone(),
            _ if matches!(self.window.view, View::PhoneOff | View::PhoneSetup(_)) => {}
            VK_RETURN => self.insert(selected, shift),
            VK_UP => self.move_to(selected.saturating_sub(1)),
            VK_DOWN => self.move_to(selected + 1),
            VK_PRIOR => self.move_to(selected.saturating_sub(5)),
            VK_NEXT => self.move_to(selected + 5),
            VK_HOME => self.move_to(0),
            VK_END => self.move_to(last),
            _ if ctrl && (0x31..=0x39).contains(&key.0) => {
                let index = usize::from(key.0 - 0x31);
                if index <= last {
                    self.insert(index, shift);
                }
            }
            _ if self.window.view == View::Results => {}
            VK_DELETE => self.delete(selected),
            VK_BACK if ctrl => self.search(String::new()),
            VK_BACK => {
                let mut query = self.window.query.clone();
                query.pop();
                self.search(query);
            }
            _ if ctrl => match key.0 as u8 {
                b'P' if shift => self.toggle_filter(),
                b'P' => self.pin(selected),
                b'L' => self.swap_layout(),
                b'T' => self.ask_copilot(),
                _ => {}
            },
            _ => {}
        }
    }

    fn char(&mut self, unit: u16) {
        // Символы вне основной плоскости (эмодзи) приходят двумя половинами.
        let units = match self.surrogate.take() {
            Some(high) => vec![high, unit],
            None if (0xD800..0xDC00).contains(&unit) => {
                self.surrogate = Some(unit);
                return;
            }
            None => vec![unit],
        };
        let text = String::from_utf16_lossy(&units);
        if self.window.view == View::List && !text.chars().any(char::is_control) {
            self.search(format!("{}{text}", self.window.query));
        }
    }

    fn click(&mut self, hit: Hit) {
        match hit {
            Hit::Card(i) => self.insert(i, false),
            Hit::Pin(i) => self.pin(i),
            Hit::Delete(i) => self.delete(i),
            Hit::OnlyPinned => self.toggle_filter(),
            Hit::Tab(tab) => self.switch_tab(tab),
            Hit::Setup if matches!(self.window.view, View::PhoneSetup(_)) => {
                self.window.view = View::List;
                self.refresh();
            }
            Hit::Setup => self.show_setup(),
            Hit::EnablePhone => self.enable_phone(),
            Hit::DisablePhone => self.disable_phone(),
            Hit::Back => self.back(),
            Hit::Layout => self.swap_layout(),
            Hit::Copilot => self.ask_copilot(),
            Hit::Nothing => {}
        }
    }

    fn move_to(&mut self, index: usize) {
        self.window.select(index);
        self.selection_changed();
    }

    fn search(&mut self, query: String) {
        self.window.query = query;
        self.window.selected = 0;
        self.refresh();
    }

    fn toggle_filter(&mut self) {
        self.window.only_pinned = !self.window.only_pinned;
        self.window.selected = 0;
        self.refresh();
    }

    fn back(&mut self) {
        self.window.view = View::List;
        self.window.selected = 0;
        self.refresh();
    }

    fn pin(&mut self, index: usize) {
        if let Some(Source::History(id, _)) = self.window.source(index) {
            self.history.toggle_pin(*id);
            self.dirty = true;
            self.refresh();
        }
    }

    fn delete(&mut self, index: usize) {
        if let Some(Source::History(id, _)) = self.window.source(index) {
            self.history.remove(*id);
            self.dirty = true;
            self.history_changed();
        }
    }

    fn swap_layout(&mut self) {
        let swapped = self.selected().and_then(|(_, clip)| layout::swap(clip.as_text()?));
        if let Some(text) = swapped {
            self.request += 1;
            self.show_results(
                tr("Другая раскладка", "Other keyboard layout", "Altă tastatură"),
                vec![Variant { label: tr("Готово к вставке", "Ready to paste", "Gata de lipit"), text }],
            );
        }
    }

    fn ask_copilot(&mut self) {
        if self.window.action.is_none() || matches!(self.window.status, Status::Busy(_)) {
            return;
        }
        if let Some((_, clip)) = self.selected()
            && let Some(text) = clip.as_text()
        {
            self.request += 1;
            self.copilot.ask(self.request, text.to_owned());
            self.window.status = Status::Busy(tr(
                "TextCopilot обрабатывает текст…",
                "TextCopilot is processing the text…",
                "TextCopilot prelucrează textul…",
            ));
            self.window.paint();
        }
    }

    fn answer(&mut self, id: u64, answer: Answer) {
        if id != self.request || !self.window.visible {
            return;
        }
        match answer {
            Ok(variants) => {
                self.show_results(tr("Ответ TextCopilot", "TextCopilot’s answer", "Răspunsul TextCopilot"), variants)
            }
            Err(e) => {
                self.window.status = Status::Error(e);
                self.window.paint();
            }
        }
    }

    fn show_results(&mut self, title: &'static str, variants: Vec<Variant>) {
        self.window.set_results(title, variants);
        self.selection_changed();
    }

    /// Кладёт запись в буфер обмена и вставляет в окно, из которого открыли журнал.
    fn insert(&mut self, index: usize, plain: bool) {
        let clip = match self.window.source(index) {
            Some(Source::History(_, clip)) => {
                let mut clip = Clip::clone(clip);
                clip.at = crate::clip::now();
                clip
            }
            Some(Source::Variant(variant)) => {
                let mut clip = Clip::text(variant.text.trim());
                clip.source = Some("TextCopilot".into());
                clip
            }
            None => return,
        };
        if let Err(e) = clipboard::put(self.window.hwnd, &clip, plain) {
            self.window.status = Status::Error(e);
            self.window.paint();
            return;
        }
        self.history.add(clip);
        let target = self.target.take();
        self.close(false);
        self.history_changed();
        // Если окно закрылось или не отдало фокус, запись остаётся в буфере обмена.
        if target.is_some_and(|t| t.activate()) && foreground::wait_for_modifiers() {
            foreground::press_ctrl(KEY_V);
        }
    }

    fn capture(&mut self) {
        match clipboard::capture(self.window.hwnd, &self.config) {
            Ok(Captured::New(clip)) => {
                self.history.add(clip);
            }
            Ok(Captured::RestoredByTextCopilot) => {
                self.history.forget_fresh(TEMPORARY_COPY);
            }
            // Буфер занят другой программой: эта копия пропускается.
            Ok(Captured::Nothing) | Err(_) => return,
        }
        self.history_changed();
    }

    fn tray_command(&mut self, command: Command) {
        match command {
            Command::Open => self.open(None),
            Command::TogglePause => {
                self.paused = !self.paused;
                self.tray.set_paused(self.paused);
                hook::set_enabled(self.config.intercept_win_v && !self.paused);
                if let Err(e) = self.start_phone() {
                    self.alert(&e);
                }
            }
            Command::ToggleAutostart => {
                let result = if autostart::is_enabled() { autostart::remove() } else { autostart::install() };
                self.tray.set_autostart(autostart::is_enabled());
                if let Err(e) = result {
                    self.alert(&e);
                }
            }
            Command::Clear => {
                self.history.clear();
                self.dirty = true;
                self.history_changed();
            }
            Command::OpenConfig => open_file(&self.paths.config),
            Command::Exit => unsafe { PostQuitMessage(0) },
        }
    }

    fn reload_config(&mut self) {
        let time = modified(&self.paths.config);
        if time == self.config_time {
            return;
        }
        self.config_time = time;
        match Config::load(&self.paths.config) {
            Ok(config) => {
                i18n::set(config.language);
                self.tray.translate();
                self.history.set_limit(config.history.max_items);
                hook::set_enabled(config.intercept_win_v && !self.paused);
                let port_changed = config.phone_port != self.config.phone_port;
                self.config = config;
                self.dirty = true;
                if port_changed && let Err(e) = self.start_phone() {
                    self.alert(&e);
                }
            }
            // Прежние настройки продолжают работать.
            Err(e) => self.alert(&e),
        }
    }

    fn save(&mut self) {
        self.dirty = false;
        let clips = self.history.saved(self.config.history.keep_after_restart);
        if clips.is_empty() && !self.paths.history.exists() {
            return;
        }
        if let Err(e) = store::save(&self.paths.history, &clips) {
            self.alert(&trf!(
                "Не удалось сохранить закреплённые записи: {e}",
                "Could not save the pinned items: {e}",
                "Elementele fixate nu au putut fi salvate: {e}"
            ));
        }
    }

    /// Сообщение показывается в своём потоке, чтобы не останавливать журнал.
    fn alert(&self, text: &str) {
        let text = HSTRING::from(text);
        std::thread::spawn(move || unsafe { MessageBoxW(None, &text, w!("ClipCopilot"), MB_OK | MB_ICONERROR) });
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().and_then(|m| m.modified()).ok()
}

fn open_file(path: &Path) {
    let file = HSTRING::from(path.as_os_str());
    let run = |program: PCWSTR, argument: PCWSTR| unsafe {
        ShellExecuteW(None, w!("open"), program, argument, None, SW_SHOWNORMAL).0 as isize
    };
    // Значение до 32 включительно — ошибка: чаще всего для .toml не выбрана программа.
    if run(PCWSTR(file.as_ptr()), PCWSTR::null()) <= 32 {
        let quoted = HSTRING::from(format!("\"{}\"", path.display()));
        run(w!("notepad.exe"), PCWSTR(quoted.as_ptr()));
    }
}

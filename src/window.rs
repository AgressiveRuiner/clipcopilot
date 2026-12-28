//! Окно журнала: что в нём показано, как оно рисуется и куда попал щелчок. Решения принимает `app`.

use std::rc::Rc;

use textcopilot::i18n::tr;
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute},
            Gdi::{
                ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, ValidateRect,
            },
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
            Threading::{AttachThreadInput, GetCurrentThreadId},
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, Result, w},
};

use crate::{
    app::{Event, post},
    clip::{Clip, Kind, Origin, now},
    clipboard::{Thumbnail, thumbnail},
    copilot::{Action, Variant},
    draw::{Font, Frame, LINE, Painter, Rect},
    history::{Entry, Id},
    hook::press_nothing,
};

/// Будит цикл сообщений, когда в очереди появилось событие.
pub const WM_WAKE: u32 = WM_APP + 1;
/// Win+V или повторный запуск программы.
pub const WM_OPEN: u32 = WM_APP + 2;
pub const CLASS: windows::core::PCWSTR = w!("ClipCopilotWindow");

const WIDTH: f32 = 380.0;
const HEIGHT: f32 = 580.0;
const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
const TABS: f32 = 32.0;
const SEARCH_TOP: f32 = PAD + TABS + GAP;
const LIST_BOTTOM: f32 = HEIGHT - 84.0;
const CARD_PAD: f32 = 12.0;
const TITLE_WIDTH: f32 = WIDTH - 2.0 * PAD - 2.0 * CARD_PAD;
const THUMB_HEIGHT: f32 = 110.0;
const META: f32 = 18.0;

const PIN: &str = "\u{E718}";
const DELETE: &str = "\u{E74D}";
const SEARCH: &str = "\u{E721}";
const BACK: &str = "\u{E72B}";
const QR: &str = "\u{ED14}";

struct Theme {
    background: u32,
    card: u32,
    selected: u32,
    text: u32,
    dim: u32,
    accent: u32,
    error: u32,
}

const DARK: Theme = Theme {
    background: 0x202020,
    card: 0x2B2B2B,
    selected: 0x353535,
    text: 0xFFFFFF,
    dim: 0xA6A6A6,
    accent: 0x60A5FA,
    error: 0xFF8A80,
};
const LIGHT: Theme = Theme {
    background: 0xF3F3F3,
    card: 0xFFFFFF,
    selected: 0xE8EEF7,
    text: 0x1B1B1B,
    dim: 0x616161,
    accent: 0x1F6FEB,
    error: 0xB3261E,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Card(usize),
    Pin(usize),
    Delete(usize),
    OnlyPinned,
    Tab(Origin),
    /// Показать или скрыть QR-код.
    Setup,
    EnablePhone,
    DisablePhone,
    Back,
    Layout,
    Copilot,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    List,
    /// Варианты текста от TextCopilot или другая раскладка.
    Results,
    /// Обмен с телефоном выключен.
    PhoneOff,
    /// QR-код с адресом. `None`, если компьютер не в локальной сети.
    PhoneSetup(Option<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Hint(&'static str),
    Busy(&'static str),
    Error(String),
}

pub enum Source {
    History(Id, Rc<Clip>),
    Variant(Variant),
}

struct Row {
    source: Source,
    title: String,
    thumb: Option<Thumbnail>,
    height: f32,
}

pub struct Window {
    pub hwnd: HWND,
    /// `None` только на время рисования.
    painter: Option<Painter>,
    dpi: u32,
    light: bool,
    pub visible: bool,
    pub query: String,
    pub only_pinned: bool,
    pub tab: Origin,
    pub view: View,
    results_title: &'static str,
    rows: Vec<Row>,
    pub selected: usize,
    scroll: f32,
    pub status: Status,
    /// Что TextCopilot может сделать с выбранной записью.
    pub action: Option<Action>,
    pub can_swap: bool,
    /// Положение мыши при показе: пока она не сдвинулась, выбор не меняется.
    mouse: Option<(f32, f32)>,
}

impl Window {
    pub fn new() -> Result<Self> {
        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                style: CS_DROPSHADOW,
                lpfnWndProc: Some(window_proc),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                CLASS,
                w!("ClipCopilot"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )?;
            // На Windows 10 скруглений нет, и это не ошибка.
            let corners = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corners).cast(),
                size_of_val(&corners) as u32,
            );
            Ok(Self {
                hwnd,
                painter: Some(Painter::new()?),
                dpi: 96,
                light: false,
                visible: false,
                query: String::new(),
                only_pinned: false,
                tab: Origin::Computer,
                view: View::List,
                results_title: "",
                rows: Vec::new(),
                selected: 0,
                scroll: 0.0,
                status: Status::Hint(""),
                action: None,
                can_swap: false,
                mouse: None,
            })
        }
    }

    /// Показывает окно у текстового курсора или мыши и забирает фокус.
    pub fn show(&mut self) {
        unsafe {
            let (point, line) = anchor();
            let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let (mut dpi, mut dpi_y) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
            self.dpi = dpi;
            self.light = is_light();
            self.reset_painter();
            let dark = BOOL::from(!self.light);
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark).cast(),
                size_of_val(&dark) as u32,
            );

            let area = info.rcWork;
            let (width, height) = self.size();
            let (width, height, gap) = (width as i32, height as i32, (GAP * self.scale()) as i32);
            let x = point.x.min(area.right - width - gap).max(area.left);
            let mut y = point.y + line + gap;
            if y + height > area.bottom {
                y = point.y - height - gap;
            }
            // Не поместилось ни снизу, ни сверху: прижимаем к нижнему краю.
            if y < area.top {
                y = (area.bottom - height - gap).max(area.top);
            }
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, width, height, SWP_SHOWWINDOW);
            self.visible = true;
            self.mouse = None;
            focus(self.hwnd);
        }
        self.paint();
    }

    pub fn hide(&mut self) {
        self.visible = false;
        self.reset_painter();
        self.rows.clear();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    fn size(&self) -> (u32, u32) {
        ((WIDTH * self.scale()).round() as u32, (HEIGHT * self.scale()).round() as u32)
    }

    pub fn set_entries(&mut self, entries: Vec<Entry>) {
        let mut old: Vec<Row> = std::mem::take(&mut self.rows);
        let max = (TITLE_WIDTH * self.scale(), THUMB_HEIGHT * self.scale());
        self.rows = entries
            .into_iter()
            .map(|Entry { id, clip }| {
                // Миниатюра и высота той же записи уже посчитаны.
                if let Some(i) = old
                    .iter()
                    .position(|r| matches!(&r.source, Source::History(old, c) if *old == id && c.kind == clip.kind))
                {
                    let row = old.swap_remove(i);
                    return Row { source: Source::History(id, clip), ..row };
                }
                let title = clip.title();
                let thumb = matches!(clip.kind, Kind::Image { .. })
                    .then(|| thumbnail(&clip, max.0 as u32, max.1 as u32))
                    .flatten();
                let body = match &thumb {
                    Some(t) => t.height as f32 / self.scale(),
                    None if title.is_empty() => 0.0,
                    None => self.text_height(&title, 3),
                };
                Row { source: Source::History(id, clip), title, thumb, height: body + META + 2.0 * CARD_PAD }
            })
            .collect();
        self.select(self.selected);
    }

    pub fn set_results(&mut self, title: &'static str, variants: Vec<Variant>) {
        self.view = View::Results;
        self.results_title = title;
        self.rows = variants
            .into_iter()
            .map(|v| Row {
                title: v.text.trim().to_owned(),
                thumb: None,
                height: self.text_height(v.text.trim(), 8) + META + 2.0 * CARD_PAD,
                source: Source::Variant(v),
            })
            .collect();
        self.scroll = 0.0;
        self.select(0);
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn source(&self, index: usize) -> Option<&Source> {
        self.rows.get(index).map(|r| &r.source)
    }

    /// Выбирает карточку и прокручивает список, чтобы она была видна целиком.
    pub fn select(&mut self, index: usize) {
        self.selected = index.min(self.rows.len().saturating_sub(1));
        let top: f32 = self.rows[..self.selected].iter().map(|r| r.height + GAP).sum();
        let height = self.rows.get(self.selected).map_or(0.0, |r| r.height);
        let view = LIST_BOTTOM - self.list_top();
        self.scroll = self.scroll.min(top).max(top + height - view);
        self.scroll_by(0.0);
    }

    pub fn scroll_by(&mut self, by: f32) {
        let content: f32 = self.rows.iter().map(|r| r.height + GAP).sum::<f32>() - GAP;
        self.scroll = (self.scroll + by).min(content - (LIST_BOTTOM - self.list_top())).max(0.0);
    }

    /// Над ответом нет вкладок и поиска, поэтому он начинается выше.
    fn list_top(&self) -> f32 {
        if self.view == View::Results { SEARCH_TOP + 4.0 } else { SEARCH_TOP + 48.0 }
    }

    /// Мышь сдвинулась. `Some`, если под ней другая карточка.
    pub fn hover(&mut self, x: i32, y: i32) -> Option<usize> {
        let point = (x as f32 / self.scale(), y as f32 / self.scale());
        let first = self.mouse.is_none();
        let moved = self.mouse.replace(point) != Some(point);
        match self.hit(x, y) {
            Hit::Card(i) | Hit::Pin(i) | Hit::Delete(i) if moved && !first && i != self.selected => Some(i),
            _ => None,
        }
    }

    /// Выбирает карточку под мышью, не прокручивая список.
    pub fn select_hovered(&mut self, index: usize) {
        self.selected = index;
    }

    fn cards(&self) -> impl Iterator<Item = (usize, &Row, Rect)> {
        let top = self.list_top();
        let mut y = top - self.scroll;
        self.rows.iter().enumerate().filter_map(move |(i, row)| {
            let rect = Rect::new(PAD, y, WIDTH - 2.0 * PAD, row.height);
            y += row.height + GAP;
            (rect.y + rect.h > top && rect.y < LIST_BOTTOM).then_some((i, row, rect))
        })
    }

    pub fn hit(&self, x: i32, y: i32) -> Hit {
        let (x, y) = (x as f32 / self.scale(), y as f32 / self.scale());
        let results = self.view == View::Results;
        if !results {
            for (origin, column) in TAB_COLUMNS {
                if tab_button(column).contains(x, y) {
                    return Hit::Tab(origin);
                }
            }
            if self.has_setup_button() && setup_button().contains(x, y) {
                return Hit::Setup;
            }
        }
        match self.view {
            View::PhoneOff if phone_button().contains(x, y) => return Hit::EnablePhone,
            View::PhoneSetup(_) if phone_button().contains(x, y) => return Hit::DisablePhone,
            View::PhoneOff | View::PhoneSetup(_) => return Hit::Nothing,
            View::List | View::Results => {}
        }
        if (self.list_top()..LIST_BOTTOM).contains(&y) {
            return self.cards().find(|(_, _, rect)| rect.contains(x, y)).map_or(Hit::Nothing, |(i, _, rect)| {
                match (results, pin_button(rect).contains(x, y), delete_button(rect).contains(x, y)) {
                    (false, true, _) => Hit::Pin(i),
                    (false, _, true) => Hit::Delete(i),
                    _ => Hit::Card(i),
                }
            });
        }
        if results {
            return if y < self.list_top() { Hit::Back } else { Hit::Nothing };
        }
        match () {
            _ if filter_button().contains(x, y) => Hit::OnlyPinned,
            _ if layout_button().contains(x, y) && self.can_swap => Hit::Layout,
            _ if copilot_button().contains(x, y) && self.action.is_some() => Hit::Copilot,
            _ => Hit::Nothing,
        }
    }

    pub fn paint(&mut self) {
        if !self.visible {
            return;
        }
        let Some(mut painter) = self.painter.take() else { return };
        // Ошибка означает потерю видеокарты: поверхность создастся заново при следующей перерисовке.
        let _ = painter.paint(self.hwnd, self.size(), self.dpi, |frame| self.draw(frame));
        self.painter = Some(painter);
    }

    fn reset_painter(&mut self) {
        if let Some(painter) = &mut self.painter {
            painter.reset();
        }
    }

    fn text_height(&self, text: &str, max_lines: usize) -> f32 {
        self.painter.as_ref().map_or(LINE, |p| p.text_height(text, TITLE_WIDTH, max_lines))
    }

    fn draw(&self, frame: &mut Frame) {
        let theme = if self.light { &LIGHT } else { &DARK };
        frame.clear(theme.background);
        match &self.view {
            View::Results => self.draw_results_header(frame, theme),
            View::List => {
                self.draw_tabs(frame, theme);
                self.draw_search(frame, theme);
            }
            View::PhoneOff | View::PhoneSetup(_) => {
                self.draw_tabs(frame, theme);
                self.draw_phone(frame, theme);
                return;
            }
        }
        if self.rows.is_empty() {
            let text = match () {
                _ if !self.query.is_empty() => tr("Ничего не найдено", "Nothing found", "Nu s-a găsit nimic"),
                _ if self.only_pinned => tr(
                    "Закреплённых записей нет.\nВыберите запись и нажмите Ctrl+P",
                    "No pinned items.\nSelect an item and press Ctrl+P",
                    "Nu există elemente fixate.\nSelectați un element și apăsați Ctrl+P",
                ),
                _ if self.tab == Origin::Phone => tr(
                    "С телефона пока ничего не пришло",
                    "Nothing has arrived from the phone yet",
                    "Încă nu a sosit nimic de pe telefon",
                ),
                _ => tr(
                    "Журнал пуст.\nСкопируйте что-нибудь",
                    "The history is empty.\nCopy something",
                    "Istoricul este gol.\nCopiați ceva",
                ),
            };
            frame.centered(text, Font::Body, Rect::new(PAD, self.list_top(), WIDTH - 2.0 * PAD, 160.0), theme.dim);
        }
        frame.clip(Rect::new(0.0, self.list_top(), WIDTH, LIST_BOTTOM - self.list_top()), |frame| {
            for (i, row, rect) in self.cards() {
                self.draw_card(frame, theme, row, rect, i == self.selected);
            }
        });
        self.draw_footer(frame, theme);
    }

    fn has_setup_button(&self) -> bool {
        self.tab == Origin::Phone && self.view != View::PhoneOff
    }

    fn draw_tabs(&self, frame: &Frame, theme: &Theme) {
        for (origin, column) in TAB_COLUMNS {
            let (rect, active) = (tab_button(column), origin == self.tab);
            let label = match origin {
                Origin::Computer => tr("Компьютер", "Computer", "Calculator"),
                Origin::Phone => tr("Телефон", "Phone", "Telefon"),
            };
            if active {
                frame.fill(rect, 6.0, theme.selected);
            }
            frame.centered(label, Font::Body, rect, if active { theme.text } else { theme.dim });
        }
        if self.has_setup_button() {
            let open = matches!(self.view, View::PhoneSetup(_));
            frame.centered(QR, Font::Icon, setup_button(), if open { theme.accent } else { theme.dim });
        }
    }

    fn draw_phone(&self, frame: &Frame, theme: &Theme) {
        let text = |y: f32, h: f32, text: &str| frame.text(text, Rect::new(PAD, y, WIDTH - 2.0 * PAD, h), theme.text);
        let label = match &self.view {
            View::PhoneSetup(Some(address)) => {
                text(
                    SEARCH_TOP,
                    3.0 * LINE,
                    tr(
                        "Наведите камеру телефона на код и откройте страницу. На ней показано, как за пару минут настроить обмен.",
                        "Point the phone’s camera at the code and open the page. It shows how to set up sharing in a couple of minutes.",
                        "Îndreptați camera telefonului spre cod și deschideți pagina. Ea arată cum se configurează schimbul în câteva minute.",
                    ),
                );
                draw_qr(frame, address, Rect::new((WIDTH - QR_SIZE) / 2.0, SEARCH_TOP + 70.0, QR_SIZE, QR_SIZE));
                text(
                    SEARCH_TOP + 70.0 + QR_SIZE + 16.0,
                    3.0 * LINE,
                    tr(
                        "Телефон и компьютер должны быть в одной сети Wi-Fi. Код содержит секретный ключ: не показывайте его другим.",
                        "The phone and the computer must be on the same Wi-Fi. The code contains a secret key: do not show it to others.",
                        "Telefonul și calculatorul trebuie să fie în aceeași rețea Wi-Fi. Codul conține o cheie secretă: nu îl arătați altora.",
                    ),
                );
                tr("Отключить телефон", "Disconnect phone", "Deconectează telefonul")
            }
            View::PhoneSetup(None) => {
                text(
                    SEARCH_TOP,
                    4.0 * LINE,
                    tr(
                        "Компьютер не подключён к домашней сети. Подключитесь к тому же Wi-Fi, что и телефон, и откройте вкладку снова.",
                        "The computer is not on a home network. Connect to the same Wi-Fi as the phone and open the tab again.",
                        "Calculatorul nu este conectat la rețeaua de acasă. Conectați-vă la același Wi-Fi ca telefonul și redeschideți fila.",
                    ),
                );
                tr("Отключить телефон", "Disconnect phone", "Deconectează telefonul")
            }
            _ => {
                text(
                    SEARCH_TOP,
                    5.0 * LINE,
                    tr(
                        "Скопировали на iPhone или Android, запустили команду, и текст появился здесь. И обратно: вторая команда забирает последний текст с компьютера.",
                        "Copy on an iPhone or Android phone, run a shortcut, and the text appears here. And the other way: a second shortcut takes the latest text from the computer.",
                        "Copiați pe iPhone sau Android, porniți o scurtătură, iar textul apare aici. Și invers: a doua scurtătură preia ultimul text de pe calculator.",
                    ),
                );
                text(
                    SEARCH_TOP + 6.0 * LINE,
                    5.0 * LINE,
                    tr(
                        "Обмен идёт напрямую по домашней сети, без облака. Windows может спросить о доступе к сети: разрешите его для частных сетей.",
                        "Data goes directly over your home network, without the cloud. Windows may ask about network access: allow it for private networks.",
                        "Datele trec direct prin rețeaua de acasă, fără cloud. Windows poate întreba despre accesul la rețea: permiteți-l pentru rețelele private.",
                    ),
                );
                tr("Включить обмен с телефоном", "Turn on phone sharing", "Activează schimbul cu telefonul")
            }
        };
        let button = phone_button();
        frame.fill(button, 6.0, theme.card);
        frame.centered(label, Font::Body, button, theme.text);
        if let Status::Error(error) = &self.status {
            frame.text(error, Rect::new(PAD, button.y - 4.0 * LINE, WIDTH - 2.0 * PAD, 3.0 * LINE), theme.error);
        }
    }

    fn draw_search(&self, frame: &Frame, theme: &Theme) {
        let field = Rect::new(PAD, SEARCH_TOP, WIDTH - 2.0 * PAD - 44.0, 36.0);
        frame.fill(field, 6.0, theme.card);
        frame.fill(Rect::new(field.x + 2.0, field.y + 34.0, field.w - 4.0, 2.0), 1.0, theme.accent);
        frame.centered(SEARCH, Font::Icon, Rect::new(field.x, field.y, 36.0, 36.0), theme.dim);
        let text = Rect::new(field.x + 36.0, field.y, field.w - 48.0, 36.0);
        // Длинный запрос показывается с конца: там идёт набор.
        let mut query = self.query.as_str();
        while frame.width(query, Font::Body) > text.w - 4.0 {
            query = &query[query.chars().next().map_or(0, char::len_utf8)..];
        }
        if query.is_empty() {
            frame.line(tr("Поиск", "Search", "Căutare"), Font::Body, Rect { x: text.x + 4.0, ..text }, theme.dim);
        } else {
            frame.line(query, Font::Body, text, theme.text);
        }
        let caret = text.x + frame.width(query, Font::Body) + 1.0;
        frame.fill(Rect::new(caret, field.y + 9.0, 1.5, 18.0), 0.0, theme.text);

        let filter = filter_button();
        frame.fill(filter, 6.0, if self.only_pinned { theme.accent } else { theme.card });
        frame.centered(PIN, Font::Icon, filter, if self.only_pinned { theme.background } else { theme.text });
    }

    fn draw_results_header(&self, frame: &Frame, theme: &Theme) {
        frame.centered(BACK, Font::Icon, Rect::new(PAD, PAD, 28.0, 36.0), theme.text);
        frame.line(self.results_title, Font::Body, Rect::new(PAD + 36.0, PAD, 300.0, 36.0), theme.text);
    }

    fn draw_card(&self, frame: &mut Frame, theme: &Theme, row: &Row, rect: Rect, selected: bool) {
        frame.fill(rect, 6.0, if selected { theme.selected } else { theme.card });
        if selected {
            frame.outline(rect, 6.0, 1.5, theme.accent);
        }
        let body = Rect::new(rect.x + CARD_PAD, rect.y + CARD_PAD, TITLE_WIDTH, rect.h - 2.0 * CARD_PAD - META);
        match (&row.thumb, &row.source) {
            (Some(thumb), Source::History(id, _)) => {
                let scale = self.scale();
                let size = Rect::new(body.x, body.y, thumb.width as f32 / scale, thumb.height as f32 / scale);
                frame.image(*id, thumb, size);
            }
            _ => frame.text(&row.title, body, theme.text),
        }
        let details = match &row.source {
            Source::History(_, clip) => clip.details(now()),
            Source::Variant(variant) => variant.label.to_owned(),
        };
        let meta = Rect::new(body.x, rect.y + rect.h - CARD_PAD - META + 6.0, TITLE_WIDTH - 60.0, META);
        frame.line(&details, Font::Small, meta, theme.dim);
        if let Source::History(_, clip) = &row.source {
            if selected || clip.pinned {
                let color = if clip.pinned { theme.accent } else { theme.dim };
                frame.centered(PIN, Font::Icon, pin_button(rect), color);
            }
            if selected {
                frame.centered(DELETE, Font::Icon, delete_button(rect), theme.dim);
            }
        }
    }

    fn draw_footer(&self, frame: &Frame, theme: &Theme) {
        let (text, color) = match &self.status {
            Status::Hint(text) => (*text, theme.dim),
            Status::Busy(text) => (*text, theme.accent),
            Status::Error(text) => (text.as_str(), theme.error),
        };
        let status = Rect::new(PAD, LIST_BOTTOM + 6.0, WIDTH - 2.0 * PAD, 20.0);
        if self.view == View::Results {
            frame.line(text, Font::Small, status, color);
            return;
        }
        // Длинной ошибке отдаём место кнопок: она важнее.
        if matches!(self.status, Status::Error(_)) && frame.width(text, Font::Small) > status.w {
            frame.text(text, Rect::new(status.x, status.y, status.w, 3.0 * LINE + 6.0), color);
            return;
        }
        frame.line(text, Font::Small, status, color);
        let button = |rect: Rect, label: &str, enabled: bool| {
            frame.fill(rect, 6.0, theme.card);
            frame.centered(label, Font::Body, rect, if enabled { theme.text } else { theme.dim });
        };
        button(layout_button(), tr("Раскладка  Ctrl+L", "Layout  Ctrl+L", "Tastatură  Ctrl+L"), self.can_swap);
        let label = self.action.map_or("TextCopilot", Action::label);
        button(copilot_button(), &format!("{label}  Ctrl+T"), self.action.is_some());
    }
}

const TAB_COLUMNS: [(Origin, f32); 2] = [(Origin::Computer, 0.0), (Origin::Phone, 1.0)];
const QR_SIZE: f32 = 232.0;

/// Чёрное на белом в любой теме: иначе не всякая камера распознает код.
fn draw_qr(frame: &Frame, text: &str, rect: Rect) {
    let Ok(code) = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium) else { return };
    frame.fill(rect, 8.0, 0xFFFFFF);
    // Вокруг кода обязательно поле в четыре модуля.
    let module = rect.w / (code.size() + 8) as f32;
    for y in 0..code.size() {
        for x in (0..code.size()).filter(|x| code.get_module(*x, y)) {
            let place = |v: i32| (v + 4) as f32 * module;
            // Небольшое перекрытие убирает светлые швы от сглаживания.
            frame.fill(Rect::new(rect.x + place(x), rect.y + place(y), module + 0.3, module + 0.3), 0.0, 0x000000);
        }
    }
}

fn tab_button(column: f32) -> Rect {
    Rect::new(PAD + column * 108.0, PAD, 104.0, TABS)
}

fn setup_button() -> Rect {
    Rect::new(WIDTH - PAD - 36.0, PAD, 36.0, TABS)
}

fn phone_button() -> Rect {
    Rect::new(PAD, HEIGHT - PAD - 36.0, WIDTH - 2.0 * PAD, 36.0)
}

fn filter_button() -> Rect {
    Rect::new(WIDTH - PAD - 36.0, SEARCH_TOP, 36.0, 36.0)
}

fn footer_button(column: f32) -> Rect {
    let width = (WIDTH - 2.0 * PAD - GAP) / 2.0;
    Rect::new(PAD + column * (width + GAP), HEIGHT - PAD - 36.0, width, 36.0)
}

fn layout_button() -> Rect {
    footer_button(0.0)
}

fn copilot_button() -> Rect {
    footer_button(1.0)
}

fn delete_button(card: Rect) -> Rect {
    Rect::new(card.x + card.w - 34.0, card.y + card.h - 32.0, 28.0, 28.0)
}

fn pin_button(card: Rect) -> Rect {
    let delete = delete_button(card);
    Rect { x: delete.x - 28.0, ..delete }
}

fn is_light() -> bool {
    let (mut value, mut size) = (0u32, 4u32);
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    read.is_ok() && value != 0
}

/// Точка на экране, у которой открыть окно, и высота строки под ней.
unsafe fn anchor() -> (POINT, i32) {
    unsafe {
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        if GetGUIThreadInfo(thread, &mut info).is_ok() && !info.hwndCaret.is_invalid() {
            let RECT { left, top, bottom, .. } = info.rcCaret;
            let mut point = POINT { x: left, y: top };
            if bottom > top && ClientToScreen(info.hwndCaret, &mut point).as_bool() {
                return (point, bottom - top);
            }
        }
        // Браузеры и Electron не сообщают, где текстовый курсор.
        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        (point, 0)
    }
}

/// Выводит окно на передний план. Windows разрешает это только программе, получившей последний ввод.
unsafe fn focus(window: HWND) {
    unsafe {
        press_nothing();
        if SetForegroundWindow(window).as_bool() && GetForegroundWindow() == window {
            return;
        }
        let other = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let own = GetCurrentThreadId();
        if other != 0 && other != own && AttachThreadInput(own, other, true).as_bool() {
            let _ = BringWindowToTop(window);
            let _ = SetForegroundWindow(window);
            let _ = AttachThreadInput(own, other, false);
        }
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let held = |key: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| unsafe { GetKeyState(key.0.into()) } < 0;
    let (x, y) = (i32::from(lparam.0 as i16), i32::from((lparam.0 >> 16) as i16));
    let event = match message {
        WM_PAINT => {
            unsafe {
                let _ = ValidateRect(Some(window), None);
            }
            Event::Paint
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_OPEN => Event::Open,
        WM_CLIPBOARDUPDATE => Event::ClipboardChanged,
        WM_KEYDOWN => Event::Key { key: wparam.0 as u16, ctrl: held(VK_CONTROL), shift: held(VK_SHIFT) },
        WM_CHAR => Event::Char(wparam.0 as u16),
        WM_MOUSEMOVE => Event::MouseMove(x, y),
        WM_LBUTTONUP => Event::Click(x, y),
        WM_MOUSEWHEEL => Event::Wheel(i32::from((wparam.0 >> 16) as i16)),
        WM_ACTIVATE if wparam.0 & 0xFFFF == WA_INACTIVE as usize => Event::Deactivated,
        WM_CLOSE => Event::Deactivated,
        WM_TIMER => Event::Timer(wparam.0),
        // Windows завершает работу.
        WM_QUERYENDSESSION => {
            post(Event::Save);
            return LRESULT(1);
        }
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    };
    post(event);
    LRESULT(0)
}

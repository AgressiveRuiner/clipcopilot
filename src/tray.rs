//! Значок у часов и его меню.

use std::{cell::Cell, sync::Arc};

use textcopilot::i18n::tr;
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Open,
    TogglePause,
    ToggleAutostart,
    Clear,
    OpenConfig,
    Exit,
}

const ITEMS: [(&str, Command); 6] = [
    ("open", Command::Open),
    ("pause", Command::TogglePause),
    ("autostart", Command::ToggleAutostart),
    ("clear", Command::Clear),
    ("config", Command::OpenConfig),
    ("exit", Command::Exit),
];

pub struct Tray {
    icon: TrayIcon,
    pause: MenuItem,
    autostart: MenuItem,
    open: MenuItem,
    clear: MenuItem,
    config: MenuItem,
    exit: MenuItem,
    paused: Cell<bool>,
    autostart_enabled: Cell<bool>,
}

impl Tray {
    pub fn new(on_command: impl Fn(Command) + Send + Sync + 'static) -> Result<Self, String> {
        textcopilot::look::follow_dark_menus();
        // Тексты ставит `translate`.
        let item = |id: &str| MenuItem::with_id(id, "", true, None);
        let (open, pause, autostart) = (item("open"), item("pause"), item("autostart"));
        let (clear, config, exit) = (item("clear"), item("config"), item("exit"));
        let menu = Menu::with_items(&[
            &open,
            &pause,
            &autostart,
            &PredefinedMenuItem::separator(),
            &clear,
            &config,
            &PredefinedMenuItem::separator(),
            &exit,
        ])
        .map_err(|e| e.to_string())?;

        let on_command = Arc::new(on_command);
        let on_click = on_command.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            if let Some((_, command)) = ITEMS.iter().find(|(id, _)| event.id() == id) {
                on_command(*command);
            }
        })));
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                on_click(Command::Open);
            }
        }));

        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(draw(false)?)
            .build()
            .map_err(|e| e.to_string())?;
        let tray = Self {
            icon,
            pause,
            autostart,
            open,
            clear,
            config,
            exit,
            paused: Cell::new(false),
            autostart_enabled: Cell::new(false),
        };
        tray.translate();
        Ok(tray)
    }

    pub fn set_paused(&self, paused: bool) {
        if let Ok(icon) = draw(paused) {
            let _ = self.icon.set_icon(Some(icon));
        }
        self.paused.set(paused);
        self.translate();
    }

    pub fn set_autostart(&self, enabled: bool) {
        self.autostart_enabled.set(enabled);
        self.translate();
    }

    /// Обновляет тексты меню и подсказку: сменился язык, пауза или автозапуск.
    pub fn translate(&self) {
        self.open.set_text(tr("Открыть журнал\tWin+V", "Open history\tWin+V", "Deschide istoricul\tWin+V"));
        self.clear.set_text(tr(
            "Очистить, кроме закреплённого",
            "Clear all except pinned",
            "Golește, cu excepția celor fixate",
        ));
        self.config.set_text(tr("Открыть настройки", "Open settings", "Deschide setările"));
        self.exit.set_text(tr("Выход", "Exit", "Ieșire"));
        self.autostart.set_text(if self.autostart_enabled.get() {
            tr("Выключить автозапуск", "Turn off autostart", "Dezactivează pornirea automată")
        } else {
            tr("Включить автозапуск", "Turn on autostart", "Activează pornirea automată")
        });
        let (pause, tip) = if self.paused.get() {
            (
                tr("Возобновить", "Resume", "Reia"),
                tr("ClipCopilot: на паузе", "ClipCopilot: paused", "ClipCopilot: în pauză"),
            )
        } else {
            (tr("Пауза", "Pause", "Pauză"), "ClipCopilot: Win+V")
        };
        self.pause.set_text(pause);
        let _ = self.icon.set_tooltip(Some(tip));
    }
}

/// Планшет с листом: терракотовый, на паузе серый.
fn draw(paused: bool) -> Result<Icon, String> {
    const SIZE: u32 = 32;
    let board = if paused { [0x7A, 0x7A, 0x7A] } else { [0xD9, 0x77, 0x57] };
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let inside = |l, t, r, b| (l..r).contains(&x) && (t..b).contains(&y);
            let clip = inside(11, 1, 21, 7);
            let line = inside(10, 13, 22, 15) || inside(10, 18, 22, 20) || inside(10, 23, 18, 25);
            let color = if clip || inside(7, 9, 25, 28) && !line { [0xFF; 3] } else { board };
            rgba.extend(color);
            rgba.push(if clip || inside(4, 3, 28, 31) { 0xFF } else { 0 });
        }
    }
    Icon::from_rgba(rgba, SIZE, SIZE).map_err(|e| e.to_string())
}

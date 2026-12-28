//! Значок у часов и его меню.

use std::sync::Arc;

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
}

impl Tray {
    pub fn new(on_command: impl Fn(Command) + Send + Sync + 'static) -> Result<Self, String> {
        let item = |id: &str, text: &str| MenuItem::with_id(id, text, true, None);
        let pause = item("pause", "");
        let autostart = item("autostart", "");
        let menu = Menu::with_items(&[
            &item("open", "Открыть журнал\tWin+V"),
            &pause,
            &autostart,
            &PredefinedMenuItem::separator(),
            &item("clear", "Очистить, кроме закреплённого"),
            &item("config", "Открыть настройки"),
            &PredefinedMenuItem::separator(),
            &item("exit", "Выход"),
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
        let tray = Self { icon, pause, autostart };
        tray.set_paused(false);
        Ok(tray)
    }

    pub fn set_paused(&self, paused: bool) {
        if let Ok(icon) = draw(paused) {
            let _ = self.icon.set_icon(Some(icon));
        }
        let _ = self.icon.set_tooltip(Some(if paused { "ClipCopilot: на паузе" } else { "ClipCopilot: Win+V" }));
        self.pause.set_text(if paused { "Возобновить" } else { "Пауза" });
    }

    pub fn set_autostart(&self, enabled: bool) {
        self.autostart.set_text(if enabled {
            "Выключить автозапуск"
        } else {
            "Включить автозапуск"
        });
    }
}

/// Планшет с листом: синий, на паузе серый.
fn draw(paused: bool) -> Result<Icon, String> {
    const SIZE: u32 = 32;
    let board = if paused { [0x8B, 0x94, 0x9E] } else { [0x1F, 0x6F, 0xEB] };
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

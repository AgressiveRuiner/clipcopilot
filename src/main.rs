#![windows_subsystem = "windows"]

use std::process::ExitCode;

use clipcopilot::{app, autostart};
use windows::{
    Win32::{
        System::Console::{ATTACH_PARENT_PROCESS, AttachConsole},
        UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    },
    core::{HSTRING, w},
};

const HELP: &str = "\
ClipCopilot: журнал буфера обмена по Win+V с TextCopilot

  clipcopilot.exe                      запустить, а если уже запущена, открыть журнал
  clipcopilot.exe --install-autostart  запускать при входе в Windows
  clipcopilot.exe --remove-autostart   убрать автозапуск";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        [] => return start(),
        ["--install-autostart"] => console(|| autostart::install().map(|()| println!("Автозапуск включён"))),
        ["--remove-autostart"] => console(|| autostart::remove().map(|()| println!("Автозапуск выключен"))),
        ["--help" | "-h"] => console(|| {
            println!("{HELP}");
            Ok(())
        }),
        _ => console(|| Err(format!("Неизвестные параметры\n\n{HELP}"))),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// У программы нет своей консоли: печатаем в ту, из которой её запустили.
fn console(command: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
    println!();
    command()
}

fn start() -> ExitCode {
    match app::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            unsafe {
                MessageBoxW(None, &HSTRING::from(e.as_str()), w!("ClipCopilot"), MB_OK | MB_ICONERROR);
            }
            ExitCode::FAILURE
        }
    }
}

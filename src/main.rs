#![windows_subsystem = "windows"]

use std::process::ExitCode;

use clipcopilot::{
    app, autostart,
    config::{Config, Paths},
};
use textcopilot::i18n::{self, tr};
use windows::{
    Win32::{
        System::Console::{ATTACH_PARENT_PROCESS, AttachConsole},
        UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    },
    core::{HSTRING, w},
};

fn help() -> &'static str {
    tr(
        "\
ClipCopilot: журнал буфера обмена по Win+V с TextCopilot

  clipcopilot.exe                      запустить, а если уже запущена, открыть журнал
  clipcopilot.exe --install-autostart  запускать при входе в Windows
  clipcopilot.exe --remove-autostart   убрать автозапуск",
        "\
ClipCopilot: clipboard history on Win+V with TextCopilot

  clipcopilot.exe                      start, or open the history if already running
  clipcopilot.exe --install-autostart  start when you sign in to Windows
  clipcopilot.exe --remove-autostart   turn autostart off",
        "\
ClipCopilot: istoricul clipboardului la Win+V, cu TextCopilot

  clipcopilot.exe                      pornește sau, dacă rulează deja, deschide istoricul
  clipcopilot.exe --install-autostart  pornește la conectarea în Windows
  clipcopilot.exe --remove-autostart   dezactivează pornirea automată",
    )
}

fn main() -> ExitCode {
    // При ошибке в config.toml остаётся язык Windows.
    i18n::set(i18n::Setting::Auto);
    if let Some(config) = Paths::resolve().ok().and_then(|p| Config::load(&p.config).ok()) {
        i18n::set(config.language);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        [] => return start(),
        ["--install-autostart"] => console(|| {
            autostart::install().map(|()| {
                println!("{}", tr("Автозапуск включён", "Autostart is on", "Pornirea automată este activată"))
            })
        }),
        ["--remove-autostart"] => console(|| {
            autostart::remove().map(|()| {
                println!("{}", tr("Автозапуск выключен", "Autostart is off", "Pornirea automată este dezactivată"))
            })
        }),
        ["--help" | "-h"] => console(|| {
            println!("{}", help());
            Ok(())
        }),
        _ => console(|| {
            Err(format!("{}\n\n{}", tr("Неизвестные параметры", "Unknown arguments", "Parametri necunoscuți"), help()))
        }),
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

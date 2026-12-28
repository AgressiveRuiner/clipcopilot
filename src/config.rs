//! Конфигурация `%APPDATA%\ClipCopilot\config.toml`.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use textcopilot::{
    i18n::{self, tr},
    trf,
};

pub const DEFAULT_TOML: &str = include_str!("../config.example.toml");

/// Файл, который создаётся при первом запуске. Языки отличаются только пояснениями.
pub fn default_toml() -> &'static str {
    tr(DEFAULT_TOML, include_str!("../config.example.en.toml"), include_str!("../config.example.ro.toml"))
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub language: i18n::Setting,
    pub intercept_win_v: bool,
    pub phone_port: u16,
    pub history: History,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct History {
    pub max_items: usize,
    pub max_item_mb: usize,
    pub keep_after_restart: bool,
    pub excluded_processes: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self { language: i18n::Setting::Auto, intercept_win_v: true, phone_port: 8765, history: History::default() }
    }
}

impl Default for History {
    fn default() -> Self {
        let excluded = [
            "1Password.exe",
            "Bitwarden.exe",
            "KeePass.exe",
            "KeePassXC.exe",
            "Dashlane.exe",
            "LastPass.exe",
            "ProtonPass.exe",
        ];
        Self {
            max_items: 200,
            max_item_mb: 16,
            keep_after_restart: false,
            excluded_processes: excluded.map(String::from).to_vec(),
        }
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, String> {
        // Блокнот может сохранить файл с BOM.
        let config: Self = toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| {
            trf!("Ошибка в config.toml: {e}", "Error in config.toml: {e}", "Eroare în config.toml: {e}")
        })?;
        if !(1..=5000).contains(&config.history.max_items) {
            return Err(tr(
                "config.toml: history.max_items должно быть от 1 до 5000",
                "config.toml: history.max_items must be from 1 to 5000",
                "config.toml: history.max_items trebuie să fie între 1 și 5000",
            )
            .into());
        }
        if !(1..=128).contains(&config.history.max_item_mb) {
            return Err(tr(
                "config.toml: history.max_item_mb должно быть от 1 до 128",
                "config.toml: history.max_item_mb must be from 1 to 128",
                "config.toml: history.max_item_mb trebuie să fie între 1 și 128",
            )
            .into());
        }
        if config.phone_port < 1024 {
            return Err(tr(
                "config.toml: phone_port должен быть от 1024 до 65535",
                "config.toml: phone_port must be from 1024 to 65535",
                "config.toml: phone_port trebuie să fie între 1024 și 65535",
            )
            .into());
        }
        Ok(config)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| {
            let file = path.display();
            trf!("Не удалось прочитать {file}: {e}", "Could not read {file}: {e}", "Nu s-a putut citi {file}: {e}")
        })?;
        Self::parse(&text)
    }

    /// `exe` — имя файла процесса.
    pub fn is_excluded(&self, exe: &str) -> bool {
        self.history.excluded_processes.iter().any(|p| p.trim().to_lowercase() == exe.to_lowercase())
    }
}

#[derive(Debug, Clone)]
pub struct Paths {
    pub config: PathBuf,
    pub history: PathBuf,
    /// Ключ обмена с телефоном. Нет файла — обмен выключен.
    pub phone_key: PathBuf,
}

impl Paths {
    /// `%APPDATA%\ClipCopilot`, либо `CLIPCOPILOT_HOME`, если переменная задана.
    pub fn resolve() -> io::Result<Self> {
        let dir = match std::env::var_os("CLIPCOPILOT_HOME") {
            Some(dir) => PathBuf::from(dir),
            None => PathBuf::from(std::env::var_os("APPDATA").ok_or(io::ErrorKind::NotFound)?).join("ClipCopilot"),
        };
        Ok(Self { config: dir.join("config.toml"), history: dir.join("history.bin"), phone_key: dir.join("phone.key") })
    }

    /// Создаёт папку и файл настроек, если их ещё нет.
    pub fn prepare() -> io::Result<Self> {
        let paths = Self::resolve()?;
        if let Some(dir) = paths.config.parent() {
            fs::create_dir_all(dir)?;
        }
        if !paths.config.exists() {
            fs::write(&paths.config, default_toml())?;
        }
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_matches_built_in_defaults() {
        assert_eq!(Config::parse(DEFAULT_TOML).unwrap(), Config::default());
        assert_eq!(Config::parse("\u{feff}").unwrap(), Config::default());
        for text in [include_str!("../config.example.en.toml"), include_str!("../config.example.ro.toml")] {
            assert_eq!(Config::parse(text).unwrap(), Config::default());
        }
    }

    #[test]
    fn mistakes_are_reported() {
        assert!(Config::parse("intercept = true").is_err());
        assert!(Config::parse("language = \"de\"").is_err());
        assert!(Config::parse("[history]\nmax_items = 0").is_err());
        assert!(Config::default().is_excluded("keepass.EXE"));
    }
}

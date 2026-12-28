//! Конфигурация `%APPDATA%\ClipCopilot\config.toml`.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::Deserialize;

/// Файл, который создаётся при первом запуске.
pub const DEFAULT_TOML: &str = include_str!("../config.example.toml");

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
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
        Self { intercept_win_v: true, phone_port: 8765, history: History::default() }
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
        let config: Self =
            toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("Ошибка в config.toml: {e}"))?;
        if !(1..=5000).contains(&config.history.max_items) {
            return Err("config.toml: history.max_items должно быть от 1 до 5000".into());
        }
        if !(1..=128).contains(&config.history.max_item_mb) {
            return Err("config.toml: history.max_item_mb должно быть от 1 до 128".into());
        }
        if config.phone_port < 1024 {
            return Err("config.toml: phone_port должен быть от 1024 до 65535".into());
        }
        Ok(config)
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("Не удалось прочитать {}: {e}", path.display()))?;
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
    /// Ключ обмена с iPhone. Нет файла — обмен выключен.
    pub phone_key: PathBuf,
}

impl Paths {
    /// `%APPDATA%\ClipCopilot`, либо `CLIPCOPILOT_HOME`, если переменная задана.
    /// Создаёт папку и файл настроек, если их ещё нет.
    pub fn prepare() -> io::Result<Self> {
        let dir = match std::env::var_os("CLIPCOPILOT_HOME") {
            Some(dir) => PathBuf::from(dir),
            None => PathBuf::from(std::env::var_os("APPDATA").ok_or(io::ErrorKind::NotFound)?).join("ClipCopilot"),
        };
        fs::create_dir_all(&dir)?;
        let paths = Self {
            config: dir.join("config.toml"),
            history: dir.join("history.bin"),
            phone_key: dir.join("phone.key"),
        };
        if !paths.config.exists() {
            fs::write(&paths.config, DEFAULT_TOML)?;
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
    }

    #[test]
    fn mistakes_are_reported() {
        assert!(Config::parse("intercept = true").is_err());
        assert!(Config::parse("[history]\nmax_items = 0").is_err());
        assert!(Config::default().is_excluded("keepass.EXE"));
    }
}

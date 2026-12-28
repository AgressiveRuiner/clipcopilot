//! Одна запись журнала.

use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use textcopilot::{i18n::tr, trf};

pub const CF_DIB: u32 = 8;
pub const CF_UNICODETEXT: u32 = 13;
pub const CF_HDROP: u32 = 15;

/// Формат буфера обмена. Номера зарегистрированных форматов меняются после перезагрузки,
/// поэтому такие форматы хранятся по имени.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    Standard(u32),
    Named(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Text(String),
    Files(Vec<String>),
    Image { width: u32, height: u32 },
}

pub type Formats = Vec<(Format, Vec<u8>)>;

/// Вкладка, в которой показана запись.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Origin {
    #[default]
    Computer,
    Phone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    pub origin: Origin,
    pub kind: Kind,
    /// Данные как были в буфере. У текста CF_UNICODETEXT сюда не входит: он уже есть в `kind`.
    pub formats: Formats,
    /// Программа, из которой скопировано, без `.exe`.
    pub source: Option<String>,
    /// Секунды Unix.
    pub at: u64,
    pub pinned: bool,
}

impl Clip {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            origin: Origin::Computer,
            kind: Kind::Text(text.into()),
            formats: Vec::new(),
            source: None,
            at: now(),
            pinned: false,
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match &self.kind {
            Kind::Text(text) => Some(text),
            _ => None,
        }
    }

    pub fn size(&self) -> usize {
        let main = match &self.kind {
            Kind::Text(text) => text.len(),
            Kind::Files(files) => files.iter().map(String::len).sum(),
            Kind::Image { .. } => 0,
        };
        main + self.formats.iter().map(|(_, data)| data.len()).sum::<usize>()
    }

    /// Одинаковы ли записи одной вкладки. Оформление текста не сравнивается.
    pub fn same_content(&self, other: &Self) -> bool {
        self.origin == other.origin
            && self.kind == other.kind
            && (!matches!(self.kind, Kind::Image { .. }) || self.formats == other.formats)
    }

    /// Что видно на карточке.
    pub fn title(&self) -> String {
        match &self.kind {
            Kind::Text(text) => preview(text),
            Kind::Files(files) => files.iter().map(|f| file_name(f)).collect::<Vec<_>>().join("\n"),
            Kind::Image { .. } => String::new(),
        }
    }

    pub fn details(&self, now: u64) -> String {
        let mut parts = Vec::new();
        match &self.kind {
            Kind::Image { width, height } => {
                parts.push(trf!("Картинка {width}×{height}", "Image {width}×{height}", "Imagine {width}×{height}"))
            }
            Kind::Files(files) if files.len() > 1 => {
                parts.push(format!("{}: {}", tr("Файлы", "Files", "Fișiere"), files.len()))
            }
            Kind::Files(_) => parts.push(tr("Файл", "File", "Fișier").into()),
            Kind::Text(_) => {}
        }
        parts.extend(self.source.clone());
        parts.push(ago(now.saturating_sub(self.at)));
        parts.join(" · ")
    }

    /// `needle` должен быть в нижнем регистре.
    pub fn matches(&self, needle: &str) -> bool {
        let found = |s: &str| s.to_lowercase().contains(needle);
        needle.is_empty()
            || self.source.as_deref().is_some_and(found)
            || match &self.kind {
                Kind::Text(text) => found(text),
                Kind::Files(files) => files.iter().any(|f| found(f)),
                Kind::Image { .. } => ["картинка", "image", "imagine"].iter().any(|word| word.contains(needle)),
            }
    }
}

/// Начало текста без пустых строк и общего отступа.
pub fn preview(text: &str) -> String {
    let start: String = text.trim_start().chars().take(400).collect();
    start.lines().map(str::trim).filter(|l| !l.is_empty()).take(3).collect::<Vec<_>>().join("\n")
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => tr("только что", "just now", "chiar acum").into(),
        60..3600 => {
            let n = seconds / 60;
            trf!("{n} мин назад", "{n} min ago", "acum {n} min")
        }
        3600..86400 => {
            let n = seconds / 3600;
            trf!("{n} ч назад", "{n} h ago", "acum {n} h")
        }
        _ => {
            let n = seconds / 86400;
            trf!("{n} дн. назад", "{n} d ago", "acum {n} z.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_skips_blank_lines_and_indent() {
        assert_eq!(preview("\r\n\n    fn main() {\r\n\r\n        x();\n"), "fn main() {\nx();");
        assert!(preview(&"я".repeat(100_000)).chars().count() <= 400);
    }

    #[test]
    fn details_name_the_source_and_age() {
        let mut clip = Clip::text("привет");
        clip.source = Some("notepad".into());
        clip.at = 1000;
        assert_eq!(clip.details(1000 + 125), "notepad · 2 мин назад");
        assert_eq!(clip.details(900), "notepad · только что");
    }

    #[test]
    fn search_ignores_case() {
        assert!(Clip::text("Отчёт за МАЙ").matches("за май"));
        assert!(!Clip::text("Отчёт").matches("май"));
    }
}

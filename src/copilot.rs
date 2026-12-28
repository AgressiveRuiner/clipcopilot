//! Связь с TextCopilot: его движок, детектор языка, профиль стиля и настройки.
//!
//! Работает и тогда, когда сам TextCopilot не запущен.

use std::{
    fs,
    sync::mpsc::{self, Sender},
    thread,
};

use textcopilot::{
    config::{Behavior, Engine, Paths},
    engine::{self, ClaudeEngine, Outcome},
    i18n::tr,
    lang_detect::{self, Lang},
    style::StyleStore,
    trf,
};

/// Что TextCopilot может сделать с текстом.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Translate,
    Fix,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::Translate => tr("Перевести", "Translate", "Traduce"),
            Action::Fix => tr("Исправить", "Correct", "Corectează"),
        }
    }
}

/// `None`, если язык точно не английский, русский или румынский.
pub fn action_for(text: &str) -> Option<Action> {
    // Для выбора кнопки достаточно начала текста.
    let start: String = text.chars().take(2000).collect();
    let detected = lang_detect::detect(&start);
    match detected.lang {
        Lang::En => Some(Action::Translate),
        Lang::Ru | Lang::Ro => Some(Action::Fix),
        Lang::Other => None,
    }
}

/// Вариант текста с подписью для карточки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub label: &'static str,
    pub text: String,
}

pub type Answer = Result<Vec<Variant>, String>;

pub struct Copilot {
    jobs: Sender<(u64, String)>,
}

impl Copilot {
    /// `on_answer` вызывается в рабочем потоке с номером запроса.
    pub fn new(on_answer: impl Fn(u64, Answer) + Send + 'static) -> Self {
        let (jobs, queue) = mpsc::channel::<(u64, String)>();
        thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("не удалось создать tokio runtime");
            while let Ok((mut id, mut text)) = queue.recv() {
                // Если запросов накопилось несколько, нужен только последний.
                while let Ok(newer) = queue.try_recv() {
                    (id, text) = newer;
                }
                on_answer(id, runtime.block_on(ask(&text)));
            }
        });
        Self { jobs }
    }

    pub fn ask(&self, id: u64, text: String) {
        let _ = self.jobs.send((id, text));
    }
}

async fn ask(text: &str) -> Answer {
    let paths = Paths::resolve().map_err(|e| capitalize(&e.to_string()))?;
    let (config, max_chars) = settings(&fs::read_to_string(&paths.config).unwrap_or_default());
    let core = text.trim();
    let length = core.chars().count();
    if length > max_chars {
        return Err(trf!(
            "В тексте {length} символов, а предел TextCopilot {max_chars}",
            "The text has {length} characters, the TextCopilot limit is {max_chars}",
            "Textul are {length} caractere, limita TextCopilot este {max_chars}"
        ));
    }
    let profile = StyleStore::new(paths.profile).load().map_err(|e| capitalize(&e.to_string()))?;
    let engine = ClaudeEngine::new(&config).map_err(|e| capitalize(&e.to_string()))?;
    let (outcome, _) = engine::transform(&engine, core, lang_detect::detect(core), &profile)
        .await
        .map_err(|e| capitalize(&e.to_string()))?;
    variants(outcome, core)
}

fn variants(outcome: Outcome, source: &str) -> Answer {
    match outcome {
        Outcome::Translated { ru, ro } => Ok(vec![
            Variant { label: tr("Русский", "Russian", "Rusă"), text: ru },
            Variant { label: tr("Румынский", "Romanian", "Română"), text: ro },
        ]),
        Outcome::Fixed { text, .. } if text.trim() == source => {
            Err(tr("Исправлять нечего", "Nothing to correct", "Nu este nimic de corectat").into())
        }
        Outcome::Fixed { text, .. } => {
            Ok(vec![Variant { label: tr("Исправлено", "Corrected", "Corectat"), text }])
        }
        Outcome::Unsupported => Err(tr(
            "Поддерживаются только английский, русский и румынский",
            "Only English, Russian and Romanian are supported",
            "Sunt acceptate doar engleza, rusa și româna",
        )
        .into()),
    }
}

/// Берёт из config.toml TextCopilot только нужное. Файл может быть от более новой версии
/// с незнакомыми полями, поэтому строгий разбор самого TextCopilot здесь не подходит.
fn settings(text: &str) -> (Engine, usize) {
    let (mut engine, mut max_chars) = (Engine::default(), Behavior::default().max_chars);
    let Ok(root) = text.trim_start_matches('\u{feff}').parse::<toml::Table>() else { return (engine, max_chars) };
    if let Some(table) = root.get("engine") {
        if let Some(model) = table.get("model").and_then(|v| v.as_str()) {
            engine.model = model.to_owned();
        }
        if let Some(effort) = table.get("effort").and_then(|v| v.clone().try_into().ok()) {
            engine.effort = effort;
        }
        if let Some(secs) = table.get("timeout_secs").and_then(|v| v.as_integer()) {
            engine.timeout_secs = secs.clamp(5, 600) as u64;
        }
    }
    if let Some(limit) = root.get("behavior").and_then(|b| b.get("max_chars")).and_then(|v| v.as_integer()) {
        max_chars = limit.clamp(1, 50_000) as usize;
    }
    (engine, max_chars)
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

#[cfg(test)]
mod tests {
    use textcopilot::config::{DEFAULT_TOML, Effort};

    use super::*;

    #[test]
    fn button_depends_on_language() {
        assert_eq!(action_for("Please send the report tomorrow."), Some(Action::Translate));
        assert_eq!(action_for("Пришли отчёт завтра, пожалуйста"), Some(Action::Fix));
        assert_eq!(action_for("Te rog să trimiți raportul mâine"), Some(Action::Fix));
        assert_eq!(action_for("请明天发送报告"), None);
    }

    #[test]
    fn translation_is_only_russian_and_romanian() {
        let answer = variants(Outcome::Translated { ru: "да".into(), ro: "da".into() }, "yes").unwrap();
        assert_eq!(answer.iter().map(|v| v.label).collect::<Vec<_>>(), ["Русский", "Румынский"]);
        assert!(variants(Outcome::Fixed { lang: Lang::Ru, text: "да ".into() }, "да").is_err());
    }

    #[test]
    fn settings_survive_unknown_fields_of_newer_versions() {
        assert_eq!(settings(DEFAULT_TOML), (Engine::default(), 8000));
        let newer = "layout = true\n[engine]\nkind = \"local\"\nmodel = \"claude-haiku-5-5\"\neffort = \"high\"\n[behavior]\nmax_chars = 100";
        let (engine, max_chars) = settings(newer);
        assert_eq!((engine.model.as_str(), engine.effort, max_chars), ("claude-haiku-5-5", Effort::High, 100));
        assert_eq!(settings("это не toml").1, 8000);
    }
}

//! Текст, набранный не в той раскладке: «ghbdtn» ↔ «привет». Работает без сети.

const EN: &str = "`qwertyuiop[]asdfghjkl;'zxcvbnm,./~QWERTYUIOP{}ASDFGHJKL:\"ZXCVBNM<>?@#$^&";
const RU: &str = "ёйцукенгшщзхъфывапролджэячсмитьбю.ЁЙЦУКЕНГШЩЗХЪФЫВАПРОЛДЖЭЯЧСМИТЬБЮ,\"№;:?";

/// Переводит текст в другую раскладку. `None`, если в нём нет ни латиницы, ни кириллицы.
pub fn swap(text: &str) -> Option<String> {
    let cyrillic = text.chars().filter(|c| matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё')).count();
    let latin = text.chars().filter(char::is_ascii_alphabetic).count();
    if cyrillic + latin == 0 {
        return None;
    }
    let (from, to) = if cyrillic > latin { (RU, EN) } else { (EN, RU) };
    Some(text.chars().map(|c| from.chars().position(|f| f == c).and_then(|i| to.chars().nth(i)).unwrap_or(c)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swaps_both_ways() {
        assert_eq!(EN.chars().count(), RU.chars().count());
        assert_eq!(swap("Ghbdtn, rfr ltkf&").unwrap(), "Приветб как дела?");
        assert_eq!(swap("ghbdtn? vbh/").unwrap(), "привет, мир.");
        assert_eq!(swap("руддщ").unwrap(), "hello");
        assert_eq!(swap("123 !"), None);
    }
}

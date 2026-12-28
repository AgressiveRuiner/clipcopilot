//! Список записей: новые сверху, повторы поднимаются, лишнее вытесняется.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use crate::clip::{Clip, Origin};

/// Предел памяти на весь журнал без закреплённых записей.
const MAX_BYTES: usize = 256 * 1024 * 1024;

pub type Id = u64;

#[derive(Debug, Clone)]
pub struct Entry {
    pub id: Id,
    pub clip: Rc<Clip>,
}

#[derive(Default)]
pub struct History {
    entries: Vec<Entry>,
    next: Id,
    max_items: usize,
    /// Последняя запись, которой раньше в журнале не было.
    fresh: Option<(Id, Instant)>,
}

impl History {
    pub fn new(clips: Vec<Clip>, max_items: usize) -> Self {
        let mut history = Self { max_items, ..Default::default() };
        for clip in clips {
            let id = history.new_id();
            history.entries.push(Entry { id, clip: Rc::new(clip) });
        }
        history
    }

    fn new_id(&mut self) -> Id {
        self.next += 1;
        self.next
    }

    pub fn set_limit(&mut self, max_items: usize) {
        self.max_items = max_items;
        self.trim();
    }

    /// Добавляет запись. Такая же запись не дублируется, а поднимается наверх.
    pub fn add(&mut self, mut clip: Clip) -> Id {
        let from_phone = clip.origin == Origin::Phone;
        let old = self.entries.iter().position(|e| e.clip.same_content(&clip));
        let id = match old {
            Some(index) => {
                let old = self.entries.remove(index);
                clip.pinned = old.clip.pinned;
                if !from_phone {
                    self.fresh = None;
                }
                old.id
            }
            None => {
                let id = self.new_id();
                if !from_phone {
                    self.fresh = Some((id, Instant::now()));
                }
                id
            }
        };
        self.entries.insert(0, Entry { id, clip: Rc::new(clip) });
        self.trim();
        id
    }

    /// Убирает последнюю запись, если она появилась не раньше `within` назад.
    pub fn forget_fresh(&mut self, within: Duration) -> bool {
        match self.fresh.take() {
            Some((id, at)) if at.elapsed() < within => self.remove(id),
            _ => false,
        }
    }

    fn trim(&mut self) {
        let (mut count, mut bytes) = (0, 0);
        let max_items = self.max_items;
        self.entries.retain(|e| {
            if e.clip.pinned {
                return true;
            }
            count += 1;
            bytes += e.clip.size();
            // Самая новая запись остаётся всегда.
            count == 1 || count <= max_items && bytes <= MAX_BYTES
        });
    }

    pub fn get(&self, id: Id) -> Option<&Rc<Clip>> {
        self.entries.iter().find(|e| e.id == id).map(|e| &e.clip)
    }

    pub fn remove(&mut self, id: Id) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        self.entries.len() != before
    }

    pub fn toggle_pin(&mut self, id: Id) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            let clip = Rc::make_mut(&mut entry.clip);
            clip.pinned = !clip.pinned;
        }
        self.trim();
    }

    /// Удаляет всё, кроме закреплённого.
    pub fn clear(&mut self) {
        self.entries.retain(|e| e.clip.pinned);
    }

    pub fn find(&self, origin: Origin, query: &str, only_pinned: bool) -> Vec<Entry> {
        let needle = query.trim().to_lowercase();
        let shown = |c: &Clip| c.origin == origin && (!only_pinned || c.pinned) && c.matches(&needle);
        self.entries.iter().filter(|e| shown(&e.clip)).cloned().collect()
    }

    /// Последний текст, скопированный на компьютере.
    pub fn latest_text(&self) -> Option<&str> {
        self.entries.iter().filter(|e| e.clip.origin == Origin::Computer).find_map(|e| e.clip.as_text())
    }

    /// Записи для сохранения на диск.
    pub fn saved(&self, all: bool) -> Vec<&Clip> {
        self.entries.iter().map(|e| &*e.clip).filter(|c| all || c.pinned).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(history: &History) -> Vec<String> {
        history.find(Origin::Computer, "", false).iter().map(|e| e.clip.title()).collect()
    }

    #[test]
    fn repeated_copy_moves_up_and_stays_pinned() {
        let mut h = History::new(Vec::new(), 10);
        let a = h.add(Clip::text("a"));
        h.toggle_pin(a);
        h.add(Clip::text("b"));
        assert_eq!(h.add(Clip::text("a")), a);
        assert_eq!(titles(&h), ["a", "b"]);
        assert!(h.get(a).unwrap().pinned);
    }

    #[test]
    fn limit_and_clear_never_touch_pinned() {
        let mut h = History::new(Vec::new(), 2);
        let first = h.add(Clip::text("закреплено"));
        h.toggle_pin(first);
        for i in 0..5 {
            h.add(Clip::text(i.to_string()));
        }
        assert_eq!(titles(&h), ["4", "3", "закреплено"]);
        h.clear();
        assert_eq!(titles(&h), ["закреплено"]);
        assert_eq!(h.saved(false).len(), 1);
    }

    #[test]
    fn only_a_fresh_new_entry_can_be_forgotten() {
        let long = Duration::from_secs(60);
        let mut h = History::new(Vec::new(), 10);
        h.add(Clip::text("a"));
        h.add(Clip::text("b"));
        assert!(h.forget_fresh(long));
        assert!(!h.forget_fresh(long), "второй раз забывать нечего");
        h.add(Clip::text("a"));
        assert!(!h.forget_fresh(long), "повтор существовал раньше");
        assert_eq!(titles(&h), ["a"]);
    }

    #[test]
    fn phone_clips_live_in_their_own_tab() {
        let mut h = History::new(Vec::new(), 10);
        h.add(Clip::text("код"));
        h.add(Clip { origin: Origin::Phone, ..Clip::text("код") });
        h.add(Clip { origin: Origin::Phone, ..Clip::text("с телефона") });
        assert_eq!(titles(&h), ["код"]);
        assert_eq!(h.find(Origin::Phone, "", false).len(), 2);
        assert_eq!(h.latest_text(), Some("код"));
    }

    #[test]
    fn search_and_pinned_filter() {
        let mut h = History::new(Vec::new(), 10);
        let id = h.add(Clip::text("Привет, мир"));
        h.add(Clip::text("hello"));
        assert_eq!(h.find(Origin::Computer, " МИР ", false).len(), 1);
        assert!(h.find(Origin::Computer, "", true).is_empty());
        h.toggle_pin(id);
        assert_eq!(h.find(Origin::Computer, "", true).len(), 1);
    }
}

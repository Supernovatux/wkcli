//! Level-up estimate: the earliest moment the current level could be passed if every lesson is
//! taken as soon as it unlocks and every review is answered correctly as soon as it comes up.
//!
//! A level is passed when 90% of its kanji reach the passing SRS stage (Guru). A kanji unlocks
//! once all of its component radicals have been passed, so locked kanji wait on their radicals.

use std::collections::HashMap;

const HOUR: i64 = 3600;

/// One spaced repetition system (levels 1–2 use a faster one than the rest).
#[derive(Debug, Clone)]
pub struct Srs {
    pub starting_stage: u32,
    pub passing_stage: u32,
    /// Seconds spent at each stage before its review, indexed by stage position.
    pub intervals: Vec<i64>,
}

impl Srs {
    fn interval(&self, stage: u32) -> i64 {
        self.intervals.get(stage as usize).copied().unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Passed,
    /// In reviews at `stage`; next review at `available_at` (Unix seconds).
    Review { stage: u32, available_at: i64 },
    /// Unlocked, lesson not done yet.
    Lesson,
    /// Not unlocked yet.
    Locked,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub is_kanji: bool,
    pub state: State,
    pub srs: u64,
    pub components: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Estimate {
    pub kanji_total: usize,
    pub kanji_passed: usize,
    pub kanji_needed: usize,
    pub radicals_total: usize,
    pub radicals_passed: usize,
    /// When the needed number of kanji could be passed; `None` if the level has no kanji.
    pub level_up_at: Option<i64>,
}

/// WaniKani makes reviews available at the start of the hour.
fn floor_hour(t: i64) -> i64 {
    t - t.rem_euclid(HOUR)
}

/// When an item reviewed (correctly, on time) from `stage` starting at `at` reaches passing.
fn pass_from(srs: &Srs, mut stage: u32, mut at: i64) -> i64 {
    loop {
        stage += 1;
        if stage >= srs.passing_stage {
            return at;
        }
        at = floor_hour(at + srs.interval(stage));
    }
}

/// When an item whose lesson is taken at `at` reaches passing.
fn pass_after_lesson(srs: &Srs, at: i64) -> i64 {
    let stage = srs.starting_stage;
    if stage >= srs.passing_stage {
        return at;
    }
    pass_from(srs, stage, floor_hour(at + srs.interval(stage)))
}

struct Sim<'a> {
    items: &'a HashMap<u64, Item>,
    srs: &'a HashMap<u64, Srs>,
    now: i64,
    memo: HashMap<u64, i64>,
}

impl Sim<'_> {
    /// Earliest time `id` is passed (`now` if it already is or is unknown).
    fn pass_time(&mut self, id: u64) -> i64 {
        if let Some(&t) = self.memo.get(&id) {
            return t;
        }
        let Some(item) = self.items.get(&id) else { return self.now };
        let Some(srs) = self.srs.get(&item.srs) else { return self.now };
        let t = match item.state {
            State::Passed => self.now,
            State::Review { stage, .. } if stage >= srs.passing_stage => self.now,
            State::Review { stage, available_at } => pass_from(srs, stage, available_at.max(self.now)),
            State::Lesson => pass_after_lesson(srs, self.now),
            State::Locked => {
                let unlock = item.components.iter().fold(self.now, |t, &c| t.max(self.pass_time(c)));
                pass_after_lesson(srs, unlock)
            }
        };
        self.memo.insert(id, t);
        t
    }
}

/// `items` holds the level's radicals and kanji plus any components they depend on.
pub fn estimate(items: &HashMap<u64, Item>, srs: &HashMap<u64, Srs>, level_ids: &[u64], now: i64) -> Estimate {
    let mut sim = Sim { items, srs, now, memo: HashMap::new() };
    let passed = |id: &u64| matches!(items.get(id).map(|i| i.state), Some(State::Passed));
    let kanji: Vec<u64> = level_ids.iter().copied().filter(|id| items.get(id).is_some_and(|i| i.is_kanji)).collect();
    let radicals: Vec<u64> = level_ids.iter().copied().filter(|id| items.get(id).is_some_and(|i| !i.is_kanji)).collect();
    let kanji_needed = (kanji.len() * 9).div_ceil(10);

    let mut times: Vec<i64> = kanji.iter().map(|&id| sim.pass_time(id)).collect();
    times.sort_unstable();
    Estimate {
        kanji_total: kanji.len(),
        kanji_passed: kanji.iter().filter(|id| passed(id)).count(),
        kanji_needed,
        radicals_total: radicals.len(),
        radicals_passed: radicals.iter().filter(|id| passed(id)).count(),
        level_up_at: kanji_needed.checked_sub(1).and_then(|i| times.get(i).copied()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standard() -> Srs {
        let h = HOUR;
        Srs { starting_stage: 1, passing_stage: 5, intervals: vec![0, 4 * h, 8 * h, 23 * h, 47 * h, 167 * h] }
    }

    fn item(is_kanji: bool, state: State, components: &[u64]) -> Item {
        Item { is_kanji, state, srs: 1, components: components.to_vec() }
    }

    const NOW: i64 = 1_000 * HOUR + 30 * 60; // half past the hour

    #[test]
    fn lesson_now_passes_after_four_reviews() {
        // Lesson at :30 → first review on the hour 4h later (rounded down), then 8h, 23h, 47h.
        let t = pass_after_lesson(&standard(), NOW);
        assert_eq!(t, floor_hour(NOW + 4 * HOUR) + (8 + 23 + 47) * HOUR);
    }

    #[test]
    fn overdue_review_starts_now() {
        let srs = HashMap::from([(1, standard())]);
        let overdue = |stage| {
            let items = HashMap::from([(1, item(true, State::Review { stage, available_at: NOW - 10 * HOUR }, &[]))]);
            estimate(&items, &srs, &[1], NOW).level_up_at
        };
        assert_eq!(overdue(4), Some(NOW));
        assert_eq!(overdue(3), Some(floor_hour(NOW + 47 * HOUR)));
    }

    #[test]
    fn locked_kanji_waits_for_its_slowest_radical() {
        let srs = HashMap::from([(1, standard())]);
        let r_fast = item(false, State::Review { stage: 4, available_at: NOW + 2 * HOUR }, &[]);
        let r_slow = item(false, State::Lesson, &[]);
        let k = item(true, State::Locked, &[10, 11]);
        let items = HashMap::from([(10, r_fast), (11, r_slow), (20, k)]);
        let est = estimate(&items, &srs, &[10, 11, 20], NOW);
        let unlock = pass_after_lesson(&standard(), NOW);
        assert_eq!(est.level_up_at, Some(pass_after_lesson(&standard(), unlock)));
        assert_eq!((est.kanji_total, est.kanji_needed, est.radicals_total), (1, 1, 2));
    }

    #[test]
    fn ninety_percent_of_kanji_is_enough() {
        let srs = HashMap::from([(1, standard())]);
        let mut items = HashMap::new();
        let mut ids = Vec::new();
        // 9 kanji pass soon; the 10th is slow and must not matter (ceil(0.9 * 10) = 9).
        for id in 0..9 {
            items.insert(id, item(true, State::Review { stage: 4, available_at: NOW + (id as i64) * HOUR }, &[]));
            ids.push(id);
        }
        items.insert(9, item(true, State::Lesson, &[]));
        ids.push(9);
        let est = estimate(&items, &srs, &ids, NOW);
        assert_eq!(est.kanji_needed, 9);
        assert_eq!(est.level_up_at, Some(NOW + 8 * HOUR));
    }
}

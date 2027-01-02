//! What goes to the broker, written down before it is sent. After a crash it tells what may
//! exist, and the limits of a day are counted from it.

use std::fs;
use std::io;
use std::path::Path;

use chrono::{Duration, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vs_core::{OrderDraft, RuleDraft, Time, tr, trf};

use crate::disk::{self, Folder};
use crate::hours::limit_day;

/// Both have the same content, so that one of them may be damaged or lost.
const FILES: [&str; 2] = ["orders.json", "orders-copy.json"];
/// Limits need a day and the list of orders a week.
const KEEP_DAYS: i64 = 30;
/// Seconds that a request may still take to have its effect once nobody waits for it any more. In
/// less nobody can do the same by hand.
const TRAVEL: i64 = 30;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum What {
    Order(OrderDraft),
    /// With the id that the app gave the rule.
    Rule(String, RuleDraft),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fate {
    /// From before the request until its answer.
    Sending,
    /// It may exist.
    Unknown,
    /// The id that the broker gave it.
    Accepted(String),
    Refused,
    /// It surely never arrived.
    Unsent,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// The id under which the broker makes it only once.
    pub key: String,
    pub account: i64,
    pub at: Time,
    pub what: What,
    /// Of the stock.
    pub name: String,
    /// The name of the rule that made the order.
    pub rule: Option<String>,
    /// Won for a unit of the currency, when it was sent.
    pub rate: Decimal,
    /// What it counts for the day, in won. Nothing for a sale. The full amount until it is
    /// known what was really bought. For a rule, what its order may cost.
    pub counted: Decimal,
    pub fate: Fate,
    /// Filled, canceled or refused, so it doesn't change any more.
    pub is_over: bool,
    /// Everything was stopped while it was open or on its way, so it has to be canceled, now or
    /// as soon as it turns up.
    #[serde(default)]
    pub is_unwanted: bool,
    /// Since when it isn't sent any more, if its answer was lost. What the broker has made later
    /// is something else.
    #[serde(default)]
    pub given_up: Option<Time>,
    pub note: Option<String>,
}

impl Entry {
    /// Nobody knows whether it exists.
    pub fn is_unknown(&self) -> bool {
        matches!(self.fate, Fate::Sending | Fate::Unknown)
    }

    pub fn order(&self) -> Option<&OrderDraft> {
        match &self.what {
            What::Order(draft) => Some(draft),
            What::Rule(..) => None,
        }
    }

    /// Whether something that the broker has made at this time can be what was sent here.
    pub fn can_be_from(&self, made: Time) -> bool {
        let latest = self.at + Duration::minutes(10);
        let end = self.given_up.map(|at| at + Duration::seconds(TRAVEL));
        let latest = end.map_or(latest, |end| end.min(latest));
        (self.at - Duration::minutes(1)..=latest).contains(&made)
    }

    /// The id of the broker.
    pub fn id(&self) -> Option<&str> {
        match &self.fate {
            Fate::Accepted(id) => Some(id),
            _ => None,
        }
    }
}

/// What the limits of a day have left is the difference to this.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    /// Purchases, in won.
    pub amount: Decimal,
    pub orders: u32,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    /// Grows with every change, so the newer file is known.
    version: u64,
    #[serde(default)]
    gap: Option<NaiveDate>,
    /// Read one by one, as a newer version of the app may have written some of them.
    entries: Vec<Value>,
}

pub struct Journal {
    folder: Folder,
    version: u64,
    entries: Vec<Entry>,
    /// A day whose orders aren't all known, because the files were damaged.
    gap: Option<NaiveDate>,
    /// That was found out at this start.
    is_lost: bool,
}

impl Journal {
    /// The second value is true if something in the files couldn't be read.
    pub fn load(folder: Folder, now: Time) -> (Self, bool) {
        let mut best: Option<Saved> = None;
        let mut is_damaged = false;
        for path in FILES
            .iter()
            .filter_map(|f| Some(folder.0.as_ref()?.join(f)))
        {
            match read(&path) {
                Ok(Some(saved)) => {
                    if best.as_ref().is_none_or(|b| b.version < saved.version) {
                        best = Some(saved);
                    }
                }
                Ok(None) => {}
                Err(()) => {
                    disk::set_aside(&path);
                    is_damaged = true;
                }
            }
        }
        let is_lost = best.is_none() && is_damaged;
        let saved = best.unwrap_or(Saved {
            version: 0,
            gap: None,
            entries: Vec::new(),
        });
        let count = saved.entries.len();
        let entries = saved.entries.into_iter();
        let mut entries: Vec<Entry> = entries
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect();
        let is_lost = is_lost || entries.len() < count;
        for entry in &mut entries {
            if entry.fate == Fate::Sending {
                entry.fate = Fate::Unknown;
            }
        }
        let mut journal = Self {
            folder,
            version: saved.version,
            entries,
            gap: saved.gap,
            is_lost,
        };
        if is_lost {
            journal.gap = Some(limit_day(now));
            // If that fails, it is tried again with the next change.
            let _ = journal.write(now);
        }
        (journal, is_lost)
    }

    /// Nothing may be sent unless this succeeds.
    pub fn add(&mut self, entry: Entry) -> Result<(), String> {
        let now = entry.at;
        self.entries.push(entry);
        self.write(now).map_err(|e| {
            self.entries.pop();
            trf!(
                "주문 기록을 저장하지 못해 보내지 않았습니다 ({e}).",
                "Not sent, because the order record couldn't be saved ({e})."
            )
        })
    }

    /// For an order that exists in any case, so it has to be known even if it can't be written
    /// down. Whether it is on the disk, too.
    pub fn keep(&mut self, entry: Entry) -> bool {
        let now = entry.at;
        self.entries.push(entry);
        self.write(now).is_ok()
    }

    /// Whether the change is on the disk, too. If not, it is written with the next one.
    /// Until then the files say less than what is known, which is the safe side.
    pub fn change(&mut self, key: &str, now: Time, act: impl FnOnce(&mut Entry)) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|e| e.key == key) else {
            return true;
        };
        let before = entry.clone();
        act(entry);
        *entry == before || self.write(now).is_ok()
    }

    /// Everything that is still open or on its way has to go. Whether that is on the disk, too.
    pub fn stop(&mut self, now: Time) -> bool {
        let open = self.entries.iter_mut().filter(|e| !e.is_over);
        let mut is_any = false;
        for entry in open {
            entry.is_unwanted = true;
            if entry.is_unknown() {
                // Nothing leaves after this.
                entry.given_up.get_or_insert(now);
            }
            is_any = true;
        }
        !is_any || self.write(now).is_ok()
    }

    /// After a start nobody knows when the app has sent something for the last time, but surely
    /// before this moment.
    pub fn give_up(&mut self, now: Time) {
        let lost = self.entries.iter_mut();
        let lost = lost.filter(|e| e.fate == Fate::Unknown && e.given_up.is_none());
        let count = lost.map(|e| e.given_up = Some(now)).count();
        if count > 0 {
            let _ = self.write(now);
        }
    }

    fn write(&mut self, now: Time) -> io::Result<()> {
        let Some(dir) = &self.folder.0 else {
            return Err(io::Error::other(tr!(
                "저장할 폴더가 없음",
                "no folder to save in"
            )));
        };
        let oldest = now - Duration::days(KEEP_DAYS);
        self.entries.retain(|e| !e.is_over || e.at > oldest);
        self.version += 1;
        let saved = json!({
            "version": self.version, "gap": self.gap, "entries": self.entries,
        });
        fs::create_dir_all(dir)?;
        for file in FILES {
            disk::replace(&dir.join(file), saved.to_string().as_bytes())?;
        }
        Ok(())
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Orders that can still be open. Each is for one day, so older ones are over in any case.
    pub fn open_orders(&self, now: Time) -> impl Iterator<Item = &Entry> {
        let oldest = now - Duration::days(2);
        let orders = self.entries.iter().filter(|e| e.order().is_some());
        orders.filter(move |e| !e.is_over && e.at > oldest)
    }

    pub fn get(&self, key: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.key == key)
    }

    /// The entry of an order that the broker knows by this id.
    pub fn of(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id() == Some(id))
    }

    /// All orders that were sent, or may have been, on the day of this moment. Rules only
    /// count once they have ordered something.
    pub fn usage(&self, now: Time) -> Usage {
        let day = limit_day(now);
        let sent = self.entries.iter().filter(|e| e.order().is_some());
        let sent = sent.filter(|e| limit_day(e.at) == day && e.fate != Fate::Unsent);
        sent.fold(Usage::default(), |sum, e| Usage {
            amount: sum.amount + e.counted,
            orders: sum.orders + 1,
        })
    }

    /// The clock of the computer may be wrong, so the day of a gap that was found at the start
    /// is set again by the one of the broker.
    pub fn date_gap(&mut self, now: Time) {
        if self.is_lost && self.gap != Some(limit_day(now)) {
            self.gap = Some(limit_day(now));
            let _ = self.write(now);
        }
        self.is_lost = false;
    }

    /// Whether orders of this day are missing, so that the limits can't be checked.
    pub fn has_gap(&self, now: Time) -> bool {
        self.gap == Some(limit_day(now))
    }
}

fn read(path: &Path) -> Result<Option<Saved>, ()> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(|_| ()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
    }
}

#[cfg(test)]
pub mod tests {
    use rust_decimal::dec;
    use vs_core::{OrderPrice, OrderSize, Side, Symbol};

    use super::*;
    use crate::hours::tests::at;
    use crate::tests::{Scratch, scratch};

    pub fn entry(key: &str, time: &str, counted: Decimal) -> Entry {
        Entry {
            key: key.into(),
            account: 3,
            at: at(time),
            what: What::Order(OrderDraft {
                symbol: Symbol::new("AAPL"),
                side: Side::Buy,
                price: OrderPrice::Limit(dec!(200)),
                size: OrderSize::Shares(dec!(1)),
            }),
            name: "애플".into(),
            rule: None,
            rate: dec!(1400),
            counted,
            fate: Fate::Sending,
            is_over: false,
            is_unwanted: false,
            given_up: None,
            note: None,
        }
    }

    const NOON: &str = "2026-07-02T12:00:00+09:00";

    fn open(dir: &Scratch) -> (Journal, bool) {
        Journal::load(Folder(Some(dir.to_path_buf())), at(NOON))
    }

    #[test]
    fn what_was_being_sent_in_a_crash_is_unknown_afterwards() {
        let dir = scratch();
        let (mut journal, _) = open(&dir);
        journal.add(entry("a", NOON, dec!(280_000))).unwrap();
        journal.add(entry("b", NOON, dec!(1))).unwrap();
        journal.change("b", at(NOON), |e| e.fate = Fate::Accepted("7".into()));
        let (journal, is_lost) = open(&dir);
        assert!(!is_lost);
        assert_eq!(journal.get("a").unwrap().fate, Fate::Unknown);
        assert_eq!(journal.of("7").unwrap().key, "b");
        assert_eq!(journal.usage(at(NOON)).orders, 2);
    }

    #[test]
    fn what_is_made_after_the_last_try_is_something_else() {
        let dir = scratch();
        let (mut journal, _) = open(&dir);
        for key in ["stopped", "crashed", "given up"] {
            journal.add(entry(key, NOON, dec!(5))).unwrap();
        }
        let later = |seconds| at(NOON) + Duration::seconds(seconds);
        let can_be = |journal: &Journal, key: &str, seconds| {
            journal.get(key).unwrap().can_be_from(later(seconds))
        };
        // As long as it is being sent, and the broker takes it for the same.
        assert!(can_be(&journal, "stopped", -50) && can_be(&journal, "stopped", 590));
        assert!(!can_be(&journal, "stopped", -70) && !can_be(&journal, "stopped", 610));
        journal.change("given up", later(20), |e| {
            e.fate = Fate::Unknown;
            e.given_up = Some(later(20));
        });
        journal.change("crashed", later(20), |e| e.is_over = true);
        journal.stop(later(60));
        journal.change("crashed", later(60), |e| e.is_over = false);
        let (mut journal, _) = open(&dir);
        journal.give_up(later(200));
        // By the time of the last try, of the stop and of the next start.
        for (key, last) in [("given up", 20), ("stopped", 60), ("crashed", 200)] {
            assert!(can_be(&journal, key, last + 25), "{key}");
            assert!(!can_be(&journal, key, last + 35), "{key}");
        }
    }

    #[test]
    fn either_file_is_enough() {
        for broken in FILES {
            for content in ["", "{\"version\": 9, \"entr", "\0\0\0"] {
                let dir = scratch();
                let (mut journal, _) = open(&dir);
                journal.add(entry("a", NOON, dec!(5))).unwrap();
                fs::write(dir.join(broken), content).unwrap();
                let (mut journal, is_lost) = open(&dir);
                assert!(!is_lost && journal.get("a").is_some());
                // The next change repairs the other one.
                journal.add(entry("b", NOON, dec!(5))).unwrap();
                fs::remove_file(dir.join(FILES[0])).unwrap();
                let (journal, _) = open(&dir);
                assert_eq!(journal.entries().len(), 2);
            }
        }
    }

    #[test]
    fn a_lost_journal_is_never_taken_for_an_empty_one() {
        let dir = scratch();
        let (mut journal, _) = open(&dir);
        journal.add(entry("a", NOON, dec!(5))).unwrap();
        for file in FILES {
            fs::write(dir.join(file), "garbage").unwrap();
        }
        let (journal, is_lost) = open(&dir);
        assert!(is_lost && journal.has_gap(at(NOON)));
        // Starting once more doesn't make it forget.
        let (journal, is_lost) = open(&dir);
        assert!(!is_lost && journal.has_gap(at("2026-07-03T07:59:00+09:00")));
        assert!(!journal.has_gap(at("2026-07-03T08:00:00+09:00")));
        let kept = fs::read_dir(&*dir).unwrap().filter(|f| {
            let name = f.as_ref().unwrap().file_name();
            name.to_string_lossy().contains(".damaged-")
        });
        assert_eq!(kept.count(), 2);
    }

    #[test]
    fn an_entry_of_a_newer_version_doesnt_hide_the_others() {
        let dir = scratch();
        let (mut journal, _) = open(&dir);
        journal.add(entry("a", NOON, dec!(5))).unwrap();
        for file in FILES {
            let text = fs::read_to_string(dir.join(file)).unwrap();
            let text = text.replace("\"entries\":[", "\"entries\":[{\"key\":\"new\"},");
            fs::write(dir.join(file), text).unwrap();
        }
        let (journal, is_lost) = open(&dir);
        assert!(is_lost && journal.has_gap(at(NOON)));
        assert!(journal.get("a").is_some());
    }

    #[test]
    fn nothing_is_sent_that_cant_be_written_down() {
        let dir = scratch();
        let (mut journal, _) = open(&dir);
        // A folder in place of the file, as a full disk is hard to have.
        fs::create_dir_all(dir.join("orders.json.new")).unwrap();
        let why = journal.add(entry("a", NOON, dec!(5))).unwrap_err();
        assert!(why.contains("보내지 않았습니다"), "{why}");
        assert!(journal.entries().is_empty());
        let (mut journal, _) = Journal::load(Folder(None), at(NOON));
        assert!(journal.add(entry("a", NOON, dec!(5))).is_err());
        // What exists already is another matter.
        assert!(!journal.keep(entry("b", NOON, dec!(5))));
        assert_eq!(journal.usage(at(NOON)).orders, 1);
    }

    #[test]
    fn an_order_can_only_be_open_for_a_day() {
        let dir = scratch();
        let (mut journal, _) = open(&dir);
        journal
            .add(entry("old", "2026-06-30T09:00:00+09:00", dec!(5)))
            .unwrap();
        for key in ["over", "open"] {
            journal.add(entry(key, NOON, dec!(5))).unwrap();
        }
        journal.change("over", at(NOON), |e| e.is_over = true);
        let open = journal.open_orders(at(NOON)).map(|e| e.key.as_str());
        assert_eq!(open.collect::<Vec<_>>(), ["open"]);
    }

    #[test]
    fn a_day_of_limits_lasts_through_the_american_night() {
        let dir = scratch();
        let (mut journal, _) = open(&dir);
        for (key, time) in [
            ("yesterday", "2026-07-02T07:59:59+09:00"),
            ("evening", "2026-07-02T23:30:00+09:00"),
            ("night", "2026-07-03T00:30:00+09:00"),
            ("tomorrow", "2026-07-03T08:00:00+09:00"),
        ] {
            journal.add(entry(key, time, dec!(100))).unwrap();
        }
        let usage = journal.usage(at("2026-07-03T04:00:00+09:00"));
        assert_eq!((usage.orders, usage.amount), (2, dec!(200)));
        // What never arrived doesn't count, and what was refused only as a number.
        let now = at("2026-07-03T04:00:00+09:00");
        journal.change("evening", now, |e| e.fate = Fate::Unsent);
        journal.change("night", now, |e| {
            e.fate = Fate::Refused;
            e.counted = dec!(0);
        });
        let usage = journal.usage(now);
        assert_eq!((usage.orders, usage.amount), (1, dec!(0)));
    }

    #[test]
    fn old_entries_go_only_when_they_are_over() {
        let dir = scratch();
        let (mut journal, _) = open(&dir);
        journal
            .add(entry("open", "2026-03-01T12:00:00+09:00", dec!(1)))
            .unwrap();
        let mut over = entry("over", "2026-03-01T12:00:00+09:00", dec!(1));
        over.is_over = true;
        journal.add(over).unwrap();
        journal.add(entry("new", NOON, dec!(1))).unwrap();
        let keys: Vec<&str> = journal.entries().iter().map(|e| e.key.as_str()).collect();
        assert_eq!(keys, ["open", "new"]);
    }
}

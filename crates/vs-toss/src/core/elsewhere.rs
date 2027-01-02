//! Accounts that aren't on screen. What this app has left open there goes on, so it is followed
//! all the same, and the screen gets to know how much it is.

use vs_core::{Elsewhere, tr, trf};

use super::rules::{Kept, title};
use super::{Core, Reading, Task};
use crate::auto::is_over;
use crate::failure::Failure;
use crate::hours::trading_date;

impl Core {
    /// As long as nobody knows which account will be on screen, all of them are.
    pub(super) fn is_elsewhere(&self, account: i64) -> bool {
        self.account.is_some_and(|on_screen| on_screen != account)
    }

    /// Whether these keys are for this account. With others there are other accounts, and nothing
    /// can be read or stopped there.
    pub(super) fn is_reached(&self, account: i64) -> bool {
        self.accounts.iter().any(|a| a.id == account)
    }

    /// Where something is that the screen doesn't show, for after its name.
    pub(super) fn place_of(&self, account: i64) -> String {
        if !self.is_elsewhere(account) {
            return String::new();
        }
        match self.accounts.iter().find(|a| a.id == account) {
            Some(found) => trf!(" ({} 계좌)", " ({} account)", found.label),
            None => tr!(
                " (지금 키로 볼 수 없는 계좌)",
                " (an account that this key can't see)"
            )
            .into(),
        }
    }

    /// What messages call a real rule.
    pub(super) fn name_of(&self, kept: &Kept) -> String {
        title(&kept.rule.draft) + &self.place_of(kept.account)
    }

    /// Does these as soon as possible for an account that may not be on screen.
    pub(super) fn hurry_for(&mut self, account: i64, tasks: &[Task]) {
        match self.is_elsewhere(account) {
            true => self.hurry(&[Task::Elsewhere]),
            false => self.hurry(tasks),
        }
    }

    /// The task that follows the orders or rules of an account, if `task` does it on screen.
    pub(super) fn task_for(&self, account: i64, task: Task) -> Task {
        match self.is_elsewhere(account) {
            true => Task::Elsewhere,
            false => task,
        }
    }

    /// Follows what is open in the other accounts of these keys.
    pub(super) fn ask_elsewhere(&mut self) {
        let others = self.accounts.iter().map(|a| a.id);
        let others = others.filter(|id| self.is_elsewhere(*id));
        let readings: Vec<Reading> = others.flat_map(|id| self.readings_of(id)).collect();
        if readings.is_empty() {
            return self.settle(Task::Elsewhere);
        }
        self.work(
            move |client| {
                let (mut all, mut failed) = (Vec::new(), None::<Failure>);
                for reading in readings {
                    match reading(client) {
                        Ok(then) => all.push(then),
                        // One that fails is no reason to forget the others, unless all do.
                        Err(failure) => {
                            let is_general = failure.is_general();
                            failed.get_or_insert(failure);
                            if is_general {
                                break;
                            }
                        }
                    }
                }
                Ok((all, failed))
            },
            |core, result| {
                let Ok((all, failed)) = result else {
                    return core.settle(Task::Elsewhere);
                };
                match failed {
                    Some(failure) => core.fail(Task::Elsewhere, &failure),
                    None => core.settle(Task::Elsewhere),
                }
                for then in all {
                    then(core);
                }
            },
        );
    }

    /// What has to be read of an account that isn't on screen. The orders come last, so that they
    /// have what the rules were seen to have ordered.
    fn readings_of(&self, account: i64) -> Vec<Reading> {
        let rules = || self.kept.iter().filter(|k| k.account == account);
        let has_rules = |is_daily| {
            let mut open = rules().filter(|k| k.is_open());
            open.any(|k| k.rule.draft.trigger.is_daily() == is_daily)
        };
        let has_orders = self.sent_in(account).any(|(e, _)| !e.is_over)
            || rules().any(|k| k.trace.is_some())
            || self.late.iter().any(|k| k.account == account);
        let mut all = Vec::new();
        if has_rules(false) {
            all.push(self.reading_of_conditionals(account));
        }
        if has_rules(true) {
            all.push(self.reading_of_strategies(account));
        }
        if has_orders {
            all.push(self.reading_of_orders(account));
        }
        all
    }

    /// What is open in accounts that aren't on screen, one after the other. Those of other keys
    /// come together at the end.
    pub(super) fn elsewhere(&self) -> Vec<Elsewhere> {
        // Without keys nothing can be stopped here, and the user was told that when they went.
        if self.is_sample || self.account.is_none() {
            return Vec::new();
        }
        let now = self.now();
        let count = |label: Option<&String>, is_it: &dyn Fn(i64) -> bool| {
            let orders = self.journal.open_orders(now).filter(|e| is_it(e.account));
            let rules = self.kept.iter().filter(|k| is_it(k.account) && k.is_open());
            // Nobody reads there that it is over.
            let rules = rules.filter(|k| {
                let draft = &k.rule.draft;
                label.is_some() || !is_over(draft, trading_date(draft.symbol.country(), now))
            });
            Elsewhere {
                account: label.cloned(),
                orders: orders.count(),
                rules: rules.count(),
            }
        };
        let others = self.accounts.iter().filter(|a| self.is_elsewhere(a.id));
        let others = others.map(|a| count(Some(&a.label), &|account| account == a.id));
        let unknown = count(None, &|account| !self.is_reached(account));
        let all = others.chain([unknown]);
        all.filter(|e| e.orders + e.rules > 0).collect()
    }
}

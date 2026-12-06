//! The commands of the Predictions screen and its pane: an id, a name, keys and what it does,
//! registered with the app's keymap (`keys::REGISTRY`), which binds the keys, lists them in the
//! menu bar and the ⌘/ help, and draws their keycap hints. Buttons run these same commands by
//! id, so a key and its button can't do different things.

use rune::Tx;

use super::{State, Tab};
use crate::api::record::RangeKey;
use crate::keys::Command;

/// On the Predictions screen.
pub const PREDICTIONS: &[Command] = &[
    Command { id: "predictions.next", name: "Next Prediction", keys: &["j", "down"], run: |s, tx| step(s, 1, tx) },
    Command { id: "predictions.previous", name: "Previous Prediction", keys: &["k", "up"], run: |s, tx| step(s, -1, tx) },
    Command { id: "predictions.open", name: "Open Prediction", keys: &["enter", "right"], run: open_focused },
    Command { id: "predictions.approve-trade", name: "Approve Trade…", keys: &["a"], run: |s, _| s.ask_approve_first() },
    Command { id: "predictions.reject-trade", name: "Reject Trade", keys: &["r"], run: |s, _| s.reject_first() },
    Command {
        id: "predictions.how-picks-work",
        name: "How Picks Work",
        keys: &["shift+/"],
        run: |s, _| {
            s.more.explain = !s.more.explain;
            true
        },
    },
    Command { id: "predictions.record-week", name: "Record: Last 7 Days", keys: &["alt+1"], run: |s, _| range(s, RangeKey::Week) },
    Command { id: "predictions.record-month", name: "Record: Last 30 Days", keys: &["alt+2"], run: |s, _| range(s, RangeKey::Month) },
    Command { id: "predictions.record-all", name: "Record: All Time", keys: &["alt+3"], run: |s, _| range(s, RangeKey::All) },
];

/// While a Prediction is open in the pane.
pub const PREDICTION_PANE: &[Command] = &[
    Command { id: "predictions.close-pane", name: "Close Prediction", keys: &["left"], run: close },
    Command { id: "predictions.cash-out", name: "Cash Out…", keys: &["c"], run: |s, _| s.cash_out_selected() },
];

fn range(s: &mut State, key: RangeKey) -> bool {
    s.set_range(key);
    true
}

/// Walk the list; the pane follows and the row takes focus.
fn step(s: &mut State, by: i32, tx: &mut Tx) -> bool {
    let did = s.step_prediction(by);
    if did && let Some(sel) = s.pred_sel.clone() {
        tx.focus(row_key(s, &sel), true);
    }
    did
}

/// Return or → on a Prediction's row: open it in the pane (focus stays in the list).
fn open_focused(s: &mut State, tx: &mut Tx) -> bool {
    let id = tx.focused().and_then(|f| f.strip_prefix("pred-").or_else(|| f.strip_prefix("settled-"))).map(str::to_string);
    match id {
        Some(id) => {
            s.open_prediction(id);
            true
        }
        None => false,
    }
}

/// ←: close the pane, focus back on its row.
fn close(s: &mut State, tx: &mut Tx) -> bool {
    let back = s.pred_sel.clone().map(|id| row_key(s, &id));
    if !s.close_pane() {
        return false;
    }
    if let Some(k) = back {
        tx.focus(k, true);
    }
    true
}

/// The element key of a Prediction's row in the list.
pub fn row_key(s: &State, id: &str) -> String {
    let open = s.preds.ready().and_then(|(p, _)| p.predictions.iter().find(|p| p.id == id)).is_some_and(|p| p.status == "open");
    if open { format!("pred-{id}") } else { format!("settled-{id}") }
}

impl State {
    /// The Predictions in list order: open ones, then settled.
    pub fn prediction_order(&self) -> Vec<String> {
        let Some((p, _)) = self.preds.ready() else { return vec![] };
        let open = p.predictions.iter().filter(|p| p.status == "open");
        let settled = p.predictions.iter().filter(|p| p.status != "open");
        open.chain(settled).map(|p| p.id.clone()).collect()
    }

    /// Select the next (`+1`) or previous (`-1`) Prediction; from none, the first.
    pub fn step_prediction(&mut self, by: i32) -> bool {
        if self.tab != Tab::Predictions {
            return false;
        }
        let order = self.prediction_order();
        if order.is_empty() {
            return false;
        }
        let at = self.pred_sel.as_ref().and_then(|id| order.iter().position(|o| o == id));
        let next = match at {
            None => 0,
            Some(i) => (i as i32 + by).clamp(0, order.len() as i32 - 1) as usize,
        };
        if at == Some(next) {
            return true;
        }
        self.open_prediction(order[next].clone());
        true
    }

    /// Open a Prediction in the pane (already open: stays).
    pub fn open_prediction(&mut self, id: String) {
        if self.pred_sel.as_deref() != Some(&id) {
            self.select_prediction(id);
        }
    }

    /// Cash out the open Prediction (an open one); whether a sheet opened.
    pub fn cash_out_selected(&mut self) -> bool {
        if self.tab != Tab::Predictions || self.cash.is_some() {
            return false;
        }
        let Some(id) = self.pred_sel.clone() else { return false };
        let combo = match self.preds.ready().and_then(|(p, _)| p.predictions.iter().find(|p| p.id == id)) {
            Some(p) if p.status == "open" => p.kind == "combo",
            _ => return false,
        };
        self.open_cash_out(&id, combo);
        true
    }

    fn first_pending(&self) -> Option<String> {
        self.trades.ready().and_then(|t| super::act::pending(t).first().map(|t| t.id.clone()))
    }

    /// Approve asks first (the confirm sheet), as the button does.
    pub fn ask_approve_first(&mut self) -> bool {
        match self.first_pending() {
            Some(id) if self.desk.busy.is_none() && self.tab == Tab::Predictions => {
                self.desk.confirm = Some(id);
                true
            }
            _ => false,
        }
    }

    pub fn reject_first(&mut self) -> bool {
        match self.first_pending() {
            Some(id) if self.desk.busy.is_none() && self.tab == Tab::Predictions => {
                self.decide_trade(id, false);
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn the_list_walks_and_c_cashes_out_only_an_open_one() {
        let mut s = State::demo(Config::from_env());
        s.go(Tab::Predictions);
        assert!(s.step_prediction(1));
        assert_eq!(s.pred_sel.as_deref(), Some("pr_1"));
        s.step_prediction(1);
        s.step_prediction(-1);
        assert_eq!(s.pred_sel.as_deref(), Some("pr_1"));
        assert!(s.cash_out_selected());
        assert!(s.cash.is_some());
        s.close_cash_out();
        for _ in 0..10 {
            s.step_prediction(1);
        }
        assert_eq!(s.pred_sel.as_deref(), Some("pr_6"), "stops at the end");
        assert!(!s.cash_out_selected(), "a settled one can't be cashed out");
        assert!(s.cash.is_none());
    }

    #[test]
    fn approve_asks_first_and_reject_rejects() {
        let mut s = State::demo(Config::from_env());
        s.go(Tab::Predictions);
        assert!(s.ask_approve_first());
        assert_eq!(s.desk.confirm.as_deref(), Some("tp_demo"), "asks first; nothing sent");
        s.desk.confirm = None;
        assert!(s.reject_first());
        assert!(s.desk.outcome.as_ref().is_some_and(|(_, o)| o.contains("Rejected")));
    }
}

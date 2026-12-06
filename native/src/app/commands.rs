//! The commands of the Predictions screens, Settings and Alerts: an id, a name, a suggested key
//! and what it does, for the app's keymap (menu bar, ⌘/ help, keycap hints) to take up. The
//! screens' own key handlers and buttons run these same commands by id, so a key and its button
//! can't do different things. The keys are suggestions in the keymap's words; the keymap owns
//! the final bindings.

use super::extras::SettingsTab;
use super::{State, Tab};
use crate::api::record::RangeKey;
use crate::api::sharp::PriceDisplay;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandId {
    RefreshPredictions,
    NextPrediction,
    PreviousPrediction,
    ClosePane,
    CashOut,
    ApproveTrade,
    RejectTrade,
    HowPicksWork,
    RecordWeek,
    RecordMonth,
    RecordAll,
    TogglePriceDisplay,
    Settings,
    AlertSettings,
    ToggleTheme,
    ToggleShortcutHints,
}

/// Where a command applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    Global,
    Predictions,
    /// The Prediction pane (a Prediction open beside the list).
    PredictionPane,
    Settings,
}

pub struct Command {
    pub id: CommandId,
    pub name: &'static str,
    /// The suggested key, as the help sheet would print it.
    pub key: &'static str,
    pub context: Context,
    /// Runs it; whether it did anything (a key it didn't use passes on).
    pub run: fn(&mut State) -> bool,
}

pub const COMMANDS: &[Command] = &[
    Command {
        id: CommandId::RefreshPredictions,
        name: "Refresh Predictions",
        key: "⌘R",
        context: Context::Predictions,
        run: |s| {
            s.load_predictions();
            s.load_trades();
            s.load_sharp();
            true
        },
    },
    Command {
        id: CommandId::NextPrediction,
        name: "Next Prediction",
        key: "↓ or J",
        context: Context::Predictions,
        run: |s| s.step_prediction(1),
    },
    Command {
        id: CommandId::PreviousPrediction,
        name: "Previous Prediction",
        key: "↑ or K",
        context: Context::Predictions,
        run: |s| s.step_prediction(-1),
    },
    Command {
        id: CommandId::ClosePane,
        name: "Close Prediction",
        key: "← or Esc",
        context: Context::PredictionPane,
        run: |s| s.close_pane(),
    },
    Command { id: CommandId::CashOut, name: "Cash Out…", key: "C", context: Context::PredictionPane, run: |s| s.cash_out_selected() },
    Command {
        id: CommandId::ApproveTrade,
        name: "Approve Trade…",
        key: "A",
        context: Context::Predictions,
        run: |s| s.ask_approve_first(),
    },
    Command { id: CommandId::RejectTrade, name: "Reject Trade", key: "R", context: Context::Predictions, run: |s| s.reject_first() },
    Command {
        id: CommandId::HowPicksWork,
        name: "How Picks Work",
        key: "?",
        context: Context::Predictions,
        run: |s| {
            s.more.explain = !s.more.explain;
            true
        },
    },
    Command {
        id: CommandId::RecordWeek,
        name: "Record: Last 7 Days",
        key: "⌥1",
        context: Context::Predictions,
        run: |s| {
            s.set_range(RangeKey::Week);
            true
        },
    },
    Command {
        id: CommandId::RecordMonth,
        name: "Record: Last 30 Days",
        key: "⌥2",
        context: Context::Predictions,
        run: |s| {
            s.set_range(RangeKey::Month);
            true
        },
    },
    Command {
        id: CommandId::RecordAll,
        name: "Record: All Time",
        key: "⌥3",
        context: Context::Predictions,
        run: |s| {
            s.set_range(RangeKey::All);
            true
        },
    },
    Command {
        id: CommandId::TogglePriceDisplay,
        name: "Show Prices as Multipliers",
        key: "⌘⇧M",
        context: Context::Global,
        run: |s| {
            let next = if s.more.price_display == PriceDisplay::Cents { PriceDisplay::Multiplier } else { PriceDisplay::Cents };
            s.set_price_display(next);
            true
        },
    },
    Command {
        id: CommandId::Settings,
        name: "Settings…",
        key: "⌘,",
        context: Context::Global,
        run: |s| {
            s.open_settings_tab(SettingsTab::Leagues);
            true
        },
    },
    Command {
        id: CommandId::AlertSettings,
        name: "Alerts",
        key: "⌘5",
        context: Context::Global,
        run: |s| {
            s.open_settings_tab(SettingsTab::Alerts);
            true
        },
    },
    Command {
        id: CommandId::ToggleTheme,
        name: "Light / Graphite",
        key: "⌘⇧L",
        context: Context::Global,
        run: |s| {
            // Before a choice, the Mac's appearance; the title bar's key knows which that is.
            s.set_dark(Some(!s.dark.unwrap_or(false)));
            true
        },
    },
    Command {
        id: CommandId::ToggleShortcutHints,
        name: "Show Shortcuts on Buttons",
        key: "⌘⇧/",
        context: Context::Global,
        run: |s| {
            let on = !s.more.show_shortcut_hints;
            s.set_shortcut_hints(on);
            true
        },
    },
];

pub fn command(id: CommandId) -> &'static Command {
    COMMANDS.iter().find(|c| c.id == id).unwrap_or(&COMMANDS[0])
}

/// Run a command by id.
pub fn run(s: &mut State, id: CommandId) -> bool {
    (command(id).run)(s)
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
    fn every_command_has_one_id_and_a_key() {
        let mut ids: Vec<CommandId> = COMMANDS.iter().map(|c| c.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), COMMANDS.len());
        assert!(COMMANDS.iter().all(|c| !c.key.is_empty() && !c.name.is_empty()));
        assert_eq!(command(CommandId::CashOut).key, "C");
    }

    #[test]
    fn arrows_walk_the_list_and_c_cashes_out_only_an_open_one() {
        let mut s = State::demo(Config::from_env());
        s.go(Tab::Predictions);
        assert!(run(&mut s, CommandId::NextPrediction));
        assert_eq!(s.pred_sel.as_deref(), Some("pr_1"));
        run(&mut s, CommandId::NextPrediction);
        run(&mut s, CommandId::PreviousPrediction);
        assert_eq!(s.pred_sel.as_deref(), Some("pr_1"));
        assert!(run(&mut s, CommandId::CashOut));
        assert!(s.cash.is_some());
        s.close_cash_out();
        for _ in 0..10 {
            run(&mut s, CommandId::NextPrediction);
        }
        assert_eq!(s.pred_sel.as_deref(), Some("pr_6"), "stops at the end");
        assert!(!run(&mut s, CommandId::CashOut), "a settled one can't be cashed out");
        assert!(s.cash.is_none());
    }

    #[test]
    fn a_asks_before_approving_and_r_rejects() {
        let mut s = State::demo(Config::from_env());
        s.go(Tab::Predictions);
        assert!(run(&mut s, CommandId::ApproveTrade));
        assert_eq!(s.desk.confirm.as_deref(), Some("tp_demo"), "asks first; nothing sent");
        s.desk.confirm = None;
        assert!(run(&mut s, CommandId::RejectTrade));
        assert!(s.desk.outcome.as_ref().is_some_and(|(_, o)| o.contains("Rejected")));
    }
}

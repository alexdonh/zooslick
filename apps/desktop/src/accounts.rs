//! The accounts on this device, and which one the window shows.

use gpui_kit::*;
use zooslick_core::{
    Account,
    vm::{self, AccountRow},
};

use crate::{core, log_error};

const ACTIVE: &str = "account";

pub struct Accounts {
    pub rows: Vec<AccountRow>,
    active: Option<i64>,
    /// The window shows the sign-in, which stays until [`Accounts::signed_in`].
    pub adding: bool,
    /// Something went wrong outside of any view.
    pub notice: Option<SharedString>,
    /// A message to open as soon as the view of its account is there: account, message.
    pub wanted: Option<(i64, u64)>,
    _updates: Task<()>,
}

pub struct GlobalAccounts(pub Entity<Accounts>);

impl Global for GlobalAccounts {}

/// The account has a new connection, which ends all lists of an earlier one.
pub struct Connected(pub i64);

impl EventEmitter<Connected> for Accounts {}

impl Accounts {
    pub fn global(cx: &App) -> Entity<Self> {
        cx.global::<GlobalAccounts>().0.clone()
    }

    /// Tells the person what did not work.
    pub fn notify(error: &zooslick_core::Error, cx: &mut App) {
        let text = error.message().into();
        Self::global(cx).update(cx, |accounts, cx| {
            accounts.notice = Some(text);
            cx.notify();
        });
    }

    pub fn new(cx: &mut Context<Self>) -> Self {
        let core = core(cx);
        let active = core.setting(ACTIVE).ok().flatten();
        let (mut rows, mut notice) = (vec![], None);
        let updates = match core.account_rows() {
            Ok(updates) => {
                // the first report is there at once
                if let Ok(diffs) = updates.try_recv() {
                    vm::apply(&mut rows, diffs);
                }
                cx.spawn(async move |this, cx| {
                    while let Ok(diffs) = updates.recv().await {
                        let update = |this: &mut Self, cx: &mut Context<Self>| {
                            vm::apply(&mut this.rows, diffs);
                            cx.notify();
                        };
                        if this.update(cx, update).is_err() {
                            break;
                        }
                    }
                })
            }
            Err(e) => {
                notice = Some(e.message().into());
                Task::ready(())
            }
        };
        Self {
            rows,
            active: active.and_then(|id| id.parse().ok()),
            adding: false,
            notice,
            wanted: None,
            _updates: updates,
        }
    }

    pub fn active(&self) -> Option<&AccountRow> {
        let chosen = self.rows.iter().find(|row| Some(row.id) == self.active);
        chosen.or(self.rows.first())
    }

    pub fn activate(&mut self, id: i64, cx: &mut Context<Self>) {
        self.active = Some(id);
        self.adding = false;
        log_error(core(cx).set_setting(ACTIVE, &id.to_string()));
        cx.notify();
    }

    pub fn signed_in(&mut self, account: &Account, cx: &mut Context<Self>) {
        self.notice = None;
        self.connect(account.id, cx);
        self.activate(account.id, cx);
    }

    pub fn connect(&mut self, id: i64, cx: &mut Context<Self>) {
        // its state comes with the rows
        match core(cx).connect(id) {
            Ok(_) => cx.emit(Connected(id)),
            Err(e) => self.notice = Some(e.message().into()),
        }
        cx.notify();
    }

    pub fn sign_out(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Err(e) = core(cx).remove_account(id) {
            self.notice = Some(e.message().into());
        }
        cx.notify();
    }

    /// A `zulip://` link that the browser gave to the system.
    pub fn open_link(&mut self, link: &str, cx: &mut Context<Self>) {
        match core(cx).finish_browser_login(link) {
            Ok(account) => self.signed_in(&account, cx),
            Err(e) => {
                self.notice = Some(e.message().into());
                cx.notify();
            }
        }
    }
}

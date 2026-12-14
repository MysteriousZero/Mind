use crate::app::actions::database::sync_execution_actions;
use crate::app::actions::session_recovery::flush_editor_session;
use crate::app::state::AppState;
use crate::db::backend::BackendCapabilities;
use crate::services::query_service::TransactionAction;
use crate::ui::components::status_bar::TransactionControls;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;
use gtk::gio;
use gtk::prelude::*;
use gtk::{AlertDialog, ApplicationWindow, Label};
use std::cell::Cell;
use std::rc::Rc;

pub fn sync_transaction_ui(
    window: &ApplicationWindow,
    tx_controls: &TransactionControls,
    capabilities: Option<BackendCapabilities>,
    running: bool,
    in_transaction: bool,
) {
    let tx_supported = capabilities.is_some_and(|cap| cap.transactions);
    tx_controls.sync(tx_supported, in_transaction);

    let set_enabled = |name: &str, enabled: bool| {
        if let Some(action) = window
            .lookup_action(name)
            .and_downcast::<gio::SimpleAction>()
        {
            action.set_enabled(enabled);
        }
    };

    set_enabled("tx-begin", tx_supported && !running && !in_transaction);
    set_enabled("tx-commit", tx_supported && !running && in_transaction);
    set_enabled("tx-rollback", tx_supported && !running && in_transaction);
}

pub fn install(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    editor_panel: &EditorPanel,
    schema_panel: &SchemaBrowserPanel,
) {
    for (action_name, tx_action, pending_msg, done_msg) in [
        (
            "tx-begin",
            TransactionAction::Begin,
            "Beginning transaction…",
            "Transaction started",
        ),
        (
            "tx-commit",
            TransactionAction::Commit,
            "Committing transaction…",
            "Transaction committed",
        ),
        (
            "tx-rollback",
            TransactionAction::Rollback,
            "Rolling back transaction…",
            "Transaction rolled back",
        ),
    ] {
        let action = gio::SimpleAction::new(action_name, None);
        action.set_enabled(false);

        let win = window.clone();
        let state = state.clone();
        let status = status.clone();
        let editor = editor_panel.clone();
        let schema_panel = schema_panel.clone();

        action.connect_activate(move |_, _| {
            if state.busy.get() {
                return;
            }
            let session_borrow = state.session.borrow();
            let Some(session) = session_borrow.as_ref() else {
                status.set_text("Connect to a database first");
                return;
            };

            state.busy.set(true);
            sync_execution_actions(&win, state.capabilities(), true, state.has_tabs.get());
            status.set_text(pending_msg);

            let win_done = win.clone();
            let state_done = state.clone();
            let status_done = status.clone();
            let editor_done = editor.clone();
            let schema_done = schema_panel.clone();

            session.run_transaction(tx_action, move |outcome| {
                state_done.busy.set(false);
                sync_execution_actions(
                    &win_done,
                    state_done.capabilities(),
                    false,
                    state_done.has_tabs.get(),
                );

                match outcome {
                    Ok(tx_outcome) => {
                        status_done.set_text(done_msg);
                        if let Some(Ok(snapshot)) = tx_outcome.schema {
                            schema_done.refresh(&snapshot);
                            editor_done.set_schema(Some(&snapshot));
                            editor_done.revalidate_all_tabs();
                        }
                    }
                    Err(error) => {
                        status_done.set_text(&format!("Transaction failed: {error}"));
                    }
                }
            });
        });

        window.add_action(&action);
    }

    // Warn before quitting if an uncommitted transaction is active, and persist editor tabs.
    let allow_close = Rc::new(Cell::new(false));
    let state_close = state.clone();
    let status_close = status.clone();
    let editor_close = editor_panel.clone();
    let win_close = window.clone();
    window.connect_close_request(move |win| {
        if allow_close.get() {
            flush_editor_session(&state_close, &editor_close);
            return gtk::glib::Propagation::Proceed;
        }
        let in_tx = state_close
            .session
            .borrow()
            .as_ref()
            .is_some_and(|s| s.in_transaction());
        if !in_tx {
            flush_editor_session(&state_close, &editor_close);
            return gtk::glib::Propagation::Proceed;
        }

        let allow = allow_close.clone();
        let win_to_close = win.clone();
        confirm_if_in_transaction(&win_close, &state_close, &status_close, move || {
            allow.set(true);
            win_to_close.close();
        });
        gtk::glib::Propagation::Stop
    });
}

pub fn confirm_if_in_transaction(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    on_proceed: impl FnOnce() + 'static,
) {
    let in_tx = state
        .session
        .borrow()
        .as_ref()
        .is_some_and(|s| s.in_transaction());
    if !in_tx {
        on_proceed();
        return;
    }

    let alert = AlertDialog::builder()
        .modal(true)
        .message("Uncommitted transaction")
        .detail(
            "An active transaction has uncommitted changes. Commit or roll back before continuing?",
        )
        .buttons(["Cancel", "Rollback", "Commit"])
        .cancel_button(0)
        .default_button(0)
        .build();

    let win = window.clone();
    let state = state.clone();
    let status = status.clone();
    let on_proceed = Rc::new(std::cell::RefCell::new(Some(on_proceed)));

    alert.choose(Some(window), None::<&gio::Cancellable>, move |choice| {
        let tx_action = match choice {
            Ok(1) => TransactionAction::Rollback,
            Ok(2) => TransactionAction::Commit,
            _ => return,
        };

        let session_borrow = state.session.borrow();
        let Some(session) = session_borrow.as_ref() else {
            if let Some(cb) = on_proceed.borrow_mut().take() {
                cb();
            }
            return;
        };

        state.busy.set(true);
        sync_execution_actions(&win, state.capabilities(), true, state.has_tabs.get());
        status.set_text(match tx_action {
            TransactionAction::Commit => "Committing transaction…",
            TransactionAction::Rollback => "Rolling back transaction…",
            TransactionAction::Begin => "",
        });

        let win_done = win.clone();
        let state_done = state.clone();
        let status_done = status.clone();
        let on_proceed_done = on_proceed.clone();

        session.run_transaction(tx_action, move |outcome| {
            state_done.busy.set(false);
            sync_execution_actions(
                &win_done,
                state_done.capabilities(),
                false,
                state_done.has_tabs.get(),
            );
            match outcome {
                Ok(_) => {
                    if let Some(cb) = on_proceed_done.borrow_mut().take() {
                        cb();
                    }
                }
                Err(error) => {
                    status_done.set_text(&format!("Transaction failed: {error}"));
                }
            }
        });
    });
}

use gtk::prelude::*;
use gtk::{AlertDialog, ApplicationWindow, Label};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crate::app::actions::query::refresh_history_views;
use crate::app::state::AppState;
use crate::ui::dialogs::save_query_dialog::show_save_query_dialog;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;

const AUTOSAVE_DEBOUNCE_MS: u64 = 400;

/// Immediately persists the current editor tabs for the active database connection, if any.
pub fn flush_editor_session(state: &AppState, editor: &EditorPanel) {
    let key_borrow = state.connection_key.borrow();
    let Some(key) = key_borrow.as_deref() else {
        return;
    };
    let mut store_borrow = state.editor_session.borrow_mut();
    let Some(store) = store_borrow.as_mut() else {
        return;
    };

    let snapshots = editor.snapshot_tabs();
    if let Err(error) = store.save_tabs(key, &snapshots) {
        eprintln!("Failed to persist editor session: {error}");
    }
}

pub fn install(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    editor_panel: &EditorPanel,
    results_panel: &ResultsPanel,
) {
    // Debounced auto-save for crash/exit recovery.
    let pending_timer: Rc<RefCell<Option<gtk::glib::SourceId>>> = Rc::new(RefCell::new(None));
    {
        let state_save = state.clone();
        let editor_save = editor_panel.clone();
        let timer_ref = pending_timer.clone();

        editor_panel.set_on_session_dirty(move || {
            if let Some(source_id) = timer_ref.borrow_mut().take() {
                source_id.remove();
            }

            let timer_clear = timer_ref.clone();
            let state_run = state_save.clone();
            let editor_run = editor_save.clone();
            let source_id = gtk::glib::timeout_add_local_once(
                Duration::from_millis(AUTOSAVE_DEBOUNCE_MS),
                move || {
                    *timer_clear.borrow_mut() = None;
                    flush_editor_session(&state_run, &editor_run);
                },
            );
            *timer_ref.borrow_mut() = Some(source_id);
        });
    }

    // Unsaved-changes guard when closing a modified query tab.
    {
        let win = window.clone();
        let state = state.clone();
        let status = status.clone();
        let editor = editor_panel.clone();
        let results = results_panel.clone();

        editor_panel.set_on_close_dirty_tab(move |tab_title, buffer, close_tab| {
            let alert = AlertDialog::builder()
                .modal(true)
                .message(format!("Save changes to \"{tab_title}\"?"))
                .detail("This query tab has unsaved changes that will be lost if closed.")
                .buttons(["Cancel", "Discard", "Save…"])
                .cancel_button(0)
                .default_button(2)
                .build();

            let win_choice = win.clone();
            let state_choice = state.clone();
            let status_choice = status.clone();
            let editor_choice = editor.clone();
            let results_choice = results.clone();

            alert.choose(
                Some(&win),
                None::<&gtk::gio::Cancellable>,
                move |choice| match choice {
                    Ok(1) => {
                        close_tab();
                        flush_editor_session(&state_choice, &editor_choice);
                    }
                    Ok(2) => {
                        let sql = buffer
                            .text(&buffer.start_iter(), &buffer.end_iter(), false)
                            .trim()
                            .to_string();
                        if sql.is_empty() {
                            close_tab();
                            flush_editor_session(&state_choice, &editor_choice);
                            return;
                        }

                        let history = state_choice.history.clone();
                        let connection_key = state_choice.connection_key.clone();
                        let results_done = results_choice.clone();
                        let status_done = status_choice.clone();
                        let status_err = status_choice.clone();
                        let editor_done = editor_choice.clone();
                        let state_done = state_choice.clone();
                        let buffer_done = buffer.clone();
                        let close_after = close_tab.clone();

                        show_save_query_dialog(
                            &win_choice,
                            &tab_title,
                            move |name| {
                                let key = connection_key
                                    .borrow()
                                    .as_deref()
                                    .unwrap_or("global")
                                    .to_string();
                                let history_borrow = history.borrow();
                                let Some(store) = history_borrow.as_ref() else {
                                    return Err("Saved queries store is unavailable.".to_string());
                                };
                                store
                                    .save_query(&key, &name, &sql)
                                    .map_err(|error| format!("Failed to save query: {error}"))?;
                                editor_done.mark_buffer_saved(&buffer_done, Some(&name));
                                refresh_history_views(&history, &connection_key, &results_done);
                                status_done.set_text(&format!("Saved query \"{name}\""));
                                close_after();
                                flush_editor_session(&state_done, &editor_done);
                                Ok(())
                            },
                            move |msg| status_err.set_text(msg),
                        );
                    }
                    _ => {}
                },
            );
        });
    }
}

use crate::app::actions::browse::BrowseState;
use crate::app::actions::database::sync_execution_actions;
use crate::app::state::AppState;
use crate::ui::dialogs::insert_row_dialog::show_insert_row_dialog;
use crate::ui::panels::results::ResultsPanel;
use gtk::{AlertDialog, ApplicationWindow, Label};
use std::cell::RefCell;
use std::rc::Rc;

pub(super) fn install_mutations(
    window: &ApplicationWindow,
    state: &AppState,
    browse_state: &Rc<RefCell<Option<BrowseState>>>,
    results_panel: &ResultsPanel,
    status: &Label,
    reload_current: Rc<dyn Fn(bool)>,
) {
    // Inline cell edits & Set Cell to NULL.
    {
        let session = state.session.clone();
        let busy = state.busy.clone();
        let has_tabs = state.has_tabs.clone();
        let browse_state = browse_state.clone();
        let panel = results_panel.clone();
        let status = status.clone();
        let win = window.clone();

        let reload_for_edit = reload_current.clone();

        results_panel.set_on_edit_cell(move |row_index, locator, column_name, new_value| {
            if busy.get() {
                status.set_text("Database is busy. Wait for the current operation to finish.");
                return;
            }
            let Some(table_name) = browse_state.borrow().as_ref().map(|s| s.table_name.clone())
            else {
                return;
            };
            let session_borrow = session.borrow();
            let Some(db_session) = session_borrow.as_ref() else {
                status.set_text("No database connected.");
                return;
            };

            let caps = db_session.capabilities();
            busy.set(true);
            sync_execution_actions(&win, Some(caps), true, has_tabs.get());
            status.set_text(&format!("Updating {table_name}.{column_name}…"));

            let panel_done = panel.clone();
            let status_done = status.clone();
            let busy_done = busy.clone();
            let has_tabs_done = has_tabs.clone();
            let win_done = win.clone();
            let table_done = table_name.clone();
            let col_done = column_name.clone();
            let is_mongo = db_session.driver_id() == "mongodb";
            let reload_done = reload_for_edit.clone();

            db_session.update_table_cell(
                table_name,
                locator,
                column_name,
                new_value,
                move |outcome| {
                    busy_done.set(false);
                    sync_execution_actions(&win_done, Some(caps), false, has_tabs_done.get());

                    match outcome {
                        Ok(updated) => {
                            if is_mongo {
                                reload_done(false);
                            } else {
                                panel_done.update_browsed_row(
                                    row_index,
                                    updated.values,
                                    Some(updated.locator),
                                );
                            }
                            status_done.set_text(&format!(
                                "Updated {table_done}.{col_done} (row {})",
                                row_index + 1
                            ));
                        }
                        Err(err) => {
                            status_done.set_text(&format!("Cell update failed: {err}"));
                        }
                    }
                },
            );
        });
    }

    // Insert new row via modal dialog.
    {
        let session = state.session.clone();
        let busy = state.busy.clone();
        let has_tabs = state.has_tabs.clone();
        let browse_state = browse_state.clone();
        let status = status.clone();
        let win = window.clone();
        let reload = reload_current.clone();

        results_panel.set_on_insert_row(move || {
            if busy.get() {
                status.set_text("Database is busy. Wait for the current operation to finish.");
                return;
            }
            let Some((table_name, cols)) = browse_state
                .borrow()
                .as_ref()
                .map(|s| (s.table_name.clone(), s.columns.clone()))
            else {
                return;
            };
            if cols.is_empty() {
                status.set_text("No column metadata available for insert.");
                return;
            }

            let session_for_submit = session.clone();
            let busy_for_submit = busy.clone();
            let has_tabs_for_submit = has_tabs.clone();
            let status_for_submit = status.clone();
            let win_for_submit = win.clone();
            let reload_for_submit = reload.clone();
            let table_for_submit = table_name.clone();

            show_insert_row_dialog(&win, &table_name, &cols, move |values| {
                let session_borrow = session_for_submit.borrow();
                let Some(db_session) = session_borrow.as_ref() else {
                    status_for_submit.set_text("No database connected.");
                    return;
                };

                let caps = db_session.capabilities();
                busy_for_submit.set(true);
                sync_execution_actions(
                    &win_for_submit,
                    Some(caps),
                    true,
                    has_tabs_for_submit.get(),
                );
                status_for_submit.set_text(&format!("Inserting row into {table_for_submit}…"));

                let busy_done = busy_for_submit.clone();
                let has_tabs_done = has_tabs_for_submit.clone();
                let win_done = win_for_submit.clone();
                let status_done = status_for_submit.clone();
                let reload_done = reload_for_submit.clone();
                let tbl_done = table_for_submit.clone();

                db_session.insert_table_row(table_for_submit, values, move |outcome| {
                    busy_done.set(false);
                    sync_execution_actions(&win_done, Some(caps), false, has_tabs_done.get());

                    match outcome {
                        Ok(()) => {
                            status_done.set_text(&format!("Inserted row into {tbl_done}"));
                            reload_done(false);
                        }
                        Err(err) => {
                            status_done.set_text(&format!("Insert failed: {err}"));
                        }
                    }
                });
            });
        });
    }

    // Delete selected row with confirmation.
    {
        let session = state.session.clone();
        let busy = state.busy.clone();
        let has_tabs = state.has_tabs.clone();
        let browse_state = browse_state.clone();
        let status = status.clone();
        let win = window.clone();
        let reload = reload_current;

        results_panel.set_on_delete_row(move |row_index, locator| {
            if busy.get() {
                status.set_text("Database is busy. Wait for the current operation to finish.");
                return;
            }
            let Some((table_name, total_rows, offset, page_size)) = browse_state
                .borrow()
                .as_ref()
                .map(|s| (s.table_name.clone(), s.total_rows, s.offset, s.page_size))
            else {
                return;
            };

            let alert = AlertDialog::builder()
                .modal(true)
                .message(format!("Delete row {} from {table_name}?", row_index + 1))
                .detail("This permanently deletes the row from the SQLite database.")
                .buttons(["Cancel", "Delete"])
                .cancel_button(0)
                .default_button(0)
                .build();

            let session = session.clone();
            let busy = busy.clone();
            let has_tabs = has_tabs.clone();
            let status = status.clone();
            let win_for_alert = win.clone();
            let win = win.clone();
            let reload = reload.clone();

            alert.choose(
                Some(&win_for_alert),
                None::<&gtk::gio::Cancellable>,
                move |choice| {
                    if choice != Ok(1) {
                        return;
                    }
                    let session_borrow = session.borrow();
                    let Some(db_session) = session_borrow.as_ref() else {
                        status.set_text("No database connected.");
                        return;
                    };

                    let caps = db_session.capabilities();
                    busy.set(true);
                    sync_execution_actions(&win, Some(caps), true, has_tabs.get());
                    status.set_text(&format!("Deleting row from {table_name}…"));

                    let busy_done = busy.clone();
                    let has_tabs_done = has_tabs.clone();
                    let win_done = win.clone();
                    let status_done = status.clone();
                    let reload_done = reload.clone();
                    let step_back_page = offset >= page_size && offset + 1 >= total_rows;

                    db_session.delete_table_row(table_name.clone(), locator, move |outcome| {
                        busy_done.set(false);
                        sync_execution_actions(&win_done, Some(caps), false, has_tabs_done.get());

                        match outcome {
                            Ok(()) => {
                                status_done.set_text(&format!("Deleted row from {table_name}"));
                                reload_done(step_back_page);
                            }
                            Err(err) => {
                                status_done.set_text(&format!("Delete failed: {err}"));
                            }
                        }
                    });
                },
            );
        });
    }

    {
        let status = status.clone();
        results_panel.set_on_edit_notice(move |message| {
            status.set_text(message);
        });
    }
}

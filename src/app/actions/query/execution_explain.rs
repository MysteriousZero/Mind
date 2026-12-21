use super::execution::{session_dialect, session_driver_id};
use crate::app::actions::database::sync_execution_actions;
use crate::app::actions::query_feedback::{
    ExecutionFeedbackContext, display_explain_plan, format_duration_ms, report_execution_error,
    statement_at_cursor_with_offset_for_driver,
};
use crate::app::actions::query_params::{ParamCache, resolve_single_params};
use crate::app::state::AppState;
use crate::db::error::DbError;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;
use gtk::gio;
use gtk::prelude::*;
use gtk::{ApplicationWindow, Label};
use std::time::Instant;

pub(super) fn install_explain_and_stop_actions(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    editor_panel: &EditorPanel,
    panel: &ResultsPanel,
    param_cache: &ParamCache,
) {
    // Explain query plan for statement at cursor.
    {
        let explain_action = gio::SimpleAction::new("explain-query", None);
        explain_action.set_enabled(false);

        let session_ref = state.session.clone();
        let busy = state.busy.clone();
        let has_tabs = state.has_tabs.clone();
        let status_for_action = status.clone();
        let editor_for_action = editor_panel.clone();
        let panel = panel.clone();
        let win = window.clone();
        let param_cache = param_cache.clone();

        explain_action.connect_activate(move |_, _| {
            if busy.get() {
                return;
            }

            let Some(buffer) = editor_for_action.active_buffer() else {
                return;
            };
            let dialect = session_dialect(&session_ref);
            let driver_id = session_driver_id(&session_ref);
            let Some(stmt_input) = statement_at_cursor_with_offset_for_driver(&buffer, driver_id)
            else {
                let full_empty = buffer
                    .text(&buffer.start_iter(), &buffer.end_iter(), false)
                    .trim()
                    .is_empty();
                if full_empty {
                    status_for_action.set_text("SQL editor is empty");
                } else {
                    status_for_action.set_text("Place cursor on a SQL statement");
                }
                return;
            };

            if session_ref.borrow().is_none() {
                status_for_action.set_text("Connect to a database first");
                return;
            }

            let sql_to_explain = stmt_input.sql;
            let stmt_start_byte = stmt_input.start_byte;
            let buffer_run = buffer.clone();
            let busy_run = busy.clone();
            let has_tabs_run = has_tabs.clone();
            let session_run = session_ref.clone();
            let win_run = win.clone();
            let status_run = status_for_action.clone();
            let panel_run = panel.clone();
            let editor_run = editor_for_action.clone();

            resolve_single_params(
                &win,
                dialect,
                &sql_to_explain.clone(),
                "Bind Explain Parameters",
                &param_cache,
                move |bound_params| {
                    if busy_run.get() {
                        return;
                    }
                    let session_borrow = session_run.borrow();
                    let Some(session) = session_borrow.as_ref() else {
                        status_run.set_text("Connect to a database first");
                        return;
                    };

                    busy_run.set(true);
                    sync_execution_actions(
                        &win_run,
                        Some(session.capabilities()),
                        true,
                        has_tabs_run.get(),
                    );
                    status_run.set_text("Explaining query plan…");

                    let started_at = Instant::now();
                    let explained_sql = sql_to_explain.clone();
                    let buffer_done = buffer_run.clone();
                    let busy_done = busy_run.clone();
                    let has_tabs_done = has_tabs_run.clone();
                    let session_done = session_run.clone();
                    let win_done = win_run.clone();
                    let status_done = status_run.clone();
                    let panel_done = panel_run.clone();
                    let editor_done = editor_run.clone();

                    session.explain_query_plan_with_params(
                        sql_to_explain,
                        bound_params,
                        move |outcome| {
                            let wall_ms = started_at.elapsed().as_millis() as u64;
                            busy_done.set(false);
                            sync_execution_actions(
                                &win_done,
                                session_done.borrow().as_ref().map(|s| s.capabilities()),
                                false,
                                has_tabs_done.get(),
                            );

                            match outcome {
                                Ok(outcome) => {
                                    display_explain_plan(
                                        &explained_sql,
                                        &outcome.rows,
                                        outcome.duration_ms,
                                        &panel_done,
                                        &status_done,
                                    );
                                }
                                Err(DbError::Cancelled) => {
                                    let dur = format_duration_ms(wall_ms);
                                    panel_done
                                        .show_message(&format!("Explain cancelled after {dur}."));
                                    status_done.set_text(&format!("Explain cancelled ({dur})"));
                                }
                                Err(error) => {
                                    report_execution_error(
                                        ExecutionFeedbackContext {
                                            editor: &editor_done,
                                            buffer: &buffer_done,
                                            panel: &panel_done,
                                            status: &status_done,
                                        },
                                        stmt_start_byte,
                                        None,
                                        &error,
                                        wall_ms,
                                    );
                                }
                            }
                        },
                    );
                },
            );
        });

        window.add_action(&explain_action);
    }

    // Stop active query or table load.
    {
        let stop_action = gio::SimpleAction::new("stop-query", None);
        stop_action.set_enabled(false);

        let session_ref = state.session.clone();
        let status_for_action = status.clone();

        stop_action.connect_activate(move |action, _| {
            if let Some(session) = session_ref.borrow().as_ref() {
                session.cancel();
                action.set_enabled(false);
                status_for_action.set_text("Stopping query…");
            }
        });

        window.add_action(&stop_action);
    }
}

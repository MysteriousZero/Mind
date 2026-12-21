use super::execution_batch::install_run_all_action;
use super::execution_explain::install_explain_and_stop_actions;
use gtk::gio;
use gtk::prelude::*;
use gtk::{ApplicationWindow, Label};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use super::{HistoryRecord, record_and_refresh};
use crate::app::actions::database::sync_execution_actions;
use crate::app::actions::query_feedback::{
    ExecutionFeedbackContext, display_single_result, format_duration_ms, report_execution_error,
    statement_at_cursor_with_offset_for_driver,
};
use crate::app::actions::query_params::{ParamCache, resolve_single_params};
use crate::app::state::AppState;
use crate::db::error::DbError;
use crate::db::schema::SchemaSnapshot;
use crate::services::query_service::DbSession;
use crate::services::sql::dialect::SqlDialect;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;

pub(super) fn session_dialect(session: &Rc<RefCell<Option<DbSession>>>) -> SqlDialect {
    session
        .borrow()
        .as_ref()
        .map(|s| SqlDialect::from_driver_id(s.driver_id()))
        .unwrap_or_default()
}

pub(super) fn session_driver_id(session: &Rc<RefCell<Option<DbSession>>>) -> &'static str {
    session
        .borrow()
        .as_ref()
        .map(|s| s.driver_id())
        .unwrap_or("sqlite")
}

pub(super) fn apply_schema_refresh(
    schema_result: Result<SchemaSnapshot, DbError>,
    failure_prefix: &str,
    schema_panel: &SchemaBrowserPanel,
    editor_panel: &EditorPanel,
    status: &Label,
) {
    match schema_result {
        Ok(snapshot) => {
            schema_panel.refresh(&snapshot);
            editor_panel.set_schema(Some(&snapshot));
            editor_panel.revalidate_all_tabs();
        }
        Err(error) => {
            status.set_text(&format!("{failure_prefix}: {error}"));
        }
    }
}

pub(super) fn install_execution_actions(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    editor_panel: &EditorPanel,
    panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
    param_cache: &ParamCache,
) {
    // Execute single statement at cursor.
    {
        let run_action = gio::SimpleAction::new("run-query", None);
        run_action.set_enabled(false);

        let session_ref = state.session.clone();
        let connection_key = state.connection_key.clone();
        let history = state.history.clone();
        let busy = state.busy.clone();
        let has_tabs = state.has_tabs.clone();
        let status_for_action = status.clone();
        let editor_for_action = editor_panel.clone();
        let panel = panel.clone();
        let schema_panel = schema_panel.clone();
        let win = window.clone();
        let param_cache = param_cache.clone();

        run_action.connect_activate(move |_, _| {
            if busy.get() {
                return;
            }

            let Some(buffer) = editor_for_action.active_buffer() else {
                return;
            };
            let dialect = session_dialect(&session_ref);
            let driver_id = session_driver_id(&session_ref);
            let tab_title = editor_for_action
                .active_tab_title()
                .unwrap_or_else(|| "Query".to_string());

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

            let sql_to_run = stmt_input.sql;
            let stmt_start_byte = stmt_input.start_byte;
            let buffer_run = buffer.clone();
            let busy_run = busy.clone();
            let has_tabs_run = has_tabs.clone();
            let session_run = session_ref.clone();
            let connection_key_run = connection_key.clone();
            let history_run = history.clone();
            let win_run = win.clone();
            let status_run = status_for_action.clone();
            let panel_run = panel.clone();
            let editor_run = editor_for_action.clone();
            let schema_run = schema_panel.clone();

            resolve_single_params(
                &win,
                dialect,
                &sql_to_run.clone(),
                "Bind Query Parameters",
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
                    status_run.set_text("Executing query…");

                    let started_at = Instant::now();
                    let executed_sql = sql_to_run.clone();
                    let buffer_done = buffer_run.clone();
                    let busy_done = busy_run.clone();
                    let has_tabs_done = has_tabs_run.clone();
                    let session_done = session_run.clone();
                    let connection_key_done = connection_key_run.clone();
                    let history_done = history_run.clone();
                    let win_done = win_run.clone();
                    let status_done = status_run.clone();
                    let panel_done = panel_run.clone();
                    let editor_done = editor_run.clone();
                    let schema_done = schema_run.clone();

                    session.execute_single_with_params(sql_to_run, bound_params, move |outcome| {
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
                                let elapsed_ms = outcome.duration_ms;
                                let summary = if let Some(affected) = outcome.result.affected_rows {
                                    format!("{affected} affected")
                                } else {
                                    format!("{} row(s)", outcome.result.rows.len())
                                };

                                display_single_result(
                                    &outcome.result,
                                    elapsed_ms,
                                    &panel_done,
                                    &status_done,
                                );
                                record_and_refresh(
                                    &history_done,
                                    &connection_key_done,
                                    &panel_done,
                                    HistoryRecord {
                                        tab_title: &tab_title,
                                        sql: &executed_sql,
                                        status: "ok",
                                        summary: &summary,
                                        duration_ms: elapsed_ms,
                                    },
                                );

                                apply_schema_refresh(
                                    outcome.schema,
                                    "Query succeeded, but schema refresh failed",
                                    &schema_done,
                                    &editor_done,
                                    &status_done,
                                );
                            }
                            Err(DbError::Cancelled) => {
                                let dur = format_duration_ms(wall_ms);
                                panel_done.show_message(&format!("Query cancelled after {dur}."));
                                status_done.set_text(&format!("Query cancelled ({dur})"));
                                record_and_refresh(
                                    &history_done,
                                    &connection_key_done,
                                    &panel_done,
                                    HistoryRecord {
                                        tab_title: &tab_title,
                                        sql: &executed_sql,
                                        status: "cancelled",
                                        summary: "Cancelled",
                                        duration_ms: wall_ms,
                                    },
                                );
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
                                record_and_refresh(
                                    &history_done,
                                    &connection_key_done,
                                    &panel_done,
                                    HistoryRecord {
                                        tab_title: &tab_title,
                                        sql: &executed_sql,
                                        status: "error",
                                        summary: "Error",
                                        duration_ms: wall_ms,
                                    },
                                );
                            }
                        }
                    });
                },
            );
        });

        window.add_action(&run_action);
    }

    install_run_all_action(
        window,
        state,
        status,
        editor_panel,
        panel,
        schema_panel,
        param_cache,
    );
    install_explain_and_stop_actions(window, state, status, editor_panel, panel, param_cache);
}

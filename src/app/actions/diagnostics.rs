use gtk::gio;
use gtk::prelude::*;
use gtk::{AlertDialog, ApplicationWindow, Label};

use crate::app::actions::database::sync_execution_actions;
use crate::app::actions::query_feedback::format_duration_ms;
use crate::app::state::AppState;
use crate::db::backend::{ForeignKeyCheckReport, IntegrityCheckMode, IntegrityCheckReport};
use crate::db::query::{CellValue, QueryResult};
use crate::ui::panels::results::ResultsPanel;

const MAX_ALERT_PREVIEW_ITEMS: usize = 5;

fn show_diagnostic_alert(window: &ApplicationWindow, title: &str, detail: &str) {
    AlertDialog::builder()
        .modal(true)
        .message(title)
        .detail(detail)
        .buttons(["OK"])
        .default_button(0)
        .cancel_button(0)
        .build()
        .show(Some(window));
}

fn integrity_issues_to_result(report: &IntegrityCheckReport) -> QueryResult {
    QueryResult {
        columns: vec!["issue".to_string()],
        rows: report
            .issues
            .iter()
            .map(|line| vec![CellValue::Text(line.clone())])
            .collect(),
        affected_rows: None,
    }
}

fn foreign_key_violations_to_result(report: &ForeignKeyCheckReport) -> QueryResult {
    QueryResult {
        columns: vec![
            "table".to_string(),
            "rowid".to_string(),
            "parent".to_string(),
            "fkid".to_string(),
        ],
        rows: report
            .violations
            .iter()
            .map(|v| {
                vec![
                    CellValue::Text(v.table.clone()),
                    v.rowid.map(CellValue::Integer).unwrap_or(CellValue::Null),
                    CellValue::Text(v.parent.clone()),
                    CellValue::Integer(v.fkid),
                ]
            })
            .collect(),
        affected_rows: None,
    }
}

fn format_preview_lines(lines: &[String], total: usize) -> String {
    let mut out = lines
        .iter()
        .take(MAX_ALERT_PREVIEW_ITEMS)
        .map(|line| format!("• {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    if total > MAX_ALERT_PREVIEW_ITEMS {
        out.push_str(&format!(
            "\n… and {} more.",
            total - MAX_ALERT_PREVIEW_ITEMS
        ));
    }
    out
}

fn install_integrity_action(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
    action_name: &str,
    mode: IntegrityCheckMode,
) {
    let action = gio::SimpleAction::new(action_name, None);
    action.set_enabled(false);

    let win = window.clone();
    let state = state.clone();
    let status = status.clone();
    let results = results_panel.clone();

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
        status.set_text(match mode {
            IntegrityCheckMode::Quick => "Running quick integrity check…",
            IntegrityCheckMode::Full => "Running integrity check…",
        });

        let win_done = win.clone();
        let state_done = state.clone();
        let status_done = status.clone();
        let results_done = results.clone();

        session.run_integrity_check(mode, move |outcome| {
            state_done.busy.set(false);
            sync_execution_actions(
                &win_done,
                state_done.capabilities(),
                false,
                state_done.has_tabs.get(),
            );

            match outcome {
                Ok(report) => {
                    let dur = format_duration_ms(report.duration_ms);
                    if report.ok {
                        let msg = format!(
                            "{} executed in {dur}.\nResult: ok — no database corruption or index inconsistencies detected.",
                            mode.label()
                        );
                        results_done.show_message(&msg);
                        status_done.set_text(&format!("{} passed ({dur})", mode.label()));
                        show_diagnostic_alert(
                            &win_done,
                            &format!("{} Passed", mode.label()),
                            &format!(
                                "{} completed cleanly ({dur}). No corruption or index inconsistencies were found.",
                                mode.label()
                            ),
                        );
                    } else {
                        let count = report.issues.len();
                        let grid_result = integrity_issues_to_result(&report);
                        let msg = format!(
                            "{} executed in {dur}.\n{count} issue(s) detected:\n{}",
                            mode.label(),
                            report.issues.join("\n")
                        );
                        results_done.show_query_result(&grid_result, &msg);
                        status_done.set_text(&format!("{} found {count} issue(s) ({dur})", mode.label()));
                        let preview = format_preview_lines(&report.issues, count);
                        show_diagnostic_alert(
                            &win_done,
                            &format!("{} Found {count} Issue(s)", mode.label()),
                            &format!(
                                "{preview}\n\nFull diagnostic output is shown in the Results panel."
                            ),
                        );
                    }
                }
                Err(error) => {
                    let err_msg = format!("{} failed: {error}", mode.label());
                    status_done.set_text(&err_msg);
                    results_done.show_message(&err_msg);
                    show_diagnostic_alert(
                        &win_done,
                        &format!("{} Failed", mode.label()),
                        &error.to_string(),
                    );
                }
            }
        });
    });

    window.add_action(&action);
}

fn install_foreign_key_action(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
) {
    let action = gio::SimpleAction::new("db-foreign-key-check", None);
    action.set_enabled(false);

    let win = window.clone();
    let state = state.clone();
    let status = status.clone();
    let results = results_panel.clone();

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
        status.set_text("Checking foreign-key constraints…");

        let win_done = win.clone();
        let state_done = state.clone();
        let status_done = status.clone();
        let results_done = results.clone();

        session.run_foreign_key_check(move |outcome| {
            state_done.busy.set(false);
            sync_execution_actions(
                &win_done,
                state_done.capabilities(),
                false,
                state_done.has_tabs.get(),
            );

            match outcome {
                Ok(report) => {
                    let dur = format_duration_ms(report.duration_ms);
                    let fk_state = if report.enforcement_enabled { "ON" } else { "OFF" };
                    if report.violations.is_empty() {
                        let msg = format!(
                            "PRAGMA foreign_key_check executed in {dur}.\nViolations: 0\nForeign-key enforcement (PRAGMA foreign_keys): {fk_state}."
                        );
                        results_done.show_message(&msg);
                        status_done.set_text(&format!("Foreign-key check passed: 0 violations ({dur})"));
                        let detail = if report.enforcement_enabled {
                            format!(
                                "No foreign-key violations found ({dur}).\nForeign-key enforcement (PRAGMA foreign_keys) is ON."
                            )
                        } else {
                            format!(
                                "No foreign-key violations found ({dur}).\n\nNote: Foreign-key enforcement (PRAGMA foreign_keys) is currently OFF on this connection."
                            )
                        };
                        show_diagnostic_alert(&win_done, "Foreign-Key Check Passed", &detail);
                    } else {
                        let count = report.violations.len();
                        let grid_result = foreign_key_violations_to_result(&report);
                        let msg = format!(
                            "PRAGMA foreign_key_check executed in {dur}.\n{count} foreign-key violation(s) found.\nForeign-key enforcement (PRAGMA foreign_keys): {fk_state}."
                        );
                        results_done.show_query_result(&grid_result, &msg);
                        status_done.set_text(&format!("{count} foreign-key violation(s) found ({dur})"));

                        let preview_items: Vec<String> = report
                            .violations
                            .iter()
                            .take(MAX_ALERT_PREVIEW_ITEMS)
                            .map(|v| {
                                let row_desc = v
                                    .rowid
                                    .map(|id| format!("rowid {id}"))
                                    .unwrap_or_else(|| "WITHOUT ROWID".to_string());
                                format!("{} ({row_desc}) -> {} (fkid {})", v.table, v.parent, v.fkid)
                            })
                            .collect();
                        let preview = format_preview_lines(&preview_items, count);
                        show_diagnostic_alert(
                            &win_done,
                            &format!("{count} Foreign-Key Violation(s) Found"),
                            &format!(
                                "{preview}\n\nForeign-key enforcement (PRAGMA foreign_keys): {fk_state}.\nAll violation rows are shown in the Data panel."
                            ),
                        );
                    }
                }
                Err(error) => {
                    let err_msg = format!("Foreign-key check failed: {error}");
                    status_done.set_text(&err_msg);
                    results_done.show_message(&format!("PRAGMA foreign_key_check failed: {error}"));
                    show_diagnostic_alert(
                        &win_done,
                        "Foreign-Key Check Failed",
                        &error.to_string(),
                    );
                }
            }
        });
    });

    window.add_action(&action);
}

pub fn install(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
) {
    install_integrity_action(
        window,
        state,
        status,
        results_panel,
        "db-integrity-check",
        IntegrityCheckMode::Full,
    );
    install_integrity_action(
        window,
        state,
        status,
        results_panel,
        "db-quick-check",
        IntegrityCheckMode::Quick,
    );
    install_foreign_key_action(window, state, status, results_panel);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::backend::ForeignKeyViolation;

    #[test]
    fn converts_foreign_key_violations_into_query_result_rows() {
        let report = ForeignKeyCheckReport {
            enforcement_enabled: false,
            violations: vec![
                ForeignKeyViolation {
                    table: "books".to_string(),
                    rowid: Some(10),
                    parent: "authors".to_string(),
                    fkid: 0,
                },
                ForeignKeyViolation {
                    table: "tags".to_string(),
                    rowid: None,
                    parent: "books".to_string(),
                    fkid: 1,
                },
            ],
            duration_ms: 2,
        };

        let result = foreign_key_violations_to_result(&report);
        assert_eq!(result.columns, vec!["table", "rowid", "parent", "fkid"]);
        assert_eq!(result.rows.len(), 2);
        assert_eq!(
            result.rows[0],
            vec![
                CellValue::Text("books".to_string()),
                CellValue::Integer(10),
                CellValue::Text("authors".to_string()),
                CellValue::Integer(0),
            ]
        );
        assert_eq!(
            result.rows[1],
            vec![
                CellValue::Text("tags".to_string()),
                CellValue::Null,
                CellValue::Text("books".to_string()),
                CellValue::Integer(1),
            ]
        );
    }
}

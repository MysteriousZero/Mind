use super::diagnostics_actions::{install_foreign_key_action, install_integrity_action};
use crate::app::state::AppState;
use crate::db::backend::{ForeignKeyCheckReport, IntegrityCheckMode, IntegrityCheckReport};
use crate::db::query::{CellValue, QueryResult};
use crate::ui::panels::results::ResultsPanel;
use gtk::{AlertDialog, ApplicationWindow, Label};

pub(super) const MAX_ALERT_PREVIEW_ITEMS: usize = 5;

pub(super) fn show_diagnostic_alert(window: &ApplicationWindow, title: &str, detail: &str) {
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

pub(super) fn integrity_issues_to_result(report: &IntegrityCheckReport) -> QueryResult {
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

pub(super) fn foreign_key_violations_to_result(report: &ForeignKeyCheckReport) -> QueryResult {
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

pub(super) fn format_preview_lines(lines: &[String], total: usize) -> String {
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

use gtk::Label;
use gtk::prelude::*;
use sourceview5::Buffer;

use crate::db::error::DbError;
use crate::db::query::{ExplainPlanRow, QueryResult};
use crate::services::mql::{mql_statement_at_offset, split_mql_statement_spans};
use crate::services::query_service::BatchQueryOutcome;
pub use crate::services::query_service::format_duration_ms;
use crate::services::sql::diagnostics::{build_sqlite_diagnostic, clamp_to_char_boundary};
use crate::services::sql::dialect::SqlDialect;
use crate::services::sql::explain::analyze_plan;
use crate::services::sql::lexer::{split_statement_spans, statement_span_at_offset};
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatementInput {
    pub sql: String,
    pub start_byte: usize,
}

fn byte_offset_at_char(text: &str, char_offset: i32) -> usize {
    if char_offset <= 0 {
        return 0;
    }
    text.char_indices()
        .nth(char_offset as usize)
        .map(|(byte_idx, _)| byte_idx)
        .unwrap_or(text.len())
}

pub fn statement_at_cursor_with_offset_for_driver(
    buffer: &Buffer,
    driver_id: &str,
) -> Option<StatementInput> {
    let full_sql = buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), false)
        .to_string();

    if let Some((sel_start, sel_end)) = buffer.selection_bounds() {
        let selected = buffer.text(&sel_start, &sel_end, false);
        let trimmed = selected.trim();
        if !trimmed.is_empty() {
            let leading_ws = selected.len() - selected.trim_start().len();
            let sel_start_byte = byte_offset_at_char(&full_sql, sel_start.offset());
            return Some(StatementInput {
                sql: trimmed.to_string(),
                start_byte: sel_start_byte
                    .saturating_add(leading_ws)
                    .min(full_sql.len()),
            });
        }
    }

    if full_sql.trim().is_empty() {
        return None;
    }

    let cursor = buffer.iter_at_mark(&buffer.get_insert());
    let cursor_byte = byte_offset_at_char(&full_sql, cursor.offset());

    if driver_id == "mongodb" {
        return mql_statement_at_offset(&full_sql, cursor_byte).map(|(s, e)| StatementInput {
            sql: full_sql[s..e].to_string(),
            start_byte: s,
        });
    }

    let dialect = SqlDialect::from_driver_id(driver_id);
    statement_span_at_offset(dialect, &full_sql, cursor_byte).map(|span| StatementInput {
        sql: full_sql[span.trimmed_start..span.end_no_semi].to_string(),
        start_byte: span.trimmed_start,
    })
}

pub fn batch_statements_with_offsets_for_driver(
    full_sql: &str,
    driver_id: &str,
) -> Vec<StatementInput> {
    if driver_id == "mongodb" {
        return split_mql_statement_spans(full_sql)
            .into_iter()
            .map(|(s, e)| StatementInput {
                sql: full_sql[s..e].to_string(),
                start_byte: s,
            })
            .collect();
    }
    let dialect = SqlDialect::from_driver_id(driver_id);
    split_statement_spans(dialect, full_sql)
        .into_iter()
        .map(|span| StatementInput {
            sql: full_sql[span.trimmed_start..span.end_no_semi].to_string(),
            start_byte: span.trimmed_start,
        })
        .collect()
}

pub fn display_single_result(
    result: &QueryResult,
    duration_ms: u64,
    panel: &ResultsPanel,
    status: &Label,
) {
    let dur = format_duration_ms(duration_ms);
    if let Some(affected_rows) = result.affected_rows {
        let message = format!("Query executed in {dur}.\n{affected_rows} row(s) affected.");
        panel.show_message(&message);
        status.set_text(&format!("{affected_rows} row(s) affected ({dur})"));
    } else {
        let row_count = result.rows.len();
        let message = format!("Query executed in {dur}. {row_count} row(s) returned.");
        panel.show_query_result(result, &message);
        status.set_text(&format!("{row_count} row(s) returned ({dur})"));
    }
}

pub fn display_batch_result(outcome: &BatchQueryOutcome, panel: &ResultsPanel, status: &Label) {
    if outcome.total_statements <= 1 {
        display_single_result(&outcome.last_result, outcome.duration_ms, panel, status);
        return;
    }

    let dur = format_duration_ms(outcome.duration_ms);
    let mut lines = Vec::with_capacity(outcome.summaries.len() + 2);
    lines.push(format!(
        "Executed {} statements in {dur} ({} total row(s) affected).",
        outcome.total_statements, outcome.total_affected
    ));

    for stmt in &outcome.summaries {
        let stmt_dur = format_duration_ms(stmt.duration_ms);
        if let Some(affected) = stmt.affected_rows {
            lines.push(format!(
                "Statement {}: {affected} row(s) affected ({stmt_dur})",
                stmt.index
            ));
        } else if let Some(rows) = stmt.row_count {
            lines.push(format!(
                "Statement {}: {rows} row(s) returned ({stmt_dur})",
                stmt.index
            ));
        }
    }

    let message = lines.join("\n");
    if outcome.last_result.affected_rows.is_some() {
        panel.show_message(&message);
        status.set_text(&format!(
            "Executed {} statements ({} row(s) affected, {dur})",
            outcome.total_statements, outcome.total_affected
        ));
    } else {
        panel.show_query_result(&outcome.last_result, &message);
        status.set_text(&format!(
            "Executed {} statements, {} row(s) returned ({dur})",
            outcome.total_statements,
            outcome.last_result.rows.len()
        ));
    }
}

pub struct ExecutionFeedbackContext<'a> {
    pub editor: &'a EditorPanel,
    pub buffer: &'a Buffer,
    pub panel: &'a ResultsPanel,
    pub status: &'a Label,
}

pub fn report_execution_error(
    ctx: ExecutionFeedbackContext<'_>,
    statement_offset: usize,
    batch_context: Option<(usize, usize)>,
    error: &DbError,
    duration_ms: u64,
) {
    let editor = ctx.editor;
    let buffer = ctx.buffer;
    let panel = ctx.panel;
    let status = ctx.status;
    let full_sql = buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), false)
        .to_string();
    let clamped_stmt = clamp_to_char_boundary(&full_sql, statement_offset);
    let err_msg = error.to_string();
    let tok = error.token_offset();
    let diag = build_sqlite_diagnostic(&full_sql, clamped_stmt, tok.unwrap_or(0), &err_msg);
    let line = diag.line;
    let col = diag.column;

    let jump_cursor = tok.is_some() || batch_context.is_some();
    editor.reveal_execution_error(buffer, diag, jump_cursor);

    let dur = format_duration_ms(duration_ms);
    if let Some((stmt_idx, total_count)) = batch_context {
        panel.show_message(&format!(
            "SQL error in statement {stmt_idx} of {total_count} (Line {line}, Column {col}) after {dur}:\n{err_msg}"
        ));
        status.set_text(&format!(
            "Stmt {stmt_idx}/{total_count} Ln {line}, Col {col}: {err_msg}"
        ));
    } else {
        panel.show_message(&format!(
            "SQL error at Line {line}, Column {col} ({dur}):\n{err_msg}"
        ));
        status.set_text(&format!("Ln {line}, Col {col}: {err_msg} ({dur})"));
    }
}

pub fn display_explain_plan(
    sql: &str,
    rows: &[ExplainPlanRow],
    duration_ms: u64,
    panel: &ResultsPanel,
    status: &Label,
) {
    let analysis = analyze_plan(rows);
    let dur = format_duration_ms(duration_ms);
    let summary = format!(
        "Plan: {} step(s) ({} indexed, {} scan(s), {} temp B-tree) ({dur})",
        analysis.total_steps,
        analysis.index_lookup_count,
        analysis.full_scan_count,
        analysis.temp_btree_count
    );
    panel.show_explain_plan(sql, &analysis, duration_ms);
    status.set_text(&summary);
}

#[cfg(test)]
mod tests {
    use super::{batch_statements_with_offsets_for_driver, format_duration_ms};

    #[test]
    fn formats_execution_durations_cleanly() {
        assert_eq!(format_duration_ms(0), "< 1 ms");
        assert_eq!(format_duration_ms(42), "42 ms");
        assert_eq!(format_duration_ms(1250), "1.25 s");
    }

    #[test]
    fn collects_batch_statements_with_exact_start_bytes() {
        let sql = "  SELECT 1;\n  DELETE FROM t;";
        let stmts = batch_statements_with_offsets_for_driver(sql, "sqlite");
        assert_eq!(stmts.len(), 2);
        assert_eq!(stmts[0].sql, "SELECT 1");
        assert_eq!(stmts[0].start_byte, 2);
        assert_eq!(stmts[1].sql, "DELETE FROM t");
        assert_eq!(stmts[1].start_byte, 14);
    }

    #[test]
    fn collects_postgres_dollar_quoted_batch_statements() {
        let sql = "DO $$ BEGIN PERFORM 1; END; $$; SELECT 1;";
        let stmts = batch_statements_with_offsets_for_driver(sql, "postgres");
        assert_eq!(stmts.len(), 2);
        assert_eq!(stmts[0].sql, "DO $$ BEGIN PERFORM 1; END; $$");
        assert_eq!(stmts[0].start_byte, 0);
        assert_eq!(stmts[1].sql, "SELECT 1");
        assert_eq!(stmts[1].start_byte, 32);
    }
}

use super::sql_diagnostics_controller::CursorDiagnosticCallback;
use crate::services::sql::diagnostics::{self, SqlDiagnostic};
use gtk::prelude::*;
use sourceview5::Buffer;
use std::collections::HashSet;

pub(super) fn char_offset_at_byte(text: &str, byte_offset: usize) -> i32 {
    let clamped = diagnostics::clamp_to_char_boundary(text, byte_offset);
    text[..clamped].chars().count() as i32
}

pub(super) fn byte_offset_at_char(text: &str, char_offset: i32) -> usize {
    if char_offset <= 0 {
        return 0;
    }
    text.char_indices()
        .nth(char_offset as usize)
        .map(|(byte_idx, _)| byte_idx)
        .unwrap_or(text.len())
}

pub(super) fn is_suppressed_pending_table_error(
    message: &str,
    pending_objects: &HashSet<String>,
) -> bool {
    if let Some(rest) = message.strip_prefix("no such table:") {
        let table = rest.trim();
        let unqualified = table.rsplit('.').next().unwrap_or(table).trim();
        return pending_objects.contains(&unqualified.to_ascii_lowercase());
    }

    for prefix in ["relation \"", "type \""] {
        if let Some(rest) = message.strip_prefix(prefix)
            && let Some(end_quote) = rest.find('"')
            && rest[end_quote + 1..].starts_with(" does not exist")
        {
            let name = rest[..end_quote].trim();
            let unqualified = name.rsplit('.').next().unwrap_or(name).trim();
            return pending_objects.contains(&name.to_ascii_lowercase())
                || pending_objects.contains(&unqualified.to_ascii_lowercase());
        }
    }

    false
}

pub(super) fn apply_diagnostics_to_buffer(
    buffer: &Buffer,
    sql: &str,
    diagnostics: &[SqlDiagnostic],
) {
    let start = buffer.start_iter();
    let end = buffer.end_iter();
    buffer.remove_tag_by_name("sql-diagnostic-error", &start, &end);

    for diag in diagnostics {
        let start_iter = buffer.iter_at_offset(char_offset_at_byte(sql, diag.start_byte));
        let end_iter = buffer.iter_at_offset(char_offset_at_byte(sql, diag.end_byte));
        buffer.apply_tag_by_name("sql-diagnostic-error", &start_iter, &end_iter);
    }
}

pub(super) fn emit_cursor_diagnostic(
    buffer: &Buffer,
    diagnostics: &[SqlDiagnostic],
    callback_ref: &CursorDiagnosticCallback,
) {
    let Some(callback) = callback_ref.borrow().as_ref().cloned() else {
        return;
    };
    if diagnostics.is_empty() {
        callback(None);
        return;
    }
    let full_sql = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
    let byte_pos = byte_offset_at_char(&full_sql, buffer.cursor_position());
    let active_diag = diagnostics
        .iter()
        .find(|d| byte_pos >= d.start_byte && byte_pos <= d.end_byte)
        .cloned();
    callback(active_diag);
}

#[cfg(test)]
mod tests {
    use super::is_suppressed_pending_table_error;
    use std::collections::HashSet;

    #[test]
    fn suppresses_sqlite_and_postgres_pending_created_objects() {
        let mut pending = HashSet::new();
        pending.insert("orders".to_string());
        pending.insert("billing.invoices".to_string());
        pending.insert("order_status".to_string());

        assert!(is_suppressed_pending_table_error(
            "no such table: orders",
            &pending
        ));
        assert!(is_suppressed_pending_table_error(
            "relation \"orders\" does not exist",
            &pending
        ));
        assert!(is_suppressed_pending_table_error(
            "relation \"billing.invoices\" does not exist",
            &pending
        ));
        assert!(is_suppressed_pending_table_error(
            "type \"order_status\" does not exist",
            &pending
        ));
        assert!(!is_suppressed_pending_table_error(
            "relation \"missing_tbl\" does not exist",
            &pending
        ));
    }
}

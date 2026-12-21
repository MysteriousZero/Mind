use crate::db::query::SqlStatementIssue;
use crate::services::sql::diagnostics::{self, SqlDiagnostic};
use crate::services::sql::dialect::SqlDialect;
use gtk::glib;
use gtk::prelude::*;
use gtk::{TextWindowType, gdk};
use sourceview5::prelude::BufferExt;
use sourceview5::{Buffer, View};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

pub type ValidateBufferCallback =
    Rc<RefCell<Option<Rc<dyn Fn(Buffer, u64, Vec<(usize, String)>, HashSet<String>)>>>>;
pub type CursorDiagnosticCallback = Rc<RefCell<Option<Rc<dyn Fn(Option<SqlDiagnostic>)>>>>;

#[derive(Clone)]
pub struct DiagnosticsController {
    buffer: Buffer,
    dialect: Rc<Cell<SqlDialect>>,
    diagnostics: Rc<RefCell<Vec<SqlDiagnostic>>>,
    revision: Rc<Cell<u64>>,
    debounce_source: Rc<RefCell<Option<glib::SourceId>>>,
    on_validate_buffer: ValidateBufferCallback,
    on_cursor_diagnostic: CursorDiagnosticCallback,
    is_active: Rc<dyn Fn(&Buffer) -> bool>,
}

impl DiagnosticsController {
    pub fn attach(
        view: &View,
        buffer: &Buffer,
        dialect: Rc<Cell<SqlDialect>>,
        on_validate_buffer: ValidateBufferCallback,
        on_cursor_diagnostic: CursorDiagnosticCallback,
        is_active: Rc<dyn Fn(&Buffer) -> bool>,
    ) -> Self {
        buffer.create_tag(
            Some("sql-diagnostic-error"),
            &[
                ("underline", &gtk::pango::Underline::Error),
                ("underline-rgba", &gdk::RGBA::new(0.88, 0.22, 0.22, 1.0)),
            ],
        );

        let diagnostics_list: Rc<RefCell<Vec<SqlDiagnostic>>> = Rc::new(RefCell::new(Vec::new()));
        let revision: Rc<Cell<u64>> = Rc::new(Cell::new(0));
        let debounce_source: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));

        // Hover tooltip for syntax error underlines.
        {
            view.set_has_tooltip(true);
            let buffer_for_tip = buffer.clone();
            let diags_for_tip = diagnostics_list.clone();
            view.connect_query_tooltip(move |view, x, y, keyboard_mode, tooltip| {
                let iter = if keyboard_mode {
                    buffer_for_tip.iter_at_offset(buffer_for_tip.cursor_position())
                } else {
                    let (bx, by) = view.window_to_buffer_coords(TextWindowType::Widget, x, y);
                    let Some(it) = view.iter_at_location(bx, by) else {
                        return false;
                    };
                    it
                };

                let full_sql = buffer_for_tip.text(
                    &buffer_for_tip.start_iter(),
                    &buffer_for_tip.end_iter(),
                    false,
                );
                let byte_pos = byte_offset_at_char(&full_sql, iter.offset());
                if let Some(diag) = diags_for_tip
                    .borrow()
                    .iter()
                    .find(|d| byte_pos >= d.start_byte && byte_pos <= d.end_byte)
                {
                    tooltip.set_text(Some(&diag.message));
                    true
                } else {
                    false
                }
            });
        }

        let controller = Self {
            buffer: buffer.clone(),
            dialect,
            diagnostics: diagnostics_list.clone(),
            revision,
            debounce_source,
            on_validate_buffer,
            on_cursor_diagnostic: on_cursor_diagnostic.clone(),
            is_active: is_active.clone(),
        };

        // Run local syntax diagnostics immediately and debounce SQLite validation.
        {
            let ctrl = controller.clone();
            buffer.connect_changed(move |_| {
                ctrl.schedule();
            });
        }

        // Report diagnostic at cursor when moving between lines/tokens.
        {
            let diags_for_cursor = diagnostics_list;
            let on_cursor_diag = on_cursor_diagnostic;
            let is_active_for_cursor = is_active;
            buffer.connect_cursor_position_notify(move |buf| {
                if is_active_for_cursor(buf) {
                    emit_cursor_diagnostic(buf, &diags_for_cursor.borrow(), &on_cursor_diag);
                }
            });
        }

        controller
    }

    pub fn schedule(&self) {
        let rev = self.revision.get().wrapping_add(1);
        self.revision.set(rev);

        self.cancel_debounce();

        let full_sql = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), false)
            .to_string();
        let is_mql = self
            .buffer
            .language()
            .is_some_and(|lang| lang.id() != "sql");
        if is_mql {
            use crate::services::mql::{BuiltinMqlLanguageProvider, MqlLanguageProvider};
            let mql_diags: Vec<SqlDiagnostic> = BuiltinMqlLanguageProvider
                .validate(&full_sql)
                .into_iter()
                .map(|d| diagnostics::build_sqlite_diagnostic(&full_sql, d.offset, 0, &d.message))
                .collect();
            apply_diagnostics_to_buffer(&self.buffer, &full_sql, &mql_diags);
            *self.diagnostics.borrow_mut() = mql_diags.clone();
            if (self.is_active)(&self.buffer) {
                emit_cursor_diagnostic(&self.buffer, &mql_diags, &self.on_cursor_diagnostic);
            }
            return;
        }
        let report = diagnostics::analyze_sql(self.dialect.get(), &full_sql);

        apply_diagnostics_to_buffer(&self.buffer, &full_sql, &report.diagnostics);
        *self.diagnostics.borrow_mut() = report.diagnostics.clone();

        if (self.is_active)(&self.buffer) {
            emit_cursor_diagnostic(
                &self.buffer,
                &report.diagnostics,
                &self.on_cursor_diagnostic,
            );
        }

        if report.valid_statements.is_empty() {
            return;
        }

        let buffer = self.buffer.clone();
        let rev_cell = self.revision.clone();
        let debounce_cell = self.debounce_source.clone();
        let on_validate = self.on_validate_buffer.clone();
        let valid_statements = report.valid_statements;
        let pending_objects = report.pending_objects;

        let source_id = glib::timeout_add_local_once(Duration::from_millis(280), move || {
            debounce_cell.borrow_mut().take();
            if rev_cell.get() != rev {
                return;
            }
            if let Some(callback) = on_validate.borrow().as_ref() {
                callback(buffer, rev, valid_statements, pending_objects);
            }
        });
        *self.debounce_source.borrow_mut() = Some(source_id);
    }

    pub fn apply_sqlite_issues(
        &self,
        expected_revision: u64,
        issues: Vec<SqlStatementIssue>,
        pending_objects: &HashSet<String>,
    ) {
        if self.revision.get() != expected_revision {
            return;
        }

        let full_sql = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), false)
            .to_string();
        let mut merged = diagnostics::analyze_sql(self.dialect.get(), &full_sql).diagnostics;

        for issue in issues {
            if is_suppressed_pending_table_error(&issue.message, pending_objects) {
                continue;
            }
            merged.push(diagnostics::build_sqlite_diagnostic(
                &full_sql,
                issue.statement_offset,
                issue.token_offset,
                &issue.message,
            ));
        }

        apply_diagnostics_to_buffer(&self.buffer, &full_sql, &merged);
        *self.diagnostics.borrow_mut() = merged.clone();

        if (self.is_active)(&self.buffer) {
            emit_cursor_diagnostic(&self.buffer, &merged, &self.on_cursor_diagnostic);
        }
    }

    pub fn show_execution_diagnostic(&self, diag: SqlDiagnostic) {
        let full_sql = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), false)
            .to_string();

        let mut merged = self.diagnostics.borrow().clone();
        let already_present = merged.iter().any(|existing| {
            existing.start_byte == diag.start_byte && existing.end_byte == diag.end_byte
        });
        if !already_present {
            merged.push(diag);
        }

        apply_diagnostics_to_buffer(&self.buffer, &full_sql, &merged);
        *self.diagnostics.borrow_mut() = merged;
    }

    pub fn emit_current_cursor(&self) {
        emit_cursor_diagnostic(
            &self.buffer,
            &self.diagnostics.borrow(),
            &self.on_cursor_diagnostic,
        );
    }

    pub fn cancel_debounce(&self) {
        if let Some(source_id) = self.debounce_source.borrow_mut().take() {
            source_id.remove();
        }
    }
}

fn char_offset_at_byte(text: &str, byte_offset: usize) -> i32 {
    let clamped = diagnostics::clamp_to_char_boundary(text, byte_offset);
    text[..clamped].chars().count() as i32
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

fn is_suppressed_pending_table_error(message: &str, pending_objects: &HashSet<String>) -> bool {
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

fn apply_diagnostics_to_buffer(buffer: &Buffer, sql: &str, diagnostics: &[SqlDiagnostic]) {
    let start = buffer.start_iter();
    let end = buffer.end_iter();
    buffer.remove_tag_by_name("sql-diagnostic-error", &start, &end);

    for diag in diagnostics {
        let start_iter = buffer.iter_at_offset(char_offset_at_byte(sql, diag.start_byte));
        let end_iter = buffer.iter_at_offset(char_offset_at_byte(sql, diag.end_byte));
        buffer.apply_tag_by_name("sql-diagnostic-error", &start_iter, &end_iter);
    }
}

fn emit_cursor_diagnostic(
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

use super::EditorPanel;
use super::tabs::EditorTab;
use crate::db::query::SqlStatementIssue;
use crate::services::sql::definition::{self, DefinitionTarget};
use crate::services::sql::diagnostics::{SqlDiagnostic, clamp_to_char_boundary};
use gtk::prelude::*;
use sourceview5::{Buffer, View};
use std::collections::HashSet;

impl EditorPanel {
    pub fn trigger_go_to_definition(&self) {
        let Some(active) = self.pages_stack.visible_child() else {
            return;
        };
        let active_tab = self
            .tabs
            .borrow()
            .iter()
            .find(|tab| tab.page.upcast_ref::<gtk::Widget>() == &active)
            .cloned();
        if let Some(tab) = active_tab {
            let iter = tab.buffer.iter_at_mark(&tab.buffer.get_insert());
            self.go_to_definition_at_iter(&tab.buffer, &tab.view, &iter);
        }
    }

    pub(super) fn go_to_definition_at_iter(
        &self,
        buffer: &Buffer,
        view: &View,
        iter: &gtk::TextIter,
    ) {
        let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
        let char_offset = iter.offset().max(0) as usize;
        let byte_offset = text
            .char_indices()
            .nth(char_offset)
            .map(|(idx, _)| idx)
            .unwrap_or(text.len());
        let target = {
            let schema = self.schema.borrow();
            if self.is_mql.get() {
                crate::services::mql::resolve_mql_definition(
                    text.as_str(),
                    byte_offset,
                    schema.as_ref(),
                )
            } else {
                definition::resolve_definition(
                    self.dialect.get(),
                    text.as_str(),
                    byte_offset,
                    schema.as_ref(),
                )
            }
        };
        if let Some(DefinitionTarget::Cte {
            byte_offset: def_byte,
            ..
        }) = &target
        {
            let clamped = clamp_to_char_boundary(text.as_str(), *def_byte);
            let def_char = text[..clamped].chars().count() as i32;
            let mut target_iter = buffer.iter_at_offset(def_char);
            buffer.place_cursor(&target_iter);
            view.scroll_to_iter(&mut target_iter, 0.15, false, 0.0, 0.0);
            view.grab_focus();
        }
        if let Some(cb) = self.on_go_to_definition.borrow().as_ref() {
            cb(target);
        }
    }

    pub fn revalidate_all_tabs(&self) {
        let tabs: Vec<EditorTab> = self.tabs.borrow().clone();
        for tab in tabs {
            tab.diagnostics.schedule();
        }
    }

    pub fn apply_buffer_sqlite_issues(
        &self,
        buffer: &Buffer,
        expected_revision: u64,
        issues: Vec<SqlStatementIssue>,
        pending_objects: &HashSet<String>,
    ) {
        let maybe_tab = self
            .tabs
            .borrow()
            .iter()
            .find(|tab| &tab.buffer == buffer)
            .cloned();
        if let Some(tab) = maybe_tab {
            tab.diagnostics
                .apply_sqlite_issues(expected_revision, issues, pending_objects);
        }
    }

    pub fn reveal_execution_error(&self, buffer: &Buffer, diag: SqlDiagnostic, jump_cursor: bool) {
        let maybe_tab = self
            .tabs
            .borrow()
            .iter()
            .find(|tab| &tab.buffer == buffer)
            .cloned();
        let Some(tab) = maybe_tab else {
            return;
        };

        self.select_page(&tab.page);
        let start_byte = diag.start_byte;
        tab.diagnostics.show_execution_diagnostic(diag);

        if jump_cursor {
            let full_sql = tab
                .buffer
                .text(&tab.buffer.start_iter(), &tab.buffer.end_iter(), false);
            let clamped = clamp_to_char_boundary(full_sql.as_str(), start_byte);
            let char_off = full_sql[..clamped].chars().count() as i32;
            let mut iter = tab.buffer.iter_at_offset(char_off);
            tab.buffer.place_cursor(&iter);
            tab.view.scroll_to_iter(&mut iter, 0.2, false, 0.0, 0.0);
            tab.view.grab_focus();
        }
    }

    pub(super) fn is_active_buffer(&self, buffer: &Buffer) -> bool {
        let Some(active) = self.pages_stack.visible_child() else {
            return false;
        };
        self.tabs
            .borrow()
            .iter()
            .any(|tab| tab.page.upcast_ref::<gtk::Widget>() == &active && &tab.buffer == buffer)
    }
}

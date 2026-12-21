use gtk::gio;
use gtk::prelude::*;
use gtk::{ApplicationWindow, Label};
use std::cell::RefCell;
use std::rc::Rc;

use super::refresh_history_views;
use crate::app::state::AppState;
use crate::services::mql::{BuiltinMqlLanguageProvider, MqlLanguageProvider};
use crate::services::sql::formatter::format_sql;
use crate::ui::dialogs::save_query_dialog::show_save_query_dialog;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;

pub(super) fn install_editor_actions(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    editor_panel: &EditorPanel,
    panel: &ResultsPanel,
) {
    // New query tab.
    {
        let new_tab_action = gio::SimpleAction::new("new-query", None);
        let editor = editor_panel.clone();
        new_tab_action.connect_activate(move |_, _| {
            editor.new_tab();
        });
        window.add_action(&new_tab_action);
    }

    // Close active query tab.
    {
        let close_tab_action = gio::SimpleAction::new("close-query-tab", None);
        close_tab_action.set_enabled(false);
        let editor = editor_panel.clone();
        close_tab_action.connect_activate(move |_, _| {
            editor.close_current_tab();
        });
        window.add_action(&close_tab_action);
    }

    // Format SQL (selection if active, otherwise full buffer).
    {
        let format_action = gio::SimpleAction::new("format-sql", None);
        format_action.set_enabled(false);
        let editor_for_action = editor_panel.clone();
        let status_for_action = status.clone();

        format_action.connect_activate(move |_, _| {
            let Some(buffer) = editor_for_action.active_buffer() else {
                return;
            };

            let (mut start, mut end, has_selection) =
                if let Some((sel_start, sel_end)) = buffer.selection_bounds() {
                    (sel_start, sel_end, true)
                } else {
                    (buffer.start_iter(), buffer.end_iter(), false)
                };

            let raw = buffer.text(&start, &end, false);
            if raw.trim().is_empty() {
                status_for_action.set_text("SQL editor is empty");
                return;
            }

            let formatted = if editor_for_action.is_mql() {
                BuiltinMqlLanguageProvider.format(&raw)
            } else {
                format_sql(editor_for_action.dialect(), &raw)
            };
            if formatted == raw.as_str() {
                status_for_action.set_text("SQL is already formatted");
                return;
            }

            buffer.begin_user_action();
            buffer.delete(&mut start, &mut end);
            buffer.insert(&mut start, &formatted);
            buffer.end_user_action();

            if has_selection {
                status_for_action.set_text("Selected SQL formatted");
            } else {
                status_for_action.set_text("SQL formatted");
            }
        });

        window.add_action(&format_action);
    }

    // Find / Find & Replace in active SQL tab.
    {
        let find_action = gio::SimpleAction::new("find", None);
        find_action.set_enabled(false);
        let editor_for_find = editor_panel.clone();
        find_action.connect_activate(move |_, _| {
            editor_for_find.open_find();
        });
        window.add_action(&find_action);
    }
    {
        let replace_action = gio::SimpleAction::new("replace", None);
        replace_action.set_enabled(false);
        let editor_for_replace = editor_panel.clone();
        replace_action.connect_activate(move |_, _| {
            editor_for_replace.open_replace();
        });
        window.add_action(&replace_action);
    }

    // Save current query (selection if active, otherwise full buffer).
    {
        let save_action = gio::SimpleAction::new("save-query", None);
        save_action.set_enabled(false);

        let editor_for_action = editor_panel.clone();
        let history = state.history.clone();
        let connection_key = state.connection_key.clone();
        let status_for_action = status.clone();
        let panel_for_action = panel.clone();
        let parent_window = window.clone();

        save_action.connect_activate(move |_, _| {
            let Some(buffer) = editor_for_action.active_buffer() else {
                return;
            };
            let (start, end, is_full_buffer) =
                if let Some((sel_start, sel_end)) = buffer.selection_bounds() {
                    let full = sel_start == buffer.start_iter() && sel_end == buffer.end_iter();
                    (sel_start, sel_end, full)
                } else {
                    (buffer.start_iter(), buffer.end_iter(), true)
                };
            let sql = buffer.text(&start, &end, false).trim().to_string();
            if sql.is_empty() {
                status_for_action.set_text("SQL editor is empty");
                return;
            }

            let default_name = editor_for_action
                .active_tab_title()
                .unwrap_or_else(|| "Saved query".to_string());

            let history = history.clone();
            let connection_key = connection_key.clone();
            let panel_done = panel_for_action.clone();
            let status_done = status_for_action.clone();
            let status_err = status_for_action.clone();
            let editor_done = editor_for_action.clone();
            let buffer_done = buffer.clone();

            show_save_query_dialog(
                &parent_window,
                &default_name,
                move |name| {
                    let key = connection_key
                        .borrow()
                        .as_deref()
                        .unwrap_or("global")
                        .to_string();
                    if let Some(store) = history.borrow().as_ref() {
                        store
                            .save_query(&key, &name, &sql)
                            .map_err(|error| format!("Failed to save query: {error}"))?;
                        if is_full_buffer {
                            editor_done.mark_buffer_saved(&buffer_done, Some(&name));
                        }
                        refresh_history_views(&history, &connection_key, &panel_done);
                        status_done.set_text(&format!("Saved query \"{name}\""));
                    }
                    Ok(())
                },
                move |msg| status_err.set_text(msg),
            );
        });

        window.add_action(&save_action);
    }

    // Wire History & Saved tabs in ResultsPanel.
    {
        let editor = editor_panel.clone();
        panel.set_on_open_sql(move |title, sql| {
            editor.open_sql(title, sql);
        });
    }
    {
        let history = state.history.clone();
        let connection_key = state.connection_key.clone();
        let panel_for_clear = panel.clone();
        let status_for_clear = status.clone();
        panel.set_on_clear_history(move || {
            clear_history_for_active(
                &history,
                &connection_key,
                &panel_for_clear,
                &status_for_clear,
            );
        });
    }
    {
        let history = state.history.clone();
        let connection_key = state.connection_key.clone();
        let panel_for_delete = panel.clone();
        let status_for_delete = status.clone();
        panel.set_on_delete_saved(move |id| {
            let Some(key) = connection_key.borrow().clone() else {
                status_for_delete.set_text("Connect to a database first");
                return;
            };
            if let Some(store) = history.borrow().as_ref()
                && let Err(error) = store.delete_saved_query(id, &key)
            {
                status_for_delete.set_text(&format!("Failed to delete saved query: {error}"));
                return;
            }
            refresh_history_views(&history, &connection_key, &panel_for_delete);
            status_for_delete.set_text("Saved query removed");
        });
    }
}

fn clear_history_for_active(
    history: &Rc<RefCell<Option<crate::db::history::HistoryStore>>>,
    connection_key: &Rc<RefCell<Option<String>>>,
    panel: &ResultsPanel,
    status: &Label,
) {
    let Some(key) = connection_key.borrow().clone() else {
        status.set_text("Connect to a database first");
        return;
    };
    if let Some(store) = history.borrow().as_ref()
        && let Err(error) = store.clear_history(Some(&key))
    {
        status.set_text(&format!("Failed to clear history: {error}"));
        return;
    }
    refresh_history_views(history, connection_key, panel);
    status.set_text("Query history cleared");
}

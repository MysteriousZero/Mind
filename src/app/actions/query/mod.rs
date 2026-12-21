mod editor_actions;
mod execution;
mod execution_batch;
mod execution_explain;

use gtk::{ApplicationWindow, Label};
use std::cell::RefCell;
use std::rc::Rc;

use crate::app::actions::query_params::new_param_cache;
use crate::app::state::AppState;
use crate::db::history::HistoryStore;
use crate::ui::panels::editor::EditorPanel;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;

const HISTORY_DISPLAY_LIMIT: usize = 100;

pub fn refresh_history_views(
    history: &Rc<RefCell<Option<HistoryStore>>>,
    connection_key: &Rc<RefCell<Option<String>>>,
    panel: &ResultsPanel,
) {
    let key = connection_key.borrow();
    let Some(key) = key.as_deref() else {
        panel.show_history_message("Connect to a database to view its query history.");
        panel.show_saved_message("Connect to a database to view its saved queries.");
        return;
    };

    let store_ref = history.borrow();
    let Some(store) = store_ref.as_ref() else {
        panel.show_history_message("Query history store is unavailable.");
        panel.show_saved_message("Saved queries store is unavailable.");
        return;
    };

    match store.list_history(Some(key), HISTORY_DISPLAY_LIMIT) {
        Ok(entries) => panel.refresh_history(&entries),
        Err(error) => {
            panel.show_history_message(&format!("Failed to load query history: {error}"));
        }
    }

    match store.list_saved_queries(Some(key)) {
        Ok(saved) => panel.refresh_saved(&saved),
        Err(error) => {
            panel.show_saved_message(&format!("Failed to load saved queries: {error}"));
        }
    }
}

struct HistoryRecord<'a> {
    tab_title: &'a str,
    sql: &'a str,
    status: &'a str,
    summary: &'a str,
    duration_ms: u64,
}

fn record_and_refresh(
    history: &Rc<RefCell<Option<HistoryStore>>>,
    connection_key: &Rc<RefCell<Option<String>>>,
    panel: &ResultsPanel,
    entry: HistoryRecord<'_>,
) {
    let key = connection_key
        .borrow()
        .as_deref()
        .unwrap_or("global")
        .to_string();

    if let Some(store) = history.borrow().as_ref()
        && let Err(error) = store.record_history(
            &key,
            entry.tab_title,
            entry.sql,
            entry.status,
            entry.summary,
            entry.duration_ms,
        )
    {
        eprintln!("Failed to record query history: {error}");
    }

    refresh_history_views(history, connection_key, panel);
}

pub fn install(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    editor_panel: &EditorPanel,
    panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
) {
    let param_cache = new_param_cache();

    execution::install_execution_actions(
        window,
        state,
        status,
        editor_panel,
        panel,
        schema_panel,
        &param_cache,
    );
    editor_actions::install_editor_actions(window, state, status, editor_panel, panel);

    refresh_history_views(&state.history, &state.connection_key, panel);
}

use gtk::prelude::*;
use gtk::{ApplicationWindow, Label};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::app::actions::browse_mutations::install_mutations;
use crate::app::actions::database::sync_execution_actions;
use crate::app::state::AppState;
use crate::db::error::DbError;
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{SortDirection, TableQuery};
use crate::services::query_service::DbSession;
use crate::ui::panels::results::ResultsPanel;
use crate::ui::panels::schema_browser::SchemaBrowserPanel;

#[derive(Clone)]
pub(super) struct BrowseState {
    pub(super) table_name: String,
    pub(super) page_size: usize,
    pub(super) offset: usize,
    pub(super) total_rows: usize,
    pub(super) sort_column: Option<String>,
    pub(super) sort_direction: Option<SortDirection>,
    pub(super) filter_where: Option<String>,
    pub(super) search_text: Option<String>,
    pub(super) columns: Vec<ColumnMetadata>,
}

impl BrowseState {
    fn new(table_name: String, page_size: usize) -> Self {
        Self {
            table_name,
            page_size,
            offset: 0,
            total_rows: 0,
            sort_column: None,
            sort_direction: None,
            filter_where: None,
            search_text: None,
            columns: Vec::new(),
        }
    }

    fn to_table_query(&self, offset: usize) -> TableQuery {
        TableQuery {
            table_name: self.table_name.clone(),
            limit: self.page_size,
            offset,
            sort_column: self.sort_column.clone(),
            sort_direction: self.sort_direction,
            filter_where: self.filter_where.clone(),
            search_text: self.search_text.clone(),
        }
    }
}

fn load_query(
    window: &ApplicationWindow,
    session_ref: &Rc<RefCell<Option<DbSession>>>,
    busy: &Rc<Cell<bool>>,
    has_tabs: &Rc<Cell<bool>>,
    browse_state: &Rc<RefCell<Option<BrowseState>>>,
    pending_refresh: &Rc<Cell<bool>>,
    candidate: BrowseState,
    results_panel: &ResultsPanel,
    status: &Label,
) {
    if busy.get() {
        pending_refresh.set(true);
        return;
    }

    let session_borrow = session_ref.borrow();
    let Some(session) = session_borrow.as_ref() else {
        status.set_text("Connect to a database first");
        return;
    };

    let query = candidate.to_table_query(candidate.offset);
    let table_name = query.table_name.clone();
    let target_offset = query.offset;

    busy.set(true);
    sync_execution_actions(window, Some(session.capabilities()), true, has_tabs.get());
    results_panel.prev_button.set_sensitive(false);
    results_panel.next_button.set_sensitive(false);
    status.set_text(&format!("Loading rows from {table_name}…"));

    let busy_done = busy.clone();
    let has_tabs_done = has_tabs.clone();
    let session_done = session_ref.clone();
    let browse_done = browse_state.clone();
    let pending_done = pending_refresh.clone();
    let win_done = window.clone();
    let panel_done = results_panel.clone();
    let status_done = status.clone();

    session.fetch_table_rows(query, move |outcome| {
        busy_done.set(false);
        sync_execution_actions(
            &win_done,
            session_done.borrow().as_ref().map(|s| s.capabilities()),
            false,
            has_tabs_done.get(),
        );

        match outcome {
            Ok(page) => {
                let returned = page.result.rows.len();
                let mut committed = candidate;
                committed.total_rows = page.total_rows;
                committed.columns = page.columns.clone();
                let active_sort = committed
                    .sort_column
                    .as_deref()
                    .zip(committed.sort_direction);
                *browse_done.borrow_mut() = Some(committed.clone());

                panel_done.show_table_page(
                    &table_name,
                    &page,
                    target_offset,
                    committed.page_size,
                    active_sort,
                );

                let suffix = if page.editable { "" } else { " (read-only)" };
                if page.total_rows == 0 || returned == 0 {
                    status_done.set_text(&format!("{table_name}: 0 matching rows{suffix}"));
                } else {
                    status_done.set_text(&format!(
                        "Showing rows {}–{} of {} from {}{suffix}",
                        target_offset + 1,
                        target_offset + returned,
                        page.total_rows,
                        table_name
                    ));
                }
            }
            Err(DbError::Cancelled) => {
                restore_pagination_buttons(&browse_done, &panel_done);
                status_done.set_text(&format!("Cancelled loading {table_name}"));
            }
            Err(error) => {
                restore_pagination_buttons(&browse_done, &panel_done);
                status_done.set_text(&format!("Browse error on {table_name}: {error}"));
            }
        }

        if pending_done.replace(false)
            && let Some(latest) = browse_done.borrow().clone()
        {
            load_query(
                &win_done,
                &session_done,
                &busy_done,
                &has_tabs_done,
                &browse_done,
                &pending_done,
                latest,
                &panel_done,
                &status_done,
            );
        }
    });
}

fn restore_pagination_buttons(
    browse_state: &Rc<RefCell<Option<BrowseState>>>,
    panel: &ResultsPanel,
) {
    if let Some(prev_state) = browse_state.borrow().as_ref() {
        panel.prev_button.set_sensitive(prev_state.offset > 0);
        panel
            .next_button
            .set_sensitive(prev_state.offset + prev_state.page_size < prev_state.total_rows);
    }
}

pub fn install(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
) {
    let browse_state: Rc<RefCell<Option<BrowseState>>> = Rc::new(RefCell::new(None));
    let pending_refresh: Rc<Cell<bool>> = Rc::new(Cell::new(false));

    // Double-click / activate a table or view in the schema tree.
    {
        let session = state.session.clone();
        let preferences = state.preferences.clone();
        let busy = state.busy.clone();
        let has_tabs = state.has_tabs.clone();
        let browse_state = browse_state.clone();
        let pending_refresh = pending_refresh.clone();
        let results_panel = results_panel.clone();
        let status = status.clone();
        let win = window.clone();

        schema_panel.set_on_browse_table(move |table_name| {
            results_panel.reset_browse_inputs();
            let page_size = preferences.borrow().browse_page_size;
            let candidate = BrowseState::new(table_name.to_string(), page_size);
            load_query(
                &win,
                &session,
                &busy,
                &has_tabs,
                &browse_state,
                &pending_refresh,
                candidate,
                &results_panel,
                &status,
            );
        });
    }

    // Column header click -> sort ascending/descending.
    {
        let session = state.session.clone();
        let busy = state.busy.clone();
        let has_tabs = state.has_tabs.clone();
        let browse_state = browse_state.clone();
        let pending_refresh = pending_refresh.clone();
        let panel = results_panel.clone();
        let status = status.clone();
        let win = window.clone();

        results_panel.set_on_sort(move |column_name, direction| {
            let Some(mut candidate) = browse_state.borrow().clone() else {
                return;
            };
            candidate.sort_column = Some(column_name.to_string());
            candidate.sort_direction = Some(direction);
            candidate.offset = 0;

            load_query(
                &win,
                &session,
                &busy,
                &has_tabs,
                &browse_state,
                &pending_refresh,
                candidate,
                &panel,
                &status,
            );
        });
    }

    // Live search across all columns.
    {
        let session = state.session.clone();
        let busy = state.busy.clone();
        let has_tabs = state.has_tabs.clone();
        let browse_state = browse_state.clone();
        let pending_refresh = pending_refresh.clone();
        let panel = results_panel.clone();
        let status = status.clone();
        let win = window.clone();

        results_panel.set_on_search(move |search| {
            let trimmed = search.trim();
            let next_search = (!trimmed.is_empty()).then(|| trimmed.to_string());

            let candidate = {
                let mut current = browse_state.borrow_mut();
                let Some(state) = current.as_mut() else {
                    return;
                };
                state.search_text = next_search;
                state.offset = 0;
                state.clone()
            };

            load_query(
                &win,
                &session,
                &busy,
                &has_tabs,
                &browse_state,
                &pending_refresh,
                candidate,
                &panel,
                &status,
            );
        });
    }

    // SQL WHERE filter (Enter or Apply).
    {
        let session = state.session.clone();
        let busy = state.busy.clone();
        let has_tabs = state.has_tabs.clone();
        let browse_state = browse_state.clone();
        let pending_refresh = pending_refresh.clone();
        let panel = results_panel.clone();
        let status = status.clone();
        let win = window.clone();

        results_panel.set_on_filter(move |filter| {
            let trimmed = filter.trim();
            let Some(mut candidate) = browse_state.borrow().clone() else {
                return;
            };
            candidate.filter_where = (!trimmed.is_empty()).then(|| trimmed.to_string());
            candidate.offset = 0;

            load_query(
                &win,
                &session,
                &busy,
                &has_tabs,
                &browse_state,
                &pending_refresh,
                candidate,
                &panel,
                &status,
            );
        });
    }

    // Reset search, filter, and sort.
    {
        let session = state.session.clone();
        let preferences = state.preferences.clone();
        let busy = state.busy.clone();
        let has_tabs = state.has_tabs.clone();
        let browse_state = browse_state.clone();
        let pending_refresh = pending_refresh.clone();
        let panel = results_panel.clone();
        let status = status.clone();
        let win = window.clone();

        results_panel.set_on_reset_browse(move || {
            panel.reset_browse_inputs();
            let Some(current) = browse_state.borrow().clone() else {
                return;
            };
            let page_size = preferences.borrow().browse_page_size;
            let candidate = BrowseState::new(current.table_name, page_size);
            load_query(
                &win,
                &session,
                &busy,
                &has_tabs,
                &browse_state,
                &pending_refresh,
                candidate,
                &panel,
                &status,
            );
        });
    }

    // Previous page button.
    {
        let session = state.session.clone();
        let busy = state.busy.clone();
        let has_tabs = state.has_tabs.clone();
        let browse_state = browse_state.clone();
        let pending_refresh = pending_refresh.clone();
        let panel = results_panel.clone();
        let status = status.clone();
        let win = window.clone();

        results_panel.prev_button.connect_clicked(move |_| {
            let Some(mut candidate) = browse_state.borrow().clone() else {
                return;
            };
            if candidate.offset == 0 {
                return;
            }
            let step = candidate.page_size;
            candidate.offset = candidate.offset.saturating_sub(step);

            load_query(
                &win,
                &session,
                &busy,
                &has_tabs,
                &browse_state,
                &pending_refresh,
                candidate,
                &panel,
                &status,
            );
        });
    }

    // Next page button.
    {
        let session = state.session.clone();
        let busy = state.busy.clone();
        let has_tabs = state.has_tabs.clone();
        let browse_state = browse_state.clone();
        let pending_refresh = pending_refresh.clone();
        let panel = results_panel.clone();
        let status = status.clone();
        let win = window.clone();

        results_panel.next_button.connect_clicked(move |_| {
            let Some(mut candidate) = browse_state.borrow().clone() else {
                return;
            };
            if candidate.offset + candidate.page_size >= candidate.total_rows {
                return;
            }
            candidate.offset += candidate.page_size;

            load_query(
                &win,
                &session,
                &busy,
                &has_tabs,
                &browse_state,
                &pending_refresh,
                candidate,
                &panel,
                &status,
            );
        });
    }

    let reload_current: Rc<dyn Fn(bool)> = {
        let session = state.session.clone();
        let busy = state.busy.clone();
        let has_tabs = state.has_tabs.clone();
        let browse_state = browse_state.clone();
        let pending_refresh = pending_refresh.clone();
        let panel = results_panel.clone();
        let status = status.clone();
        let win = window.clone();
        Rc::new(move |step_back_page| {
            let Some(mut candidate) = browse_state.borrow().clone() else {
                return;
            };
            if step_back_page {
                let step = candidate.page_size;
                candidate.offset = candidate.offset.saturating_sub(step);
            }
            load_query(
                &win,
                &session,
                &busy,
                &has_tabs,
                &browse_state,
                &pending_refresh,
                candidate,
                &panel,
                &status,
            );
        })
    };

    install_mutations(
        window,
        state,
        &browse_state,
        results_panel,
        status,
        reload_current,
    );
}

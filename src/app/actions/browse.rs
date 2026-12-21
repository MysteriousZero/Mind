use super::browse_loader::{BrowseContext, load_query};
use gtk::prelude::*;
use gtk::{ApplicationWindow, Label};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::app::actions::browse_mutations::install_mutations;
use crate::app::state::AppState;
use crate::db::metadata::ColumnMetadata;
use crate::db::query::{SortDirection, TableQuery};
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
    pub(super) fn new(table_name: String, page_size: usize) -> Self {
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

    pub(super) fn to_table_query(&self, offset: usize) -> TableQuery {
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

pub fn install(
    window: &ApplicationWindow,
    state: &AppState,
    status: &Label,
    results_panel: &ResultsPanel,
    schema_panel: &SchemaBrowserPanel,
) {
    let browse_state: Rc<RefCell<Option<BrowseState>>> = Rc::new(RefCell::new(None));
    let pending_refresh: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let ctx = BrowseContext {
        window: window.clone(),
        session_ref: state.session.clone(),
        busy: state.busy.clone(),
        has_tabs: state.has_tabs.clone(),
        browse_state: browse_state.clone(),
        pending_refresh,
        results_panel: results_panel.clone(),
        status: status.clone(),
    };

    // Double-click / activate a table or view in the schema tree.
    {
        let preferences = state.preferences.clone();
        let ctx = ctx.clone();

        schema_panel.set_on_browse_table(move |table_name| {
            ctx.results_panel.reset_browse_inputs();
            let page_size = preferences.borrow().browse_page_size;
            let candidate = BrowseState::new(table_name.to_string(), page_size);
            load_query(&ctx, candidate);
        });
    }

    // Column header click -> sort ascending/descending.
    {
        let ctx = ctx.clone();

        results_panel.set_on_sort(move |column_name, direction| {
            let Some(mut candidate) = ctx.browse_state.borrow().clone() else {
                return;
            };
            candidate.sort_column = Some(column_name.to_string());
            candidate.sort_direction = Some(direction);
            candidate.offset = 0;

            load_query(&ctx, candidate);
        });
    }

    // Live search across all columns.
    {
        let ctx = ctx.clone();

        results_panel.set_on_search(move |search| {
            let trimmed = search.trim();
            let next_search = (!trimmed.is_empty()).then(|| trimmed.to_string());

            let candidate = {
                let mut current = ctx.browse_state.borrow_mut();
                let Some(state) = current.as_mut() else {
                    return;
                };
                state.search_text = next_search;
                state.offset = 0;
                state.clone()
            };

            load_query(&ctx, candidate);
        });
    }

    // SQL WHERE filter (Enter or Apply).
    {
        let ctx = ctx.clone();

        results_panel.set_on_filter(move |filter| {
            let trimmed = filter.trim();
            let Some(mut candidate) = ctx.browse_state.borrow().clone() else {
                return;
            };
            candidate.filter_where = (!trimmed.is_empty()).then(|| trimmed.to_string());
            candidate.offset = 0;

            load_query(&ctx, candidate);
        });
    }

    // Reset search, filter, and sort.
    {
        let preferences = state.preferences.clone();
        let ctx = ctx.clone();

        results_panel.set_on_reset_browse(move || {
            ctx.results_panel.reset_browse_inputs();
            let Some(current) = ctx.browse_state.borrow().clone() else {
                return;
            };
            let page_size = preferences.borrow().browse_page_size;
            let candidate = BrowseState::new(current.table_name, page_size);
            load_query(&ctx, candidate);
        });
    }

    // Previous page button.
    {
        let ctx = ctx.clone();

        results_panel.prev_button.connect_clicked(move |_| {
            let Some(mut candidate) = ctx.browse_state.borrow().clone() else {
                return;
            };
            if candidate.offset == 0 {
                return;
            }
            let step = candidate.page_size;
            candidate.offset = candidate.offset.saturating_sub(step);

            load_query(&ctx, candidate);
        });
    }

    // Next page button.
    {
        let ctx = ctx.clone();

        results_panel.next_button.connect_clicked(move |_| {
            let Some(mut candidate) = ctx.browse_state.borrow().clone() else {
                return;
            };
            if candidate.offset + candidate.page_size >= candidate.total_rows {
                return;
            }
            candidate.offset += candidate.page_size;

            load_query(&ctx, candidate);
        });
    }

    let reload_current: Rc<dyn Fn(bool)> = {
        let ctx = ctx.clone();
        Rc::new(move |step_back_page| {
            let Some(mut candidate) = ctx.browse_state.borrow().clone() else {
                return;
            };
            if step_back_page {
                let step = candidate.page_size;
                candidate.offset = candidate.offset.saturating_sub(step);
            }
            load_query(&ctx, candidate);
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

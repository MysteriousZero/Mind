use super::browse::BrowseState;
use crate::app::actions::database::sync_execution_actions;
use crate::db::error::DbError;
use crate::services::query_service::DbSession;
use crate::ui::panels::results::ResultsPanel;
use gtk::prelude::*;
use gtk::{ApplicationWindow, Label};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone)]
pub(super) struct BrowseContext {
    pub window: ApplicationWindow,
    pub session_ref: Rc<RefCell<Option<DbSession>>>,
    pub busy: Rc<Cell<bool>>,
    pub has_tabs: Rc<Cell<bool>>,
    pub browse_state: Rc<RefCell<Option<BrowseState>>>,
    pub pending_refresh: Rc<Cell<bool>>,
    pub results_panel: ResultsPanel,
    pub status: Label,
}

pub(super) fn load_query(ctx: &BrowseContext, candidate: BrowseState) {
    if ctx.busy.get() {
        ctx.pending_refresh.set(true);
        return;
    }

    let session_borrow = ctx.session_ref.borrow();
    let Some(session) = session_borrow.as_ref() else {
        ctx.status.set_text("Connect to a database first");
        return;
    };

    let query = candidate.to_table_query(candidate.offset);
    let table_name = query.table_name.clone();
    let target_offset = query.offset;

    ctx.busy.set(true);
    sync_execution_actions(
        &ctx.window,
        Some(session.capabilities()),
        true,
        ctx.has_tabs.get(),
    );
    ctx.results_panel.prev_button.set_sensitive(false);
    ctx.results_panel.next_button.set_sensitive(false);
    ctx.status
        .set_text(&format!("Loading rows from {table_name}…"));

    let done_ctx = ctx.clone();

    session.fetch_table_rows(query, move |outcome| {
        done_ctx.busy.set(false);
        sync_execution_actions(
            &done_ctx.window,
            done_ctx
                .session_ref
                .borrow()
                .as_ref()
                .map(|s| s.capabilities()),
            false,
            done_ctx.has_tabs.get(),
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
                *done_ctx.browse_state.borrow_mut() = Some(committed.clone());

                done_ctx.results_panel.show_table_page(
                    &table_name,
                    &page,
                    target_offset,
                    committed.page_size,
                    active_sort,
                );

                let suffix = if page.editable { "" } else { " (read-only)" };
                if page.total_rows == 0 || returned == 0 {
                    done_ctx
                        .status
                        .set_text(&format!("{table_name}: 0 matching rows{suffix}"));
                } else {
                    done_ctx.status.set_text(&format!(
                        "Showing rows {}–{} of {} from {}{suffix}",
                        target_offset + 1,
                        target_offset + returned,
                        page.total_rows,
                        table_name
                    ));
                }
            }
            Err(DbError::Cancelled) => {
                restore_pagination_buttons(&done_ctx.browse_state, &done_ctx.results_panel);
                done_ctx
                    .status
                    .set_text(&format!("Cancelled loading {table_name}"));
            }
            Err(error) => {
                restore_pagination_buttons(&done_ctx.browse_state, &done_ctx.results_panel);
                done_ctx
                    .status
                    .set_text(&format!("Browse error on {table_name}: {error}"));
            }
        }

        if done_ctx.pending_refresh.replace(false)
            && let Some(latest) = done_ctx.browse_state.borrow().clone()
        {
            load_query(&done_ctx, latest);
        }
    });
}

pub(super) fn restore_pagination_buttons(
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

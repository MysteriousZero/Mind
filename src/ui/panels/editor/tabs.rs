use super::EditorPanel;
use super::session::compute_is_dirty;
use crate::ui::components::sql_completion_popup::CompletionPopupHandle;
use crate::ui::components::sql_diagnostics_controller::DiagnosticsController;
use gtk::prelude::*;
use gtk::{Box as GtkBox, Label, ScrolledWindow};
use sourceview5::{Buffer, View};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub(super) struct EditorTab {
    pub(super) number: usize,
    pub(super) title: String,
    pub(super) tab_widget: GtkBox,
    pub(super) tab_label: Label,
    pub(super) dirty_dot: Label,
    pub(super) saved_baseline: Rc<RefCell<String>>,
    pub(super) page: ScrolledWindow,
    pub(super) buffer: Buffer,
    pub(super) view: View,
    pub(super) completion_popup: CompletionPopupHandle,
    pub(super) diagnostics: DiagnosticsController,
}

impl EditorTab {
    pub(super) fn is_dirty(&self) -> bool {
        let text = self
            .buffer
            .text(&self.buffer.start_iter(), &self.buffer.end_iter(), false);
        compute_is_dirty(text.as_str(), &self.saved_baseline.borrow())
    }

    pub(super) fn sync_dirty(&self) {
        let dirty = self.is_dirty();
        self.dirty_dot.set_visible(dirty);
        if dirty {
            self.tab_widget.set_tooltip_text(Some("Unsaved changes"));
        } else {
            self.tab_widget.set_tooltip_text(None);
        }
    }
}

impl EditorPanel {
    pub(super) fn next_tab_number(&self) -> usize {
        let tabs = self.tabs.borrow();
        let mut candidate = 1usize;
        while tabs.iter().any(|tab| tab.number == candidate) {
            candidate += 1;
        }
        candidate
    }

    pub(super) fn sync_visibility(&self) {
        let has_sql_tabs = self.has_tabs();
        let has_any_tabs =
            has_sql_tabs || self.erd_tab.borrow().is_some() || self.settings_tab.borrow().is_some();
        if has_any_tabs {
            self.root.set_visible_child_name("tabs");
        } else {
            self.root.set_visible_child_name("empty");
        }

        if let Some(callback) = self.on_tabs_changed.borrow().as_ref() {
            callback(has_sql_tabs);
        }
    }

    pub(super) fn select_page(&self, page: &ScrolledWindow) {
        let mut focus_target: Option<(Buffer, View)> = None;
        let mut selected_diag: Option<DiagnosticsController> = None;
        if let Some(erd) = self.erd_tab.borrow().as_ref() {
            erd.tab_widget.remove_css_class("active");
        }
        if let Some(settings) = self.settings_tab.borrow().as_ref() {
            settings.tab_widget.remove_css_class("active");
        }
        self.action_bar
            .set_visible(self.preferences.borrow().show_editor_toolbar);
        let mut active_tab_widget = None;
        for tab in self.tabs.borrow().iter() {
            tab.completion_popup.hide();
            if &tab.page == page {
                tab.tab_widget.add_css_class("active");
                focus_target = Some((tab.buffer.clone(), tab.view.clone()));
                selected_diag = Some(tab.diagnostics.clone());
                active_tab_widget = Some(tab.tab_widget.clone());
            } else {
                tab.tab_widget.remove_css_class("active");
            }
        }
        self.pages_stack.set_visible_child(page);
        if let Some(tab_widget) = active_tab_widget {
            self.ensure_tab_visible(&tab_widget);
        }
        if let Some(diag) = selected_diag {
            diag.emit_current_cursor();
        }
        if let Some((buffer, view)) = focus_target {
            self.find_bar.set_target(Some((buffer, view.clone())));
            view.grab_focus();
        }
        self.emit_session_dirty();
    }

    pub fn new_tab(&self) -> Buffer {
        self.new_tab_with_title(None)
    }

    pub(super) fn request_close_page(&self, page: &ScrolledWindow) {
        let dirty_info = self
            .tabs
            .borrow()
            .iter()
            .find(|tab| &tab.page == page && tab.is_dirty())
            .map(|tab| (tab.title.clone(), tab.buffer.clone()));

        if let Some((title, buffer)) = dirty_info
            && let Some(handler) = self.on_close_dirty_tab.borrow().clone()
        {
            let panel = self.clone();
            let page_close = page.clone();
            handler(
                title,
                buffer,
                Rc::new(move || panel.close_page(&page_close)),
            );
            return;
        }

        self.close_page(page);
    }

    pub fn close_current_tab(&self) {
        let Some(active) = self.pages_stack.visible_child() else {
            return;
        };
        let is_erd_active = self
            .erd_tab
            .borrow()
            .as_ref()
            .is_some_and(|erd| &active == erd.page.upcast_ref::<gtk::Widget>());
        if is_erd_active {
            self.close_erd_tab();
            return;
        }
        let is_settings_active = self
            .settings_tab
            .borrow()
            .as_ref()
            .is_some_and(|s| &active == s.page.upcast_ref::<gtk::Widget>());
        if is_settings_active {
            self.close_settings_tab();
            return;
        }
        if let Ok(page) = active.downcast::<ScrolledWindow>() {
            self.request_close_page(&page);
        }
    }

    pub fn close_all_tabs(&self) {
        self.close_erd_tab();
        self.close_settings_tab();
        self.find_bar.close_bar();
        self.find_bar.set_target(None);
        let removed_tabs: Vec<EditorTab> = self.tabs.borrow_mut().drain(..).collect();
        for tab in removed_tabs {
            tab.completion_popup.hide();
            tab.diagnostics.cancel_debounce();
            self.tabs_strip.remove(&tab.tab_widget);
            self.pages_stack.remove(&tab.page);
        }
        if let Some(callback) = self.on_cursor_diagnostic.borrow().as_ref() {
            callback(None);
        }
        self.sync_visibility();
    }

    fn close_page(&self, page: &ScrolledWindow) {
        let was_active = self
            .pages_stack
            .visible_child()
            .is_some_and(|active| &active == page.upcast_ref::<gtk::Widget>());

        let removed_idx = {
            let mut tabs = self.tabs.borrow_mut();
            let idx = tabs.iter().position(|tab| &tab.page == page);
            if let Some(i) = idx {
                let removed = tabs.remove(i);
                removed.completion_popup.hide();
                removed.diagnostics.cancel_debounce();
                self.tabs_strip.remove(&removed.tab_widget);
            }
            idx
        };

        self.pages_stack.remove(page);

        if was_active {
            let next_page = removed_idx.and_then(|idx| {
                let tabs = self.tabs.borrow();
                if tabs.is_empty() {
                    None
                } else {
                    Some(tabs[idx.min(tabs.len() - 1)].page.clone())
                }
            });
            if let Some(next) = next_page {
                self.select_page(&next);
            } else {
                self.find_bar.close_bar();
                self.find_bar.set_target(None);
                if let Some(callback) = self.on_cursor_diagnostic.borrow().as_ref() {
                    callback(None);
                }
            }
        }

        self.sync_visibility();
        self.emit_session_dirty();
    }
}

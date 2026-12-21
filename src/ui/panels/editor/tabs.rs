use super::EditorPanel;
use super::session::compute_is_dirty;
use super::view_config::{
    apply_view_preferences, create_sql_buffer, create_sql_view, set_buffer_language,
};
use crate::ui::components::icon;
use crate::ui::components::sql_completion_popup::{self, CompletionPopupHandle};
use crate::ui::components::sql_diagnostics_controller::DiagnosticsController;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, GestureClick, Label, Orientation, PolicyType, ScrolledWindow, gdk,
};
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
    fn next_tab_number(&self) -> usize {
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

    pub(super) fn new_tab_with_title(&self, custom_title: Option<&str>) -> Buffer {
        let tab_number = self.next_tab_number();

        let buffer = create_sql_buffer(&self.editor_scheme.borrow());
        if self.is_mql.get() {
            set_buffer_language(&buffer, true);
        }
        let view = create_sql_view(&buffer);
        apply_view_preferences(&view, &self.preferences.borrow());
        let completion_popup =
            sql_completion_popup::attach(&view, &buffer, &self.schema, &self.dialect);
        let panel_for_active = self.clone();
        let diagnostics = DiagnosticsController::attach(
            &view,
            &buffer,
            self.dialect.clone(),
            self.on_validate_buffer.clone(),
            self.on_cursor_diagnostic.clone(),
            Rc::new(move |buf| panel_for_active.is_active_buffer(buf)),
        );

        // F12 triggers Go to Definition at the current cursor position.
        {
            let key_ctrl = gtk::EventControllerKey::new();
            key_ctrl.set_propagation_phase(gtk::PropagationPhase::Capture);
            let panel = self.clone();
            let buf = buffer.clone();
            let v = view.clone();
            key_ctrl.connect_key_pressed(move |_, key, _, mods| {
                let accel = panel.preferences.borrow().shortcut_for("go-to-definition");
                if crate::app::shortcuts::event_matches_accel(&accel, key, mods) {
                    let iter = buf.iter_at_mark(&buf.get_insert());
                    panel.go_to_definition_at_iter(&buf, &v, &iter);
                    return gtk::glib::Propagation::Stop;
                }
                gtk::glib::Propagation::Proceed
            });
            view.add_controller(key_ctrl);
        }

        // Ctrl+Click triggers Go to Definition at the clicked SQL token.
        {
            let click = GestureClick::builder().button(gdk::BUTTON_PRIMARY).build();
            click.set_propagation_phase(gtk::PropagationPhase::Capture);
            let panel = self.clone();
            let buf = buffer.clone();
            let v = view.clone();
            click.connect_pressed(move |gesture, n_press, x, y| {
                if n_press != 1 {
                    return;
                }
                let state = gesture.current_event_state();
                let ctrl_only = state.contains(gdk::ModifierType::CONTROL_MASK)
                    && !state.intersects(
                        gdk::ModifierType::ALT_MASK
                            | gdk::ModifierType::SHIFT_MASK
                            | gdk::ModifierType::SUPER_MASK,
                    );
                if !ctrl_only {
                    return;
                }
                let (bx, by) =
                    v.window_to_buffer_coords(gtk::TextWindowType::Widget, x as i32, y as i32);
                if let Some(iter) = v.iter_at_location(bx, by) {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                    panel.go_to_definition_at_iter(&buf, &v, &iter);
                }
            });
            view.add_controller(click);
        }

        let scrolled_window = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Automatic)
            .vscrollbar_policy(PolicyType::Automatic)
            .hexpand(true)
            .vexpand(true)
            .child(&view)
            .build();

        let title = custom_title
            .map(str::to_string)
            .unwrap_or_else(|| format!("Query {tab_number}"));

        let tab_widget = GtkBox::new(Orientation::Horizontal, 6);
        tab_widget.add_css_class("editor-tab");
        tab_widget.set_valign(Align::Center);

        let tab_label = Label::new(Some(&title));
        let dirty_dot = Label::new(Some("•"));
        dirty_dot.add_css_class("tab-dirty-dot");
        dirty_dot.set_visible(false);

        let close_button = Button::new();
        close_button.set_child(Some(&icon::sized_image("x", 12)));
        close_button.set_tooltip_text(Some("Close tab"));
        close_button.add_css_class("flat");
        close_button.add_css_class("tab-close-button");

        tab_widget.append(&tab_label);
        tab_widget.append(&dirty_dot);
        tab_widget.append(&close_button);

        {
            let click = GestureClick::builder().button(0).build();
            let panel = self.clone();
            let page_for_click = scrolled_window.clone();
            click.connect_pressed(move |gesture, _, _, _| {
                if gesture.current_button() == gdk::BUTTON_PRIMARY {
                    panel.select_page(&page_for_click);
                } else if gesture.current_button() == gdk::BUTTON_MIDDLE {
                    panel.request_close_page(&page_for_click);
                }
            });
            tab_widget.add_controller(click);
        }

        self.tabs_strip.append(&tab_widget);
        self.pages_stack.add_child(&scrolled_window);

        let saved_baseline = Rc::new(RefCell::new(String::new()));
        let tab = EditorTab {
            number: tab_number,
            title,
            tab_widget,
            tab_label,
            dirty_dot,
            saved_baseline,
            page: scrolled_window.clone(),
            buffer: buffer.clone(),
            view: view.clone(),
            completion_popup,
            diagnostics,
        };

        {
            let tab_for_change = tab.clone();
            let panel_for_change = self.clone();
            buffer.connect_changed(move |_| {
                tab_for_change.sync_dirty();
                panel_for_change.emit_session_dirty();
            });
        }
        {
            let panel_for_cursor = self.clone();
            buffer.connect_cursor_position_notify(move |_| {
                panel_for_cursor.emit_session_dirty();
            });
        }

        self.tabs.borrow_mut().push(tab);

        let panel = self.clone();
        let page_for_close = scrolled_window.clone();
        close_button.connect_clicked(move |_| {
            panel.request_close_page(&page_for_close);
        });

        self.sync_visibility();
        self.select_page(&scrolled_window);

        buffer
    }

    fn request_close_page(&self, page: &ScrolledWindow) {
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

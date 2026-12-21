use super::EditorPanel;
use super::tabs::EditorTab;
use super::view_config::{
    apply_view_preferences, create_sql_buffer, create_sql_view, set_buffer_language,
};
use crate::ui::components::icon;
use crate::ui::components::sql_completion_popup;
use crate::ui::components::sql_diagnostics_controller::DiagnosticsController;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, GestureClick, Label, Orientation, PolicyType, ScrolledWindow, gdk,
};
use sourceview5::Buffer;
use std::cell::RefCell;
use std::rc::Rc;

impl EditorPanel {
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
}

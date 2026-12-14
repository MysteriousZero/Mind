use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, Button, Label, Orientation, Separator, Switch, ToggleButton};
use std::cell::RefCell;
use std::rc::Rc;

type ShowCallback = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

#[derive(Clone)]
pub struct ViewMenuPanel {
    pub root: GtkBox,
    pub schema_switch: Switch,
    pub results_switch: Switch,
    pub toolbar_switch: Switch,
    pub zoom_out_btn: Button,
    pub zoom_reset_btn: Button,
    pub zoom_in_btn: Button,
    on_show: ShowCallback,
}

fn switch_row(title: &str) -> (GtkBox, Switch) {
    let row = GtkBox::new(Orientation::Horizontal, 8);
    row.set_margin_start(6);
    row.set_margin_end(4);
    row.set_margin_top(1);
    row.set_margin_bottom(1);

    let label = Label::new(Some(title));
    label.set_xalign(0.0);
    label.set_hexpand(true);
    label.set_valign(Align::Center);

    let switch = Switch::new();
    switch.add_css_class("view-switch");
    switch.set_valign(Align::Center);

    row.append(&label);
    row.append(&switch);
    (row, switch)
}

fn separator() -> Separator {
    let sep = Separator::new(Orientation::Horizontal);
    sep.set_margin_top(2);
    sep.set_margin_bottom(2);
    sep
}

impl ViewMenuPanel {
    pub fn build() -> Self {
        let root = GtkBox::new(Orientation::Vertical, 1);
        root.set_margin_top(1);
        root.set_margin_bottom(2);

        let (schema_row, schema_switch) = switch_row("Schema Browser");
        let (results_row, results_switch) = switch_row("Results Panel");
        let (toolbar_row, toolbar_switch) = switch_row("Editor Toolbar");

        root.append(&schema_row);
        root.append(&results_row);
        root.append(&toolbar_row);
        root.append(&separator());

        // Zoom row: Zoom [ - ] 100% [ + ]
        let zoom_row = GtkBox::new(Orientation::Horizontal, 6);
        zoom_row.set_margin_start(6);
        zoom_row.set_margin_end(4);
        zoom_row.set_margin_top(1);
        zoom_row.set_margin_bottom(1);

        let zoom_title = Label::new(Some("Zoom"));
        zoom_title.set_xalign(0.0);
        zoom_title.set_hexpand(true);
        zoom_title.set_valign(Align::Center);

        let zoom_controls = GtkBox::new(Orientation::Horizontal, 2);
        zoom_controls.set_valign(Align::Center);

        let zoom_out_btn = Button::with_label("-");
        zoom_out_btn.add_css_class("view-zoom-btn");
        zoom_out_btn.set_tooltip_text(Some("Zoom out"));

        let zoom_reset_btn = Button::with_label("100%");
        zoom_reset_btn.add_css_class("flat");
        zoom_reset_btn.add_css_class("view-zoom-value");
        zoom_reset_btn.set_tooltip_text(Some("Reset zoom to 100%"));

        let zoom_in_btn = Button::with_label("+");
        zoom_in_btn.add_css_class("view-zoom-btn");
        zoom_in_btn.set_tooltip_text(Some("Zoom in"));

        zoom_controls.append(&zoom_out_btn);
        zoom_controls.append(&zoom_reset_btn);
        zoom_controls.append(&zoom_in_btn);

        zoom_row.append(&zoom_title);
        zoom_row.append(&zoom_controls);
        root.append(&zoom_row);
        root.append(&separator());

        // Appearance: [ System ] [ Light ] [ Dark ]
        let appearance_box = GtkBox::new(Orientation::Vertical, 4);
        appearance_box.set_margin_start(6);
        appearance_box.set_margin_end(4);
        appearance_box.set_margin_top(2);
        appearance_box.set_margin_bottom(2);

        let appearance_label = Label::new(Some("Appearance"));
        appearance_label.set_xalign(0.0);
        appearance_label.add_css_class("dim-label");
        appearance_label.add_css_class("caption");

        let mode_row = GtkBox::new(Orientation::Horizontal, 0);
        mode_row.add_css_class("linked");
        mode_row.set_homogeneous(true);

        let system_btn = ToggleButton::with_label("System");
        system_btn.set_action_name(Some("win.theme-mode"));
        system_btn.set_action_target_value(Some(&"system".to_variant()));

        let light_btn = ToggleButton::with_label("Light");
        light_btn.set_action_name(Some("win.theme-mode"));
        light_btn.set_action_target_value(Some(&"light".to_variant()));

        let dark_btn = ToggleButton::with_label("Dark");
        dark_btn.set_action_name(Some("win.theme-mode"));
        dark_btn.set_action_target_value(Some(&"dark".to_variant()));

        system_btn.add_css_class("view-appearance-btn");
        light_btn.add_css_class("view-appearance-btn");
        dark_btn.add_css_class("view-appearance-btn");

        mode_row.append(&system_btn);
        mode_row.append(&light_btn);
        mode_row.append(&dark_btn);

        appearance_box.append(&appearance_label);
        appearance_box.append(&mode_row);
        root.append(&appearance_box);

        Self {
            root,
            schema_switch,
            results_switch,
            toolbar_switch,
            zoom_out_btn,
            zoom_reset_btn,
            zoom_in_btn,
            on_show: Rc::new(RefCell::new(None)),
        }
    }

    pub fn set_on_show(&self, handler: impl Fn() + 'static) {
        *self.on_show.borrow_mut() = Some(Rc::new(handler));
    }

    pub fn notify_show(&self) {
        if let Some(cb) = self.on_show.borrow().as_ref() {
            cb();
        }
    }
}

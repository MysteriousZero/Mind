use crate::app::shortcuts::format_accel_display;
use crate::ui::components::icon;
use crate::ui::components::view_menu::ViewMenuPanel;
use gtk::gio;
use gtk::prelude::*;
use gtk::{
    Align, Application, Box as GtkBox, Button, Label, Orientation, Popover, Separator, Stack,
    StackTransitionType,
};
use std::cell::RefCell;
use std::rc::Rc;

type ShortcutLabels = Rc<RefCell<Vec<(String, Label)>>>;

pub fn build_popover(
    model: &gio::MenuModel,
    app: Option<&Application>,
    view_panel: Option<&ViewMenuPanel>,
) -> Popover {
    let popover = Popover::new();
    popover.add_css_class("app-menu-popover");
    popover.set_has_arrow(true);

    let stack = Stack::new();
    stack.set_transition_type(StackTransitionType::SlideLeftRight);
    stack.set_transition_duration(150);
    stack.set_vhomogeneous(false);
    stack.set_hhomogeneous(true);

    let shortcut_labels: ShortcutLabels = Rc::new(RefCell::new(Vec::new()));
    let mut next_page_id = 0usize;

    build_menu_page(
        model,
        None,
        None,
        "main",
        &stack,
        &popover,
        &shortcut_labels,
        view_panel,
        &mut next_page_id,
    );
    stack.set_visible_child_name("main");

    popover.set_child(Some(&stack));

    // Reset to root menu page and sync latest shortcut hints whenever opened.
    {
        let stack_show = stack.clone();
        let app_weak = app.map(|a| a.downgrade());
        let labels = shortcut_labels.clone();
        let view_panel_show = view_panel.cloned();
        popover.connect_show(move |_| {
            stack_show.set_visible_child_name("main");
            if let Some(panel) = &view_panel_show {
                panel.notify_show();
            }
            if let Some(app_ref) = app_weak.as_ref().and_then(|w| w.upgrade()) {
                for (action, lbl) in labels.borrow().iter() {
                    let accels = app_ref.accels_for_action(action);
                    let text = accels
                        .first()
                        .map(|a| format_accel_display(a.as_str()))
                        .filter(|s| s != "Unassigned")
                        .unwrap_or_default();
                    lbl.set_text(&text);
                    lbl.set_visible(!text.is_empty());
                }
            }
        });
    }

    popover
}

#[allow(clippy::too_many_arguments)]
fn build_menu_page(
    model: &gio::MenuModel,
    parent_page: Option<&str>,
    title: Option<&str>,
    page_name: &str,
    stack: &Stack,
    popover: &Popover,
    shortcut_labels: &ShortcutLabels,
    view_panel: Option<&ViewMenuPanel>,
    next_page_id: &mut usize,
) {
    let page_box = GtkBox::new(Orientation::Vertical, 2);
    page_box.set_width_request(260);
    page_box.set_margin_top(4);
    page_box.set_margin_bottom(4);
    page_box.set_margin_start(4);
    page_box.set_margin_end(4);

    if let (Some(parent), Some(heading)) = (parent_page, title) {
        let back_btn = Button::new();
        back_btn.add_css_class("flat");
        back_btn.add_css_class("app-menu-row");

        let row = GtkBox::new(Orientation::Horizontal, 8);
        row.set_valign(Align::Center);
        row.append(&icon::sized_image("chevron-left", 14));
        let lbl = Label::new(Some(heading));
        lbl.set_xalign(0.0);
        lbl.set_hexpand(true);
        lbl.add_css_class("heading");
        row.append(&lbl);
        back_btn.set_child(Some(&row));

        let stack_back = stack.clone();
        let parent_name = parent.to_string();
        back_btn.connect_clicked(move |_| {
            stack_back.set_visible_child_name(&parent_name);
        });

        page_box.append(&back_btn);
        let sep = Separator::new(Orientation::Horizontal);
        sep.set_margin_top(2);
        sep.set_margin_bottom(2);
        page_box.append(&sep);
    }

    if title == Some("View")
        && let Some(panel) = view_panel
    {
        page_box.append(&panel.root);
    } else {
        append_model_items(
            model,
            &page_box,
            page_name,
            stack,
            popover,
            shortcut_labels,
            view_panel,
            next_page_id,
        );
    }

    stack.add_named(&page_box, Some(page_name));
}

#[allow(clippy::too_many_arguments)]
fn append_model_items(
    model: &gio::MenuModel,
    container: &GtkBox,
    current_page: &str,
    stack: &Stack,
    popover: &Popover,
    shortcut_labels: &ShortcutLabels,
    view_panel: Option<&ViewMenuPanel>,
    next_page_id: &mut usize,
) {
    let count = model.n_items();
    let mut need_separator = false;
    let mut has_items = false;

    for idx in 0..count {
        if let Some(section) = model.item_link(idx, gio::MENU_LINK_SECTION) {
            if has_items {
                let sep = Separator::new(Orientation::Horizontal);
                sep.set_margin_top(3);
                sep.set_margin_bottom(3);
                container.append(&sep);
            }
            let before = container.last_child();
            append_model_items(
                &section,
                container,
                current_page,
                stack,
                popover,
                shortcut_labels,
                view_panel,
                next_page_id,
            );
            if container.last_child() != before {
                has_items = true;
                need_separator = true;
            }
            continue;
        }

        if need_separator && has_items {
            let sep = Separator::new(Orientation::Horizontal);
            sep.set_margin_top(3);
            sep.set_margin_bottom(3);
            container.append(&sep);
            need_separator = false;
        }

        let label = model
            .item_attribute_value(idx, gio::MENU_ATTRIBUTE_LABEL, None)
            .and_then(|v| v.str().map(str::to_string))
            .unwrap_or_default();
        let icon_name = model
            .item_attribute_value(idx, "mind-icon", None)
            .and_then(|v| v.str().map(str::to_string));

        if let Some(submenu) = model.item_link(idx, gio::MENU_LINK_SUBMENU) {
            *next_page_id += 1;
            let child_page = format!("sub_{next_page_id}");
            build_menu_page(
                &submenu,
                Some(current_page),
                Some(&label),
                &child_page,
                stack,
                popover,
                shortcut_labels,
                view_panel,
                next_page_id,
            );

            let btn = Button::new();
            btn.add_css_class("flat");
            btn.add_css_class("app-menu-row");

            let row = GtkBox::new(Orientation::Horizontal, 8);
            row.set_valign(Align::Center);
            append_row_icon(&row, icon_name.as_deref());

            let text_lbl = Label::new(Some(&label));
            text_lbl.set_xalign(0.0);
            text_lbl.set_hexpand(true);
            row.append(&text_lbl);

            let arrow = icon::sized_image("chevron-right", 14);
            arrow.add_css_class("dim-label");
            row.append(&arrow);

            btn.set_child(Some(&row));

            let stack_sub = stack.clone();
            btn.connect_clicked(move |_| {
                stack_sub.set_visible_child_name(&child_page);
            });
            container.append(&btn);
            has_items = true;
            continue;
        }

        if let Some(action) = model
            .item_attribute_value(idx, gio::MENU_ATTRIBUTE_ACTION, None)
            .and_then(|v| v.str().map(str::to_string))
        {
            let btn = Button::new();
            btn.add_css_class("flat");
            btn.add_css_class("app-menu-row");
            btn.set_action_name(Some(&action));

            let row = GtkBox::new(Orientation::Horizontal, 8);
            row.set_valign(Align::Center);
            append_row_icon(&row, icon_name.as_deref());

            let text_lbl = Label::new(Some(&label));
            text_lbl.set_xalign(0.0);
            text_lbl.set_hexpand(true);
            row.append(&text_lbl);

            let accel_lbl = Label::new(None);
            accel_lbl.add_css_class("dim-label");
            accel_lbl.add_css_class("caption");
            accel_lbl.set_visible(false);
            row.append(&accel_lbl);
            shortcut_labels.borrow_mut().push((action, accel_lbl));

            btn.set_child(Some(&row));

            let pop = popover.clone();
            btn.connect_clicked(move |_| {
                pop.popdown();
            });
            container.append(&btn);
            has_items = true;
        }
    }
}

fn append_row_icon(row: &GtkBox, icon_name: Option<&str>) {
    if let Some(name) = icon_name {
        let img = icon::sized_image(name, 15);
        img.set_valign(Align::Center);
        row.append(&img);
    } else {
        let spacer = GtkBox::new(Orientation::Horizontal, 0);
        spacer.set_width_request(15);
        row.append(&spacer);
    }
}

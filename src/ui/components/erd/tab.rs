use crate::db::schema::SchemaSnapshot;
use crate::ui::components::erd::ErdCanvas;
use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{Align, Box as GtkBox, Button, GestureClick, Label, Orientation, gdk};

#[derive(Clone)]
pub struct ErdWorkspaceTab {
    pub tab_widget: GtkBox,
    pub page: GtkBox,
    pub canvas: ErdCanvas,
}

impl ErdWorkspaceTab {
    pub fn build(
        schema: Option<&SchemaSnapshot>,
        on_select_tab: impl Fn() + 'static,
        on_close_tab: impl Fn() + 'static,
        on_select_table: impl Fn(Option<&str>) + 'static,
        on_open_table: impl Fn(&str) + 'static,
    ) -> Self {
        let canvas = ErdCanvas::build();
        canvas.set_schema(schema);
        canvas.set_on_select_table(on_select_table);
        canvas.set_on_open_table(on_open_table);

        let page = GtkBox::new(Orientation::Vertical, 0);
        page.set_hexpand(true);
        page.set_vexpand(true);
        page.append(&canvas.root);

        let tab_widget = GtkBox::new(Orientation::Horizontal, 6);
        tab_widget.add_css_class("editor-tab");
        tab_widget.set_valign(Align::Center);

        let tab_icon = icon::sized_image("git-fork", 13);
        tab_icon.set_valign(Align::Center);

        let tab_label = Label::new(Some("Schema Diagram"));

        let close_button = Button::new();
        close_button.set_child(Some(&icon::sized_image("x", 12)));
        close_button.set_tooltip_text(Some("Close diagram"));
        close_button.add_css_class("flat");
        close_button.add_css_class("tab-close-button");

        tab_widget.append(&tab_icon);
        tab_widget.append(&tab_label);
        tab_widget.append(&close_button);

        {
            let click = GestureClick::builder().button(0).build();
            let on_select = std::rc::Rc::new(on_select_tab);
            let on_close_mid = std::rc::Rc::new(on_close_tab);
            let on_close_btn = on_close_mid.clone();

            click.connect_pressed(move |gesture, _, _, _| {
                if gesture.current_button() == gdk::BUTTON_PRIMARY {
                    on_select();
                } else if gesture.current_button() == gdk::BUTTON_MIDDLE {
                    on_close_mid();
                }
            });
            tab_widget.add_controller(click);

            close_button.connect_clicked(move |_| {
                on_close_btn();
            });
        }

        Self {
            tab_widget,
            page,
            canvas,
        }
    }
}

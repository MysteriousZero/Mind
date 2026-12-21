use crate::ui::components::view_menu::ViewMenuPanel;
use crate::ui::components::{app_menu, icon};
use gtk::gio;
use gtk::prelude::*;
use gtk::{Application, Box, Button, HeaderBar, Label, MenuButton, Orientation};

pub struct HeaderBarWidgets {
    pub header: HeaderBar,
    pub schema_button: Button,
    pub results_button: Button,
    pub theme_button: Button,
    pub view_menu: Option<ViewMenuPanel>,
}

pub fn set_button_tooltip_and_label(button: &Button, text: &str) {
    button.set_tooltip_text(Some(text));
    button.update_property(&[gtk::accessible::Property::Label(text)]);
}

fn icon_button(icon_name: &str, tooltip: &str) -> Button {
    let button = Button::new();

    button.set_child(Some(&icon::image(icon_name)));
    set_button_tooltip_and_label(&button, tooltip);
    button.add_css_class("flat");

    button
}

fn theme_button() -> Button {
    icon_button("sun", "Switch to dark mode")
}

pub fn build(
    menu_model: Option<&gio::MenuModel>,
    application: Option<&Application>,
) -> HeaderBarWidgets {
    let header = HeaderBar::new();

    header.set_show_title_buttons(true);
    header.set_decoration_layout(Some(":minimize,maximize,close"));
    header.add_css_class("flat");

    let menu_button = MenuButton::new();
    menu_button.set_child(Some(&icon::image("menu")));
    menu_button.set_tooltip_text(Some("Application menu"));
    menu_button.update_property(&[gtk::accessible::Property::Label("Application menu")]);
    menu_button.add_css_class("flat");
    let view_menu = if let Some(model) = menu_model {
        let panel = ViewMenuPanel::build();
        let popover = app_menu::build_popover(model, application, Some(&panel));
        menu_button.set_popover(Some(&popover));
        Some(panel)
    } else {
        None
    };

    header.pack_start(&menu_button);

    let title_box = Box::new(Orientation::Horizontal, 8);

    let logo = icon::sized_image("mind-logo", 26);
    let title = Label::new(Some("Mind"));

    title_box.append(&logo);
    title_box.append(&title);

    header.set_title_widget(Some(&title_box));

    let schema_button = icon_button("panel-left", "Show Schema Browser");
    let results_button = icon_button("panel-bottom", "Show Results Panel");
    let theme_button = theme_button();

    header.pack_end(&theme_button);
    header.pack_end(&results_button);
    header.pack_end(&schema_button);

    HeaderBarWidgets {
        header,
        schema_button,
        results_button,
        theme_button,
        view_menu,
    }
}

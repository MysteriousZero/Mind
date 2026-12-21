use crate::app::shortcuts::{SHORTCUT_SPECS, ShortcutCategory, format_accel_display};
use crate::app::state::AppState;
use crate::ui::components::icon;
use gtk::gio;
use gtk::prelude::*;
use gtk::{
    AboutDialog, Align, ApplicationWindow, Box as GtkBox, Button, Label, Orientation, PolicyType,
    ScrolledWindow, Window,
};

fn show_shortcuts_panel(parent: &ApplicationWindow, state: &AppState) {
    let dialog = Window::builder()
        .title("Keyboard Shortcuts")
        .transient_for(parent)
        .modal(true)
        .default_width(620)
        .default_height(560)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 12);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);
    outer.set_margin_start(16);
    outer.set_margin_end(16);

    let header = Label::new(Some(
        "All Mind keyboard shortcuts and what they do. You can reassign or clear any shortcut in Settings.",
    ));
    header.set_xalign(0.0);
    header.set_wrap(true);
    header.add_css_class("dim-label");
    outer.append(&header);

    let list_box = GtkBox::new(Orientation::Vertical, 14);
    let prefs = state.preferences.borrow();

    for category in ShortcutCategory::ALL {
        let card = GtkBox::new(Orientation::Vertical, 8);
        card.add_css_class("settings-card");

        let cat_icon = match category {
            ShortcutCategory::FileAndConnections => "folder",
            ShortcutCategory::QueryAndEditor => "code-2",
            ShortcutCategory::ViewAndTools => "settings",
        };
        let heading_row = GtkBox::new(Orientation::Horizontal, 8);
        heading_row.set_valign(Align::Center);
        let heading = Label::new(Some(category.label()));
        heading.set_xalign(0.0);
        heading.add_css_class("heading");
        heading_row.append(&icon::sized_image(cat_icon, 16));
        heading_row.append(&heading);
        card.append(&heading_row);

        for spec in SHORTCUT_SPECS.iter().filter(|s| s.category == category) {
            let row = GtkBox::new(Orientation::Horizontal, 12);
            row.set_valign(Align::Center);

            let text_col = GtkBox::new(Orientation::Vertical, 2);
            text_col.set_hexpand(true);

            let title = Label::new(Some(spec.title));
            title.set_xalign(0.0);
            let desc = Label::new(Some(spec.description));
            desc.set_xalign(0.0);
            desc.add_css_class("dim-label");
            desc.add_css_class("caption");
            desc.set_wrap(true);

            text_col.append(&title);
            text_col.append(&desc);

            let accel = prefs.shortcut_for(spec.id);
            let keycap = Label::new(Some(&format_accel_display(&accel)));
            keycap.add_css_class("shortcut-keycap");
            keycap.set_valign(Align::Center);
            if accel.trim().is_empty() {
                keycap.add_css_class("dim-label");
            }

            row.append(&text_col);
            row.append(&keycap);
            card.append(&row);
        }

        list_box.append(&card);
    }
    drop(prefs);

    let scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .vscrollbar_policy(PolicyType::Automatic)
        .vexpand(true)
        .child(&list_box)
        .build();
    outer.append(&scroll);

    let footer = GtkBox::new(Orientation::Horizontal, 8);
    footer.set_halign(Align::End);
    let customize_btn = Button::new();
    let cust_row = GtkBox::new(Orientation::Horizontal, 6);
    cust_row.set_valign(Align::Center);
    cust_row.append(&icon::sized_image("keyboard", 14));
    cust_row.append(&Label::new(Some("Customize Shortcuts")));
    customize_btn.set_child(Some(&cust_row));
    let close_btn = Button::with_label("Close");
    close_btn.add_css_class("suggested-action");
    footer.append(&customize_btn);
    footer.append(&close_btn);
    outer.append(&footer);

    dialog.set_child(Some(&outer));

    let dialog_customize = dialog.clone();
    let win_for_customize = parent.clone();
    customize_btn.connect_clicked(move |_| {
        dialog_customize.close();
        gtk::prelude::ActionGroupExt::activate_action(
            &win_for_customize,
            "preferences-shortcuts",
            None,
        );
    });

    let dialog_close = dialog.clone();
    close_btn.connect_clicked(move |_| {
        dialog_close.close();
    });

    dialog.present();
}

pub fn install(window: &ApplicationWindow, state: &AppState) {
    {
        let shortcuts_action = gio::SimpleAction::new("shortcuts", None);
        let parent = window.clone();
        let state_ref = state.clone();
        shortcuts_action.connect_activate(move |_, _| {
            show_shortcuts_panel(&parent, &state_ref);
        });
        window.add_action(&shortcuts_action);
    }

    let about_action = gio::SimpleAction::new("about", None);
    let parent = window.clone();

    about_action.connect_activate(move |_, _| {
        let dialog = AboutDialog::builder()
            .transient_for(&parent)
            .modal(true)
            .program_name("Mind")
            .version(env!("CARGO_PKG_VERSION"))
            .comments(env!("CARGO_PKG_DESCRIPTION"))
            .logo_icon_name(crate::app::APP_ID)
            .license_type(gtk::License::MitX11)
            .website(env!("CARGO_PKG_REPOSITORY"))
            .website_label("GitHub Repository")
            .authors(["SamsterZero"])
            .build();

        dialog.present();
    });

    window.add_action(&about_action);
}

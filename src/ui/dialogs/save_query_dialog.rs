use gtk::prelude::*;
use gtk::{Align, ApplicationWindow, Box as GtkBox, Button, Entry, Label, Orientation, Window};
use std::cell::RefCell;
use std::rc::Rc;

pub fn show_save_query_dialog(
    parent: &ApplicationWindow,
    default_name: &str,
    on_save: impl FnOnce(String) -> Result<(), String> + 'static,
    on_error: impl Fn(&str) + 'static,
) {
    let dialog = Window::builder()
        .title("Save Query")
        .transient_for(parent)
        .modal(true)
        .resizable(false)
        .default_width(360)
        .build();

    let content = GtkBox::new(Orientation::Vertical, 10);
    content.set_margin_start(16);
    content.set_margin_end(16);
    content.set_margin_top(16);
    content.set_margin_bottom(16);

    let prompt = Label::new(Some("Query name:"));
    prompt.set_xalign(0.0);

    let entry = Entry::new();
    entry.set_text(default_name);
    entry.select_region(0, -1);

    let buttons = GtkBox::new(Orientation::Horizontal, 8);
    buttons.set_halign(Align::End);
    buttons.set_margin_top(4);

    let cancel_button = Button::with_label("Cancel");
    let save_button = Button::with_label("Save");
    save_button.add_css_class("suggested-action");

    buttons.append(&cancel_button);
    buttons.append(&save_button);

    content.append(&prompt);
    content.append(&entry);
    content.append(&buttons);

    dialog.set_child(Some(&content));

    let dialog_for_cancel = dialog.clone();
    cancel_button.connect_clicked(move |_| {
        dialog_for_cancel.close();
    });

    let on_save = Rc::new(RefCell::new(Some(on_save)));
    let perform_save: Rc<dyn Fn()> = {
        let dialog = dialog.clone();
        let entry = entry.clone();
        let on_save = on_save.clone();
        Rc::new(move || {
            let name = entry.text().trim().to_string();
            if name.is_empty() {
                on_error("Enter a name to save the query");
                return;
            }
            if let Some(cb) = on_save.borrow_mut().take()
                && let Err(msg) = cb(name)
            {
                on_error(&msg);
            }
            dialog.close();
        })
    };

    {
        let perform_save = perform_save.clone();
        save_button.connect_clicked(move |_| {
            perform_save();
        });
    }

    entry.connect_activate(move |_| {
        perform_save();
    });

    dialog.present();
    entry.grab_focus();
}

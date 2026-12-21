mod form;
mod form_ops;
mod keyring;
mod layout;

pub(crate) use form::MongoForm;

use crate::db::backend::ConnectionConfig;
use crate::db::registry::DriverRegistry;
use crate::ui::dialogs::postgres_dialog::{PostgresDialogResult, spawn_connect_task};
use gtk::prelude::*;
use gtk::{ApplicationWindow, Box as GtkBox, Button, Label, Orientation, Window};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

pub fn show_mongo_connection_dialog(
    parent: &ApplicationWindow,
    initial_name: Option<&str>,
    initial: Option<ConnectionConfig>,
    initial_error: Option<&str>,
    registry: Arc<DriverRegistry>,
    on_save_profile: impl FnOnce(Option<&str>, ConnectionConfig) + 'static,
    on_connected: impl FnOnce(PostgresDialogResult, bool) + 'static,
) {
    let dialog_title = if initial.is_some() {
        "MongoDB Connection Profile"
    } else {
        "Connect to MongoDB"
    };
    let dialog = Window::builder()
        .title(dialog_title)
        .transient_for(parent)
        .modal(true)
        .default_width(510)
        .resizable(false)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 12);
    outer.set_margin_start(18);
    outer.set_margin_end(18);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);

    let feedback_label = Label::new(None);
    feedback_label.set_xalign(0.0);
    feedback_label.set_wrap(true);
    if let Some(err) = initial_error {
        feedback_label.add_css_class("error-label");
        feedback_label.set_text(err);
        feedback_label.set_visible(true);
    } else {
        feedback_label.set_visible(false);
    }

    let show_feedback = {
        let feedback_label = feedback_label.clone();
        Rc::new(move |text: &str, is_error: bool| {
            if is_error {
                feedback_label.remove_css_class("plan-badge-ok");
                feedback_label.add_css_class("error-label");
            } else {
                feedback_label.remove_css_class("error-label");
                feedback_label.add_css_class("plan-badge-ok");
            }
            feedback_label.set_text(text);
            feedback_label.set_visible(true);
        })
    };

    let form = MongoForm::build(&dialog, initial_name, initial.as_ref(), false, {
        let show = show_feedback.clone();
        move |msg, is_err| show(msg, is_err)
    });
    outer.append(&form.widget);
    outer.append(&feedback_label);

    let footer = GtkBox::new(Orientation::Horizontal, 8);
    let test_btn = Button::with_label("Test Connection");
    let spacer = GtkBox::new(Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    let cancel_btn = Button::with_label("Cancel");
    let save_btn = Button::with_label("Save Profile");
    let connect_btn = Button::with_label("Connect");
    connect_btn.add_css_class("suggested-action");

    footer.append(&test_btn);
    footer.append(&spacer);
    footer.append(&cancel_btn);
    footer.append(&save_btn);
    footer.append(&connect_btn);
    outer.append(&footer);

    dialog.set_child(Some(&outer));

    let set_busy = {
        let form = form.clone();
        let test_btn = test_btn.clone();
        let cancel_btn = cancel_btn.clone();
        let save_btn = save_btn.clone();
        let connect_btn = connect_btn.clone();

        Rc::new(move |busy: bool, connect_label: &str, test_label: &str| {
            let sensitive = !busy;
            form.set_sensitive(sensitive);
            test_btn.set_sensitive(sensitive);
            cancel_btn.set_sensitive(sensitive);
            save_btn.set_sensitive(sensitive);
            connect_btn.set_sensitive(sensitive);
            connect_btn.set_label(connect_label);
            test_btn.set_label(test_label);
        })
    };

    let on_save_cb = Rc::new(RefCell::new(Some(on_save_profile)));
    {
        let dialog_save = dialog.clone();
        let form = form.clone();
        let show_feedback = show_feedback.clone();
        let on_save_cb = on_save_cb.clone();

        save_btn.connect_clicked(move |_| match form.read_inputs() {
            Ok((custom_name, config)) => {
                if let Err(err) = form.sync_keyring(
                    custom_name.as_deref(),
                    &config,
                    form.save_connection_checked(),
                ) {
                    show_feedback(&err, true);
                    return;
                }
                dialog_save.close();
                if let Some(cb) = on_save_cb.borrow_mut().take() {
                    cb(custom_name.as_deref(), config.clone());
                }
                let _ = form.cleanup_replaced_secret(&config);
            }
            Err(err) => show_feedback(&err, true),
        });
    }

    {
        let dialog_test = dialog.clone();
        let form = form.clone();
        let set_busy = set_busy.clone();
        let show_feedback = show_feedback.clone();
        let feedback_label = feedback_label.clone();
        let registry = registry.clone();

        test_btn.connect_clicked(move |_| {
            let (_, config) = match form.read_inputs() {
                Ok(parsed) => parsed,
                Err(err) => {
                    show_feedback(&err, true);
                    return;
                }
            };

            feedback_label.set_visible(false);
            set_busy(true, "Connect", "Testing…");

            let set_busy_done = set_busy.clone();
            let show_feedback_done = show_feedback.clone();
            spawn_connect_task(&dialog_test, registry.clone(), config, move |outcome| {
                set_busy_done(false, "Connect", "Test Connection");
                match outcome {
                    Ok(_) => show_feedback_done("Connection succeeded!", false),
                    Err(error) => show_feedback_done(&error.to_string(), true),
                }
            });
        });
    }

    let on_connected_cb = Rc::new(RefCell::new(Some(on_connected)));
    let attempt_connect = {
        let dialog = dialog.clone();
        let form = form.clone();
        let set_busy = set_busy.clone();
        let show_feedback = show_feedback.clone();
        let feedback_label = feedback_label.clone();
        let on_connected_cb = on_connected_cb.clone();
        let registry = registry.clone();

        Rc::new(move || {
            let (custom_name, config) = match form.read_inputs() {
                Ok(parsed) => parsed,
                Err(err) => {
                    show_feedback(&err, true);
                    return;
                }
            };

            feedback_label.set_visible(false);
            set_busy(true, "Connecting…", "Test Connection");

            let dialog_done = dialog.clone();
            let form_done = form.clone();
            let set_busy_done = set_busy.clone();
            let show_feedback_done = show_feedback.clone();
            let on_connected_done = on_connected_cb.clone();
            let cfg_done = config.clone();
            let remember_active = form.save_connection_checked();

            spawn_connect_task(&dialog, registry.clone(), config, move |res| match res {
                Ok(backend) => {
                    if let Err(err) =
                        form_done.sync_keyring(custom_name.as_deref(), &cfg_done, remember_active)
                    {
                        set_busy_done(false, "Connect", "Test Connection");
                        show_feedback_done(
                            &format!("Connected, but failed to update OS keyring: {err}"),
                            true,
                        );
                        return;
                    }
                    dialog_done.close();
                    if let Some(cb) = on_connected_done.borrow_mut().take() {
                        cb(
                            PostgresDialogResult {
                                custom_name,
                                config: cfg_done,
                                backend,
                            },
                            remember_active,
                        );
                    }
                }
                Err(error) => {
                    set_busy_done(false, "Connect", "Test Connection");
                    show_feedback_done(&error.to_string(), true);
                }
            });
        })
    };

    form.connect_activate({
        let submit = attempt_connect.clone();
        move || submit()
    });
    {
        let submit = attempt_connect.clone();
        connect_btn.connect_clicked(move |_| submit());
    }
    {
        let dialog_cancel = dialog.clone();
        cancel_btn.connect_clicked(move |_| dialog_cancel.close());
    }

    let key_ctrl = gtk::EventControllerKey::new();
    {
        let dialog_esc = dialog.clone();
        key_ctrl.connect_key_pressed(move |_, key, _, _| {
            if key == gtk::gdk::Key::Escape {
                dialog_esc.close();
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
    }
    dialog.add_controller(key_ctrl);

    dialog.present();
    if initial.is_some() && form.password_entry.text().is_empty() {
        form.grab_default_focus(true);
    } else if initial.is_some() {
        connect_btn.grab_focus();
    } else {
        form.grab_default_focus(false);
    }
}

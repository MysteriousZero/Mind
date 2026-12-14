use crate::app::preferences::AppPreferences;
use crate::app::shortcuts::{
    SHORTCUT_SPECS, ShortcutCategory, ShortcutSpec, accel_from_key_event, find_duplicate_shortcut,
    format_accel_display,
};
use crate::ui::components::icon;
use gtk::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, EventControllerKey, Label, Orientation, PropagationPhase,
    SearchEntry, Window, gdk, glib,
};
use std::cell::RefCell;
use std::rc::Rc;

type PrefsUpdateFn = Rc<dyn Fn(Box<dyn FnOnce(&mut AppPreferences)>)>;
type ShortcutRowUpdaters = Rc<RefCell<Vec<(ShortcutSpec, GtkBox, Button, Button)>>>;

pub struct ShortcutsSettingsSection {
    pub root: GtkBox,
    sync_fn: Rc<dyn Fn(&AppPreferences)>,
}

impl ShortcutsSettingsSection {
    pub fn sync(&self, prefs: &AppPreferences) {
        (self.sync_fn)(prefs);
    }

    pub fn build(prefs_state: Rc<RefCell<AppPreferences>>, on_update: PrefsUpdateFn) -> Self {
        let root = GtkBox::new(Orientation::Vertical, 12);

        let search = SearchEntry::new();
        search.set_placeholder_text(Some("Filter shortcuts by action, description, or key…"));
        root.append(&search);

        let feedback_label = Label::new(None);
        feedback_label.set_xalign(0.0);
        feedback_label.set_wrap(true);
        feedback_label.add_css_class("error");
        feedback_label.set_visible(false);
        root.append(&feedback_label);

        let row_updaters: ShortcutRowUpdaters = Rc::new(RefCell::new(Vec::new()));

        for category in ShortcutCategory::ALL {
            let card = GtkBox::new(Orientation::Vertical, 10);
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
                let row = GtkBox::new(Orientation::Horizontal, 10);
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

                let key_btn = Button::with_label(&format_accel_display(
                    &prefs_state.borrow().shortcut_for(spec.id),
                ));
                key_btn.set_valign(Align::Center);
                key_btn.set_tooltip_text(Some("Click to reassign shortcut"));

                let clear_btn = Button::new();
                clear_btn.set_child(Some(&icon::sized_image("x", 13)));
                clear_btn.add_css_class("flat");
                clear_btn.set_valign(Align::Center);
                clear_btn.set_tooltip_text(Some("Clear shortcut"));

                let reset_row_btn = Button::new();
                reset_row_btn.set_child(Some(&icon::sized_image("rotate-ccw", 13)));
                reset_row_btn.add_css_class("flat");
                reset_row_btn.set_valign(Align::Center);
                reset_row_btn.set_tooltip_text(Some("Reset to default shortcut"));

                row.append(&text_col);
                row.append(&key_btn);
                row.append(&clear_btn);
                row.append(&reset_row_btn);
                card.append(&row);

                // Click key button -> open modal capture window (prevents Ctrl+Q/W/S from firing app actions).
                {
                    let spec = *spec;
                    let prefs_state = prefs_state.clone();
                    let on_update = on_update.clone();
                    let feedback = feedback_label.clone();
                    let key_btn_for_click = key_btn.clone();
                    let clear_btn_for_click = clear_btn.clone();
                    key_btn.connect_clicked(move |btn| {
                        let parent = btn.root().and_downcast::<Window>();
                        show_capture_dialog(
                            parent.as_ref(),
                            spec,
                            &prefs_state,
                            &on_update,
                            &feedback,
                            &key_btn_for_click,
                            &clear_btn_for_click,
                        );
                    });
                }

                // Clear shortcut
                {
                    let spec = *spec;
                    let on_update = on_update.clone();
                    let feedback = feedback_label.clone();
                    let key_btn_ref = key_btn.clone();
                    let clear_btn_ref = clear_btn.clone();
                    clear_btn.connect_clicked(move |_| {
                        feedback.set_visible(false);
                        let id = spec.id.to_string();
                        on_update(Box::new(move |p| {
                            p.shortcuts.insert(id, String::new());
                        }));
                        key_btn_ref.set_label("Unassigned");
                        clear_btn_ref.set_sensitive(false);
                    });
                }

                // Reset single shortcut to default
                {
                    let spec = *spec;
                    let prefs_state = prefs_state.clone();
                    let on_update = on_update.clone();
                    let feedback = feedback_label.clone();
                    let key_btn_ref = key_btn.clone();
                    let clear_btn_ref = clear_btn.clone();
                    reset_row_btn.connect_clicked(move |_| {
                        let def = spec.default_accel;
                        if !def.is_empty()
                            && let Some(conflict) = find_duplicate_shortcut(
                                &prefs_state.borrow().shortcuts,
                                spec.id,
                                def,
                            )
                        {
                            feedback.set_text(&format!(
                                "Cannot reset \"{}\": default {} is currently used by \"{}\".",
                                spec.title,
                                format_accel_display(def),
                                conflict.title
                            ));
                            feedback.set_visible(true);
                            return;
                        }
                        feedback.set_visible(false);
                        let id = spec.id.to_string();
                        let val = def.to_string();
                        on_update(Box::new(move |p| {
                            p.shortcuts.insert(id, val);
                        }));
                        key_btn_ref.set_label(&format_accel_display(def));
                        clear_btn_ref.set_sensitive(!def.is_empty());
                    });
                }

                row_updaters
                    .borrow_mut()
                    .push((*spec, row, key_btn, clear_btn));
            }

            root.append(&card);
        }

        // Filter shortcut rows dynamically as user types.
        {
            let row_updaters = row_updaters.clone();
            let prefs_state = prefs_state.clone();
            search.connect_search_changed(move |entry| {
                let query = entry.text().trim().to_ascii_lowercase();
                let prefs = prefs_state.borrow();
                for (spec, row, _, _) in row_updaters.borrow().iter() {
                    if query.is_empty() {
                        row.set_visible(true);
                        continue;
                    }
                    let key_disp =
                        format_accel_display(&prefs.shortcut_for(spec.id)).to_ascii_lowercase();
                    let matches = spec.title.to_ascii_lowercase().contains(&query)
                        || spec.description.to_ascii_lowercase().contains(&query)
                        || key_disp.contains(&query);
                    row.set_visible(matches);
                }
            });
        }

        let sync_fn: Rc<dyn Fn(&AppPreferences)> = {
            let row_updaters = row_updaters.clone();
            let feedback = feedback_label.clone();
            Rc::new(move |prefs: &AppPreferences| {
                feedback.set_visible(false);
                for (spec, _, key_btn, clear_btn) in row_updaters.borrow().iter() {
                    let accel = prefs.shortcut_for(spec.id);
                    key_btn.set_label(&format_accel_display(&accel));
                    clear_btn.set_sensitive(!accel.trim().is_empty());
                }
            })
        };

        Self { root, sync_fn }
    }
}

fn show_capture_dialog(
    parent: Option<&Window>,
    spec: ShortcutSpec,
    prefs_state: &Rc<RefCell<AppPreferences>>,
    on_update: &PrefsUpdateFn,
    parent_feedback: &Label,
    key_btn: &Button,
    clear_btn: &Button,
) {
    let dialog_builder = Window::builder()
        .title("Reassign Shortcut")
        .modal(true)
        .resizable(false)
        .default_width(400);
    let dialog = match parent {
        Some(p) => dialog_builder.transient_for(p).build(),
        None => dialog_builder.build(),
    };

    let content = GtkBox::new(Orientation::Vertical, 12);
    content.set_margin_top(18);
    content.set_margin_bottom(18);
    content.set_margin_start(18);
    content.set_margin_end(18);

    let title_row = GtkBox::new(Orientation::Horizontal, 8);
    title_row.set_valign(Align::Center);
    let title = Label::new(Some(&format!("Shortcut for \"{}\"", spec.title)));
    title.set_xalign(0.0);
    title.add_css_class("heading");
    title_row.append(&icon::sized_image("keyboard", 16));
    title_row.append(&title);

    let hint = Label::new(Some(
        "Press the new key combination (include Ctrl, Alt, Shift, or F1–F12). Press Esc to cancel.",
    ));
    hint.set_xalign(0.0);
    hint.set_wrap(true);
    hint.add_css_class("dim-label");

    let current = prefs_state.borrow().shortcut_for(spec.id);
    let preview = Label::new(Some(&format!(
        "Current: {}",
        format_accel_display(&current)
    )));
    preview.add_css_class("settings-card");
    preview.set_halign(Align::Fill);

    let conflict_label = Label::new(None);
    conflict_label.set_xalign(0.0);
    conflict_label.set_wrap(true);
    conflict_label.add_css_class("error");
    conflict_label.set_visible(false);

    let actions = GtkBox::new(Orientation::Horizontal, 8);
    actions.set_halign(Align::End);
    let cancel_btn = Button::with_label("Cancel");
    actions.append(&cancel_btn);

    content.append(&title_row);
    content.append(&hint);
    content.append(&preview);
    content.append(&conflict_label);
    content.append(&actions);
    dialog.set_child(Some(&content));

    let dialog_cancel = dialog.clone();
    cancel_btn.connect_clicked(move |_| {
        dialog_cancel.close();
    });

    let key_ctrl = EventControllerKey::new();
    key_ctrl.set_propagation_phase(PropagationPhase::Capture);
    let dialog_key = dialog.clone();
    let prefs_state = prefs_state.clone();
    let on_update = on_update.clone();
    let parent_feedback = parent_feedback.clone();
    let key_btn = key_btn.clone();
    let clear_btn = clear_btn.clone();

    key_ctrl.connect_key_pressed(move |_, key, _, mods| {
        let relevant_mods = mods
            & (gdk::ModifierType::CONTROL_MASK
                | gdk::ModifierType::SHIFT_MASK
                | gdk::ModifierType::ALT_MASK
                | gdk::ModifierType::SUPER_MASK);
        if key == gdk::Key::Escape && relevant_mods.is_empty() {
            dialog_key.close();
            return glib::Propagation::Stop;
        }

        let Some(accel) = accel_from_key_event(key, mods) else {
            return glib::Propagation::Proceed;
        };

        let display = format_accel_display(&accel);
        if let Some(conflict) =
            find_duplicate_shortcut(&prefs_state.borrow().shortcuts, spec.id, &accel)
        {
            conflict_label.set_text(&format!(
                "{display} is already assigned to \"{}\". Choose a different shortcut.",
                conflict.title
            ));
            conflict_label.set_visible(true);
            return glib::Propagation::Stop;
        }

        conflict_label.set_visible(false);
        parent_feedback.set_visible(false);
        let id = spec.id.to_string();
        let accel_save = accel.clone();
        on_update(Box::new(move |p| {
            p.shortcuts.insert(id, accel_save);
        }));
        key_btn.set_label(&display);
        clear_btn.set_sensitive(true);
        dialog_key.close();
        glib::Propagation::Stop
    });

    dialog.add_controller(key_ctrl);
    dialog.present();
}

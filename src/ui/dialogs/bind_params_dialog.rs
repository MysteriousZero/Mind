use crate::db::query::CellValue;
use crate::services::sql::params::{CachedParamValue, ParamTypeMode, parse_bind_value};
use gtk::prelude::*;
use gtk::{
    Align, ApplicationWindow, Box as GtkBox, Button, DropDown, Entry, Grid, Label, Orientation,
    PolicyType, ScrolledWindow, Window,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Debug, Clone)]
pub struct ParamPromptItem {
    pub cache_key: String,
    pub label: String,
}

struct ParamFieldWidgets {
    item: ParamPromptItem,
    entry: Entry,
    type_dropdown: DropDown,
}

pub fn prompt_bind_parameters(
    parent: &ApplicationWindow,
    title: &str,
    items: &[ParamPromptItem],
    cache: &Rc<RefCell<HashMap<String, CachedParamValue>>>,
    on_submit: impl FnOnce(HashMap<String, CellValue>) + 'static,
) {
    let dialog = Window::builder()
        .title(title)
        .transient_for(parent)
        .modal(true)
        .default_width(480)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 12);
    outer.set_margin_start(16);
    outer.set_margin_end(16);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);

    let subtitle = Label::new(Some("Provide values for the SQL bind parameters below."));
    subtitle.set_xalign(0.0);
    subtitle.add_css_class("dim-label");
    outer.append(&subtitle);

    let grid = Grid::new();
    grid.set_row_spacing(8);
    grid.set_column_spacing(10);

    let mut fields = Vec::with_capacity(items.len());
    let mut first_entry: Option<Entry> = None;
    let cached_map = cache.borrow();

    for (row_idx, item) in items.iter().enumerate() {
        let name_label = Label::new(Some(&item.label));
        name_label.set_xalign(0.0);
        name_label.add_css_class("heading");

        let entry = Entry::new();
        entry.set_hexpand(true);
        entry.set_placeholder_text(Some("Value"));

        let type_dropdown = DropDown::from_strings(&ParamTypeMode::ALL_LABELS);

        if let Some(prev) = cached_map.get(&item.cache_key) {
            entry.set_text(&prev.text);
            type_dropdown.set_selected(prev.mode.to_index());
            if prev.mode == ParamTypeMode::Null {
                entry.set_sensitive(false);
            }
        }

        {
            let entry_for_mode = entry.clone();
            type_dropdown.connect_selected_notify(move |dd| {
                let is_null = ParamTypeMode::from_index(dd.selected()) == ParamTypeMode::Null;
                entry_for_mode.set_sensitive(!is_null);
            });
        }

        if first_entry.is_none() && entry.is_sensitive() {
            first_entry = Some(entry.clone());
        }

        let r = row_idx as i32;
        grid.attach(&name_label, 0, r, 1, 1);
        grid.attach(&entry, 1, r, 1, 1);
        grid.attach(&type_dropdown, 2, r, 1, 1);

        fields.push(ParamFieldWidgets {
            item: item.clone(),
            entry,
            type_dropdown,
        });
    }
    drop(cached_map);

    if items.len() > 6 {
        let scroll = ScrolledWindow::new();
        scroll.set_policy(PolicyType::Never, PolicyType::Automatic);
        scroll.set_min_content_height(240);
        scroll.set_max_content_height(360);
        scroll.set_child(Some(&grid));
        outer.append(&scroll);
    } else {
        outer.append(&grid);
    }

    let error_label = Label::new(None);
    error_label.add_css_class("error-label");
    error_label.set_xalign(0.0);
    error_label.set_wrap(true);
    error_label.set_visible(false);
    outer.append(&error_label);

    let footer = GtkBox::new(Orientation::Horizontal, 8);
    footer.set_halign(Align::End);
    let cancel_btn = Button::with_label("Cancel");
    let run_btn = Button::with_label("Run");
    run_btn.add_css_class("suggested-action");
    footer.append(&cancel_btn);
    footer.append(&run_btn);
    outer.append(&footer);

    dialog.set_child(Some(&outer));

    let fields_rc = Rc::new(fields);
    let on_submit_cb = Rc::new(RefCell::new(Some(on_submit)));

    let try_submit = {
        let dialog = dialog.clone();
        let error_label = error_label.clone();
        let fields_rc = fields_rc.clone();
        let cache = cache.clone();
        let on_submit_cb = on_submit_cb.clone();

        Rc::new(move || {
            let mut bound = HashMap::with_capacity(fields_rc.len());
            let mut updated_cache = Vec::with_capacity(fields_rc.len());

            for field in fields_rc.iter() {
                let raw = field.entry.text().to_string();
                let mode = ParamTypeMode::from_index(field.type_dropdown.selected());
                match parse_bind_value(&raw, mode, &field.item.label) {
                    Ok(value) => {
                        bound.insert(field.item.cache_key.clone(), value);
                        updated_cache.push((
                            field.item.cache_key.clone(),
                            CachedParamValue { text: raw, mode },
                        ));
                    }
                    Err(err) => {
                        error_label.set_text(&err);
                        error_label.set_visible(true);
                        return;
                    }
                }
            }

            {
                let mut cache_mut = cache.borrow_mut();
                for (key, cached) in updated_cache {
                    cache_mut.insert(key, cached);
                }
            }

            dialog.close();
            if let Some(cb) = on_submit_cb.borrow_mut().take() {
                cb(bound);
            }
        })
    };

    for field in fields_rc.iter() {
        let submit = try_submit.clone();
        field.entry.connect_activate(move |_| submit());
    }

    {
        let submit = try_submit.clone();
        run_btn.connect_clicked(move |_| submit());
    }

    {
        let dialog_cancel = dialog.clone();
        cancel_btn.connect_clicked(move |_| {
            dialog_cancel.close();
        });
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
    if let Some(entry) = first_entry {
        entry.grab_focus();
    }
}

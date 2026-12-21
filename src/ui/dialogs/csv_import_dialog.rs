use super::csv_import_preview::{
    DELIMITERS, EvaluatedImport, PreviewControls, build_refresh_preview,
};
use crate::db::backend::CsvImportRequest;
use crate::db::schema::SchemaSnapshot;
use crate::services::csv_import::{
    build_typed_rows, column_metadata_list, detect_delimiter, sanitize_identifier,
};
use gtk::prelude::*;
use gtk::{
    Align, ApplicationWindow, Box as GtkBox, Button, CheckButton, DropDown, Entry, Grid, Label,
    Orientation, PolicyType, ScrolledWindow, Window,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

pub fn show_csv_import_dialog(
    parent: &ApplicationWindow,
    csv_path: PathBuf,
    raw_csv: String,
    schema: Option<SchemaSnapshot>,
    on_import: impl FnOnce(CsvImportRequest) + 'static,
) {
    let file_name = csv_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("import.csv")
        .to_string();
    let default_table = csv_path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| sanitize_identifier(s, "imported_table"))
        .unwrap_or_else(|| "imported_table".to_string());

    let existing_tables = schema
        .as_ref()
        .map(|s| s.tables.clone())
        .unwrap_or_default();

    let dialog = Window::builder()
        .title(format!("Import CSV — {file_name}"))
        .transient_for(parent)
        .modal(true)
        .default_width(640)
        .default_height(520)
        .build();

    let outer = GtkBox::new(Orientation::Vertical, 12);
    outer.set_margin_start(16);
    outer.set_margin_end(16);
    outer.set_margin_top(16);
    outer.set_margin_bottom(16);

    // Header summary
    let summary_label = Label::new(None);
    summary_label.set_xalign(0.0);
    summary_label.add_css_class("heading");
    outer.append(&summary_label);

    // Target controls
    let target_grid = Grid::new();
    target_grid.set_row_spacing(8);
    target_grid.set_column_spacing(12);

    let mode_title = Label::new(Some("Destination"));
    mode_title.set_xalign(0.0);
    mode_title.add_css_class("dim-label");

    let mode_strings: Vec<&str> = if existing_tables.is_empty() {
        vec!["Create new table"]
    } else {
        vec!["Create new table", "Append to existing table"]
    };
    let mode_dropdown = DropDown::from_strings(&mode_strings);
    mode_dropdown.set_hexpand(true);

    let table_title = Label::new(Some("Table"));
    table_title.set_xalign(0.0);
    table_title.add_css_class("dim-label");

    let new_table_entry = Entry::new();
    new_table_entry.set_text(&default_table);
    new_table_entry.set_placeholder_text(Some("New table name"));
    new_table_entry.set_hexpand(true);

    let existing_names: Vec<&str> = existing_tables.iter().map(|t| t.name.as_str()).collect();
    let existing_dropdown = if existing_names.is_empty() {
        DropDown::from_strings(&["No tables available"])
    } else {
        DropDown::from_strings(&existing_names)
    };
    existing_dropdown.set_hexpand(true);
    existing_dropdown.set_visible(false);

    let target_box = GtkBox::new(Orientation::Horizontal, 0);
    target_box.set_hexpand(true);
    target_box.append(&new_table_entry);
    target_box.append(&existing_dropdown);

    let delim_title = Label::new(Some("Delimiter"));
    delim_title.set_xalign(0.0);
    delim_title.add_css_class("dim-label");

    let delim_labels: Vec<&str> = DELIMITERS.iter().map(|(_, label)| *label).collect();
    let delimiter_dropdown = DropDown::from_strings(&delim_labels);
    let initial_delim = detect_delimiter(&raw_csv, Some(&csv_path));
    if let Some(pos) = DELIMITERS.iter().position(|(ch, _)| *ch == initial_delim) {
        delimiter_dropdown.set_selected(pos as u32);
    }

    target_grid.attach(&mode_title, 0, 0, 1, 1);
    target_grid.attach(&mode_dropdown, 1, 0, 1, 1);
    target_grid.attach(&table_title, 0, 1, 1, 1);
    target_grid.attach(&target_box, 1, 1, 1, 1);
    target_grid.attach(&delim_title, 0, 2, 1, 1);
    target_grid.attach(&delimiter_dropdown, 1, 2, 1, 1);
    outer.append(&target_grid);

    // Check options
    let checks_row = GtkBox::new(Orientation::Horizontal, 16);
    let header_check = CheckButton::with_label("First row is header");
    header_check.set_active(true);
    let empty_null_check = CheckButton::with_label("Treat empty values as NULL");
    empty_null_check.set_active(true);
    checks_row.append(&header_check);
    checks_row.append(&empty_null_check);
    outer.append(&checks_row);

    // Preview scroll area
    let preview_title = Label::new(Some("Column Mapping & Preview"));
    preview_title.set_xalign(0.0);
    preview_title.add_css_class("dim-label");
    outer.append(&preview_title);

    let preview_container = GtkBox::new(Orientation::Vertical, 8);
    preview_container.set_margin_start(8);
    preview_container.set_margin_end(8);
    preview_container.set_margin_top(8);
    preview_container.set_margin_bottom(8);

    let preview_scroll = ScrolledWindow::new();
    preview_scroll.set_policy(PolicyType::Automatic, PolicyType::Automatic);
    preview_scroll.set_vexpand(true);
    preview_scroll.set_min_content_height(200);
    preview_scroll.set_child(Some(&preview_container));
    outer.append(&preview_scroll);

    let error_label = Label::new(None);
    error_label.add_css_class("error-label");
    error_label.set_xalign(0.0);
    error_label.set_wrap(true);
    error_label.set_visible(false);
    outer.append(&error_label);

    // Footer buttons
    let footer = GtkBox::new(Orientation::Horizontal, 8);
    footer.set_halign(Align::End);
    let cancel_btn = Button::with_label("Cancel");
    let import_btn = Button::with_label("Import");
    import_btn.add_css_class("suggested-action");
    footer.append(&cancel_btn);
    footer.append(&import_btn);
    outer.append(&footer);

    dialog.set_child(Some(&outer));

    let current_eval: Rc<RefCell<Option<EvaluatedImport>>> = Rc::new(RefCell::new(None));

    let refresh_preview = build_refresh_preview(PreviewControls {
        file_name,
        raw_csv,
        existing_tables,
        summary_label,
        mode_dropdown: mode_dropdown.clone(),
        new_table_entry: new_table_entry.clone(),
        existing_dropdown: existing_dropdown.clone(),
        delimiter_dropdown: delimiter_dropdown.clone(),
        header_check: header_check.clone(),
        empty_null_check: empty_null_check.clone(),
        preview_container,
        error_label: error_label.clone(),
        import_btn: import_btn.clone(),
        current_eval: current_eval.clone(),
    });
    refresh_preview();

    {
        let refresh = refresh_preview.clone();
        mode_dropdown.connect_selected_notify(move |_| refresh());
    }
    {
        let refresh = refresh_preview.clone();
        existing_dropdown.connect_selected_notify(move |_| refresh());
    }
    {
        let refresh = refresh_preview.clone();
        new_table_entry.connect_changed(move |_| refresh());
    }
    {
        let refresh = refresh_preview.clone();
        delimiter_dropdown.connect_selected_notify(move |_| refresh());
    }
    {
        let refresh = refresh_preview.clone();
        header_check.connect_toggled(move |_| refresh());
    }
    {
        let refresh = refresh_preview.clone();
        empty_null_check.connect_toggled(move |_| refresh());
    }

    {
        let dialog_cancel = dialog.clone();
        cancel_btn.connect_clicked(move |_| {
            dialog_cancel.close();
        });
    }

    let on_import_cb = Rc::new(RefCell::new(Some(on_import)));
    {
        let dialog_submit = dialog.clone();
        let error_submit = error_label.clone();
        let current_eval = current_eval.clone();
        import_btn.connect_clicked(move |_| {
            let eval_guard = current_eval.borrow();
            let Some(eval) = eval_guard.as_ref() else {
                return;
            };

            let rows = match build_typed_rows(&eval.parsed, &eval.mappings, eval.empty_as_null) {
                Ok(rows) => rows,
                Err(err) => {
                    error_submit.set_text(&err);
                    error_submit.set_visible(true);
                    return;
                }
            };

            let request = CsvImportRequest {
                table_name: eval.table_name.clone(),
                create_table: eval.create_table,
                columns: column_metadata_list(&eval.mappings),
                rows,
            };

            drop(eval_guard);
            dialog_submit.close();
            if let Some(cb) = on_import_cb.borrow_mut().take() {
                cb(request);
            }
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
}

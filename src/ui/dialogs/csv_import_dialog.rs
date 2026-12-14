use crate::db::backend::CsvImportRequest;
use crate::db::schema::SchemaSnapshot;
use crate::services::csv_import::{
    CsvColumnMapping, ParsedCsv, build_typed_rows, column_metadata_list, detect_delimiter,
    infer_column_types, map_csv_to_existing_table, mappings_for_new_table, parse_csv_str,
    sanitize_identifier,
};
use gtk::prelude::*;
use gtk::{
    Align, ApplicationWindow, Box as GtkBox, Button, CheckButton, DropDown, Entry, Grid, Label,
    Orientation, PolicyType, ScrolledWindow, Window,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

const PREVIEW_ROW_LIMIT: usize = 12;
const PREVIEW_CELL_MAX_CHARS: usize = 48;

const DELIMITERS: &[(char, &str)] = &[
    (',', "Comma (,)"),
    ('\t', "Tab (\\t)"),
    (';', "Semicolon (;)"),
    ('|', "Pipe (|)"),
];

fn truncate_preview(text: &str) -> String {
    let single_line = text.replace('\r', "").replace('\n', " ⏎ ");
    if single_line.chars().count() <= PREVIEW_CELL_MAX_CHARS {
        return single_line;
    }
    let truncated: String = single_line
        .chars()
        .take(PREVIEW_CELL_MAX_CHARS - 1)
        .collect();
    format!("{truncated}…")
}

struct EvaluatedImport {
    parsed: ParsedCsv,
    mappings: Vec<CsvColumnMapping>,
    create_table: bool,
    table_name: String,
    empty_as_null: bool,
}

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

    let refresh_preview = {
        let raw_csv = Rc::new(raw_csv);
        let existing_tables = Rc::new(existing_tables);
        let summary_label = summary_label.clone();
        let mode_dropdown = mode_dropdown.clone();
        let new_table_entry = new_table_entry.clone();
        let existing_dropdown = existing_dropdown.clone();
        let delimiter_dropdown = delimiter_dropdown.clone();
        let header_check = header_check.clone();
        let empty_null_check = empty_null_check.clone();
        let preview_container = preview_container.clone();
        let error_label = error_label.clone();
        let import_btn = import_btn.clone();
        let current_eval = current_eval.clone();

        Rc::new(move || {
            while let Some(child) = preview_container.first_child() {
                preview_container.remove(&child);
            }

            let append_mode = mode_dropdown.selected() == 1 && !existing_tables.is_empty();
            new_table_entry.set_visible(!append_mode);
            existing_dropdown.set_visible(append_mode);

            let delim_idx = delimiter_dropdown.selected() as usize;
            let delimiter = DELIMITERS.get(delim_idx).map(|(c, _)| *c).unwrap_or(',');
            let has_header = header_check.is_active();
            let empty_as_null = empty_null_check.is_active();

            let parsed = match parse_csv_str(&raw_csv, has_header, delimiter) {
                Ok(p) => p,
                Err(err) => {
                    summary_label.set_text(&format!("{file_name} — parse error"));
                    error_label.set_text(&err);
                    error_label.set_visible(true);
                    import_btn.set_sensitive(false);
                    *current_eval.borrow_mut() = None;
                    return;
                }
            };

            summary_label.set_text(&format!(
                "{file_name} — {} data row(s) × {} column(s)",
                parsed.rows.len(),
                parsed.headers.len()
            ));

            let (table_name, mappings_res) = if append_mode {
                let idx = existing_dropdown.selected() as usize;
                let Some(table) = existing_tables.get(idx) else {
                    error_label.set_text("Select a target table.");
                    error_label.set_visible(true);
                    import_btn.set_sensitive(false);
                    *current_eval.borrow_mut() = None;
                    return;
                };
                (
                    table.name.clone(),
                    map_csv_to_existing_table(&parsed, table),
                )
            } else {
                let name = new_table_entry.text().trim().to_string();
                let inferred = infer_column_types(&parsed, empty_as_null);
                let mappings = mappings_for_new_table(&parsed, &inferred);
                let res = if name.is_empty() {
                    Err("Enter a name for the new table.".to_string())
                } else if existing_tables
                    .iter()
                    .any(|t| t.name.eq_ignore_ascii_case(&name))
                {
                    Err(format!(
                        "Table \"{name}\" already exists. Switch destination to \"Append to existing table\" or choose another name."
                    ))
                } else {
                    Ok(mappings)
                };
                (name, res)
            };

            let mappings = match mappings_res {
                Ok(m) => m,
                Err(err) => {
                    error_label.set_text(&err);
                    error_label.set_visible(true);
                    import_btn.set_sensitive(false);
                    *current_eval.borrow_mut() = None;
                    return;
                }
            };

            // Build preview grid: row 0 = mapped column header + type, rows 1.. = sample data
            let grid = Grid::new();
            grid.set_column_spacing(14);
            grid.set_row_spacing(4);

            for (col_idx, map) in mappings.iter().enumerate() {
                let type_tag = if map.sql_type.is_empty() {
                    "ANY"
                } else {
                    map.sql_type.as_str()
                };
                let col_label = Label::new(Some(&format!("{} ({type_tag})", map.target_name)));
                col_label.set_xalign(0.0);
                col_label.add_css_class("heading");
                grid.attach(&col_label, col_idx as i32, 0, 1, 1);
            }

            for (r_idx, row) in parsed.rows.iter().take(PREVIEW_ROW_LIMIT).enumerate() {
                for (col_idx, map) in mappings.iter().enumerate() {
                    let raw = row.get(map.csv_index).map(String::as_str).unwrap_or("");
                    let cell_label = if empty_as_null && raw.is_empty() {
                        let lbl = Label::new(Some("NULL"));
                        lbl.add_css_class("dim-label");
                        lbl
                    } else {
                        Label::new(Some(&truncate_preview(raw)))
                    };
                    cell_label.set_xalign(0.0);
                    grid.attach(&cell_label, col_idx as i32, (r_idx + 1) as i32, 1, 1);
                }
            }

            preview_container.append(&grid);

            if parsed.rows.len() > PREVIEW_ROW_LIMIT {
                let more = Label::new(Some(&format!(
                    "Showing first {PREVIEW_ROW_LIMIT} of {} rows.",
                    parsed.rows.len()
                )));
                more.set_xalign(0.0);
                more.add_css_class("dim-label");
                more.add_css_class("caption");
                preview_container.append(&more);
            }

            error_label.set_visible(false);
            import_btn.set_sensitive(true);
            *current_eval.borrow_mut() = Some(EvaluatedImport {
                parsed,
                mappings,
                create_table: !append_mode,
                table_name,
                empty_as_null,
            });
        })
    };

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

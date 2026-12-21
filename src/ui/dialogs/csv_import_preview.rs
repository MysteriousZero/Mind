use crate::db::schema::TableSchema;
use crate::services::csv_import::{
    CsvColumnMapping, ParsedCsv, infer_column_types, map_csv_to_existing_table,
    mappings_for_new_table, parse_csv_str,
};
use gtk::prelude::*;
use gtk::{Box as GtkBox, Button, CheckButton, DropDown, Entry, Grid, Label};
use std::cell::RefCell;
use std::rc::Rc;

const PREVIEW_ROW_LIMIT: usize = 12;
const PREVIEW_CELL_MAX_CHARS: usize = 48;

pub(super) const DELIMITERS: &[(char, &str)] = &[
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

pub(super) struct EvaluatedImport {
    pub parsed: ParsedCsv,
    pub mappings: Vec<CsvColumnMapping>,
    pub create_table: bool,
    pub table_name: String,
    pub empty_as_null: bool,
}

pub(super) struct PreviewControls {
    pub file_name: String,
    pub raw_csv: String,
    pub existing_tables: Vec<TableSchema>,
    pub summary_label: Label,
    pub mode_dropdown: DropDown,
    pub new_table_entry: Entry,
    pub existing_dropdown: DropDown,
    pub delimiter_dropdown: DropDown,
    pub header_check: CheckButton,
    pub empty_null_check: CheckButton,
    pub preview_container: GtkBox,
    pub error_label: Label,
    pub import_btn: Button,
    pub current_eval: Rc<RefCell<Option<EvaluatedImport>>>,
}

pub(super) fn build_refresh_preview(c: PreviewControls) -> Rc<dyn Fn()> {
    let file_name = c.file_name;
    let raw_csv = c.raw_csv;
    let existing_tables = c.existing_tables;
    let summary_label = c.summary_label;
    let mode_dropdown = c.mode_dropdown;
    let new_table_entry = c.new_table_entry;
    let existing_dropdown = c.existing_dropdown;
    let delimiter_dropdown = c.delimiter_dropdown;
    let header_check = c.header_check;
    let empty_null_check = c.empty_null_check;
    let preview_container = c.preview_container;
    let error_label = c.error_label;
    let import_btn = c.import_btn;
    let current_eval = c.current_eval;

    let raw_csv = Rc::new(raw_csv);
    let existing_tables = Rc::new(existing_tables);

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
}

use crate::db::query::CellValue;
use gtk::gdk;
use gtk::prelude::*;
use std::fmt::Write as _;

pub fn format_cell_raw(value: &CellValue) -> String {
    match value {
        CellValue::Null => "NULL".to_string(),
        CellValue::Integer(n) => n.to_string(),
        CellValue::Float(f) => f.to_string(),
        CellValue::Text(s) => s.clone(),
        CellValue::Bytes(bytes) => format_bytes_hex(bytes),
    }
}

pub(super) fn format_bytes_hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2 + 3);
    hex.push_str("X'");
    for byte in bytes {
        let _ = write!(&mut hex, "{byte:02X}");
    }
    hex.push('\'');
    hex
}

pub fn format_row_tsv(row: &[CellValue]) -> String {
    row.iter()
        .map(|value| match value {
            CellValue::Null => "NULL".to_string(),
            CellValue::Integer(n) => n.to_string(),
            CellValue::Float(f) => f.to_string(),
            CellValue::Text(s) => s
                .replace('\\', "\\\\")
                .replace('\t', "\\t")
                .replace('\r', "\\r")
                .replace('\n', "\\n"),
            CellValue::Bytes(bytes) => format_bytes_hex(bytes),
        })
        .collect::<Vec<_>>()
        .join("\t")
}

pub(super) fn format_csv_text(s: &str) -> String {
    let needs_quoting = s == "NULL" || s.contains([',', '"', '\n', '\r']);
    if needs_quoting {
        let escaped = s.replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        s.to_string()
    }
}

fn format_csv_field(value: &CellValue) -> String {
    match value {
        CellValue::Null => "NULL".to_string(),
        CellValue::Integer(n) => n.to_string(),
        CellValue::Float(f) => f.to_string(),
        CellValue::Bytes(bytes) => format_bytes_hex(bytes),
        CellValue::Text(s) => format_csv_text(s),
    }
}

pub fn format_row_csv(row: &[CellValue]) -> String {
    row.iter()
        .map(format_csv_field)
        .collect::<Vec<_>>()
        .join(",")
}

fn quote_sql_identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn format_sql_literal(value: &CellValue) -> String {
    match value {
        CellValue::Null => "NULL".to_string(),
        CellValue::Integer(n) => n.to_string(),
        CellValue::Float(f) => {
            if f.is_finite() {
                f.to_string()
            } else {
                "NULL".to_string()
            }
        }
        CellValue::Text(s) => format!("'{}'", s.replace('\'', "''")),
        CellValue::Bytes(bytes) => format_bytes_hex(bytes),
    }
}

pub fn format_row_insert(table_name: &str, columns: &[String], row: &[CellValue]) -> String {
    let quoted_table = quote_sql_identifier(table_name);
    let quoted_columns = columns
        .iter()
        .map(|col| quote_sql_identifier(col))
        .collect::<Vec<_>>()
        .join(", ");
    let values = row
        .iter()
        .map(format_sql_literal)
        .collect::<Vec<_>>()
        .join(", ");

    format!("INSERT INTO {quoted_table} ({quoted_columns}) VALUES ({values});")
}

pub fn copy_to_clipboard(text: &str) {
    if let Some(display) = gdk::Display::default() {
        display.clipboard().set_text(text);
    }
}

#[cfg(test)]
mod tests {
    use super::{format_cell_raw, format_row_csv, format_row_insert, format_row_tsv};
    use crate::db::query::CellValue;

    #[test]
    fn formats_raw_cell_values_for_clipboard() {
        assert_eq!(format_cell_raw(&CellValue::Null), "NULL");
        assert_eq!(format_cell_raw(&CellValue::Integer(42)), "42");
        assert_eq!(format_cell_raw(&CellValue::Float(3.5)), "3.5");
        assert_eq!(
            format_cell_raw(&CellValue::Text("hello\nworld".to_string())),
            "hello\nworld"
        );
        assert_eq!(
            format_cell_raw(&CellValue::Bytes(vec![0xCA, 0xFE])),
            "X'CAFE'"
        );
    }

    #[test]
    fn formats_row_as_tsv_and_csv_with_null_and_escaping() {
        let row = vec![
            CellValue::Integer(1),
            CellValue::Null,
            CellValue::Text("a, \"b\"\tc".to_string()),
            CellValue::Text("NULL".to_string()),
        ];

        assert_eq!(format_row_tsv(&row), "1\tNULL\ta, \"b\"\\tc\tNULL");
        assert_eq!(format_row_csv(&row), "1,NULL,\"a, \"\"b\"\"\tc\",\"NULL\"");
    }

    #[test]
    fn formats_row_as_insert_statement() {
        let columns = vec![
            "id".to_string(),
            "name".to_string(),
            "note".to_string(),
            "raw".to_string(),
        ];
        let row = vec![
            CellValue::Integer(7),
            CellValue::Text("O'Reilly".to_string()),
            CellValue::Null,
            CellValue::Bytes(vec![0xDE, 0xAD]),
        ];

        assert_eq!(
            format_row_insert("my \"orders\"", &columns, &row),
            "INSERT INTO \"my \"\"orders\"\"\" (\"id\", \"name\", \"note\", \"raw\") VALUES (7, 'O''Reilly', NULL, X'DEAD');"
        );
    }
}

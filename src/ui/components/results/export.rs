use super::clipboard::{format_bytes_hex, format_csv_text, format_row_csv};
use crate::db::query::{CellValue, QueryResult};
use std::fmt::Write as _;

pub fn format_query_result_csv(result: &QueryResult) -> String {
    let mut out = String::new();
    let headers: Vec<String> = result
        .columns
        .iter()
        .map(|col| format_csv_text(col))
        .collect();
    out.push_str(&headers.join(","));
    out.push('\n');

    for row in &result.rows {
        out.push_str(&format_row_csv(row));
        out.push('\n');
    }
    out
}

pub fn format_query_result_json(result: &QueryResult) -> String {
    if result.rows.is_empty() {
        return "[]\n".to_string();
    }

    let mut out = String::from("[\n");
    for (row_idx, row) in result.rows.iter().enumerate() {
        out.push_str("  {\n");
        for (col_idx, col_name) in result.columns.iter().enumerate() {
            out.push_str("    ");
            push_json_string(&mut out, col_name);
            out.push_str(": ");
            let value = row.get(col_idx).unwrap_or(&CellValue::Null);
            push_json_value(&mut out, value);
            if col_idx + 1 < result.columns.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str("  }");
        if row_idx + 1 < result.rows.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("]\n");
    out
}

fn push_json_value(out: &mut String, value: &CellValue) {
    match value {
        CellValue::Null => out.push_str("null"),
        CellValue::Integer(n) => {
            let _ = write!(out, "{n}");
        }
        CellValue::Float(f) => {
            if f.is_finite() {
                let _ = write!(out, "{f}");
            } else {
                out.push_str("null");
            }
        }
        CellValue::Text(s) => push_json_string(out, s),
        CellValue::Bytes(bytes) => push_json_string(out, &format_bytes_hex(bytes)),
    }
}

fn push_json_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::{format_query_result_csv, format_query_result_json};
    use crate::db::query::{CellValue, QueryResult};

    fn sample_result() -> QueryResult {
        QueryResult {
            columns: vec![
                "id".to_string(),
                "full, name".to_string(),
                "note".to_string(),
                "blob".to_string(),
            ],
            rows: vec![
                vec![
                    CellValue::Integer(1),
                    CellValue::Text("Ada \"Lovelace\"\n".to_string()),
                    CellValue::Null,
                    CellValue::Bytes(vec![0xDE, 0xAD]),
                ],
                vec![
                    CellValue::Integer(2),
                    CellValue::Text("NULL".to_string()),
                    CellValue::Float(3.5),
                    CellValue::Null,
                ],
            ],
            affected_rows: None,
        }
    }

    #[test]
    fn exports_query_result_as_csv() {
        let csv = format_query_result_csv(&sample_result());
        assert_eq!(
            csv,
            "id,\"full, name\",note,blob\n1,\"Ada \"\"Lovelace\"\"\n\",NULL,X'DEAD'\n2,\"NULL\",3.5,NULL\n"
        );
    }

    #[test]
    fn exports_query_result_as_json() {
        let json = format_query_result_json(&sample_result());
        let expected = "\
[
  {
    \"id\": 1,
    \"full, name\": \"Ada \\\"Lovelace\\\"\\n\",
    \"note\": null,
    \"blob\": \"X'DEAD'\"
  },
  {
    \"id\": 2,
    \"full, name\": \"NULL\",
    \"note\": 3.5,
    \"blob\": null
  }
]
";
        assert_eq!(json, expected);
    }
}
